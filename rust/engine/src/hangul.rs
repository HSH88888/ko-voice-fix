//! 한글 음절 ↔ 자모(초성·중성·종성) 분해와 조합.
//!
//! STT 오류는 거의 언제나 '소리' 층위에서 생긴다. 그러니 교정의 첫 단계는
//! 글자를 소리 조각으로 풀어 두는 일이다. 여기서는 유니코드 한글 음절
//! (U+AC00..U+D7A3)을 19×21×28 자모 격자로 풀고 다시 조합한다.

pub const SYL_BASE: u32 = 0xAC00;
pub const SYL_LAST: u32 = 0xD7A3;

pub const CHO: [char; 19] = [
    'ㄱ', 'ㄲ', 'ㄴ', 'ㄷ', 'ㄸ', 'ㄹ', 'ㅁ', 'ㅂ', 'ㅃ', 'ㅅ', 'ㅆ', 'ㅇ', 'ㅈ', 'ㅉ', 'ㅊ', 'ㅋ',
    'ㅌ', 'ㅍ', 'ㅎ',
];

pub const JUNG: [char; 21] = [
    'ㅏ', 'ㅐ', 'ㅑ', 'ㅒ', 'ㅓ', 'ㅔ', 'ㅕ', 'ㅖ', 'ㅗ', 'ㅘ', 'ㅙ', 'ㅚ', 'ㅛ', 'ㅜ', 'ㅝ', 'ㅞ',
    'ㅟ', 'ㅠ', 'ㅡ', 'ㅢ', 'ㅣ',
];

pub const JONG: [char; 28] = [
    '\u{0}', 'ㄱ', 'ㄲ', 'ㄳ', 'ㄴ', 'ㄵ', 'ㄶ', 'ㄷ', 'ㄹ', 'ㄺ', 'ㄻ', 'ㄼ', 'ㄽ', 'ㄾ', 'ㄿ',
    'ㅀ', 'ㅁ', 'ㅂ', 'ㅄ', 'ㅅ', 'ㅆ', 'ㅇ', 'ㅈ', 'ㅊ', 'ㅋ', 'ㅌ', 'ㅍ', 'ㅎ',
];

#[inline]
pub fn is_syllable(c: char) -> bool {
    let u = c as u32;
    (SYL_BASE..=SYL_LAST).contains(&u)
}

/// 음절 → (초성 0..19, 중성 0..21, 종성 0..28)
#[inline]
pub fn decompose(c: char) -> Option<(usize, usize, usize)> {
    if !is_syllable(c) {
        return None;
    }
    let idx = c as u32 - SYL_BASE;
    let cho = (idx / (21 * 28)) as usize;
    let jung = ((idx % (21 * 28)) / 28) as usize;
    let jong = (idx % 28) as usize;
    Some((cho, jung, jong))
}

/// (초성, 중성, 종성) → 음절
#[inline]
pub fn compose(cho: usize, jung: usize, jong: usize) -> char {
    let idx = SYL_BASE + (cho * 21 + jung) as u32 * 28 + jong as u32;
    char::from_u32(idx).unwrap_or('\u{0}')
}

/// 글자 수(음절 기준). 알파벳·숫자는 1자로 센다.
pub fn syllable_count(s: &str) -> usize {
    s.chars()
        .filter(|c| is_syllable(*c) || c.is_alphanumeric())
        .count()
}

/// 호환 자모(ㄱ·ㅏ…)를 음절로 묶을 수 있으면 묶는다. "ㅎㅏㄴ" → "한"
pub fn compose_jamo_run(chars: &[char]) -> Option<char> {
    // 초성 + 중성 (+종성)
    if chars.len() < 2 {
        return None;
    }
    let cho = CHO.iter().position(|c| *c == chars[0])?;
    let jung = JUNG.iter().position(|c| *c == chars[1])?;
    let jong = if chars.len() >= 3 {
        JONG.iter().position(|c| *c == chars[2])?
    } else {
        0
    };
    Some(compose(cho, jung, jong))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_every_syllable() {
        for u in SYL_BASE..=SYL_LAST {
            let c = char::from_u32(u).unwrap();
            let (a, b, d) = decompose(c).unwrap();
            assert_eq!(compose(a, b, d), c);
        }
    }

    #[test]
    fn decomposes_repository() {
        let (cho, jung, jong) = decompose('레').unwrap();
        assert_eq!(CHO[cho], 'ㄹ');
        assert_eq!(JUNG[jung], 'ㅔ');
        assert_eq!(jong, 0);
        let (cho, jung, jong) = decompose('릿').unwrap();
        assert_eq!(CHO[cho], 'ㄹ');
        assert_eq!(JUNG[jung], 'ㅣ');
        assert_eq!(JONG[jong], 'ㅅ');
    }

    #[test]
    fn counts_syllables() {
        assert_eq!(syllable_count("레포지터리"), 5);
        assert_eq!(syllable_count("LLM"), 3);
        assert_eq!(syllable_count("100KB"), 5);
    }
}
