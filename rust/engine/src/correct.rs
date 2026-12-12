//! 교정기 — 원문 한 줄을 받아 고친 글과 바뀐 곳 목록을 돌려준다.
//!
//! 순서:
//!   1. 자가학습 표 → 2. 문장 조각 별칭(오인 표기) → 3. 낱말 하나씩:
//!      규칙(영문·숫자) → 사전에 있으면 그대로 → 소리 후보 + 문맥 점수
//!
//! 점수는 세 가지를 섞는다. 소리가 얼마나 비슷한가(0.52), 그 말이 얼마나 흔한가(0.18),
//! 앞뒤 말과 얼마나 잘 어울리는가(0.30). 원문을 그대로 두는 쪽에도 같은 점수를 매겨
//! "바꾸는 것이 확실히 이득일 때만" 바꾼다 — 멀쩡한 말을 건드리지 않는 것이 교정기의
//! 절반이다.
//!
//! 1.0.2 부터는 짧은 낱말을 더 조심한다. 1~2음절 낱말은 배운 것·별칭이 아니면
//! 문맥이 단단히 받쳐 주고 소리가 거의 같을 때만 바꾼다 ("물자"→"문자",
//! "받은"→"버튼" 같은 과교정을 막는다). 사용자가 되돌린 낱말은 자가학습의
//! "그대로 두기"(keep) 목록에 남아 어떤 크기에서도 손대지 않는다.

use crate::brain;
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
/// 사전에 없던 3음절 이상 낱말 — 이만큼 소리가 비슷해야 사전 낱말로 바꾼다
const MIN_SIM_LONG_OOV: f32 = 0.88;
/// 1~2음절 낱말 — 문맥이 단단히 받쳐 줄 때만, 그리고 이만큼 비슷할 때만
const MIN_SIM_SHORT: f32 = 0.90;
/// 문맥이 "단단하다"고 볼 바이그램 최소 횟수
const STRONG_BIGRAM: u16 = 2;
/// 서술어 끝으로 끝나는 낱말 — 이만큼 소리가 비슷하고 문맥이 정확히 받쳐 줄 때만 바꾼다
const MIN_SIM_PREDICATE: f32 = 0.92;

// 점수 가중치 — 문맥의 몫을 1.0.1(0.14)보다 크게 키워, 흔하다는 이유만으로
// 문맥에 안 맞는 후보가 이기지 못하게 한다.
const W_SIM: f32 = 0.52;
const W_FREQ: f32 = 0.18;
const W_CTX: f32 = 0.30;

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

/// 함께 쓰인 횟수 → 0~1 세기 (3번 넘으면 사실상 1.0)
fn ctx_strength(count: u16) -> f32 {
    if count == 0 {
        0.0
    } else {
        ((count as f32).ln_1p() / 3f32.ln_1p()).min(1.0)
    }
}

/// 앞뒤 말과 얼마나 잘 어울리는가 — 양쪽 바이그램과 트라이그램을 함께 본다.
fn context_score(model: &Model, cand: &str, prev: Option<&str>, next: Option<&str>) -> f32 {
    let mut sum = 0.0f32;
    let mut tot = 0.0f32;
    if let Some(p) = prev {
        tot += 1.0;
        sum += ctx_strength(model.bigram_count(p, cand));
    }
    if let Some(n) = next {
        tot += 1.0;
        sum += ctx_strength(model.bigram_count(cand, n));
    }
    if tot == 0.0 {
        return 0.0;
    }
    let pair = sum / tot;
    let tri = match (prev, next) {
        (Some(p), Some(n)) => ctx_strength(model.trigram_count(p, cand, n)),
        _ => 0.0,
    };
    (0.7 * pair + 0.3 * tri).min(1.0)
}

/// 문맥이 단단히 받쳐 주는가 — 짧은 낱말을 건드릴 수 있는 유일한 문.
///
/// 한쪽 이웃만 있을 때는 그 바이그램이 여러 번 함께 쓰였어야 하고,
/// 양쪽 이웃이 있으면 양쪽 다 그렇거나 트라이그램이 실제로 있어야 한다.
fn strong_context(model: &Model, cand: &str, prev: Option<&str>, next: Option<&str>) -> bool {
    match (prev, next) {
        (Some(p), Some(n)) => {
            if model.trigram_count(p, cand, n) > 0 {
                return true;
            }
            model.bigram_count(p, cand) >= STRONG_BIGRAM
                && model.bigram_count(cand, n) >= STRONG_BIGRAM
        }
        (Some(p), None) => model.bigram_count(p, cand) >= STRONG_BIGRAM,
        (None, Some(n)) => model.bigram_count(cand, n) >= STRONG_BIGRAM,
        (None, None) => false,
    }
}

/// 흔한 활용 꼴(조사·어미가 붙은 꼴)로 끝나는가 — 이런 말은 서로를 쉽게 밀어낸다
const COMMON_INFLECTION_TAILS: &[&str] = &["은", "는", "을", "이", "가", "에", "로", "고", "며", "서"];

/// 서술어(동사·형용사)가 문장을 맺는 흔한 꼴 — 긴 것부터.
///
/// 멀쩡한 서술어는 소리만으로 흔한 사전 낱말과 쉽게 뒤바뀐다
/// (바랍니다→빠릅니다, 많습니다→맞습니다, 조정하겠습니다→추천하겠습니다,
/// 보고한다→비교한다). 이런 꼴로 끝나는 말은 배운 것·별칭이 아니면 손대지 않는다.
const PREDICATE_TAILS: &[&str] = &[
    "습니다", "ㅂ니다", "니다", "세요", "어요", "아요", "는다", "한다", "된다", "했다", "해라",
    "하라", "해요", "해줘",
];

/// 서술어가 문장을 맺는 꼴로 끝나는가 (줄기까지 있어야 한다 — "합니다" 는 되고 "니다" 는 안 된다)
fn predicate_tail(core: &str) -> Option<&'static str> {
    PREDICATE_TAILS
        .iter()
        .copied()
        .find(|t| core.len() > t.len() && core.ends_with(t))
}

/// 문맥이 이 후보를 정확히 받쳐 주는가 — 실제로 함께 쓰인 적이 있는가(0보다 큼).
///
/// 서술어 끝 잠금의 유일한 문: 소리가 거의 같고(0.92 이상) 문맥이 실제로 이 짝을
/// 쓴 적이 있을 때만 바꾼다.
fn exact_context(model: &Model, cand: &str, prev: Option<&str>, next: Option<&str>) -> bool {
    match (prev, next) {
        (Some(p), Some(n)) => {
            model.trigram_count(p, cand, n) > 0
                || (model.bigram_count(p, cand) > 0 && model.bigram_count(cand, n) > 0)
        }
        (Some(p), None) => model.bigram_count(p, cand) > 0,
        (None, Some(n)) => model.bigram_count(cand, n) > 0,
        (None, None) => false,
    }
}

fn ends_with_common_inflection(core: &str) -> bool {
    COMMON_INFLECTION_TAILS.iter().any(|t| core.len() > t.len() && core.ends_with(t))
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
        let score = 0.50 * sim + 0.20 * freq_norm(w.freq) + 0.30 * ctx;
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
        let score = W_SIM * sim + W_FREQ * freq_norm(w.freq) + W_CTX * ctx - infl_penalty;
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

    // 1b) 사용자가 "그대로 두기"로 확인한 낱말 — 어떤 크기에서든 손대지 않는다
    if !key.is_empty() && learn.is_kept(&key) {
        return None;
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

    // 3c) 서술어가 문장을 맺는 꼴 — 사전에 없는 멀쩡한 서술어다. 배운 것·별칭은 위에서
    // 이미 처리됐으니, 여기서부터는 소리만 비슷해서는 건드리지 않는다 (1.0.3)
    let predicate = predicate_tail(core).is_some();

    // 4) 소리 후보 — 한 글자짜리는 건드리지 않는다 (거/걸/켜 같은 흔한 말이 서로를 밀어낸다)
    let syl = hangul::syllable_count(core);
    if syl < 2 {
        return None;
    }
    let cand = best_candidate(model, core, prev, next)?;
    let w = model.word(cand.id);
    // 서술어 끝 잠금 — 소리가 거의 같고 문맥이 실제로 이 짝을 쓴 적이 있을 때만 통과
    if predicate
        && !(cand.sim >= MIN_SIM_PREDICATE && exact_context(model, &w.text, prev, next))
    {
        return None;
    }
    // 사전에 없던 말을 바꿀 때는 훨씬 조심한다 — 멀쩡한 낱말을 사전 단어로 끌어들이지 않도록.
    if cand.sim < MIN_SIM || cand.sim < 0.82 {
        return None;
    }
    let inflected = w.flags & crate::model::FLAG_INFLECTED != 0;
    if inflected && cand.sim < 0.93 {
        return None;
    }

    let ctx_cand = context_score(model, &w.text, prev, next);
    let ctx_keep = context_score(model, core, prev, next);
    let strong = strong_context(model, &w.text, prev, next);

    if syl <= 2 {
        // 1~2음절은 아주 조심한다. 짧은 말은 소리만 비슷해서는 서로를 밀어낸다
        // (물자→문자, 받은→버튼). 배운 것과 별칭은 위에서 이미 처리됐다.
        if ends_with_common_inflection(core) {
            return None;
        }
        if !(strong && cand.sim >= MIN_SIM_SHORT) {
            return None;
        }
    } else {
        // 3음절 이상 — 소리가 아주 비슷하거나 문맥이 받쳐 줄 때만 바꾼다.
        // 멀쩡한 도메인 낱말이 흔한 사전 낱말로 끌려가지 않도록.
        if cand.sim < MIN_SIM_LONG_OOV && !strong {
            return None;
        }
        if !strong && ctx_cand < 0.5 {
            // 문맥이 받쳐 주지 않으면 "거의 같은 소리 + 같은 길이" 일 때만 바꾼다.
            // 긴 낱말(4음절 이상)은 그 자체로 변별력이 커서 조금 더 너그럽게 본다.
            let same_len = hangul::syllable_count(&w.text) == syl;
            let long_word_ok = syl >= 4 && same_len && cand.sim >= 0.92;
            if !(long_word_ok || (cand.sim >= 0.90 && same_len && w.freq >= 800)) {
                return None;
            }
        }
    }
    let keep_score = W_SIM + W_CTX * ctx_keep;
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
        // 사용자가 "그대로 두기"로 확인한 낱말만으로 된 조각은 건드리지 않는다
        let all_kept = tokens[start..start + span].iter().all(|t| {
            let (core, _) = split_tail(t);
            let k = squash_key(core);
            !k.is_empty() && learn.is_kept(&k)
        });
        if all_kept {
            continue;
        }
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
        // 배운 짝이 있으면 그것을 따르고, 없으면 "그대로 두기"를 따른다
        if let Some(e) = learn.get(&key) {
            return Some((1, format!("{}{}", e.correct, tail), "learned"));
        }
        if learn.is_kept(&key) {
            return None;
        }
        if let Some(a) = model.alias(&key) {
            return Some((1, format!("{}{}", a.to, tail), "alias"));
        }
    }
    None
}

/// 이 낱말 하나만 놓고 보았을 때 엔진이 바꿀 말인가 (가장 큰 내장 모델, 배운 것 없이).///
/// 자가학습이 "사용자가 원문 그대로 되돌린 낱말"을 "그대로 두기"로 기억할지 정할 때 쓴다.
pub fn would_change_alone(word: &str) -> bool {
    let model = match crate::tiers::builtin(crate::tiers::TIER_2M) {
        Ok(m) => m,
        Err(_) => return false,
    };
    let base = LearnTable::new();
    fix_token(&model, &base, word, None, None).is_some()
}

/// 4세대 두뇌가 이 자리에서 바꿀 조각을 고른다 — (낱말 수, 바꿀 글)
///
/// 안전 장치: 이 조각에 사전에 없는 한글 낱말이 있어야 하고, 사용자가 배운
/// 낱말·"그대로 두기" 낱말은 절대 건드리지 않는다.
fn brain_span(
    model: &Model,
    learn: &LearnTable,
    toks: &[&str],
    cores: &[&str],
    start: usize,
) -> Option<(usize, String)> {
    if model.brain.is_none() || toks.len() < 2 {
        return None;
    }
    // 이 자리부터 이어서 볼 수 있는 낱말 수 (배운 것·지키는 낱말·영문숫자에서 끊긴다)
    let mut max_span = 0usize;
    while max_span < 3 && start + max_span < toks.len() {
        let c = cores[start + max_span];
        if c.is_empty()
            || c.chars().any(|ch| !hangul::is_syllable(ch) && !ch.is_whitespace())
        {
            break;
        }
        let key = squash_key(c);
        if key.is_empty() || learn.is_kept(&key) || learn.get(&key).is_some() {
            break;
        }
        max_span += 1;
    }
    if max_span == 0 {
        return None;
    }
    // 두뇌는 사전에 없는 낱말이 낀 자리에서만 묻는다 (느리고, 필요 없는 곳은 건드리지 않는다)
    let mut near_oov = false;
    for t in &cores[start..start + max_span.min(2)] {
        if !model.contains(t) && hangul::syllable_count(t) >= 2 {
            near_oov = true;
        }
    }
    if !near_oov {
        return None;
    }
    let d = brain::decide(model, cores, start)?;
    if d.span > max_span {
        return None;
    }
    // 고른 조각 안에 사전에 없는 낱말이 실제로 있어야 한다
    let mut oov = false;
    for t in &cores[start..start + d.span] {
        if !model.contains(t) && hangul::syllable_count(t) >= 2 {
            oov = true;
        }
        // 서술어(동사·형용사) 꼴은 두뇌가 건드리지 않는다 — 말투가 달라지면 뜻이 달라진다
        if BRAIN_PROTECTED_TAILS.iter().any(|tail| t.len() > tail.len() && t.ends_with(tail)) {
            return None;
        }
        // 관형형(-ㄹ 것이다)처럼 받침 ㄹ 로 끝나는 꼴도 건드리지 않는다
        if t.chars()
            .last()
            .and_then(hangul::decompose)
            .map(|(_, _, jong)| jong == 8)
            .unwrap_or(false)
        {
            return None;
        }
    }
    if !oov {
        return None;
    }
    Some((d.span, d.text))
}

/// 두뇌가 절대 건드리지 않는 서술어·말투 끝 (1.0.3 의 서술어 잠금보다 조금 넓다)
const BRAIN_PROTECTED_TAILS: &[&str] = &[
    "습니다", "ㅂ니다", "니다", "세요", "어요", "아요", "해요", "예요", "이에요", "이야", "야",
    "해", "줘", "줄게", "할게", "한다", "된다", "했다", "인데", "지만", "거야", "더라", "네요",
    "나요", "을까", "ㄹ까", "해서", "하면", "가면", "오면", "으면", "니까", "면서", "는데",
    "려고", "도록", "기에", "길래", "다면", "라면", "해라", "하라", "해줘", "하자", "해도", "하거나",
];

/// 원문 → 교정 결과
pub fn fix(model: &Model, learn: &LearnTable, input: &str) -> FixOutcome {
    let toks: Vec<&str> = input.split_whitespace().collect();
    if toks.is_empty() {
        return FixOutcome { text: String::new(), changes: Vec::new() };
    }
    let cores: Vec<&str> = toks.iter().map(|t| split_tail(t).0).collect();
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
        // 4세대 두뇌 — 사전에 없는 낱말(들)을 문맥으로 다시 고른다
        if let Some((span, target)) = brain_span(model, learn, &toks, &cores, i) {
            let (_, tail) = split_tail(toks[i + span - 1]);
            let fixed = format!("{}{}", target, tail);
            let raw = toks[i..i + span].join(" ");
            if raw != fixed {
                changes.push(Change { raw: raw.clone(), fixed: fixed.clone(), kind: "brain" });
            }
            out.push(fixed);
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
