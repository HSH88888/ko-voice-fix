//! kvf-modelgen — ko-voice-fix 모델(.kvf) 생성기 + 4세대 두뇌 학습기.
//!
//! `data/` 의 한국어 자료에서 어휘·문맥을 모아, 100KB / 200KB / 1MB / 2MB 네 가지
//! 크기의 모델을 만든다. 크기는 "대략"이 아니라 **정확히** 맞춘다.
//!
//! 1.1.0 부터는 여기서 **4세대 두뇌**(Engram 표 + Sparse Attention + MoE)를
//! 오프라인으로 학습해 모델 안에 함께 넣는다:
//!
//! 1. 어휘·구(句)·문맥 표를 만든다.
//! 2. Engram 표를 skip-gram(부정 표본)으로 배운다 — 분야 낱말끼리 뜻이 가까워진다.
//! 3. Indexer(문맥에서 읽을 낱말 고르기)를 대조 학습으로 맞춘다.
//! 4. 실제 STT 오인 문장 + 합성 잡음 문장으로 MoE 를 학습한다
//!    (바른 후보가 "그대로 두기"보다 로그확률이 높아지도록).
//!
//! 실행: `cargo run -p kvf-modelgen` (또는 `sh rust/build.sh --models`)

use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;

use ko_voice_fix::brain::{self, Brain, Params, DIM, EXPERTS, FEAT};
use ko_voice_fix::hangul;
use ko_voice_fix::model::{
    token_hash, Alias, Model, ModelSpec, Phrase, Word, FLAG_INFLECTED, FLAG_LATIN, FLAG_PROPER,
};
use ko_voice_fix::phonetic;

/// 크기 · 목표 바이트 · 파일 이름 · Engram 표 줄 수
const TARGETS: [(u16, usize, &str, usize); 4] = [
    (1, 100 * 1024, "kvf_100k.kvf", 128),
    (2, 200 * 1024, "kvf_200k.kvf", 512),
    (3, 1024 * 1024, "kvf_1m.kvf", 4096),
    (4, 2 * 1024 * 1024, "kvf_2m.kvf", 8192),
];

const WINDOW: usize = 2;
const NEGATIVES: usize = 3;
const EMB_EPOCHS: usize = 6;
const ATTN_EPOCHS: usize = 12;
const MOE_EPOCHS: usize = 90;

fn data_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("data")
}

// ── 결정적 난수 ──────────────────────────────────────────────────────────────

struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Rng {
        Rng(seed | 1)
    }
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    fn f32(&mut self) -> f32 {
        (self.next() >> 40) as f32 / 16_777_216.0
    }
    fn range(&mut self, a: f32, b: f32) -> f32 {
        a + (b - a) * self.f32()
    }
    fn below(&mut self, n: usize) -> usize {
        if n == 0 {
            0
        } else {
            (self.next() % n as u64) as usize
        }
    }
    fn shuffle<T>(&mut self, v: &mut [T]) {
        for i in (1..v.len()).rev() {
            let j = self.below(i + 1);
            v.swap(i, j);
        }
    }
}

// ── 자료 읽기 ────────────────────────────────────────────────────────────────

fn read_banded(name: &str) -> Vec<(String, u16)> {
    let path = data_dir().join(name);
    let text =
        fs::read_to_string(&path).unwrap_or_else(|e| panic!("{} 읽기 실패: {}", path.display(), e));
    let mut out = Vec::new();
    let mut band: u16 = 1000;
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(rest) = line.strip_prefix("#band") {
            band = rest.trim().parse().unwrap_or(1000);
            continue;
        }
        if line.starts_with('#') {
            continue;
        }
        out.push((line.to_string(), band));
    }
    out
}

fn read_plain(name: &str) -> Vec<String> {
    let path = data_dir().join(name);
    let text =
        fs::read_to_string(&path).unwrap_or_else(|e| panic!("{} 읽기 실패: {}", path.display(), e));
    text.lines()
        .map(|l| l.trim())
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(|l| l.to_string())
        .collect()
}

/// 줄마다 "들은 글 => 바른 글"
fn read_pairs(name: &str) -> Vec<(Vec<String>, Vec<String>)> {
    read_plain(name)
        .into_iter()
        .filter_map(|line| {
            let (raw, gold) = line.split_once("=>")?;
            let r: Vec<String> = raw.split_whitespace().map(|s| s.to_string()).collect();
            let g: Vec<String> = gold.split_whitespace().map(|s| s.to_string()).collect();
            if r.is_empty() || g.is_empty() {
                None
            } else {
                Some((r, g))
            }
        })
        .collect()
}

fn read_aliases(name: &str, weight: u16) -> Vec<Alias> {
    let path = data_dir().join(name);
    let text =
        fs::read_to_string(&path).unwrap_or_else(|e| panic!("{} 읽기 실패: {}", path.display(), e));
    let mut out = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((left, right)) = line.split_once("=>") else { continue };
        let to = right.trim().to_string();
        if to.is_empty() {
            continue;
        }
        for variant in left.split('|') {
            let from = variant.trim();
            if from.is_empty() {
                continue;
            }
            out.push(Alias { from: from.to_string(), to: to.clone(), weight });
        }
    }
    out
}

fn last_jong(s: &str) -> Option<usize> {
    let c = s.chars().last()?;
    hangul::decompose(c).map(|(_, _, jong)| jong)
}

fn particle_form(noun: &str, pair: &str) -> String {
    if let Some((a, b)) = pair.split_once('/') {
        let jong = last_jong(noun).unwrap_or(0);
        if a == "으로" {
            return format!("{}{}", noun, if jong == 0 || jong == 8 { b } else { a });
        }
        return format!("{}{}", noun, if jong == 0 { b } else { a });
    }
    format!("{}{}", noun, pair)
}

fn band_scale(freq: u16, num: u32, den: u32) -> u16 {
    ((freq as u32 * num / den).max(60)).min(60_000) as u16
}

// ── 어휘 ─────────────────────────────────────────────────────────────────────

struct Pool {
    map: HashMap<String, usize>,
    items: Vec<Word>,
}

impl Pool {
    fn new() -> Pool {
        Pool { map: HashMap::new(), items: Vec::new() }
    }

    fn add(&mut self, text: &str, freq: u16, flags: u8) {
        let text = text.trim();
        if text.is_empty() {
            return;
        }
        if let Some(i) = self.map.get(text) {
            let w = &mut self.items[*i];
            if freq > w.freq {
                w.freq = freq;
            }
            w.flags |= flags;
            return;
        }
        self.map.insert(text.to_string(), self.items.len());
        self.items.push(Word { text: text.to_string(), freq, flags });
    }

    fn bump(&mut self, text: &str, extra: u16) {
        if let Some(i) = self.map.get(text) {
            let w = &mut self.items[*i];
            w.freq = w.freq.saturating_add(extra).min(60_000);
        }
    }
}

/// 글자 그대로 낱말만(문장부호 제거)
fn clean_token(t: &str) -> String {
    t.chars().filter(|c| c.is_alphanumeric()).collect()
}

// ── 학습 예 ──────────────────────────────────────────────────────────────────

#[derive(Clone)]
struct Example {
    toks: Vec<String>,
    start: usize,
    span: usize,
    gold: Option<String>,
}

fn token_diff(raw: &[String], gold: &[String]) -> Vec<(usize, usize, usize, usize)> {
    // LCS 뒤 서로 다른 구간을 (raw_start, raw_len, gold_start, gold_len) 로
    let n = raw.len();
    let m = gold.len();
    let mut dp = vec![vec![0u16; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            dp[i][j] = if raw[i] == gold[j] {
                dp[i + 1][j + 1] + 1
            } else {
                dp[i + 1][j].max(dp[i][j + 1])
            };
        }
    }
    let mut blocks = Vec::new();
    let (mut i, mut j) = (0usize, 0usize);
    let (mut rs, mut gs) = (0usize, 0usize);
    while i < n && j < m {
        if raw[i] == gold[j] {
            if i > rs || j > gs {
                blocks.push((rs, i - rs, gs, j - gs));
            }
            i += 1;
            j += 1;
            rs = i;
            gs = j;
        } else if dp[i + 1][j] >= dp[i][j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }
    if i < n || j < m {
        blocks.push((rs, n - rs, gs, m - gs));
    }
    blocks
}

/// 한 음절을 소리가 비슷한 다른 음절로 바꾼다
fn mutate_syllable(rng: &mut Rng, c: char) -> Option<char> {
    let (cho, jung, jong) = hangul::decompose(c)?;
    match rng.below(4) {
        0 => Some(hangul::compose(cho, (jung + 1) % 21, jong)),
        1 => Some(hangul::compose(cho, jung, if jong == 0 { 4 } else { 0 })),
        2 => Some(hangul::compose((cho + 1) % 19, jung, jong)),
        _ => Some(hangul::compose(cho, jung, if jong == 0 { 0 } else { (jong + 1) % 28 })),
    }
}

fn mutate_word(rng: &mut Rng, w: &str, model: &Model) -> Option<String> {
    let chars: Vec<char> = w.chars().collect();
    if chars.len() < 2 {
        return None;
    }
    for _ in 0..8 {
        let i = rng.below(chars.len());
        let mut out = chars.clone();
        match rng.below(3) {
            0 => {
                if out.len() >= 3 {
                    out.remove(i);
                } else {
                    continue;
                }
            }
            _ => {
                out[i] = mutate_syllable(rng, out[i])?;
            }
        }
        let s: String = out.iter().collect();
        if s != w && !model.contains(&s) && s.chars().all(hangul::is_syllable) {
            return Some(s);
        }
    }
    None
}

/// 문장 하나를 STT 잡음처럼 망가뜨린 학습 예 (바른 조각도 함께)
fn noisy_example(rng: &mut Rng, toks: &[String], model: &Model) -> Option<Example> {
    if toks.len() < 3 {
        return None;
    }
    let mut idxs: Vec<usize> = (0..toks.len())
        .filter(|i| {
            let w = &toks[*i];
            hangul::syllable_count(w) >= 2 && w.chars().all(hangul::is_syllable) && model.contains(w)
        })
        .collect();
    if idxs.is_empty() {
        return None;
    }
    rng.shuffle(&mut idxs);
    let i = idxs[0];
    let w = toks[i].clone();
    let kind = rng.below(4);
    let mut raw = toks.to_vec();
    let (start, span, gold);
    match kind {
        0 | 1 => {
            let muted = mutate_word(rng, &w, model)?;
            raw[i] = muted;
            start = i;
            span = 1;
            gold = w.clone();
        }
        2 => {
            // 낱말 둘을 붙여서 하나로 (STT 가 자주 그렇게 붙인다)
            if i + 1 >= toks.len() || !toks[i + 1].chars().all(hangul::is_syllable) {
                return None;
            }
            let merged = format!("{}{}", toks[i], toks[i + 1]);
            if model.contains(&merged) {
                return None;
            }
            raw[i] = merged;
            raw.remove(i + 1);
            start = i;
            span = 1;
            gold = format!("{} {}", toks[i], toks[i + 1]);
        }
        _ => {
            // 한 낱말을 둘로 (STT 가 자주 그렇게 나눈다)
            let chars: Vec<char> = w.chars().collect();
            if chars.len() < 4 {
                return None;
            }
            let cut = 1 + rng.below(chars.len() - 2);
            let a: String = chars[..cut].iter().collect();
            let b: String = chars[cut..].iter().collect();
            if model.contains(&a) || model.contains(&b) {
                return None;
            }
            raw[i] = a;
            raw.insert(i + 1, b);
            start = i;
            span = 2;
            gold = w.clone();
        }
    }
    Some(Example { toks: raw, start, span, gold: Some(gold) })
}

/// 멀쩡한 문장 — 여기서 무엇도 바뀌면 안 된다(그대로 두기가 정답)
fn clean_example(rng: &mut Rng, toks: &[String], model: &Model) -> Option<Example> {
    if toks.len() < 3 {
        return None;
    }
    let mut idxs: Vec<usize> = (0..toks.len())
        .filter(|i| hangul::syllable_count(&toks[*i]) >= 2)
        .collect();
    if idxs.is_empty() {
        return None;
    }
    rng.shuffle(&mut idxs);
    let i = idxs[0];
    let mut raw = toks.to_vec();
    // 낱말 하나를 다른 분야의 낱말로 바꿔, 문맥에 안 맞는 말을 그대로 두게 한다
    let mut other: Vec<&Word> = model.words.iter().filter(|w| w.text != toks[i]).collect();
    if other.is_empty() {
        return None;
    }
    rng.shuffle(&mut other);
    let pick = other[rng.below(other.len().min(80))].text.clone();
    if pick.chars().all(hangul::is_syllable) {
        raw[i] = pick;
    }
    Some(Example { toks: raw, start: i, span: 1, gold: None })
}

// ── 두뇌 학습 ────────────────────────────────────────────────────────────────

fn sigmoid(x: f32) -> f32 {
    1.0 / (1.0 + (-x).exp())
}

fn dot8(a: &[f32; DIM], b: &[f32; DIM]) -> f32 {
    let mut s = 0.0;
    for d in 0..DIM {
        s += a[d] * b[d];
    }
    s
}

/// Engram 표를 skip-gram(부정 표본)으로 배운다.
fn train_engram(model: &mut Model, corpus: &[Vec<String>], rng: &mut Rng) {
    let Some(b) = model.brain.as_mut() else { return };
    for row in b.engram.table.iter_mut() {
        *row = rng.range(-0.03, 0.03);
    }
    for s in corpus {
        for w in s {
            let keys = brain::word_keys(w);
            for k in keys {
                b.engram.mark(k);
            }
        }
    }
    // 부정 표본을 뽑을 빈도 목록
    let mut freq: HashMap<&str, usize> = HashMap::new();
    for s in corpus {
        for w in s {
            *freq.entry(w.as_str()).or_insert(0) += 1;
        }
    }
    let mut vocab: Vec<(&str, usize)> = freq.into_iter().collect();
    vocab.sort_by(|a, b| a.0.cmp(b.0));
    let mut weighted: Vec<usize> = Vec::new();
    for (i, (_, c)) in vocab.iter().enumerate() {
        for _ in 0..(*c).min(8) {
            weighted.push(i);
        }
    }
    let lr = 0.18f32;
    for _ in 0..EMB_EPOCHS {
        for s in corpus {
            let n = s.len();
            if n < 2 {
                continue;
            }
            for i in 0..n {
                for d in 1..=WINDOW {
                    for j in [i.wrapping_sub(d), i + d] {
                        if j >= n || j == i {
                            continue;
                        }
                        let a = b.engram.embed(&s[i]);
                        let o = b.engram.embed(&s[j]);
                        if a.iter().all(|v| *v == 0.0) || o.iter().all(|v| *v == 0.0) {
                            continue;
                        }
                        let g = sigmoid(dot8(&a, &o)) - 1.0;
                        let mut da = [0.0f32; DIM];
                        let mut ddo = [0.0f32; DIM];
                        for k in 0..DIM {
                            da[k] = g * o[k];
                            ddo[k] = g * a[k];
                        }
                        // 부정 표본 — 닮으면 안 되는 말
                        let mut neg_grads: Vec<(String, [f32; DIM])> = Vec::new();
                        for _ in 0..NEGATIVES {
                            if weighted.is_empty() {
                                break;
                            }
                            let pick = vocab[weighted[rng.below(weighted.len())]].0;
                            if pick == s[i] || pick == s[j] {
                                continue;
                            }
                            let e = b.engram.embed(pick);
                            if e.iter().all(|v| *v == 0.0) {
                                continue;
                            }
                            let gn = sigmoid(dot8(&a, &e));
                            let mut dneg = [0.0f32; DIM];
                            for k in 0..DIM {
                                da[k] += gn * e[k];
                                dneg[k] = gn * a[k];
                            }
                            neg_grads.push((pick.to_string(), dneg));
                        }
                        b.engram.apply_grad(&s[i], &da, lr);
                        b.engram.apply_grad(&s[j], &ddo, lr);
                        for (w, g2) in neg_grads {
                            b.engram.apply_grad(&w, &g2, lr);
                        }
                    }
                }
            }
        }
    }
}

fn pool_ctx(
    model: &Model,
    toks: &[&str],
    start: usize,
    span: usize,
    q: &[f32; DIM],
    pos: &[f32; 4],
) -> ([f32; DIM], usize) {
    let Some(b) = model.brain.as_ref() else { return ([0.0; DIM], 0) };
    let end = start + span;
    let mut scores: Vec<(f32, [f32; DIM])> = Vec::new();
    for (i, t) in toks.iter().enumerate() {
        if i >= start && i < end {
            continue;
        }
        let e = b.engram.embed(t);
        if e.iter().all(|v| *v == 0.0) {
            continue;
        }
        let dist = if i < start { start - i } else { i - end + 1 };
        let p = dist.min(3);
        let mut sc = pos[p];
        for d in 0..DIM {
            sc += q[d] * e[d];
        }
        scores.push((sc, e));
    }
    if scores.is_empty() {
        return ([0.0; DIM], 0);
    }
    scores.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
    scores.truncate(3);
    let m = scores[0].0;
    let mut z = 0.0f32;
    for (sc, _) in &scores {
        z += (sc - m).exp();
    }
    let mut ctx = [0.0f32; DIM];
    for (sc, e) in &scores {
        let a = (sc - m).exp() / z;
        for d in 0..DIM {
            ctx[d] += a * e[d];
        }
    }
    (ctx, scores.len())
}

/// Indexer(q·idx_pos)를 "문맥 벡터가 바른 후보 쪽을 보게" 대조 학습한다.
fn train_attention(model: &mut Model, examples: &[Example], rng: &mut Rng) {
    if model.brain.is_none() {
        return;
    }
    let mut q = model.brain.as_ref().unwrap().params.q;
    let mut pos = model.brain.as_ref().unwrap().params.idx_pos;
    let eps = 0.02f32;
    let lr = 0.05f32;
    for _ in 0..ATTN_EPOCHS {
        for ex in examples {
            let Some(gold) = ex.gold.as_ref() else { continue };
            let toks: Vec<&str> = ex.toks.iter().map(|s| s.as_str()).collect();
            if ex.start + ex.span > toks.len() {
                continue;
            }
            let emb_gold = model.brain.as_ref().unwrap().engram.embed(&gold.replace(' ', ""));
            if emb_gold.iter().all(|v| *v == 0.0) {
                continue;
            }
            let neg = model.words[rng.below(model.words.len())].text.clone();
            let emb_neg = model.brain.as_ref().unwrap().engram.embed(&neg);
            let objective = |q: &[f32; DIM], pos: &[f32; 4]| -> f32 {
                let (ctx, _) = pool_ctx(model, &toks, ex.start, ex.span, q, pos);
                let c = cos8(&ctx, &emb_gold);
                let n = if emb_neg.iter().all(|v| *v == 0.0) { 0.0 } else { cos8(&ctx, &emb_neg) };
                c - 0.35 * n
            };
            let base = objective(&q, &pos);
            let mut gq = [0.0f32; DIM];
            let mut gp = [0.0f32; 4];
            for d in 0..DIM {
                let mut q2 = q;
                q2[d] += eps;
                gq[d] = (objective(&q2, &pos) - base) / eps;
            }
            for d in 0..4 {
                let mut p2 = pos;
                p2[d] += eps;
                gp[d] = (objective(&q, &p2) - base) / eps;
            }
            let mut norm = 0.0;
            for d in 0..DIM {
                norm += gq[d] * gq[d];
            }
            norm = norm.sqrt().max(1.0);
            for d in 0..DIM {
                q[d] += lr * gq[d] / norm;
            }
            for d in 0..4 {
                pos[d] += lr * gp[d];
            }
        }
    }
    let b = model.brain.as_mut().unwrap();
    b.params.q = q;
    b.params.idx_pos = pos;
}

fn cos8(a: &[f32; DIM], b: &[f32; DIM]) -> f32 {
    let na = dot8(a, a).sqrt();
    let nb = dot8(b, b).sqrt();
    if na <= 1e-6 || nb <= 1e-6 {
        0.0
    } else {
        (dot8(a, b) / (na * nb)).clamp(-1.0, 1.0)
    }
}

// 파라미터 평탄 배열 배치
fn flat_len() -> usize {
    DIM + 4 + EXPERTS * (DIM + 1 + 1 + FEAT + DIM + DIM + DIM)
}

fn base_of(e: usize) -> usize {
    DIM + 4 + e * (DIM + 1 + 1 + FEAT + DIM + DIM + DIM)
}

fn flatten(p: &Params) -> Vec<f32> {
    let mut v = Vec::with_capacity(flat_len());
    v.extend_from_slice(&p.q);
    v.extend_from_slice(&p.idx_pos);
    for e in 0..EXPERTS {
        v.extend_from_slice(&p.rw[e]);
        v.push(p.rb[e]);
        v.push(p.ex[e].b);
        v.extend_from_slice(&p.ex[e].w);
        v.extend_from_slice(&p.ex[e].v);
        v.extend_from_slice(&p.ex[e].u);
        v.extend_from_slice(&p.ex[e].m);
    }
    v
}

fn unflatten(v: &[f32], p: &mut Params) {
    let mut i = 0usize;
    for d in 0..DIM {
        p.q[d] = v[i];
        i += 1;
    }
    for d in 0..4 {
        p.idx_pos[d] = v[i];
        i += 1;
    }
    for e in 0..EXPERTS {
        for d in 0..DIM {
            p.rw[e][d] = v[i];
            i += 1;
        }
        p.rb[e] = v[i];
        i += 1;
        p.ex[e].b = v[i];
        i += 1;
        for f in 0..FEAT {
            p.ex[e].w[f] = v[i];
            i += 1;
        }
        for d in 0..DIM {
            p.ex[e].v[d] = v[i];
            i += 1;
        }
        for d in 0..DIM {
            p.ex[e].u[d] = v[i];
            i += 1;
        }
        for d in 0..DIM {
            p.ex[e].m[d] = v[i];
            i += 1;
        }
    }
}

/// MoE 다시 고르기 학습 — 바른 후보가 "그대로 두기"보다 로그확률이 높아지게.
fn train_moe(model: &mut Model, examples: &[Example], rng: &mut Rng) -> (usize, usize) {
    let mut p = flatten(&model.brain.as_ref().unwrap().params);
    let mut m = vec![0.0f32; p.len()];
    let mut v = vec![0.0f32; p.len()];
    let mut step = 0u32;
    let beta1 = 0.9f32;
    let beta2 = 0.999f32;
    let lr = 0.006f32;
    let mut used = 0usize;
    let mut correct = 0usize;
    let mut order: Vec<usize> = (0..examples.len()).collect();
    for _epoch in 0..MOE_EPOCHS {
        rng.shuffle(&mut order);
        for &ei in &order {
            let ex = &examples[ei];
            if ex.start + ex.span > ex.toks.len() {
                continue;
            }
            let toks: Vec<&str> = ex.toks.iter().map(|s| s.as_str()).collect();
            // 지금 파라미터로 점수
            {
                let b = model.brain.as_mut().unwrap();
                unflatten(&p, &mut b.params);
            }
            let a = brain::at(model, &toks, ex.start, ex.span, 24);
            if a.cands.is_empty() {
                continue;
            }
            let gold_idx = match &ex.gold {
                None => 0usize,
                Some(g) => match a.cands.iter().position(|c| &c.text == g) {
                    Some(k) => k + 1,
                    None => continue, // 생성기가 정답을 못 만들면 이 예는 건너뛴다
                },
            };
            let mut logits = Vec::with_capacity(a.cands.len() + 1);
            logits.push(a.keep.logit);
            for c in &a.cands {
                logits.push(c.score.logit);
            }
            let mxl = logits.iter().copied().fold(f32::NEG_INFINITY, f32::max);
            let exps: Vec<f32> = logits.iter().map(|l| (l - mxl).exp()).collect();
            let z: f32 = exps.iter().sum();
            let probs: Vec<f32> = exps.iter().map(|e| e / z).collect();
            // 정답을 골랐는가 (지표)
            let best = probs
                .iter()
                .enumerate()
                .max_by(|x, y| x.1.partial_cmp(y.1).unwrap_or(std::cmp::Ordering::Equal))
                .map(|(i, _)| i)
                .unwrap_or(0);
            used += 1;
            if best == gold_idx {
                correct += 1;
            }
            // 역전파
            let mut g = vec![0.0f32; p.len()];
            for (j, prob) in probs.iter().enumerate() {
                let mut dl = *prob;
                if j == gold_idx {
                    dl -= 1.0;
                }
                if dl.abs() < 1e-6 {
                    continue;
                }
                let (feat, emb, score) = if j == 0 {
                    (&a.keep_feat, &a.keep_emb, &a.keep)
                } else {
                    let c = &a.cands[j - 1];
                    (&c.feat, &c.emb, &c.score)
                };
                for &e in &score.sel {
                    let de = dl * score.g[e];
                    let base = base_of(e);
                    g[base + DIM + 1] += de; // b : rw(DIM) + rb(1) 다음
                    for f in 0..FEAT {
                        g[base + DIM + 1 + 1 + f] += de * feat[f];
                    }
                    let vo = base + DIM + 1 + 1 + FEAT;
                    for d in 0..DIM {
                        g[vo + d] += de * emb[d];
                        g[vo + DIM + d] += de * a.ctx[d];
                        g[vo + 2 * DIM + d] += de * emb[d] * a.ctx[d];
                    }
                    let dr = dl * score.g[e] * (score.s[e] - score.logit);
                    for d in 0..DIM {
                        g[base + d] += dr * a.ctx[d];
                    }
                    g[base + DIM] += dr; // rb
                }
            }
            // Adam
            step += 1;
            let b1t = 1.0 - beta1.powi(step as i32);
            let b2t = 1.0 - beta2.powi(step as i32);
            for i in 0..p.len() {
                let gi = g[i].clamp(-5.0, 5.0);
                m[i] = beta1 * m[i] + (1.0 - beta1) * gi;
                v[i] = beta2 * v[i] + (1.0 - beta2) * gi * gi;
                let mh = m[i] / b1t;
                let vh = v[i] / b2t;
                p[i] -= lr * mh / (vh.sqrt() + 1e-8);
            }
        }
    }
    {
        let b = model.brain.as_mut().unwrap();
        unflatten(&p, &mut b.params);
    }
    (used, correct)
}

// ── 본체 ─────────────────────────────────────────────────────────────────────

fn main() {
    let nouns = read_banded("nouns.txt");
    let actions = read_banded("action.txt");
    let english = read_banded("english.txt");
    let names = read_banded("names.txt");
    let verbs = read_banded("verbs.txt");
    let particles = read_plain("particles.txt");
    let endings = read_plain("endings.txt");
    let modifiers = read_plain("modifiers.txt");
    let heads = read_plain("heads.txt");
    let phrases_data = read_banded("phrases.txt");
    let sentences = read_plain("sentences.txt");
    let domain = read_banded("domain.txt");
    let domain_sentences = read_plain("domain_sentences.txt");
    let pairs = read_pairs("stt_pairs.txt");
    let aliases_core = read_aliases("aliases.txt", 900);
    let aliases_mid = read_aliases("aliases_mid.txt", 850);
    let aliases_deep = read_aliases("aliases_deep.txt", 800);
    let aliases_max = read_aliases("aliases_max.txt", 750);

    // ── 어휘 ────────────────────────────────────────────────────────────────
    let mut pool = Pool::new();
    for (w, f) in &nouns {
        pool.add(w, *f, 0);
        for p in &particles {
            pool.add(&particle_form(w, p), band_scale(*f, 1, 4), FLAG_INFLECTED);
        }
    }
    for (w, f) in &actions {
        for e in &endings {
            pool.add(&format!("{}{}", w, e), band_scale(*f, 1, 3), FLAG_INFLECTED);
        }
    }
    for (w, f) in &english {
        pool.add(w, *f, FLAG_LATIN);
    }
    for (w, f) in &names {
        pool.add(w, *f, FLAG_PROPER);
        for p in &particles {
            pool.add(&particle_form(w, p), band_scale(*f, 1, 5), FLAG_PROPER | FLAG_INFLECTED);
        }
    }
    for (w, f) in &verbs {
        pool.add(w, *f, 0);
    }
    for m in &modifiers {
        for h in &heads {
            let word = format!("{}{}", m, h);
            pool.add(&word, 900, FLAG_INFLECTED);
            for p in &particles {
                pool.add(&particle_form(&word, p), band_scale(900, 1, 6), FLAG_INFLECTED);
            }
        }
    }
    // 분야 낱말 (전기·설비 등)
    for (w, f) in &domain {
        pool.add(w, *f, 0);
        for p in &particles {
            pool.add(&particle_form(w, p), band_scale(*f, 1, 4), FLAG_INFLECTED);
        }
    }

    // ── 문장 · 문맥 ──────────────────────────────────────────────────────────
    let mut corpus: Vec<Vec<String>> = Vec::new();
    let mut bigrams: HashMap<(String, String), u32> = HashMap::new();
    let mut trigrams: HashMap<(String, String, String), u32> = HashMap::new();
    let mut add_sentence = |s: &str, weight: u32, pool: &mut Pool| {
        let toks: Vec<String> = s
            .split_whitespace()
            .map(clean_token)
            .filter(|t| !t.is_empty())
            .collect();
        if toks.len() < 2 {
            return;
        }
        for t in &toks {
            pool.add(t, 300 * weight.min(4) as u16, 0);
            pool.bump(t, 120 * weight.min(4) as u16);
        }
        for i in 0..toks.len() {
            if i + 1 < toks.len() {
                *bigrams.entry((toks[i].clone(), toks[i + 1].clone())).or_insert(0) += weight;
            }
            if i + 2 < toks.len() {
                *trigrams
                    .entry((toks[i].clone(), toks[i + 1].clone(), toks[i + 2].clone()))
                    .or_insert(0) += weight;
            }
        }
        corpus.push(toks);
    };
    for s in &sentences {
        add_sentence(s, 1, &mut pool);
    }
    for s in &domain_sentences {
        add_sentence(s, 4, &mut pool);
    }
    for (_, gold) in &pairs {
        add_sentence(&gold.join(" "), 4, &mut pool);
    }
    for (p, _f) in &phrases_data {
        let toks: Vec<&str> = p.split_whitespace().collect();
        for t in &toks {
            pool.add(t, 200, 0);
            pool.bump(t, 60);
        }
        for w in toks.windows(2) {
            *bigrams.entry((w[0].to_string(), w[1].to_string())).or_insert(0) += 1;
        }
    }
    for m in &modifiers {
        for h in &heads {
            *bigrams.entry((m.clone(), h.clone())).or_insert(0) += 1;
        }
    }

    let mut words: Vec<Word> = pool.items;
    words.sort_by(|a, b| b.freq.cmp(&a.freq).then_with(|| a.text.cmp(&b.text)));

    // ── 사전 구(句) — 두 낱말이 함께 쓰이는 꼴 ───────────────────────────────
    let mut phrase_list: Vec<Phrase> = Vec::new();
    {
        let mut cand: Vec<(String, u32)> = Vec::new();
        for ((a, b), c) in &bigrams {
            if *c < 2 {
                continue;
            }
            if !a.chars().all(hangul::is_syllable) || !b.chars().all(hangul::is_syllable) {
                continue;
            }
            let syl = hangul::syllable_count(a) + hangul::syllable_count(b);
            if !(4..=9).contains(&syl) {
                continue;
            }
            if !pool.map.contains_key(a) || !pool.map.contains_key(b) {
                continue;
            }
            cand.push((format!("{} {}", a, b), *c));
        }
        cand.sort_by(|x, y| y.1.cmp(&x.1).then_with(|| x.0.cmp(&y.0)));
        for (text, c) in cand {
            let freq = ((c * 260).clamp(300, 60_000)) as u16;
            phrase_list.push(Phrase { text, freq });
        }
        phrase_list.dedup_by(|a, b| a.text == b.text);
    }

    let mut bigram_list: Vec<(String, String, u16)> = bigrams
        .into_iter()
        .map(|((a, b), c)| (a, b, c.min(65_000) as u16))
        .collect();
    bigram_list.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| a.0.cmp(&b.0)).then_with(|| a.1.cmp(&b.1)));
    let mut trigram_list: Vec<(String, String, String, u16)> = trigrams
        .into_iter()
        .map(|((a, b, c), n)| (a, b, c, n.min(65_000) as u16))
        .collect();
    trigram_list.sort_by(|a, b| {
        b.3.cmp(&a.3)
            .then_with(|| a.0.cmp(&b.0))
            .then_with(|| a.1.cmp(&b.1))
            .then_with(|| a.2.cmp(&b.2))
    });

    println!(
        "어휘 후보 {} 개, 구(句) {} 개, 바이그램 {} 개, 트라이그램 {} 개, 문장 {} 개",
        words.len(),
        phrase_list.len(),
        bigram_list.len(),
        trigram_list.len(),
        corpus.len()
    );

    let out_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../engine/assets");
    fs::create_dir_all(&out_dir).expect("assets 폴더");
    let mut report = String::new();

    for (tier, target, file, rows) in TARGETS {
        let name = format!(
            "ko-voice-fix {}",
            match tier {
                1 => "100KB",
                2 => "200KB",
                3 => "1MB",
                _ => "2MB",
            }
        );
        let mut aliases = aliases_core.clone();
        if tier >= 2 {
            aliases.extend(aliases_mid.clone());
        }
        if tier >= 3 {
            aliases.extend(aliases_deep.clone());
        }
        if tier >= 4 {
            aliases.extend(aliases_max.clone());
        }
        let placeholder = Brain::zeros(rows).to_bytes();
        let mut spec = ModelSpec {
            name,
            tier,
            words: Vec::new(),
            aliases,
            bigrams: Vec::new(),
            trigrams: Vec::new(),
            phrases: Vec::new(),
            brain: Some(placeholder),
            reserve: 0,
            include_phonemes: true,
        };
        // 구(句) — 작은 모델은 밀도 높은 것만 몇 개
        let max_phrases = match tier {
            1 => 80,
            2 => 160,
            _ => phrase_list.len(),
        };
        let ph_budget = target / 12;
        let mut ph_bytes = 0usize;
        for p in phrase_list.iter().take(max_phrases) {
            let b = ModelSpec::phrase_item_size(p);
            if ph_bytes + b > ph_budget {
                break;
            }
            spec.phrases.push(p.clone());
            ph_bytes += b;
        }
        // 문맥 표
        let want_bigrams = (target / 34).min(bigram_list.len());
        for (a, b, c) in bigram_list.iter().take(want_bigrams) {
            spec.bigrams.push((token_hash(a), token_hash(b), *c));
        }
        let want_trigrams = (target / 150).min(trigram_list.len());
        for (a, b, c, n) in trigram_list.iter().take(want_trigrams) {
            spec.trigrams.push((token_hash(a), token_hash(b), token_hash(c), *n));
        }
        // 어휘 — 빈도 높은 것부터, 목표에 닿을 때까지
        let mut size = spec.size();
        let phon_sizes: Vec<usize> = words
            .iter()
            .map(|w| ModelSpec::phon_item_size(&phonetic::to_phonemes(&w.text)))
            .collect();
        for (w, phon_size) in words.iter().zip(phon_sizes.iter()) {
            let add = ModelSpec::word_item_size(w) + phon_size;
            if size + add > target {
                break;
            }
            spec.words.push(w.clone());
            size += add;
        }
        // 남은 자리는 문맥 표로 채운다
        let mut bi = want_bigrams;
        while size < target && bi < bigram_list.len() {
            let (a, b, c) = &bigram_list[bi];
            spec.bigrams.push((token_hash(a), token_hash(b), *c));
            bi += 1;
            size += ModelSpec::bigram_item_size();
        }
        let mut ti = want_trigrams;
        while size < target && ti < trigram_list.len() {
            let (a, b, c, n) = &trigram_list[ti];
            spec.trigrams.push((token_hash(a), token_hash(b), token_hash(c), *n));
            ti += 1;
            size += ModelSpec::trigram_item_size();
        }
        let short = target as i64 - spec.size() as i64;
        assert!(short >= 0, "{} 목표 초과", file);
        spec.reserve = short as usize;

        // ── 4세대 두뇌 학습 ─────────────────────────────────────────────────
        let mut model = Model::from_bytes(&spec.to_bytes()).expect("학습용 모델 읽기");
        let brain_len = spec.brain.as_ref().unwrap().len();
        let mut rng = Rng::new(0x9E37_79B9 ^ (tier as u64) * 7919);
        train_engram(&mut model, &corpus, &mut rng);

        // 학습 예 모으기
        let mut examples: Vec<Example> = Vec::new();
        for (raw, gold) in &pairs {
            for (rs, rl, gs, gl) in token_diff(raw, gold) {
                if rl == 0 || gl == 0 || rl > 3 || gl > 3 {
                    continue;
                }
                examples.push(Example {
                    toks: raw.clone(),
                    start: rs,
                    span: rl,
                    gold: Some(gold[gs..gs + gl].join(" ")),
                });
            }
        }
        let pair_count = examples.len();
        for s in &corpus {
            for _ in 0..2 {
                if let Some(ex) = noisy_example(&mut rng, s, &model) {
                    examples.push(ex);
                }
            }
            if let Some(ex) = clean_example(&mut rng, s, &model) {
                examples.push(ex);
            }
        }
        // 학습에 쓸 문맥 벡터를 만들기 전에 Indexer 를 먼저 맞춘다
        train_attention(&mut model, &examples, &mut rng);
        let (used, correct) = train_moe(&mut model, &examples, &mut rng);

        let blob = model.brain.take().unwrap().to_bytes();
        assert_eq!(blob.len(), brain_len, "{} 두뇌 크기가 달라졌습니다", file);
        spec.brain = Some(blob);
        let bytes = spec.to_bytes();
        assert_eq!(bytes.len(), target, "{} 크기 {} != {}", file, bytes.len(), target);

        let check = Model::from_bytes(&bytes).expect("만든 모델 읽기");
        assert!(check.brain.is_some(), "{} 두뇌가 없습니다", file);
        let info = check.info();
        fs::write(out_dir.join(file), &bytes).expect("모델 쓰기");
        println!(
            "{:>8}  {:>9} bytes  단어 {:>6}  구 {:>5}  별칭 {:>4}  바이그램 {:>6}  트라이그램 {:>6}  표 {:>5}줄  학습 {} (정답 {})",
            file,
            bytes.len(),
            info.words,
            info.phrases,
            info.aliases,
            info.bigrams,
            info.trigrams,
            rows,
            used,
            correct
        );
        if tier == 4 {
            println!("  (실제 STT 짝 {} 개 · 합성 예 포함)", pair_count);
        }
        report.push_str(&format!(
            "{}|{}|{}|{}|{}|{}|{}|{}\n",
            file, bytes.len(), info.words, info.phrases, info.aliases, info.bigrams, info.trigrams,
            if info.brain { "brain" } else { "-" }
        ));
    }
    fs::write(out_dir.join("model_info.txt"), report).ok();
    println!("==> {}", out_dir.display());
}
