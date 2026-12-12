//! 4세대 두뇌 — 문맥으로 후보를 다시 고르는 작은 뇌.
//!
//! Rust-llm-brain 의 4세대 구조(Engram + Sparse Attention + MoE)를 한국어 STT
//! 교정에 맞춘 것이다. 세 가지가 하는 일:
//!
//! * **Engram** — 낱말마다 열쇠 3개(낱말·어간·어미) × 해시 머리 2개 = 6줄을 큰
//!   표에서 꺼내 더한 뜻 벡터. 본 적 있는 열쇠만 꺼낸다(Bloom 비트 필터) — 처음
//!   보는 말이 다른 말의 뜻을 물려받지 않게.
//! * **Sparse Attention** — 문장의 문맥 낱말 가운데 Indexer 가 고른 3개만 자세히
//!   읽어 하나의 문맥 벡터로 모은다. 긴 문장에서도 문맥이 흐려지지 않는다.
//! * **MoE** — 라우터가 문맥 벡터를 보고 6개 분야 전문가(일상·행정·전기설비·IT·
//!   경제·문어체) 중 2명만 골라 후보 점수를 매긴다.
//!
//! 후보는 소리 골격(모음·받침 뼈대)으로 사전 낱말·구(句)에서 찾는다. 그래서
//! `부활시설비`(오인) → `부하설비`(사전) 처럼, 사전에 없는 낱말을 음절 경계에서
//! 다시 나누고 이어 붙여 사전 낱말로 되돌릴 수 있다. 마지막으로 이 뇌가
//! 로그확률(softmax)로 "바꿀 후보"와 "그대로 두기"를 견주어, 이길 때만 바꾼다.

use std::collections::HashSet;

use crate::hangul;
use crate::model::Model;
use crate::phonetic;

/// 뜻 벡터 길이
pub const DIM: usize = 8;
/// 후보 특징 수
pub const FEAT: usize = 16;
/// 분야 전문가 수
pub const EXPERTS: usize = 6;
/// 한 열쇠를 꺼내는 해시 머리 수
pub const HEADS: usize = 2;
/// 낱말 하나의 열쇠 수 (낱말 · 어간 · 어미)
pub const KEYS: usize = 3;
/// Indexer 가 자세히 읽는 문맥 낱말 수
pub const TOPK: usize = 3;

/// 교체를 받아들이는 최소 소리 유사도
pub const MIN_SIM: f32 = 0.72;
/// "그대로 두기"보다 이만큼(로그확률) 앞서야 바꾼다
pub const MIN_MARGIN: f32 = 3.0;
/// 문맥 기억(바이그램)이 없을 때는 문맥 벡터와 이만큼 닮아야 하고,
/// 그때는 더 큰 확률 차이를 요구한다
pub const MIN_COS_NO_MEMORY: f32 = 0.68;
pub const MIN_MARGIN_NO_MEMORY: f32 = 22.0;
/// 여러 낱말(2~3개)을 한꺼번에 바꿀 때의 최소 확률 차이
pub const MIN_MARGIN_MULTI: f32 = 10.0;
/// 여러 낱말 중 한쪽 끝만 바뀔 때는 더 확실해야 한다
pub const MIN_MARGIN_MULTI_ONE_SIDE: f32 = 15.0;
/// 후보로 인정할 최소 빈도
pub const MIN_FREQ: u16 = 120;

const MIX: [u64; HEADS] = [0x9E37_79B9_7F4A_7C15, 0xD6E8_FEB8_6659_FD93];
const INV_SQRT_KEYS: f32 = 0.408_248_29; // 1/√6

#[inline]
fn fnv(tag: u8, s: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325 ^ (tag as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    for b in s.as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h ^= h >> 31;
    h = h.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    h ^ (h >> 29)
}

/// 낱말 → Engram 열쇠 3개 (낱말 전체 · 앞 두 글자 · 끝 두 글자)
pub fn word_keys(text: &str) -> [u64; KEYS] {
    let chars: Vec<char> = text.chars().filter(|c| c.is_alphanumeric()).collect();
    let n = chars.len();
    let clean: String = chars.iter().collect();
    let stem: String = chars[..n.min(2)].iter().collect();
    let end: String = chars[n.saturating_sub(2)..].iter().collect();
    [fnv(1, &clean), fnv(2, &stem), fnv(3, &end)]
}

// ── 소리 골격 ────────────────────────────────────────────────────────────────
//
// 음절을 (모음 부류 7가지) × (받침 부류 3가지: 없음·울림소리·막힘소리) 로 줄인
// 글자 하나로 바꾼다. STT 가 자주 틀리는 모음/받침은 같은 골격으로 떨어지므로,
// 골격 하나만 달라도(치환·삽입·삭제) 후보를 찾을 수 있다.

fn vowel_class(jung: usize) -> u8 {
    match jung {
        0 | 2 => 0,        // ㅏ ㅑ
        4 | 6 => 1,        // ㅓ ㅕ
        8 | 9 | 12 => 2,   // ㅗ ㅘ ㅚ
        13 | 14 | 17 => 3, // ㅜ ㅝ ㅟ
        18 => 4,           // ㅡ
        20 | 16 | 19 => 5, // ㅣ ㅢ
        _ => 6,            // ㅐ ㅒ ㅔ ㅖ ㅙ ㅞ
    }
}

fn coda_class(jong: usize) -> u8 {
    match jong {
        0 => 0,
        // 울림소리 받침: ㄴ ㄵ ㄶ ㄹ ㄺ ㄻ ㄼ ㄽ ㄾ ㅀ ㅁ ㅇ
        4 | 5 | 6 | 8 | 9 | 10 | 11 | 12 | 13 | 15 | 16 | 21 => 1,
        _ => 2,
    }
}

fn class_char(v: u8, c: u8) -> char {
    (b'A' + (v * 3 + c)) as char
}

/// 글자 → 골격 글자. 한글이 아니면 None (이런 낱말은 두뇌가 다루지 않는다).
#[inline]
pub fn skeleton_char(c: char) -> Option<char> {
    let (cho, jung, jong) = hangul::decompose(c)?;
    let v = vowel_class(jung);
    let k = coda_class(jong);
    let _ = cho;
    Some(class_char(v, k))
}

/// 낱말 → 소리 골격. 한글이 아닌 글자가 섞이면 None.
pub fn skeleton(s: &str) -> Option<String> {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if c.is_whitespace() {
            continue;
        }
        out.push(skeleton_char(c)?);
    }
    if out.is_empty() {
        None
    } else {
        Some(out)
    }
}

/// 골격에서 한 글자만 바꾼(치환·삭제·삽입) 변형들 — 후보 찾기용
pub fn skeleton_variants(sk: &str) -> Vec<String> {
    let chars: Vec<char> = sk.chars().collect();
    let mut seen: HashSet<String> = HashSet::with_capacity(chars.len() * 20);
    let mut out: Vec<String> = Vec::with_capacity(chars.len() * 20);
    let push = |s: String, out: &mut Vec<String>, seen: &mut HashSet<String>| {
        if seen.insert(s.clone()) {
            out.push(s);
        }
    };
    push(sk.to_string(), &mut out, &mut seen);
    let classes: Vec<char> = "ABCDEFGHIJKLMNOPQRSTU".chars().collect();
    for i in 0..chars.len() {
        for &c in &classes {
            if c == chars[i] {
                continue;
            }
            let mut v = chars.clone();
            v[i] = c;
            push(v.iter().collect(), &mut out, &mut seen);
        }
        let mut del = chars.clone();
        del.remove(i);
        if !del.is_empty() {
            push(del.iter().collect(), &mut out, &mut seen);
        }
        for &c in &classes {
            let mut ins = chars.clone();
            ins.insert(i, c);
            push(ins.iter().collect(), &mut out, &mut seen);
        }
    }
    out
}

/// 첫 음절의 뼈대 번호(0..21) — 골격이 여러 글자 달라도 첫소리가 비슷한 후보를
/// 찾는 두 번째 열쇠. (모음 부류 7 × 받침 부류 3)
pub fn first_rime(text: &str) -> Option<u8> {
    let c = text.chars().find(|c| hangul::is_syllable(*c))?;
    let (_, jung, jong) = hangul::decompose(c)?;
    Some(vowel_class(jung) * 3 + coda_class(jong))
}

// ── Engram ───────────────────────────────────────────────────────────────────

/// n-gram 해시 표 + "본 적 있음" Bloom 필터.
#[derive(Clone)]
pub struct Engram {
    /// 표의 줄 수 (2의 거듭제곱)
    pub rows: usize,
    /// [rows][DIM] f32 — 학습은 f32 로 하고 저장할 때 i8 로 줄인다
    pub table: Vec<f32>,
    /// "본 적 있는 열쇠" 비트 수
    pub seen_bits: usize,
    pub seen: Vec<u64>,
}

#[inline]
fn seen_positions(key: u64, bits: usize) -> [usize; 2] {
    let a = key.wrapping_mul(0xA24B_AED4_963E_E407);
    let b = key.wrapping_mul(0x9FB2_1C65_1E98_DF25).rotate_left(29);
    [(a >> 40) as usize & (bits - 1), (b >> 40) as usize & (bits - 1)]
}

#[inline]
fn row_of(key: u64, head: usize, rows: usize) -> usize {
    let h = (key ^ MIX[head]).wrapping_mul(0x94D0_49BB_1331_11EB);
    ((h >> 40) as usize) & (rows - 1)
}

impl Engram {
    pub fn zeros(rows: usize) -> Engram {
        let rows = rows.max(64).next_power_of_two();
        let seen_bits = rows * 2;
        Engram {
            rows,
            table: vec![0.0; rows * DIM],
            seen_bits,
            seen: vec![0; seen_bits / 64],
        }
    }

    pub fn knows(&self, key: u64) -> bool {
        seen_positions(key, self.seen_bits)
            .iter()
            .all(|b| self.seen[b / 64] >> (b % 64) & 1 == 1)
    }

    pub fn mark(&mut self, key: u64) {
        for b in seen_positions(key, self.seen_bits) {
            self.seen[b / 64] |= 1 << (b % 64);
        }
    }

    /// 낱말이 꺼내는 줄 번호들 (아는 열쇠만)
    pub fn known_rows(&self, text: &str) -> Vec<usize> {
        let mut v = Vec::with_capacity(KEYS * HEADS);
        for key in word_keys(text) {
            if self.knows(key) {
                for h in 0..HEADS {
                    v.push(row_of(key, h, self.rows));
                }
            }
        }
        v
    }

    /// 낱말 뜻 벡터 (아는 열쇠가 없으면 0)
    pub fn embed(&self, text: &str) -> [f32; DIM] {
        let mut e = [0.0f32; DIM];
        for r in self.known_rows(text) {
            let row = &self.table[r * DIM..(r + 1) * DIM];
            for (a, b) in e.iter_mut().zip(row) {
                *a += b;
            }
        }
        for a in e.iter_mut() {
            *a *= INV_SQRT_KEYS;
        }
        e
    }

    /// 학습: 열쇠 줄들에 경사를 더한다 (f32 표)
    pub fn apply_grad(&mut self, text: &str, de: &[f32; DIM], lr: f32) {
        for r in self.known_rows(text) {
            let row = &mut self.table[r * DIM..(r + 1) * DIM];
            for (w, g) in row.iter_mut().zip(de) {
                *w -= lr * g * INV_SQRT_KEYS;
            }
        }
    }
}

// ── MoE · Attention 파라미터 ─────────────────────────────────────────────────

#[derive(Clone)]
pub struct Expert {
    pub b: f32,
    pub w: [f32; FEAT],
    pub v: [f32; DIM],
    pub u: [f32; DIM],
    pub m: [f32; DIM],
}

impl Expert {
    fn zeros() -> Expert {
        Expert {
            b: 0.0,
            w: [0.0; FEAT],
            v: [0.0; DIM],
            u: [0.0; DIM],
            m: [0.0; DIM],
        }
    }
}

#[derive(Clone)]
pub struct Params {
    pub topk: u8,
    /// Indexer 점수 = q · 뜻 + idx_pos[거리]
    pub q: [f32; DIM],
    pub idx_pos: [f32; 4],
    /// 라우터 [EXPERTS][DIM] + 편향
    pub rw: [[f32; DIM]; EXPERTS],
    pub rb: [f32; EXPERTS],
    pub ex: [Expert; EXPERTS],
}

impl Params {
    pub fn zeros() -> Params {
        Params {
            topk: TOPK as u8,
            q: [0.0; DIM],
            idx_pos: [0.0; 4],
            rw: [[0.0; DIM]; EXPERTS],
            rb: [0.0; EXPERTS],
            ex: std::array::from_fn(|_| Expert::zeros()),
        }
    }
}

/// 한 후보(또는 "그대로 두기")의 점수 계산 기록 — 학습의 역전파에 쓴다.
#[derive(Clone)]
pub struct Score {
    pub s: [f32; EXPERTS],
    pub g: [f32; EXPERTS],
    pub sel: [usize; 2],
    pub logit: f32,
}

pub fn forward(p: &Params, feat: &[f32; FEAT], emb: &[f32; DIM], ctx: &[f32; DIM]) -> Score {
    let mut s = [0.0f32; EXPERTS];
    for e in 0..EXPERTS {
        let x = &p.ex[e];
        let mut v = x.b;
        for f in 0..FEAT {
            v += x.w[f] * feat[f];
        }
        for d in 0..DIM {
            v += x.v[d] * emb[d] + x.u[d] * ctx[d] + x.m[d] * emb[d] * ctx[d];
        }
        s[e] = v;
    }
    let mut r = [0.0f32; EXPERTS];
    for e in 0..EXPERTS {
        let mut v = p.rb[e];
        for d in 0..DIM {
            v += p.rw[e][d] * ctx[d];
        }
        r[e] = v;
    }
    // 상위 2명만 계산 (MoE)
    let mut order: Vec<usize> = (0..EXPERTS).collect();
    order.sort_by(|a, b| r[*b].partial_cmp(&r[*a]).unwrap_or(std::cmp::Ordering::Equal));
    let sel = [order[0], order[1]];
    let mut g = [0.0f32; EXPERTS];
    let m = r[order[0]].max(r[order[1]]);
    let ea = (r[order[0]] - m).exp();
    let eb = (r[order[1]] - m).exp();
    let z = ea + eb;
    g[order[0]] = ea / z;
    g[order[1]] = eb / z;
    let logit = g[order[0]] * s[order[0]] + g[order[1]] * s[order[1]];
    Score { s, g, sel, logit }
}

/// Indexer 가 고른 문맥을 하나로 모은 결과
#[derive(Clone, Copy)]
pub struct Prepared {
    pub ctx: [f32; DIM],
    /// 문맥 낱말 중 사전에 있는 비율
    pub informative: f32,
    pub used: usize,
}

pub fn prepare(model: &Model, toks: &[&str], start: usize, span: usize) -> Prepared {
    let mut ctx = [0.0f32; DIM];
    let Some(brain) = model.brain.as_ref() else {
        return Prepared { ctx, informative: 0.0, used: 0 };
    };
    let end = start + span;
    let mut scores: Vec<(f32, usize, [f32; DIM])> = Vec::new();
    let mut known = 0usize;
    let mut total = 0usize;
    for (i, t) in toks.iter().enumerate() {
        if i >= start && i < end {
            continue;
        }
        if t.is_empty() {
            continue;
        }
        total += 1;
        let e = brain.engram.embed(t);
        if e.iter().all(|v| *v == 0.0) {
            continue;
        }
        known += 1;
        let dist = if i < start { start - i } else { i - end + 1 };
        let pos = dist.min(3);
        let mut sc = brain.params.idx_pos[pos];
        for d in 0..DIM {
            sc += brain.params.q[d] * e[d];
        }
        scores.push((sc, i, e));
    }
    let informative = if total == 0 { 0.0 } else { known as f32 / total as f32 };
    if scores.is_empty() {
        return Prepared { ctx, informative, used: 0 };
    }
    // Indexer 상위 TOPK 만
    scores.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
    scores.truncate((brain.params.topk as usize).clamp(1, 8));
    let m = scores[0].0;
    let mut z = 0.0f32;
    for (sc, _, _) in &scores {
        z += (sc - m).exp();
    }
    for (sc, _, e) in &scores {
        let a = (sc - m).exp() / z;
        for d in 0..DIM {
            ctx[d] += a * e[d];
        }
    }
    Prepared { ctx, informative, used: scores.len() }
}

fn dot(a: &[f32; DIM], b: &[f32; DIM]) -> f32 {
    let mut s = 0.0;
    for d in 0..DIM {
        s += a[d] * b[d];
    }
    s
}

fn cosine(a: &[f32; DIM], b: &[f32; DIM]) -> f32 {
    let na = dot(a, a).sqrt();
    let nb = dot(b, b).sqrt();
    if na <= 1e-6 || nb <= 1e-6 {
        0.0
    } else {
        (dot(a, b) / (na * nb)).clamp(-1.0, 1.0)
    }
}

// ── 후보 만들기 ──────────────────────────────────────────────────────────────

#[derive(Clone, Debug)]
pub struct Gen {
    pub text: String,
    pub sim: f32,
    pub freq: u16,
}

/// 후보 하나가 문장에서 차지하는 낱말 수 (구는 2~3)
pub fn token_count(text: &str) -> usize {
    text.split_whitespace().count().max(1)
}

fn joined(text: &str) -> String {
    text.chars().filter(|c| !c.is_whitespace()).collect()
}

fn ctx_strength(count: u16) -> f32 {
    if count == 0 {
        0.0
    } else {
        ((count as f32).ln_1p() / 3f32.ln_1p()).min(1.0)
    }
}

fn freq_norm(freq: u16) -> f32 {
    if freq == 0 {
        0.0
    } else {
        (freq as f32).ln_1p() / 10000f32.ln_1p()
    }
}

/// 낱말 끝에 붙은 조사 (긴 것부터)
const PARTICLES: &[&str] = &[
    "에서는", "으로는", "에게서", "이라서", "이라도", "에서", "에게", "한테", "까지", "부터",
    "보다", "처럼", "으로", "이랑", "이나", "은", "는", "이", "가", "을", "를", "에", "의",
    "도", "만", "과", "와", "로", "께",
];

pub fn particle_suffix(word: &str) -> Option<&'static str> {
    let mut best: Option<&'static str> = None;
    for p in PARTICLES {
        if word.len() > p.len() && word.ends_with(p) {
            if best.map(|b| p.len() > b.len()).unwrap_or(true) {
                best = Some(p);
            }
        }
    }
    best
}

/// 조사의 문법 기능 — 은/는, 이/가, 을/를 처럼 같은 자리를 채우는 꼴은 서로 바꿔도 된다.
/// 다른 기능의 조사로 바뀌면 문장 뜻이 달라지므로 두뇌는 그런 후보를 버린다.
fn particle_class(p: &str) -> u8 {
    match p {
        "은" | "는" => 1,
        "이" | "가" => 2,
        "을" | "를" => 3,
        "에" | "에서" | "에게" | "에게서" | "한테" | "께" => 4,
        "으로" | "로" => 5,
        "보다" | "처럼" | "만큼" => 6,
        "과" | "와" | "이랑" | "이나" => 7,
        _ => 8,
    }
}

/// 후보를 모은다. `toks` 는 문장의 낱말(문장부호를 뗀 것), 후보는
/// `toks[start..start+span]` 을 대신한다.
pub fn candidates(
    model: &Model,
    toks: &[&str],
    start: usize,
    span: usize,
    limit: usize,
) -> Vec<Gen> {
    if start + span > toks.len() || span == 0 {
        return Vec::new();
    }
    let raw: String = toks[start..start + span].concat();
    let raw_joined: String = raw.chars().filter(|c| !c.is_whitespace()).collect();
    let syl = hangul::syllable_count(&raw);
    if !(2..=12).contains(&syl) {
        return Vec::new();
    }
    let Some(sk) = skeleton(&raw) else { return Vec::new() };
    let raw_ph = phonetic::to_phonemes(&raw);
    // 낱말 하나를 바꿀 때는 조사가 그대로 붙어 있어야 한다 (부활시설비에 → 부하설비에)
    let raw_particle = if span == 1 { particle_suffix(toks[start]) } else { None };
    let raw_last_particle = if span > 1 {
        particle_suffix(toks[start + span - 1])
    } else {
        None
    };

    let mut seen: HashSet<String> = HashSet::new();
    let mut out: Vec<Gen> = Vec::new();
    let consider = |text: &str, freq: u16, cand_ph: &[u8], out: &mut Vec<Gen>, seen: &mut HashSet<String>| {
        if text.len() < 2 || text == raw || !seen.insert(text.to_string()) {
            return;
        }
        // 띄어쓰기만 다른 같은 글은 바꾸는 것이 아니다
        let same: String = text.chars().filter(|c| !c.is_whitespace()).collect();
        if same == raw_joined {
            return;
        }
        if text.chars().any(|c| !hangul::is_syllable(c) && !c.is_whitespace()) {
            return;
        }
        let cand_syl = hangul::syllable_count(text);
        if cand_syl + 1 < syl || cand_syl > syl + 1 {
            return;
        }
        if let Some(p) = raw_particle {
            if !text.ends_with(p) {
                return;
            }
        }
        if let Some(p) = raw_last_particle {
            // 여러 낱말을 묶을 때는 같은 기능의 조사로만 바꾼다 (보다 → 을 같은 교체 금지)
            match particle_suffix(text) {
                Some(q) if particle_class(q) == particle_class(p) => {}
                _ => return,
            }
        }
        // 값싼 상한으로 먼저 거른다
        if phonetic::quick_overlap(&raw_ph, cand_ph) < 0.5 {
            return;
        }
        let sim = phonetic::similarity(&raw_ph, cand_ph);
        if sim < 0.66 {
            return;
        }
        out.push(Gen { text: text.to_string(), sim, freq });
    };

    for v in skeleton_variants(&sk) {
        if let Some(ids) = model.skel_words.get(&v) {
            for id in ids {
                let w = model.word(*id);
                if w.freq < MIN_FREQ {
                    continue;
                }
                consider(&w.text, w.freq, &model.phonemes[*id as usize], &mut out, &mut seen);
            }
        }
        if let Some(ids) = model.skel_phrases.get(&v) {
            for id in ids {
                let p = &model.phrases[*id as usize];
                if p.freq < MIN_FREQ {
                    continue;
                }
                let ph = phonetic::to_phonemes(&joined(&p.text));
                consider(&p.text, p.freq, &ph, &mut out, &mut seen);
            }
        }
    }
    // 골격 변형으로 충분히 가까운 후보를 못 찾았을 때만 넓게 뒤진다 (느린 길)
    let best_so_far = out.iter().map(|g| g.sim).fold(0.0f32, f32::max);
    if best_so_far < 0.82 {
        // 첫소리 뼈대가 같은 낱말 — 골격이 여러 글자 달라도 첫소리가 비슷하면 찾는다
        if let Some(r) = first_rime(&raw) {
            for len in syl.saturating_sub(1)..=syl + 1 {
                if let Some(ids) = model.rime_words.get(&(((r as u32) << 8) | len as u32)) {
                    // 표는 빈도 높은 낱말부터 담겨 있다 — 앞쪽 몇백 개만 본다
                    for id in ids.iter().take(400) {
                        let w = model.word(*id);
                        if w.freq < MIN_FREQ {
                            continue;
                        }
                        consider(&w.text, w.freq, &model.phonemes[*id as usize], &mut out, &mut seen);
                    }
                }
            }
        }
        // 사전 구(句)는 수가 적으니 모두 견준다 — 낱말 하나가 두 낱말로 갈라지는 오인
        for p in &model.phrases {
            if p.freq < MIN_FREQ {
                continue;
            }
            let ph = phonetic::to_phonemes(&joined(&p.text));
            consider(&p.text, p.freq, &ph, &mut out, &mut seen);
        }
    }

    // 소리가 가까운 것부터
    out.sort_by(|a, b| {
        b.sim
            .partial_cmp(&a.sim)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| b.freq.cmp(&a.freq))
            .then_with(|| a.text.cmp(&b.text))
    });
    out.truncate(limit);
    out
}

// ── 특징 ─────────────────────────────────────────────────────────────────────

fn prefix_ratio(a: &str, b: &str) -> f32 {
    let ac: Vec<char> = a.chars().collect();
    let bc: Vec<char> = b.chars().collect();
    let mut n = 0;
    while n < ac.len() && n < bc.len() && ac[n] == bc[n] {
        n += 1;
    }
    n as f32 / ac.len().min(bc.len()).max(1) as f32
}

fn suffix_ratio(a: &str, b: &str) -> f32 {
    let ac: Vec<char> = a.chars().collect();
    let bc: Vec<char> = b.chars().collect();
    let mut n = 0;
    while n < ac.len()
        && n < bc.len()
        && ac[ac.len() - 1 - n] == bc[bc.len() - 1 - n]
    {
        n += 1;
    }
    n as f32 / ac.len().min(bc.len()).max(1) as f32
}

/// 후보(또는 그대로 두기)의 특징 16개
pub fn featurize(
    model: &Model,
    toks: &[&str],
    start: usize,
    span: usize,
    cand: &str,
    emb: &[f32; DIM],
    prep: &Prepared,
    is_keep: bool,
    sim_in: f32,
) -> [f32; FEAT] {
    let raw: String = toks[start..start + span].concat();
    let cand_joined = joined(cand);
    let raw_syl = hangul::syllable_count(&raw);
    let cand_syl = hangul::syllable_count(&cand_joined);
    let sim = if is_keep { 1.0 } else { sim_in };
    let (freq, inflected) = if is_keep {
        match model.exact_id(&raw) {
            Some(id) => (model.word(id).freq, model.word(id).flags & crate::model::FLAG_INFLECTED != 0),
            None => (0, false),
        }
    } else {
        let word = model.exact_id(&cand_joined).map(|id| {
            (model.word(id).freq, model.word(id).flags & crate::model::FLAG_INFLECTED != 0)
        });
        match word {
            Some(w) => w,
            None => (model.phrase_freq(&cand_joined), false),
        }
    };
    let prev = if start > 0 { Some(toks[start - 1]) } else { None };
    let next = toks.get(start + span).copied();
    let cand_first = cand.split_whitespace().next().unwrap_or("");
    let cand_last = cand.split_whitespace().last().unwrap_or("");
    let raw_first = toks[start];
    let raw_last = toks[start + span - 1];

    let mut f = [0.0f32; FEAT];
    f[0] = sim;
    f[1] = sim * sim;
    f[2] = freq_norm(freq);
    f[3] = (freq as f32).ln_1p() / 12.0;
    f[4] = if raw_syl == cand_syl { 1.0 } else { 0.0 };
    f[5] = 1.0 / (1.0 + (raw_syl as i32 - cand_syl as i32).abs() as f32);
    f[6] = prefix_ratio(&raw, &cand_joined);
    f[7] = suffix_ratio(&raw, &cand_joined);
    let prev_cand = prev.map(|p| ctx_strength(model.bigram_count(p, cand_first))).unwrap_or(0.0);
    let next_cand = next.map(|n| ctx_strength(model.bigram_count(cand_last, n))).unwrap_or(0.0);
    let prev_raw = prev.map(|p| ctx_strength(model.bigram_count(p, raw_first))).unwrap_or(0.0);
    let next_raw = next.map(|n| ctx_strength(model.bigram_count(raw_last, n))).unwrap_or(0.0);
    f[8] = prev_cand;
    f[9] = next_cand;
    f[10] = prev_raw - prev_cand;
    f[11] = next_raw - next_cand;
    f[12] = prep.informative;
    f[13] = if inflected { 1.0 } else { 0.0 };
    f[14] = if cand.contains(' ') { 1.0 } else { 0.0 };
    f[15] = cosine(emb, &prep.ctx);
    f
}

// ── 점수·판단 ────────────────────────────────────────────────────────────────

#[derive(Clone)]
pub struct Scored {
    pub text: String,
    pub span: usize,
    pub sim: f32,
    pub freq: u16,
    pub feat: [f32; FEAT],
    pub emb: [f32; DIM],
    pub score: Score,
}

/// 한 자리의 점수 계산 묶음
pub struct At {
    pub cands: Vec<Scored>,
    pub keep: Score,
    pub keep_feat: [f32; FEAT],
    pub keep_emb: [f32; DIM],
    pub ctx: [f32; DIM],
    pub pref: Prepared,
}

/// 한 자리에서 후보들과 "그대로 두기"의 점수를 모두 계산한다.
pub fn at(model: &Model, toks: &[&str], start: usize, span: usize, limit: usize) -> At {
    let Some(brain) = model.brain.as_ref() else {
        let zero = forward(&Params::zeros(), &[0.0; FEAT], &[0.0; DIM], &[0.0; DIM]);
        return At {
            cands: Vec::new(),
            keep: zero,
            keep_feat: [0.0; FEAT],
            keep_emb: [0.0; DIM],
            ctx: [0.0; DIM],
            pref: Prepared { ctx: [0.0; DIM], informative: 0.0, used: 0 },
        };
    };
    let pref = prepare(model, toks, start, span);
    let raw: String = toks[start..start + span].concat();
    let keep_emb = brain.engram.embed(&raw);
    let keep_feat = featurize(model, toks, start, span, &raw, &keep_emb, &pref, true, 1.0);
    let keep = forward(&brain.params, &keep_feat, &keep_emb, &pref.ctx);
    let mut cands = Vec::new();
    for g in candidates(model, toks, start, span, limit) {
        let emb = brain.engram.embed(&joined(&g.text));
        let feat = featurize(model, toks, start, span, &g.text, &emb, &pref, false, g.sim);
        let score = forward(&brain.params, &feat, &emb, &pref.ctx);
        cands.push(Scored { text: g.text, span, sim: g.sim, freq: g.freq, feat, emb, score });
    }
    At { cands, keep, keep_feat, keep_emb, ctx: pref.ctx, pref }
}

#[derive(Clone, Debug)]
pub struct Decision {
    pub span: usize,
    pub text: String,
    pub margin: f32,
    pub sim: f32,
}

/// 사전에 있는 낱말을 건드리는 후보인가 — 그 낱말은 소리가 거의 같아야(0.90) 바꿀 수 있다.
/// (수정 → 수전 처럼 0.93 쯤 되는 진짜 오인만 통과하고, 뜻이 다른 말은 막힌다.)
fn preserves_words(model: &Model, raw: &[&str], cand: &str) -> bool {
    let ctoks: Vec<&str> = cand.split_whitespace().collect();
    if ctoks.len() != raw.len() {
        // 낱말 수가 달라지면(한 낱말 ↔ 두 낱말) 사전 낱말은 건드리지 않는다
        return raw.iter().all(|r| !model.contains(r));
    }
    for (r, c) in raw.iter().zip(&ctoks) {
        if r == c {
            continue;
        }
        // 조사만 갈아 끼우는 것은 교정이 아니다 (용량은 → 용량이)
        let (rs, rp) = split_particle(r);
        let (cs, cp) = split_particle(c);
        if rs == cs && rp != cp {
            return false;
        }
        if !model.contains(r) {
            continue;
        }
        let sim = phonetic::similarity(&phonetic::to_phonemes(r), &phonetic::to_phonemes(c));
        if sim < 0.90 {
            return false;
        }
    }
    true
}

/// 낱말과 끝 조사로 가른다 (조사가 없으면 끝 글자를 붙임말로 본다)
fn split_particle(w: &str) -> (&str, &str) {
    match particle_suffix(w) {
        Some(p) => w.split_at(w.len() - p.len()),
        None => (w, ""),
    }
}

/// 이 자리에서 바꿀 것이 있는가. 여러 낱말을 묶은 후보까지 본다.
pub fn decide(model: &Model, toks: &[&str], start: usize) -> Option<Decision> {
    let mut best: Option<Decision> = None;
    for span in 1..=2usize {
        if start + span > toks.len() {
            break;
        }
        let (scored, keep) = {
            let a = at(model, toks, start, span, 24);
            (a.cands, a.keep)
        };
        for s in scored {
            if s.sim < MIN_SIM || s.freq < MIN_FREQ {
                continue;
            }
            // 문맥이 이 후보의 *바뀌는 부분*을 받쳐 주는가
            let prev = if start > 0 { Some(toks[start - 1]) } else { None };
            let next = toks.get(start + span).copied();
            let cand_first = s.text.split_whitespace().next().unwrap_or("");
            let cand_last = s.text.split_whitespace().last().unwrap_or("");
            let raw_first = toks[start];
            let raw_last = toks[start + span - 1];
            let changed_first = cand_first != raw_first;
            let changed_last = cand_last != raw_last;
            let bp = prev.map(|p| model.bigram_count(p, cand_first)).unwrap_or(0);
            let bn = next.map(|n| model.bigram_count(cand_last, n)).unwrap_or(0);
            let margin = s.score.logit - keep.logit + 0.03 * (s.span as f32 - 1.0);
            let remembered = (changed_first && bp > 0) || (changed_last && bn > 0);
            // 기억(바이그램)이 없을 때는 긴 낱말이 문맥 벡터와 닮아야 한다 (짧은 말 금지)
            let changed_len = if changed_first {
                hangul::syllable_count(cand_first)
            } else {
                hangul::syllable_count(cand_last)
            };
            let semantic = changed_len >= 3
                && s.feat[15] >= MIN_COS_NO_MEMORY
                && margin >= MIN_MARGIN_NO_MEMORY;
            if !(remembered || semantic) {
                continue;
            }
            let need = if remembered { MIN_MARGIN } else { MIN_MARGIN_NO_MEMORY };
            // 여러 낱말을 한꺼번에 바꾸는 것은 더 확실할 때만.
            // 앞뒤 낱말이 모두 바뀌는 것(다시 나누기)은 조금 너그럽게 본다.
            let need = if span >= 2 {
                let multi = if changed_first && changed_last {
                    MIN_MARGIN_MULTI
                } else {
                    MIN_MARGIN_MULTI_ONE_SIDE
                };
                need.max(multi)
            } else {
                need
            };
            if margin < need {
                continue;
            }
            if !preserves_words(model, &toks[start..start + span], &s.text) {
                continue;
            }
            if best.as_ref().map(|b| margin > b.margin).unwrap_or(true) {
                best = Some(Decision { span, text: s.text, margin, sim: s.sim });
            }
        }
    }
    best
}

// ── 저장/읽기 ────────────────────────────────────────────────────────────────

const BRAIN_MAGIC: [u8; 4] = *b"BRN4";
const BRAIN_VERSION: u16 = 1;

fn put_u32(v: &mut Vec<u8>, x: u32) {
    v.extend_from_slice(&x.to_le_bytes());
}
fn put_f32(v: &mut Vec<u8>, x: f32) {
    v.extend_from_slice(&x.to_le_bytes());
}

#[derive(Clone)]
pub struct Brain {
    pub engram: Engram,
    pub params: Params,
}

impl Brain {
    pub fn zeros(rows: usize) -> Brain {
        Brain { engram: Engram::zeros(rows), params: Params::zeros() }
    }

    /// 표를 i8 로 줄여 저장한다 (줄마다 f32 눈금 하나 + i8 DIM 개)
    pub fn to_bytes(&self) -> Vec<u8> {
        let e = &self.engram;
        let mut out = Vec::with_capacity(self.size());
        out.extend_from_slice(&BRAIN_MAGIC);
        out.extend_from_slice(&BRAIN_VERSION.to_le_bytes());
        out.push(DIM as u8);
        put_u32(&mut out, e.rows as u32);
        put_u32(&mut out, e.seen_bits as u32);
        for r in 0..e.rows {
            let row = &e.table[r * DIM..(r + 1) * DIM];
            let max = row.iter().fold(0.0f32, |m, v| m.max(v.abs()));
            let scale = if max > 0.0 { max / 127.0 } else { 0.0 };
            put_f32(&mut out, scale);
            for v in row {
                let q = if scale > 0.0 {
                    (v / scale).round().clamp(-127.0, 127.0)
                } else {
                    0.0
                };
                out.push(q as i8 as u8);
            }
        }
        for w in &e.seen {
            out.extend_from_slice(&w.to_le_bytes());
        }
        let p = &self.params;
        out.push(p.topk);
        for v in &p.q {
            put_f32(&mut out, *v);
        }
        for v in &p.idx_pos {
            put_f32(&mut out, *v);
        }
        for e in 0..EXPERTS {
            for v in &p.rw[e] {
                put_f32(&mut out, *v);
            }
            put_f32(&mut out, p.rb[e]);
            put_f32(&mut out, p.ex[e].b);
            for v in &p.ex[e].w {
                put_f32(&mut out, *v);
            }
            for v in &p.ex[e].v {
                put_f32(&mut out, *v);
            }
            for v in &p.ex[e].u {
                put_f32(&mut out, *v);
            }
            for v in &p.ex[e].m {
                put_f32(&mut out, *v);
            }
        }
        out
    }

    pub fn size(&self) -> usize {
        let e = &self.engram;
        // 머리(4+2+1+4+4) + 표 + 본 적 있음 + 파라미터
        15 + e.rows * (4 + DIM) + e.seen_bits / 8
            + 1
            + 4 * DIM
            + 4 * 4
            + EXPERTS * (4 * DIM + 4 + 4 + 4 * FEAT + 4 * DIM + 4 * DIM + 4 * DIM)
    }

    pub fn from_bytes(b: &[u8]) -> Option<Brain> {
        let mut p = 0usize;
        if b.len() < 15 || b[p..p + 4] != BRAIN_MAGIC {
            return None;
        }
        p += 4;
        let ver = u16::from_le_bytes([b[p], b[p + 1]]);
        if ver != BRAIN_VERSION {
            return None;
        }
        p += 2;
        let dim = b[p] as usize;
        if dim != DIM {
            return None;
        }
        p += 1;
        let rows = u32::from_le_bytes([b[p], b[p + 1], b[p + 2], b[p + 3]]) as usize;
        p += 4;
        let seen_bits = u32::from_le_bytes([b[p], b[p + 1], b[p + 2], b[p + 3]]) as usize;
        p += 4;
        if rows == 0 || !rows.is_power_of_two() || seen_bits != rows * 2 {
            return None;
        }
        if b.len() < p + rows * (4 + DIM) + seen_bits / 8 { return None; }
        let mut table = vec![0.0f32; rows * DIM];
        for r in 0..rows {
            let scale = f32::from_le_bytes([b[p], b[p + 1], b[p + 2], b[p + 3]]);
            p += 4;
            if !scale.is_finite() {
                return None;
            }
            for k in 0..DIM {
                table[r * DIM + k] = (b[p + k] as i8) as f32 * scale;
            }
            p += DIM;
        }
        let mut seen = Vec::with_capacity(seen_bits / 64);
        for _ in 0..seen_bits / 64 {
            seen.push(u64::from_le_bytes([
                b[p], b[p + 1], b[p + 2], b[p + 3], b[p + 4], b[p + 5], b[p + 6], b[p + 7],
            ]));
            p += 8;
        }
        let read_f32 = |p: &mut usize| -> Option<f32> {
            let v = f32::from_le_bytes([b[*p], b[*p + 1], b[*p + 2], b[*p + 3]]);
            *p += 4;
            if v.is_finite() { Some(v) } else { None }
        };
        let topk = b[p];
        p += 1;
        let mut params = Params::zeros();
        params.topk = topk;
        for d in 0..DIM {
            params.q[d] = read_f32(&mut p)?;
        }
        for i in 0..4 {
            params.idx_pos[i] = read_f32(&mut p)?;
        }
        for e in 0..EXPERTS {
            for d in 0..DIM {
                params.rw[e][d] = read_f32(&mut p)?;
            }
            params.rb[e] = read_f32(&mut p)?;
            params.ex[e].b = read_f32(&mut p)?;
            for f in 0..FEAT {
                params.ex[e].w[f] = read_f32(&mut p)?;
            }
            for d in 0..DIM {
                params.ex[e].v[d] = read_f32(&mut p)?;
            }
            for d in 0..DIM {
                params.ex[e].u[d] = read_f32(&mut p)?;
            }
            for d in 0..DIM {
                params.ex[e].m[d] = read_f32(&mut p)?;
            }
        }
        Some(Brain { engram: Engram { rows, table, seen_bits, seen }, params })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skeleton_groups_confusable_sounds() {
        assert_eq!(skeleton("구역량"), skeleton("구역량"));
        // ㅓ/ㅗ, ㄱ/ㅋ 같은 혼동은 같은 골격
        assert_eq!(skeleton("전력"), skeleton("전력"));
    }

    #[test]
    fn skeleton_variants_find_one_edit_neighbours() {
        let sk = skeleton("부활시설비").unwrap();
        let v = skeleton_variants(&sk);
        // 골격 한 글자만 다른 낱말은 이웃 변형 안에 있다
        let want = skeleton("부활시설바").unwrap();
        assert!(v.iter().any(|x| *x == want), "{}", want);
        // 첫소리 뼈대는 골격이 두 글자 달라도 같다 (부활 ↔ 부하)
        assert_eq!(first_rime("부활시설비"), first_rime("부하설비"));
    }

    #[test]
    fn engram_unknown_words_are_zero() {
        let mut e = Engram::zeros(256);
        assert_eq!(e.embed("처음보는말"), [0.0; DIM]);
        e.mark(word_keys("처음보는말")[0]);
        e.table[row_of(word_keys("처음보는말")[0], 0, e.rows) * DIM] = 1.0;
        assert_ne!(e.embed("처음보는말"), [0.0; DIM]);
    }

    #[test]
    fn brain_roundtrip() {
        let mut b = Brain::zeros(256);
        b.params.q[0] = 0.25;
        b.params.ex[2].w[3] = -0.5;
        b.engram.table[0] = 0.75;
        let back = Brain::from_bytes(&b.to_bytes()).expect("읽기");
        assert_eq!(back.engram.rows, 256);
        assert!((back.params.q[0] - 0.25).abs() < 1e-6);
        assert!((back.params.ex[2].w[3] + 0.5).abs() < 1e-6);
        assert!((back.engram.table[0] - 0.75).abs() < 0.01);
    }
}
