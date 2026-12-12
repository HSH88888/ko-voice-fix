//! 소리(음소) 층위 표현과 혼동 비용.
//!
//! 한국어 STT 오류의 대부분은 발음이 비슷한 소리를 잘못 알아듣는 데서 온다.
//! 그래서 글자를 그대로 비교하지 않고, ①자모를 소리 부류로 묶고 ②연음·비음화·
//! ㅎ 탈락 같은 실제 발음 규칙을 적용한 뒤 ③혼동 비용(confusion cost)으로
//! 가중 편집거리를 잰다.
//!
//! 소리 부류는 일부러 조금 넓게 묶었다. ㄱ/ㅋ/ㄲ 을 같은 부류로 두면
//! "코 보이스" ↔ "고 보이스" 같은 오인을 거의 공짜로 잡아낸다.

use crate::hangul;

// ── 소리 코드 ────────────────────────────────────────────────────────────────
pub const K: u8 = 1; // ㄱ ㄲ ㅋ
pub const N: u8 = 2; // ㄴ
pub const T: u8 = 3; // ㄷ ㄸ ㅌ (받침 ㅅㅆㅈㅊㅎ 도 [ㄷ]으로)
pub const L: u8 = 4; // ㄹ
pub const M: u8 = 5; // ㅁ
pub const P: u8 = 6; // ㅂ ㅃ ㅍ
pub const S: u8 = 7; // ㅅ ㅆ
pub const C: u8 = 8; // ㅈ ㅉ ㅊ
pub const H: u8 = 9; // ㅎ
pub const NG: u8 = 10; // 받침 ㅇ [ŋ]

pub const A: u8 = 32; // ㅏ ㅑ
pub const EO: u8 = 33; // ㅓ ㅕ
pub const O: u8 = 34; // ㅗ ㅛ
pub const U: u8 = 35; // ㅜ ㅠ
pub const EU: u8 = 36; // ㅡ
pub const I: u8 = 37; // ㅣ
pub const AE: u8 = 38; // ㅐ ㅒ ㅔ ㅖ

const DIGIT: u8 = 64; // 64..=73 : 숫자 0..9
const NEUTRAL: u8 = 90; // 그 밖의 글자

#[inline]
pub fn is_vowel(c: u8) -> bool {
    (A..=AE).contains(&c)
}

#[inline]
pub fn is_digit(c: u8) -> bool {
    (DIGIT..DIGIT + 10).contains(&c)
}

#[inline]
fn is_cons(c: u8) -> bool {
    (K..=NG).contains(&c)
}

fn cho_class(i: usize) -> u8 {
    match i {
        0 | 15 => K,       // ㄱ ㅋ
        1 => K,            // ㄲ
        2 => N,            // ㄴ
        3 | 16 => T,       // ㄷ ㅌ
        4 => T,            // ㄸ
        5 => L,            // ㄹ
        6 => M,            // ㅁ
        7 | 17 => P,       // ㅂ ㅍ
        8 => P,            // ㅃ
        9 | 10 => S,       // ㅅ ㅆ
        11 => 0,           // ㅇ : 초성에서는 소리 없음
        12 | 14 => C,      // ㅈ ㅊ
        13 => C,           // ㅉ
        18 => H,           // ㅎ
        _ => 0,
    }
}

fn jung_class(i: usize) -> u8 {
    // ㅏㅐㅑㅒㅓㅔㅕㅖㅗㅘㅙㅚㅛㅜㅝㅞㅟㅠㅡㅢㅣ
    match i {
        0 | 2 => A,
        4 | 6 => EO,
        8 | 9 | 12 => O,
        13 | 14 | 17 => U,
        18 => EU,
        20 | 16 | 19 => I, // ㅣ ㅟ ㅢ
        _ => AE,           // ㅐㅒㅔㅖㅙㅚㅞ
    }
}

fn jong_class(i: usize) -> u8 {
    // 0없음 1ㄱ 2ㄲ 3ㄳ 4ㄴ 5ㄵ 6ㄶ 7ㄷ 8ㄹ 9ㄺ 10ㄻ 11ㄼ 12ㄽ 13ㄾ 14ㄿ 15ㅀ
    // 16ㅁ 17ㅂ 18ㅄ 19ㅅ 20ㅆ 21ㅇ 22ㅈ 23ㅊ 24ㅋ 25ㅌ 26ㅍ 27ㅎ
    match i {
        0 => 0,
        1 | 2 | 3 | 9 | 24 => K,           // ㄱㄲㄳㄺㅋ
        4 | 5 | 6 => N,                    // ㄴㄵㄶ
        7 | 22 | 23 | 25 | 27 => T,        // ㄷㅈㅊㅌㅎ → [ㄷ]
        8 | 11 | 12 | 13 | 15 => L,        // ㄹㄼㄽㄾㅀ
        16 => M,                           // ㅁ
        14 | 17 | 18 | 26 => P,            // ㄿㅂㅄㅍ → [ㅂ]
        19 | 20 => S,                      // ㅅㅆ
        21 => NG,                          // ㅇ
        _ => 0,
    }
}

/// 겹받침의 대표 소리 (앞자음을 원칙으로 한다)
fn cluster_lead(jong: usize) -> u8 {
    // 겹받침은 앞자리 소리를 대표로 쓴다 (값 → ㄱ, 삶 → ㄹ …)
    match jong {
        9 => K,  // ㄺ
        10 => L, // ㄻ
        11 => L, // ㄼ
        12 => L, // ㄽ
        13 => L, // ㄾ
        14 => P, // ㄿ
        15 => L, // ㅀ
        3 => K,  // ㄳ
        _ => jong_class(jong),
    }
}

fn latin_code(c: char) -> Option<u8> {
    let up = c.to_ascii_uppercase();
    let code = match up {
        'A' => A,
        'E' => AE,
        'I' => I,
        'O' => O,
        'U' => U,
        'Y' => I,
        'B' | 'V' | 'F' | 'P' => P,
        'C' | 'K' | 'Q' | 'G' => K,
        'D' | 'T' => T,
        'L' | 'R' => L,
        'M' => M,
        'N' => N,
        'S' | 'Z' | 'X' => S,
        'J' => C,
        'H' => H,
        'W' => U,
        _ => return None,
    };
    Some(code)
}

/// 글자 → 소리 코드. 한글 음절은 아래 `to_phonemes` 에서 자모로 풀린다.
fn char_code(c: char) -> u8 {
    if c.is_ascii_digit() {
        return DIGIT + (c as u8 - b'0');
    }
    if let Some(k) = latin_code(c) {
        return k;
    }
    NEUTRAL
}

struct Syll {
    onset: u8,
    vowel: u8,
    coda: u8,
}

/// 글자 → 발음된 소리열. 연음·비음화·ㅎ 탈락·유음화를 적용한다.
pub fn to_phonemes(text: &str) -> Vec<u8> {
    let chars: Vec<char> = text.chars().collect();
    let mut out: Vec<u8> = Vec::with_capacity(chars.len() * 2 + 2);
    let mut syls: Vec<Syll> = Vec::with_capacity(chars.len());
    let mut direct: Vec<Option<u8>> = Vec::with_capacity(chars.len());

    for c in chars {
        match hangul::decompose(c) {
            Some((cho, jung, jong)) => {
                syls.push(Syll {
                    onset: cho_class(cho),
                    vowel: jung_class(jung),
                    coda: if jong == 0 { 0 } else { cluster_lead(jong) },
                });
                direct.push(None);
            }
            None => {
                syls.push(Syll { onset: 0, vowel: 0, coda: 0 });
                direct.push(Some(char_code(c)));
            }
        }
    }

    // 발음 규칙
    let n = syls.len();
    for i in 0..n {
        if syls[i].vowel == 0 {
            continue; // 한글 음절이 아님
        }
        // ㅎ 받침은 소리가 약해 거의 사라진다 (좋아 → 조아)
        if syls[i].coda == H {
            syls[i].coda = 0;
        }
        if i + 1 < n && syls[i + 1].vowel != 0 {
            let next_onset = syls[i + 1].onset;
            // 연음: 받침 + 초성 ㅇ → 받침이 다음 글자 첫소리로
            if syls[i].coda != 0 && next_onset == 0 {
                syls[i + 1].onset = if syls[i].coda == NG { N } else { syls[i].coda };
                syls[i].coda = 0;
            }
            // 비음화: 받침 ㄱㄷㅂ + 초성 ㄴㅁ → ㅇㄴㅁ
            if syls[i].coda != 0 && (next_onset == N || next_onset == M) {
                syls[i].coda = match syls[i].coda {
                    K => NG,
                    T => N,
                    P => M,
                    other => other,
                };
            }
            // 유음화: 받침 ㄹ + 초성 ㄴ → ㄹㄹ
            if syls[i].coda == L && next_onset == N {
                syls[i + 1].onset = L;
            }
        }
    }

    for (i, s) in syls.iter().enumerate() {
        match direct[i] {
            Some(code) => out.push(code),
            None => {
                if s.onset != 0 {
                    out.push(s.onset);
                }
                out.push(s.vowel);
                if s.coda != 0 {
                    out.push(s.coda);
                }
            }
        }
    }
    out
}

/// 두 소리 사이의 혼동 비용 (0 = 같다, 1 = 전혀 다르다)
pub fn sub_cost(a: u8, b: u8) -> f32 {
    if a == b {
        return 0.0;
    }
    if is_digit(a) && is_digit(b) {
        return 0.75;
    }
    if is_vowel(a) && is_vowel(b) {
        let (x, y) = (a.min(b), a.max(b));
        return match (x, y) {
            (A, EO) => 0.45,
            (EO, O) => 0.35,
            (O, U) => 0.3,
            (A, AE) => 0.4,
            (AE, I) => 0.4,
            (EU, I) => 0.45,
            (EU, U) => 0.4,
            (O, AE) => 0.5,
            (A, O) => 0.55,
            (EO, U) => 0.5,
            (EO, AE) => 0.45,
            (A, I) => 0.6,
            (A, U) => 0.65,
            _ => 0.55,
        };
    }
    if is_cons(a) && is_cons(b) {
        let (x, y) = (a.min(b), a.max(b));
        let nasal = |c: u8| c == N || c == M || c == NG;
        if nasal(x) && nasal(y) {
            return 0.35;
        }
        return match (x, y) {
            (N, L) => 0.4,
            (L, NG) => 0.45,
            (T, S) => 0.6,
            (T, C) => 0.55,
            (K, C) => 0.6,
            (M, P) => 0.55,
            (K, H) => 0.7,
            (L, P) => 0.65,
            (K, P) => 0.7,
            _ => 0.8,
        };
    }
    if a == NEUTRAL || b == NEUTRAL {
        return 0.9;
    }
    0.95 // 모음 ↔ 자음
}

fn indel_cost(c: u8) -> f32 {
    if is_vowel(c) {
        0.55
    } else if c == N || c == M || c == NG {
        0.6
    } else if is_digit(c) {
        0.9
    } else if c == NEUTRAL {
        0.8
    } else {
        0.8
    }
}

/// 가중 편집거리 (0 = 같다). 길이로 나누지 않은 원값.
pub fn distance(a: &[u8], b: &[u8]) -> f32 {
    if a.is_empty() {
        return b.iter().map(|c| indel_cost(*c)).sum();
    }
    if b.is_empty() {
        return a.iter().map(|c| indel_cost(*c)).sum();
    }
    let mut prev: Vec<f32> = Vec::with_capacity(b.len() + 1);
    let mut cur: Vec<f32> = vec![0.0; b.len() + 1];
    prev.push(0.0);
    for (j, cb) in b.iter().enumerate() {
        prev.push(prev[j] + indel_cost(*cb));
    }
    for ca in a.iter() {
        cur[0] = prev[0] + indel_cost(*ca);
        for (j, cb) in b.iter().enumerate() {
            let sub = prev[j] + sub_cost(*ca, *cb);
            let del = prev[j + 1] + indel_cost(*ca);
            let ins = cur[j] + indel_cost(*cb);
            cur[j + 1] = sub.min(del).min(ins);
        }
        std::mem::swap(&mut prev, &mut cur);
    }
    prev[b.len()]
}

/// 0..1 유사도 (1 = 같은 소리)
pub fn similarity(a: &[u8], b: &[u8]) -> f32 {
    let m = a.len().max(b.len());
    if m == 0 {
        return 1.0;
    }
    let d = distance(a, b) / m as f32;
    (1.0 - d).clamp(0.0, 1.0)
}

/// 값싼 상한 필터 — 소리를 얼마나 같이 갖고 있는지만 센다 (편집거리 전에 거른다)
pub fn quick_overlap(a: &[u8], b: &[u8]) -> f32 {
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    let mut counts = [0u8; 256];
    for c in b {
        counts[*c as usize] += 1;
    }
    let mut hit = 0usize;
    for c in a {
        let slot = &mut counts[*c as usize];
        if *slot > 0 {
            *slot -= 1;
            hit += 1;
        }
    }
    hit as f32 / a.len().max(b.len()) as f32
}

/// 별칭(오인 표기) 빠른 조회용 열쇠 — 소문자로 만들고 공백·하이픈·문장부호를 지운다.
pub fn squash_key(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if c.is_alphanumeric() {
            for lc in c.to_lowercase() {
                out.push(lc);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn liaison_is_applied() {
        // 옷이 [오시] — 받침이 다음 글자 첫소리로 넘어간다
        let a = to_phonemes("옷이");
        let b = to_phonemes("오시");
        assert!(similarity(&a, &b) > 0.95, "{}", similarity(&a, &b));
    }

    #[test]
    fn nasalization_is_applied() {
        // 국물 [궁물]
        let a = to_phonemes("국물");
        let b = to_phonemes("궁물");
        assert!(similarity(&a, &b) > 0.95);
    }

    #[test]
    fn ae_and_e_are_free() {
        assert!(similarity(&to_phonemes("네"), &to_phonemes("레")) > 0.55);
        assert!(similarity(&to_phonemes("애"), &to_phonemes("에")) > 0.99);
    }

    #[test]
    fn acronym_letter_confusion() {
        let s = similarity(&to_phonemes("LMM"), &to_phonemes("LLM"));
        assert!(s > 0.7 && s < 0.98, "LMM/LLM {}", s);
    }

    #[test]
    fn different_words_are_far() {
        let s = similarity(&to_phonemes("사과"), &to_phonemes("레포지터리"));
        assert!(s < 0.55, "{}", s);
    }
}
