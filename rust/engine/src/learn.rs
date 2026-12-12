//! 자가학습 — 사용자가 고친 (오인 → 바른말) 짝과, 사용자가 "그대로 두라"고 확인한
//! 낱말(keep)을 작은 델타 표에 쌓아 둔다.
//!
//! 이 표는 모델(.kvf)과 따로 산다. 그래서 100KB 모델이든 2MB 모델이든,
//! 사용자가 한 번 고친 말은 그다음부터 모든 크기에서 똑같이 고쳐진다.
//! 파일 형식은 사람이 읽을 수 있는 한 줄짜리 텍스트다 (오인 \t 바른말 \t 횟수,
//! 그리고 `#keep` 줄 아래에 낱말 \t 횟수). 1.0.1 이 만든 파일도 그대로 읽는다.
//!
//! keep 목록이 필요한 이유: 엔진이 `받은` 을 `버튼` 으로 잘못 바꿨을 때 사용자가
//! 원문대로 되돌리면, 원문과 고친 글의 그 낱말은 서로 같다. 짝으로는 배울 것이
//! 없지만 "이 낱말은 건드리지 마라"는 뜻이므로 keep 에 넣는다. 짝으로 배우면
//! `버튼 → 받은` 같은 위험한 거꾸로 별칭이 생기므로 절대 그렇게 하지 않는다.

use std::collections::HashMap;
use std::fs;
use std::sync::{Mutex, OnceLock};

use crate::phonetic;

#[derive(Clone, Debug)]
pub struct LearnEntry {
    pub wrong: String,
    pub correct: String,
    pub count: u16,
}

/// "이 낱말은 그대로 두기" — 사용자가 엔진의 변경을 원문대로 되돌린 낱말
#[derive(Clone, Debug)]
pub struct KeepEntry {
    pub word: String,
    pub count: u16,
}

/// 텍스트 파일에서 keep 목록이 시작하는 줄
const KEEP_MARKER: &str = "#keep";

#[derive(Default, Clone)]
pub struct LearnTable {
    entries: Vec<LearnEntry>,
    index: HashMap<String, usize>,
    keep: Vec<KeepEntry>,
    keep_index: HashMap<String, usize>,
}

impl LearnTable {
    pub fn new() -> LearnTable {
        LearnTable::default()
    }

    /// 배운 것 전체(짝 + 그대로 두기)
    pub fn len(&self) -> usize {
        self.entries.len() + self.keep.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// 오인 → 바른말 짝의 수
    pub fn pairs_len(&self) -> usize {
        self.entries.len()
    }

    /// 그대로 두기 낱말의 수
    pub fn keep_len(&self) -> usize {
        self.keep.len()
    }

    /// 오인 → 바른말을 넣는다. 이미 있으면 횟수를 올린다.
    pub fn add(&mut self, wrong: &str, correct: &str) -> bool {
        let wrong = wrong.trim();
        let correct = correct.trim();
        if wrong.is_empty() || correct.is_empty() || wrong == correct {
            return false;
        }
        let key = phonetic::squash_key(wrong);
        if key.is_empty() || key == phonetic::squash_key(correct) {
            return false;
        }
        if let Some(i) = self.index.get(&key) {
            self.entries[*i].count = self.entries[*i].count.saturating_add(1);
            self.entries[*i].correct = correct.to_string();
            return true;
        }
        // "그대로 두기"로 지키던 낱말이라도 새 짝을 가르치면 그쪽을 따른다
        if self.keep_index.contains_key(&key) {
            return false;
        }
        self.index.insert(key, self.entries.len());
        self.entries.push(LearnEntry {
            wrong: wrong.to_string(),
            correct: correct.to_string(),
            count: 1,
        });
        true
    }

    /// 이 낱말은 건드리지 말라고 기억한다. 새로 넣었으면 true.
    pub fn keep_word(&mut self, word: &str) -> bool {
        let word = word.trim().trim_end_matches(|c: char| !c.is_alphanumeric());
        let key = phonetic::squash_key(word);
        // 한 글자짜리는 흔한 말이 너무 많아 지킬 수 없다
        if key.chars().count() < 2 {
            return false;
        }
        if let Some(i) = self.keep_index.get(&key) {
            self.keep[*i].count = self.keep[*i].count.saturating_add(1);
            return false;
        }
        // 이미 (오인 → 바른말)로 배운 낱말이면 그 짝을 존중한다
        if self.index.contains_key(&key) {
            return false;
        }
        self.keep_index.insert(key, self.keep.len());
        self.keep.push(KeepEntry { word: word.to_string(), count: 1 });
        true
    }

    /// "그대로 두기"로 기억한 낱말인가 (squash 키로 본다)
    pub fn is_kept(&self, squash: &str) -> bool {
        self.keep_index.contains_key(squash)
    }

    pub fn get(&self, squash: &str) -> Option<&LearnEntry> {
        let i = self.index.get(squash)?;
        Some(&self.entries[*i])
    }

    pub fn entries(&self) -> &[LearnEntry] {
        &self.entries
    }

    pub fn keeps(&self) -> &[KeepEntry] {
        &self.keep
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.index.clear();
        self.keep.clear();
        self.keep_index.clear();
    }

    /// 사용자가 고친 문장 전체(원문 → 고친 글)에서 배운다. 배운 것의 수를 돌려준다.
    ///
    /// 두 문장의 낱말 수가 같으면 낱말끼리 짝지어 다른 것만 배우고,
    /// 띄어쓰기가 달라졌으면 문장 전체를 한 짝으로 배운다.
    pub fn learn_revision(&mut self, raw: &str, edited: &str) -> usize {
        self.learn_revision_against(raw, None, edited)
    }

    /// 엔진이 실제로 내놓은 글(`fixed`)까지 함께 보는 학습.
    ///
    /// 원문과 고친 글이 같은 낱말인데 엔진이 그 낱말을 바꿔 놓았다면, 사용자가 그것을
    /// 되돌린 것이다 — 그 낱말을 "그대로 두기"로 기억한다(거꾸로 별칭을 만들지 않는다).
    /// `fixed` 가 없으면 엔진이 그 낱말 하나만으로도 바꿀 말인지 스스로 물어 본다.
    pub fn learn_revision_against(&mut self, raw: &str, fixed: Option<&str>, edited: &str) -> usize {
        let a: Vec<&str> = raw.split_whitespace().collect();
        let b: Vec<&str> = edited.split_whitespace().collect();
        if a.is_empty() || b.is_empty() {
            return 0;
        }
        let f: Option<Vec<&str>> = fixed.map(|s| s.split_whitespace().collect());
        let mut learned = 0usize;
        if a.len() == b.len() {
            // 원문·고친 글·엔진 출력의 낱말 수가 모두 같을 때만 낱말끼리 맞춰 본다
            let aligned_fixed = f.as_ref().filter(|f| f.len() == a.len());
            for (i, (x, y)) in a.iter().zip(b.iter()).enumerate() {
                if x != y {
                    if self.add(x, y) {
                        learned += 1;
                    }
                    continue;
                }
                // 사용자가 원문 그대로 둔(또는 되돌린) 낱말 — 엔진이 건드릴 말이면 지킨다
                let engine_changed = match aligned_fixed {
                    Some(f) => f[i] != *x,
                    None => crate::correct::would_change_alone(x),
                };
                if engine_changed && self.keep_word(x) {
                    learned += 1;
                }
            }
            return learned;
        }
        if self.add(raw.trim(), edited.trim()) {
            learned = 1;
        }
        learned
    }

    pub fn to_text(&self) -> String {
        let mut out = String::new();
        out.push_str("# ko-voice-fix 자가학습 표 (오인 \t 바른말 \t 횟수)\n");
        for e in &self.entries {
            out.push_str(&format!("{}\t{}\t{}\n", e.wrong, e.correct, e.count));
        }
        if !self.keep.is_empty() {
            out.push_str(KEEP_MARKER);
            out.push_str(" (낱말 \t 횟수) — 사용자가 그대로 두기로 확인한 낱말\n");
            for k in &self.keep {
                out.push_str(&format!("{}\t{}\n", k.word, k.count));
            }
        }
        out
    }

    pub fn from_text(text: &str) -> LearnTable {
        let mut t = LearnTable::new();
        let mut in_keep = false;
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            if line.starts_with(KEEP_MARKER) {
                in_keep = true;
                continue;
            }
            if line.starts_with('#') {
                continue;
            }
            let mut it = line.split('\t');
            if in_keep {
                let word = it.next().unwrap_or("").trim();
                if word.is_empty() {
                    continue;
                }
                let key = phonetic::squash_key(word);
                if key.chars().count() < 2
                    || t.keep_index.contains_key(&key)
                    || t.index.contains_key(&key)
                {
                    continue;
                }
                let count: u16 = it.next().unwrap_or("1").trim().parse().unwrap_or(1);
                t.keep_index.insert(key, t.keep.len());
                t.keep.push(KeepEntry { word: word.to_string(), count });
                continue;
            }
            let wrong = it.next().unwrap_or("");
            let correct = it.next().unwrap_or("");
            if correct.is_empty() {
                continue;
            }
            let key = phonetic::squash_key(wrong);
            if key.is_empty() {
                continue;
            }
            if t.index.contains_key(&key) {
                continue;
            }
            let count: u16 = it.next().unwrap_or("1").trim().parse().unwrap_or(1);
            t.index.insert(key, t.entries.len());
            t.entries.push(LearnEntry {
                wrong: wrong.to_string(),
                correct: correct.to_string(),
                count,
            });
        }
        t
    }

    pub fn save(&self, path: &str) -> std::io::Result<usize> {
        let text = self.to_text();
        fs::write(path, text.as_bytes())?;
        Ok(self.len())
    }

    pub fn load(&mut self, path: &str) -> std::io::Result<usize> {
        let text = fs::read_to_string(path)?;
        let loaded = LearnTable::from_text(&text);
        // 이미 배운 것이 있으면 합친다
        for e in loaded.entries {
            let key = phonetic::squash_key(&e.wrong);
            if let Some(i) = self.index.get(&key) {
                self.entries[*i].count = self.entries[*i].count.max(e.count);
                self.entries[*i].correct = e.correct;
            } else {
                self.index.insert(key, self.entries.len());
                self.entries.push(e);
            }
        }
        for k in loaded.keep {
            let key = phonetic::squash_key(&k.word);
            if let Some(i) = self.keep_index.get(&key) {
                self.keep[*i].count = self.keep[*i].count.max(k.count);
            } else if !self.index.contains_key(&key) {
                self.keep_index.insert(key, self.keep.len());
                self.keep.push(k);
            }
        }
        Ok(self.len())
    }
}

static GLOBAL: OnceLock<Mutex<LearnTable>> = OnceLock::new();

pub fn table() -> &'static Mutex<LearnTable> {
    GLOBAL.get_or_init(|| Mutex::new(LearnTable::new()))
}

pub fn snapshot() -> LearnTable {
    match table().lock() {
        Ok(t) => t.clone(),
        Err(e) => e.into_inner().clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn add_and_lookup() {
        let mut t = LearnTable::new();
        assert!(t.add("네프릿", "레포지터리"));
        assert!(t.add("네프릿", "레포지터리"));
        assert_eq!(t.len(), 1);
        assert_eq!(t.get(&phonetic::squash_key("네프릿")).unwrap().count, 2);
        assert!(t.get(&phonetic::squash_key("네프릿")).is_some());
    }

    #[test]
    fn text_roundtrip() {
        let mut t = LearnTable::new();
        t.add("코보이스픽스", "ko-voice-fix");
        let text = t.to_text();
        let back = LearnTable::from_text(&text);
        assert_eq!(back.len(), 1);
        assert_eq!(back.entries()[0].correct, "ko-voice-fix");
    }

    #[test]
    fn revision_same_token_count() {
        let mut t = LearnTable::new();
        let n = t.learn_revision("내 네프릿 고쳐줘", "내 레포지터리 고쳐줘");
        assert_eq!(n, 1);
        assert_eq!(t.get(&phonetic::squash_key("네프릿")).unwrap().correct, "레포지터리");
    }

    #[test]
    fn revision_spacing_change() {
        let mut t = LearnTable::new();
        let n = t.learn_revision("샘플로 선호종 만들어", "샘플로 서너 종 만들어");
        assert_eq!(n, 1);
        assert!(t.entries().iter().any(|e| e.correct == "샘플로 서너 종 만들어"));
    }

    #[test]
    fn keep_word_roundtrip_in_text() {
        let mut t = LearnTable::new();
        t.add("네프릿", "레포지터리");
        assert!(t.keep_word("물자"));
        assert!(!t.keep_word("물자"), "같은 낱말은 한 번만 센다");
        assert_eq!(t.pairs_len(), 1);
        assert_eq!(t.keep_len(), 1);
        assert_eq!(t.len(), 2);
        let text = t.to_text();
        let back = LearnTable::from_text(&text);
        assert_eq!(back.pairs_len(), 1);
        assert_eq!(back.keep_len(), 1);
        assert!(back.is_kept(&phonetic::squash_key("물자")));
        assert_eq!(back.keep_len(), 1);
    }

    #[test]
    fn one_syllable_words_are_not_kept() {
        let mut t = LearnTable::new();
        assert!(!t.keep_word("중"));
        assert_eq!(t.keep_len(), 0);
    }

    #[test]
    fn old_format_still_loads() {
        // 1.0.1 이 만든 파일 (짝만 있다)
        let text = "# ko-voice-fix 자가학습 표 (오인 \t 바른말 \t 횟수)\n네프릿\t레포지터리\t2\n";
        let t = LearnTable::from_text(text);
        assert_eq!(t.pairs_len(), 1);
        assert_eq!(t.keep_len(), 0);
        assert_eq!(t.get(&phonetic::squash_key("네프릿")).unwrap().count, 2);
    }

    #[test]
    fn restored_word_is_kept_not_reverse_aliased() {
        let mut t = LearnTable::new();
        // 엔진이 받은 → 버튼 으로 바꿨고, 사용자가 받은 으로 되돌렸다
        let n = t.learn_revision_against("감사를 받은 공무원", Some("감사를 버튼 공무원"), "감사를 받은 공무원");
        assert_eq!(n, 1);
        assert!(t.is_kept(&phonetic::squash_key("받은")));
        // 거꾸로 별칭(버튼 → 받은)은 만들어지지 않는다
        assert!(t.get(&phonetic::squash_key("버튼")).is_none());
        assert!(t.get(&phonetic::squash_key("받은")).is_none());
    }
}
