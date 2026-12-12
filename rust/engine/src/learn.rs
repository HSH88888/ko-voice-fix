//! 자가학습 — 사용자가 고친 (오인 → 바른말) 짝을 작은 델타 표에 쌓아 둔다.
//!
//! 이 표는 모델(.kvf)과 따로 산다. 그래서 100KB 모델이든 2MB 모델이든,
//! 사용자가 한 번 고친 말은 그다음부터 모든 크기에서 똑같이 고쳐진다.
//! 파일 형식은 사람이 읽을 수 있는 한 줄짜리 텍스트다 (오인 \t 바른말 \t 횟수).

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

#[derive(Default, Clone)]
pub struct LearnTable {
    entries: Vec<LearnEntry>,
    index: HashMap<String, usize>,
}

impl LearnTable {
    pub fn new() -> LearnTable {
        LearnTable::default()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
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
        self.index.insert(key, self.entries.len());
        self.entries.push(LearnEntry {
            wrong: wrong.to_string(),
            correct: correct.to_string(),
            count: 1,
        });
        true
    }

    pub fn get(&self, squash: &str) -> Option<&LearnEntry> {
        let i = self.index.get(squash)?;
        Some(&self.entries[*i])
    }

    pub fn entries(&self) -> &[LearnEntry] {
        &self.entries
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.index.clear();
    }

    /// 사용자가 고친 문장 전체(원문 → 고친 글)에서 배운다. 고친 짝의 수를 돌려준다.
    ///
    /// 두 문장의 낱말 수가 같으면 낱말끼리 짝지어 다른 것만 배우고,
    /// 띄어쓰기가 달라졌으면 문장 전체를 한 짝으로 배운다.
    pub fn learn_revision(&mut self, raw: &str, edited: &str) -> usize {
        let a: Vec<&str> = raw.split_whitespace().collect();
        let b: Vec<&str> = edited.split_whitespace().collect();
        if a.is_empty() || b.is_empty() || raw.trim() == edited.trim() {
            return 0;
        }
        let mut learned = 0usize;
        if a.len() == b.len() {
            for (x, y) in a.iter().zip(b.iter()) {
                if x != y && self.add(x, y) {
                    learned += 1;
                }
            }
        } else if self.add(raw.trim(), edited.trim()) {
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
        out
    }

    pub fn from_text(text: &str) -> LearnTable {
        let mut t = LearnTable::new();
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let mut it = line.split('\t');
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
        Ok(self.entries.len())
    }

    pub fn load(&mut self, path: &str) -> std::io::Result<usize> {
        let text = fs::read_to_string(path)?;
        let loaded = LearnTable::from_text(&text);
        // 이미 배운 것이 있으면 합친다
        for e in loaded.entries {
            if let Some(i) = self.index.get(&phonetic::squash_key(&e.wrong)) {
                self.entries[*i].count = self.entries[*i].count.max(e.count);
                self.entries[*i].correct = e.correct;
            } else {
                self.index.insert(phonetic::squash_key(&e.wrong), self.entries.len());
                self.entries.push(e);
            }
        }
        Ok(self.entries.len())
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
}
