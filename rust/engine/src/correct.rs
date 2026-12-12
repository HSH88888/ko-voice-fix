//! 교정기 — 원문 한 줄을 받아 고친 글과 바뀐 곳 목록을 돌려준다.
//!
//! 순서:
//!   1. 자가학습 표 → 2. 문장 조각 별칭(오인 표기) → 3. 낱말 하나씩:
//!      규칙(영문·숫자) → 사전에 있으면 그대로 → 소리 후보 + 문맥 점수
//!
//! 점수는 세 가지를 섞는다. 소리가 얼마나 비슷한가(0.62), 그 말이 얼마나 흔한가(0.24),
//! 앞뒤 말과 얼마나 잘 어울리는가(0.14). 원문을 그대로 두는 쪽에도 같은 점수를 매겨
//! "바꾸는 것이 확실히 이득일 때만" 바꾼다 — 멀쩡한 말을 건드리지 않는 것이 교정기의
//! 절반이다.

use crate::learn::LearnTable;
use crate::model::{Model, FLAG_LATIN};
use crate::phonetic::{self, squash_key};
use crate::hangul;

const MAX_PHRASE_TOKENS: usize = 6;
const MIN_CANDIDATE_FREQ: u16 = 80;

/// 후보로 인정할 최소 빈도 — 긴 낱말은 드물게 쓰여도 후보가 된다
fn min_freq_for(syl: usize) -> u16 {
    match syl {
        0..=2 => 500,
        3 => 250,
        _ => 80,
    }
}
const MIN_SIM: f32 = 0.79;
const REPLACE_MARGIN: f32 = 0.075;

#[derive(Clone, Debug, PartialEq)]
pub struct Change {
    pub raw: String,
    pub fixed: String,
    pub kind: &'static str,
}

#[derive(Clone, Debug, Default)]
pub struct FixOutcome {
    pub text: String,
    pub changes: Vec<Change>,
}

pub fn freq_norm(freq: u16) -> f32 {
    if freq == 0 {
        return 0.0;
    }
    (freq as f32).ln_1p() / 10000f32.ln_1p()
}

fn split_tail(tok: &str) -> (&str, &str) {
    let trimmed = tok.trim_end_matches(|c: char| {
        matches!(
            c,
            '.' | ',' | '!' | '?' | '~' | '…' | '"' | '\'' | '”' | '’' | ')' | ']' | '}' | '·'
                | ':' | ';'
        )
    });
    let cut = trimmed.len();
    (&tok[..cut], &tok[cut..])
}

fn is_latin_word(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| c.is_ascii_alphabetic())
}

fn context_score(model: &Model, cand: &str, prev: Option<&str>, next: Option<&str>) -> f32 {
    let mut hit = 0.0f32;
    let mut tot = 0.0f32;
    if let Some(p) = prev {
        tot += 1.0;
        if model.bigram_count(p, cand) > 0 {
            hit += 1.0;
        }
    }
    if let Some(n) = next {
        tot += 1.0;
        if model.bigram_count(cand, n) > 0 {
            hit += 1.0;
        }
    }
    if tot == 0.0 {
        0.0
    } else {
        hit / tot
    }
}

/// 낱말 끝에 붙은 조사 떼기 (긴 것부터) — "대쉬보드에" → ("대쉬보드", "에")
const PARTICLE_SUFFIXES: &[&str] = &[
    "에서는", "으로는", "에게서", "이라서", "이라도", "에서", "에게", "한테", "까지", "부터",
    "보다", "처럼", "으로", "이랑", "이나", "은", "는", "이", "가", "을", "를", "에", "의",
    "도", "만", "과", "와", "로", "께",
];

fn strip_particle(core: &str) -> Option<(&str, &str)> {
    for suf in PARTICLE_SUFFIXES {
        if core.len() > suf.len() && core.ends_with(suf) {
            return Some(core.split_at(core.len() - suf.len()));
        }
    }
    None
}

/// IT·용량 맥락인가 — 숫자+단위(kg→KB) 규칙을 켜는 열쇠
const IT_WORDS: &[&str] = &[
    "모델", "파일", "용량", "메모리", "사이즈", "크기", "앱", "어플", "데이터", "이미지",
    "다운로드", "업로드", "모델로", "모델은", "모델이", "모델을", "저장", "빌드", "패키지",
    "바이너리", "가중치", "토큰", "렉시콘", "사전", "db", "디비", "서버", "캐시",
];

fn it_context(prev: Option<&str>, next: Option<&str>) -> bool {
    for t in [prev, next].into_iter().flatten() {
        let low = t.to_lowercase();
        for w in IT_WORDS {
            if low.contains(w) {
                return true;
            }
        }
    }
    false
}

/// 숫자 뒤에 붙은 단위(kg·g·m…)를 IT 맥락에서 용량 단위로 바로잡는다.
fn fix_unit(run: &str) -> Option<&'static str> {
    match run.to_ascii_lowercase().as_str() {
        "kg" | "kb" | "k" => Some("KB"),
        "g" | "gb" | "gm" => Some("GB"),
        "m" | "mb" => Some("MB"),
        "t" | "tb" => Some("TB"),
        _ => None,
    }
}

/// 영문 약어를 소리·문맥으로 바로잡는다 (LMM → LLM).
fn fix_acronym(
    model: &Model,
    run: &str,
    prev: Option<&str>,
    next: Option<&str>,
) -> Option<String> {
    if run.len() < 2 || run.len() > 6 || !run.chars().all(|c| c.is_ascii_uppercase()) {
        return None;
    }
    if model.contains(run) {
        return None;
    }
    let ph = phonetic::to_phonemes(run);
    let first = ph.first().copied().unwrap_or(0);
    let mut best: Option<(f32, u32)> = None;
    for id in model.candidates(run.len(), first) {
        let w = model.word(id);
        if !is_latin_word(&w.text) || w.text.len() != run.len() {
            continue;
        }
        if w.flags & FLAG_LATIN == 0 {
            continue;
        }
        let sim = phonetic::similarity(&ph, &model.phonemes[id as usize]);
        if sim < 0.6 {
            continue;
        }
        let ctx = context_score(model, &w.text, prev, next);
        if ctx <= 0.0 {
            continue; // 문맥이 받쳐 주지 않으면 약어를 바꾸지 않는다
        }
        let score = 0.55 * sim + 0.25 * freq_norm(w.freq) + 0.20 * ctx;
        if best.map(|(s, _)| score > s).unwrap_or(true) {
            best = Some((score, id));
        }
    }
    let (score, id) = best?;
    if score > 0.62 {
        Some(model.word(id).text.clone())
    } else {
        None
    }
}

/// 영문·숫자가 섞인 낱말 안에서 필요한 부분만 바로잡는다 (100kg짜리 → 100KB짜리)
fn fix_mixed(
    model: &Model,
    core: &str,
    prev: Option<&str>,
    next: Option<&str>,
) -> Option<String> {
    if !core.chars().any(|c| c.is_ascii_alphabetic()) {
        return None;
    }
    let chars: Vec<char> = core.chars().collect();
    let mut out = String::with_capacity(core.len());
    let mut changed = false;
    let mut i = 0usize;
    let mut digits_before = false;
    while i < chars.len() {
        let c = chars[i];
        if c.is_ascii_alphabetic() {
            let start = i;
            while i < chars.len() && chars[i].is_ascii_alphabetic() {
                i += 1;
            }
            let run: String = chars[start..i].iter().collect();
            let mut replaced: Option<String> = None;
            if digits_before && it_context(prev, next) {
                if let Some(unit) = fix_unit(&run) {
                    if run != unit {
                        replaced = Some(unit.to_string());
                    }
                }
            }
            if replaced.is_none() {
                replaced = fix_acronym(model, &run, prev, next);
            }
            if let Some(t) = replaced {
                out.push_str(&t);
                changed = true;
            } else {
                out.push_str(&run);
            }
            digits_before = false;
            continue;
        }
        if c.is_ascii_digit() {
            digits_before = true;
        } else if c != '.' && c != ',' && c != '-' {
            digits_before = false;
        }
        out.push(c);
        i += 1;
    }
    if changed {
        Some(out)
    } else {
        None
    }
}

/// 사전 후보 하나
struct Cand {
    id: u32,
    sim: f32,
    score: f32,
}

/// 사전 후보 중 최선
fn best_candidate(
    model: &Model,
    core: &str,
    prev: Option<&str>,
    next: Option<&str>,
) -> Option<Cand> {
    let ph = phonetic::to_phonemes(core);
    if ph.is_empty() {
        return None;
    }
    let syl = hangul::syllable_count(core);
    if syl == 0 {
        return None;
    }
    let first = ph[0];
    let mut pool: Vec<(f32, u32)> = Vec::new();
    for id in model.candidates(syl, first) {
        let w = model.word(id);
        if w.freq < MIN_CANDIDATE_FREQ || w.freq < min_freq_for(hangul::syllable_count(&w.text)) {
            continue;
        }
        if w.text.eq_ignore_ascii_case(core) {
            continue;
        }
        let ph2 = &model.phonemes[id as usize];
        if phonetic::quick_overlap(&ph, ph2) < 0.45 {
            continue;
        }
        pool.push((phonetic::similarity(&ph, ph2), id));
    }
    if pool.is_empty() {
        return None;
    }
    pool.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
    pool.truncate(48);

    let mut best: Option<Cand> = None;
    for (sim, id) in pool {
        if sim < MIN_SIM {
            continue;
        }
        let w = model.word(id);
        let ctx = context_score(model, &w.text, prev, next);
        // 활용형(조사·어미가 붙은 꼴)이 원형을 밀어내지 않게 살짝 눌러 준다
        let infl_penalty = if w.flags & crate::model::FLAG_INFLECTED != 0 { 0.03 } else { 0.0 };
        let score = 0.62 * sim + 0.24 * freq_norm(w.freq) + 0.14 * ctx - infl_penalty;
        if best.as_ref().map(|b| score > b.score).unwrap_or(true) {
            best = Some(Cand { id, sim, score });
        }
    }
    best
}

/// 낱말 하나 교정. 바뀌면 (새 낱말, 종류) 를 돌려준다.
fn fix_token(
    model: &Model,
    learn: &LearnTable,
    token: &str,
    prev: Option<&str>,
    next: Option<&str>,
) -> Option<(String, &'static str)> {
    let (core, tail) = split_tail(token);
    if core.is_empty() {
        return None;
    }
    let key = squash_key(core);

    // 1) 자가학습 (정확히 배운 것)
    if !key.is_empty() {
        if let Some(e) = learn.get(&key) {
            if e.correct != core {
                return Some((format!("{}{}", e.correct, tail), "learned"));
            }
        }
    }

    // 2) 규칙 — 영문·숫자 섞인 낱말
    if core.chars().any(|c| c.is_ascii_alphabetic()) {
        if let Some(fixed) = fix_mixed(model, core, prev, next) {
            return Some((format!("{}{}", fixed, tail), "rule"));
        }
    }

    // 3) 사전에 이미 있는 말이면 그대로 둔다
    if model.contains(core) {
        return None;
    }

    // 3b) 조사가 붙은 오인 표기 — "대쉬보드에" → "대시보드에"
    if let Some((base, suffix)) = strip_particle(core) {
        if let Some(a) = model.alias(&squash_key(base)) {
            if a.to != base {
                return Some((format!("{}{}{}", a.to, suffix, tail), "alias"));
            }
        }
    }

    // 4) 소리 후보 — 한 글자짜리는 건드리지 않는다 (거/걸/켜 같은 흔한 말이 서로를 밀어낸다)
    let syl = hangul::syllable_count(core);
    if syl < 2 {
        return None;
    }
    let cand = best_candidate(model, core, prev, next)?;
    let w = model.word(cand.id);
    let ctx_cand = context_score(model, &w.text, prev, next);
    let ctx_keep = context_score(model, core, prev, next);
    let keep_score = 0.62 + 0.14 * ctx_keep;
    if cand.sim < MIN_SIM {
        return None;
    }
    // 사전에 없던 말을 바꿀 때는 훨씬 조심한다 — 멀쩡한 낱말을 사전 단어로 끌어들이지 않도록.
    if cand.sim < 0.82 {
        return None;
    }
    let inflected = w.flags & crate::model::FLAG_INFLECTED != 0;
    if inflected && cand.sim < 0.93 {
        return None;
    }
    if ctx_cand < 0.5 {
        // 문맥이 받쳐 주지 않으면 "거의 같은 소리 + 같은 길이" 일 때만 바꾼다.
        // 긴 낱말(4음절 이상)은 그 자체로 변별력이 커서 조금 더 너그럽게 본다.
        let same_len = hangul::syllable_count(&w.text) == syl;
        let long_word_ok = syl >= 4 && same_len && cand.sim >= 0.92;
        if !(long_word_ok || (cand.sim >= 0.90 && same_len && w.freq >= 800)) {
            return None;
        }
    }
    if cand.score >= keep_score + REPLACE_MARGIN {
        return Some((format!("{}{}", w.text, tail), "phonetic"));
    }
    None
}

/// 문장 조각 별칭을 가장 긴 것부터 찾는다.
fn match_phrase<'a>(
    model: &'a Model,
    learn: &'a LearnTable,
    tokens: &[&str],
    start: usize,
) -> Option<(usize, String, &'static str)> {
    let max = MAX_PHRASE_TOKENS.min(tokens.len() - start);
    for span in (2..=max).rev() {
        let mut key = String::new();
        for t in &tokens[start..start + span] {
            let (core, _) = split_tail(t);
            key.push_str(&squash_key(core));
        }
        if key.chars().count() < 4 {
            continue;
        }
        // 마지막 낱말의 문장부호는 그대로 살린다 (픽스? → ko-voice-fix?)
        let (_, tail) = split_tail(tokens[start + span - 1]);
        if let Some(e) = learn.get(&key) {
            return Some((span, format!("{}{}", e.correct, tail), "learned"));
        }
        if let Some(a) = model.alias(&key) {
            return Some((span, format!("{}{}", a.to, tail), "phrase"));
        }
    }
    // 낱말 하나짜리 별칭도 본다
    let (core, tail) = split_tail(tokens[start]);
    let key = squash_key(core);
    if key.chars().count() >= 2 {
        if let Some(e) = learn.get(&key) {
            return Some((1, format!("{}{}", e.correct, tail), "learned"));
        }
        if let Some(a) = model.alias(&key) {
            return Some((1, format!("{}{}", a.to, tail), "alias"));
        }
    }
    None
}

/// 원문 → 교정 결과
pub fn fix(model: &Model, learn: &LearnTable, input: &str) -> FixOutcome {
    let toks: Vec<&str> = input.split_whitespace().collect();
    if toks.is_empty() {
        return FixOutcome { text: String::new(), changes: Vec::new() };
    }
    let mut out: Vec<String> = Vec::with_capacity(toks.len());
    let mut changes: Vec<Change> = Vec::new();
    let mut i = 0usize;
    while i < toks.len() {
        if let Some((span, target, kind)) = match_phrase(model, learn, &toks, i) {
            let raw = toks[i..i + span].join(" ");
            if raw != target {
                changes.push(Change { raw: raw.clone(), fixed: target.clone(), kind });
            }
            out.push(target);
            i += span;
            continue;
        }
        let prev = out.last().map(|s| s.as_str());
        // 다음 낱말은 아직 교정 전이므로 원문 그대로 문맥에 쓴다 (끝 문장부호는 뗀다)
        let next = toks.get(i + 1).map(|n| split_tail(n).0);
        match fix_token(model, learn, toks[i], prev, next) {
            Some((fixed, kind)) => {
                let raw = toks[i].to_string();
                if raw != fixed {
                    changes.push(Change { raw: raw.clone(), fixed: fixed.clone(), kind });
                }
                out.push(fixed);
            }
            None => out.push(toks[i].to_string()),
        }
        i += 1;
    }
    FixOutcome { text: out.join(" "), changes }
}

/// 바뀐 곳 수만 센다
pub fn change_count(model: &Model, learn: &LearnTable, input: &str) -> usize {
    fix(model, learn, input).changes.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tail_split_keeps_punctuation() {
        assert_eq!(split_tail("레포지터리."), ("레포지터리", "."));
        assert_eq!(split_tail("정말?!"), ("정말", "?!"));
        assert_eq!(split_tail("앱"), ("앱", ""));
    }

    #[test]
    fn unit_rule_needs_it_context() {
        assert_eq!(fix_unit("kg"), Some("KB"));
        assert_eq!(fix_unit("g"), Some("GB"));
        assert_eq!(fix_unit("zz"), None);
    }
}
