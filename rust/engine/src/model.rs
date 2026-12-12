//! `.kvf` 모델 형식 — 읽기/쓰기.
//!
//! 형식은 단순하고 스스로를 설명한다. 머리(36바이트) + 이름 + 조각들.
//! 조각은 `[태그 4바이트][길이 u32][자료]` 로 이어진다.
//!
//! ```text
//! KVFM | ver u16 | tier u16 | 전체길이 u32 | 단어수 | 별칭수 | 바이그램수 | 트라이그램수 | 예약 u32 | 이름길이 u32
//! "WORD" [단어: u16길이+UTF-8 + u16빈도 + u8깃발 …]
//! "ALIA" [별칭: u16+squash(오인표기) + u16+고칠말 + u16가중치 …]
//! "BIGR" [(u32해시, u32해시, u16횟수) …]
//! "TRIG" [(u32해시, u32해시, u32해시, u16횟수) …]
//! "RESV" [0 …]  ← 정렬·확장 여유 (수 바이트)
//! ```

use std::collections::HashMap;

use crate::brain;
use crate::hangul;
use crate::phonetic;

pub const MAGIC: [u8; 4] = *b"KVFM";
pub const VERSION: u16 = 1;
const HEADER_LEN: usize = 36;
const SECTION_OVERHEAD: usize = 8;

pub const FLAG_CORE: u8 = 1;
pub const FLAG_INFLECTED: u8 = 2;
pub const FLAG_PROPER: u8 = 4;
pub const FLAG_LATIN: u8 = 8;
pub const FLAG_PHRASE: u8 = 16;

#[derive(Clone, Debug)]
pub struct Word {
    pub text: String,
    pub freq: u16,
    pub flags: u8,
}

#[derive(Clone, Debug)]
pub struct Alias {
    pub from: String,
    pub to: String,
    pub weight: u16,
}

/// 사전 구(句) — 두세 낱말이 함께 쓰이는 꼴 ("수전 설비는", "변압기 명판")
#[derive(Clone, Debug)]
pub struct Phrase {
    pub text: String,
    pub freq: u16,
}

#[derive(Clone, Debug, Default)]
pub struct ModelSpec {
    pub name: String,
    pub tier: u16,
    pub words: Vec<Word>,
    pub aliases: Vec<Alias>,
    pub bigrams: Vec<(u32, u32, u16)>,
    pub trigrams: Vec<(u32, u32, u32, u16)>,
    /// 4세대 두뇌가 찾을 사전 구(句)
    pub phrases: Vec<Phrase>,
    /// 4세대 두뇌 — Engram 표 + Sparse Attention + MoE (이미 직렬화한 바이트)
    pub brain: Option<Vec<u8>>,
    /// RESV 조각 길이 — 파일을 정확한 목표 크기로 맞추는 정렬 여유(수 바이트)
    pub reserve: usize,
    /// 미리 계산한 발음 열(PHON)을 파일에 넣을까 — 넣으면 불러올 때 다시 계산하지 않는다
    pub include_phonemes: bool,
}

impl ModelSpec {
    pub fn header_size(&self) -> usize {
        HEADER_LEN + self.name.len()
    }

    pub fn word_item_size(w: &Word) -> usize {
        2 + w.text.len() + 2 + 1
    }

    pub fn alias_item_size(a: &Alias) -> usize {
        2 + phonetic::squash_key(&a.from).len() + 2 + a.to.len() + 2
    }

    pub fn phrase_item_size(p: &Phrase) -> usize {
        2 + p.text.len() + 2
    }

    pub fn bigram_item_size() -> usize {
        10
    }

    pub fn trigram_item_size() -> usize {
        14
    }

    pub fn phon_item_size(ph: &[u8]) -> usize {
        1 + ph.len()
    }

    /// 지금까지 쌓인 그대로 직렬화했을 때의 바이트 수
    pub fn size(&self) -> usize {
        let words: usize = self.words.iter().map(Self::word_item_size).sum();
        let phon: usize = if self.include_phonemes {
            self.words
                .iter()
                .map(|w| Self::phon_item_size(&phonetic::to_phonemes(&w.text)))
                .sum()
        } else {
            0
        };
        let aliases: usize = self.aliases.iter().map(Self::alias_item_size).sum();
        let phrases: usize = self.phrases.iter().map(Self::phrase_item_size).sum();
        self.header_size()
            + SECTION_OVERHEAD * 8
            + words
            + phon
            + aliases
            + phrases
            + self.brain.as_ref().map(|b| b.len()).unwrap_or(0)
            + self.bigrams.len() * Self::bigram_item_size()
            + self.trigrams.len() * Self::trigram_item_size()
            + self.reserve
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out: Vec<u8> = Vec::with_capacity(self.size() + 16);
        out.extend_from_slice(&MAGIC);
        out.extend_from_slice(&VERSION.to_le_bytes());
        out.extend_from_slice(&self.tier.to_le_bytes());
        // 전체 길이는 이름·조각을 모두 쓴 뒤에 채운다 (아래에서 덮어씀)
        let total_at = out.len();
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&(self.words.len() as u32).to_le_bytes());
        out.extend_from_slice(&(self.aliases.len() as u32).to_le_bytes());
        out.extend_from_slice(&(self.bigrams.len() as u32).to_le_bytes());
        out.extend_from_slice(&(self.trigrams.len() as u32).to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes()); // 예약
        out.extend_from_slice(&(self.name.len() as u32).to_le_bytes());
        debug_assert_eq!(out.len(), HEADER_LEN);
        out.extend_from_slice(self.name.as_bytes());

        // WORD
        out.extend_from_slice(b"WORD");
        out.extend_from_slice(&(body_len_words(self) as u32).to_le_bytes());
        for w in &self.words {
            out.extend_from_slice(&(w.text.len() as u16).to_le_bytes());
            out.extend_from_slice(w.text.as_bytes());
            out.extend_from_slice(&w.freq.to_le_bytes());
            out.push(w.flags);
        }

        // PHON — 발음 열 (WORD 와 같은 순서)
        out.extend_from_slice(b"PHON");
        let phon_len: usize = if self.include_phonemes {
            self.words
                .iter()
                .map(|w| Self::phon_item_size(&phonetic::to_phonemes(&w.text)))
                .sum()
        } else {
            0
        };
        out.extend_from_slice(&(phon_len as u32).to_le_bytes());
        if self.include_phonemes {
            for w in &self.words {
                let ph = phonetic::to_phonemes(&w.text);
                out.push(ph.len().min(255) as u8);
                out.extend_from_slice(&ph[..ph.len().min(255)]);
            }
        }

        // ALIA
        out.extend_from_slice(b"ALIA");
        out.extend_from_slice(&(body_len_aliases(self) as u32).to_le_bytes());
        for a in &self.aliases {
            let key = phonetic::squash_key(&a.from);
            out.extend_from_slice(&(key.len() as u16).to_le_bytes());
            out.extend_from_slice(key.as_bytes());
            out.extend_from_slice(&(a.to.len() as u16).to_le_bytes());
            out.extend_from_slice(a.to.as_bytes());
            out.extend_from_slice(&a.weight.to_le_bytes());
        }

        // PHR — 사전 구(句)
        out.extend_from_slice(b"PHR ");
        out.extend_from_slice(&(body_len_phrases(self) as u32).to_le_bytes());
        for p in &self.phrases {
            out.extend_from_slice(&(p.text.len() as u16).to_le_bytes());
            out.extend_from_slice(p.text.as_bytes());
            out.extend_from_slice(&p.freq.to_le_bytes());
        }

        // BRAI — 4세대 두뇌 (Engram + Sparse Attention + MoE)
        if let Some(b) = &self.brain {
            out.extend_from_slice(b"BRAI");
            out.extend_from_slice(&(b.len() as u32).to_le_bytes());
            out.extend_from_slice(b);
        }

        // BIGR
        out.extend_from_slice(b"BIGR");
        out.extend_from_slice(&((self.bigrams.len() * 10) as u32).to_le_bytes());
        for (a, b, c) in &self.bigrams {
            out.extend_from_slice(&a.to_le_bytes());
            out.extend_from_slice(&b.to_le_bytes());
            out.extend_from_slice(&c.to_le_bytes());
        }

        // TRIG
        out.extend_from_slice(b"TRIG");
        out.extend_from_slice(&((self.trigrams.len() * 14) as u32).to_le_bytes());
        for (a, b, c, n) in &self.trigrams {
            out.extend_from_slice(&a.to_le_bytes());
            out.extend_from_slice(&b.to_le_bytes());
            out.extend_from_slice(&c.to_le_bytes());
            out.extend_from_slice(&n.to_le_bytes());
        }

        // RESV — 정렬/확장 여유
        out.extend_from_slice(b"RESV");
        out.extend_from_slice(&(self.reserve as u32).to_le_bytes());
        out.resize(out.len() + self.reserve, 0);

        let total = out.len() as u32;
        out[total_at..total_at + 4].copy_from_slice(&total.to_le_bytes());
        out
    }
}

fn body_len_words(spec: &ModelSpec) -> usize {
    spec.words.iter().map(ModelSpec::word_item_size).sum()
}

fn body_len_aliases(spec: &ModelSpec) -> usize {
    spec.aliases.iter().map(ModelSpec::alias_item_size).sum()
}

fn body_len_phrases(spec: &ModelSpec) -> usize {
    spec.phrases.iter().map(ModelSpec::phrase_item_size).sum()
}

/// 불러온 모델 — 조회용 색인까지 갖는다.
pub struct Model {
    pub name: String,
    pub tier: u16,
    pub bytes: usize,
    pub words: Vec<Word>,
    /// 단어 → 소리열 (한 번만 계산)
    pub phonemes: Vec<Vec<u8>>,
    /// 사전 구(句)
    pub phrases: Vec<Phrase>,
    /// 4세대 두뇌 (없는 모델도 있다 — 1.0.x 와 사용자가 만든 .kvf)
    pub brain: Option<brain::Brain>,
    /// 소문자 단어 → 단어 번호
    exact: HashMap<String, u32>,
    /// squash(오인표기) → 별칭 번호
    alias_index: HashMap<String, Vec<u32>>,
    pub aliases: Vec<Alias>,
    /// (음절수 << 8) | 첫 소리 → 단어 번호들
    buckets: HashMap<u32, Vec<u32>>,
    /// 소리 골격 → 단어 번호들 (4세대 두뇌의 후보 찾기)
    pub skel_words: HashMap<String, Vec<u32>>,
    /// (첫 음절 뼈대 << 8) | 음절수 → 단어 번호들 (골격이 두 글자 다른 후보까지)
    pub rime_words: HashMap<u32, Vec<u32>>,
    /// 소리 골격 → 구(句) 번호들
    pub skel_phrases: HashMap<String, Vec<u32>>,
    /// 공백을 뗀 구(句) 글자 → 빈도
    phrase_freq: HashMap<String, u16>,
    bigrams: HashMap<u64, u16>,
    trigrams: HashMap<(u32, u32, u32), u16>,
}

pub fn token_hash(s: &str) -> u32 {
    let mut h: u32 = 2166136261;
    for c in s.chars() {
        for lc in c.to_lowercase() {
            for b in lc.to_string().as_bytes() {
                h ^= *b as u32;
                h = h.wrapping_mul(16777619);
            }
        }
    }
    h
}

impl Model {
    pub fn from_bytes(data: &[u8]) -> Result<Model, String> {
        if data.len() < HEADER_LEN {
            return Err("모델이 너무 짧습니다".into());
        }
        if data[0..4] != MAGIC {
            return Err("KVFM 매직이 아닙니다".into());
        }
        let version = u16::from_le_bytes([data[4], data[5]]);
        if version != VERSION {
            return Err(format!("지원하지 않는 모델 버전: {}", version));
        }
        let tier = u16::from_le_bytes([data[6], data[7]]);
        let name_len = u32::from_le_bytes([data[32], data[33], data[34], data[35]]) as usize;
        let mut p = HEADER_LEN;
        if p + name_len > data.len() {
            return Err("이름 길이가 잘못되었습니다".into());
        }
        let name = String::from_utf8_lossy(&data[p..p + name_len]).to_string();
        p += name_len;

        let mut words: Vec<Word> = Vec::new();
        let mut aliases: Vec<Alias> = Vec::new();
        let mut phrases: Vec<Phrase> = Vec::new();
        let mut brain_raw: Option<Vec<u8>> = None;
        let mut phon_raw: Vec<Vec<u8>> = Vec::new();
        let mut bigrams_raw: Vec<(u32, u32, u16)> = Vec::new();
        let mut trigrams_raw: Vec<(u32, u32, u32, u16)> = Vec::new();

        while p + 8 <= data.len() {
            let tag = &data[p..p + 4];
            let len = u32::from_le_bytes([data[p + 4], data[p + 5], data[p + 6], data[p + 7]]) as usize;
            p += 8;
            if p + len > data.len() {
                return Err("조각 길이가 잘못되었습니다".into());
            }
            let body = &data[p..p + len];
            match tag {
                b"WORD" => {
                    let mut q = 0usize;
                    while q + 5 <= body.len() {
                        let tl = u16::from_le_bytes([body[q], body[q + 1]]) as usize;
                        q += 2;
                        if q + tl + 3 > body.len() {
                            return Err("단어 조각이 깨졌습니다".into());
                        }
                        let text = String::from_utf8_lossy(&body[q..q + tl]).to_string();
                        q += tl;
                        let freq = u16::from_le_bytes([body[q], body[q + 1]]);
                        let flags = body[q + 2];
                        q += 3;
                        words.push(Word { text, freq, flags });
                    }
                }
                b"PHON" => {
                    let mut q = 0usize;
                    while q < body.len() {
                        let n = body[q] as usize;
                        q += 1;
                        if q + n > body.len() {
                            return Err("발음 조각이 깨졌습니다".into());
                        }
                        phon_raw.push(body[q..q + n].to_vec());
                        q += n;
                    }
                }
                b"ALIA" => {
                    let mut q = 0usize;
                    while q + 6 <= body.len() {
                        let fl = u16::from_le_bytes([body[q], body[q + 1]]) as usize;
                        q += 2;
                        if q + fl + 4 > body.len() {
                            return Err("별칭 조각이 깨졌습니다".into());
                        }
                        let from = String::from_utf8_lossy(&body[q..q + fl]).to_string();
                        q += fl;
                        let tl = u16::from_le_bytes([body[q], body[q + 1]]) as usize;
                        q += 2;
                        if q + tl + 2 > body.len() {
                            return Err("별칭 조각이 깨졌습니다".into());
                        }
                        let to = String::from_utf8_lossy(&body[q..q + tl]).to_string();
                        q += tl;
                        let weight = u16::from_le_bytes([body[q], body[q + 1]]);
                        q += 2;
                        aliases.push(Alias { from, to, weight });
                    }
                }
                b"PHR " => {
                    let mut q = 0usize;
                    while q + 4 <= body.len() {
                        let tl = u16::from_le_bytes([body[q], body[q + 1]]) as usize;
                        q += 2;
                        if q + tl + 2 > body.len() {
                            return Err("구(句) 조각이 깨졌습니다".into());
                        }
                        let text = String::from_utf8_lossy(&body[q..q + tl]).to_string();
                        q += tl;
                        let freq = u16::from_le_bytes([body[q], body[q + 1]]);
                        q += 2;
                        phrases.push(Phrase { text, freq });
                    }
                }
                b"BRAI" => {
                    brain_raw = Some(body.to_vec());
                }
                b"BIGR" => {
                    let mut q = 0usize;
                    while q + 10 <= body.len() {
                        let a = u32::from_le_bytes([body[q], body[q + 1], body[q + 2], body[q + 3]]);
                        let b = u32::from_le_bytes([body[q + 4], body[q + 5], body[q + 6], body[q + 7]]);
                        let c = u16::from_le_bytes([body[q + 8], body[q + 9]]);
                        q += 10;
                        bigrams_raw.push((a, b, c));
                    }
                }
                b"TRIG" => {
                    let mut q = 0usize;
                    while q + 14 <= body.len() {
                        let a = u32::from_le_bytes([body[q], body[q + 1], body[q + 2], body[q + 3]]);
                        let b = u32::from_le_bytes([body[q + 4], body[q + 5], body[q + 6], body[q + 7]]);
                        let c = u32::from_le_bytes([body[q + 8], body[q + 9], body[q + 10], body[q + 11]]);
                        let n = u16::from_le_bytes([body[q + 12], body[q + 13]]);
                        q += 14;
                        trigrams_raw.push((a, b, c, n));
                    }
                }
                _ => {}
            }
            p += len;
        }

        let mut model = Model {
            name,
            tier,
            bytes: data.len(),
            exact: HashMap::with_capacity(words.len() * 2),
            phonemes: Vec::with_capacity(words.len()),
            words: Vec::with_capacity(words.len()),
            alias_index: HashMap::with_capacity(aliases.len() * 2),
            aliases: Vec::with_capacity(aliases.len()),
            phrases: Vec::with_capacity(phrases.len()),
            brain: None,
            skel_words: HashMap::new(),
            rime_words: HashMap::new(),
            skel_phrases: HashMap::new(),
            phrase_freq: HashMap::new(),
            buckets: HashMap::new(),
            bigrams: HashMap::with_capacity(bigrams_raw.len() * 2),
            trigrams: HashMap::with_capacity(trigrams_raw.len() * 2),
        };

        for (i, w) in words.into_iter().enumerate() {
            let ph = match phon_raw.get(i) {
                Some(p) if !p.is_empty() => p.clone(),
                _ => phonetic::to_phonemes(&w.text),
            };
            let syl = hangul::syllable_count(&w.text).min(255) as u32;
            let first = ph.first().copied().unwrap_or(0) as u32;
            model.buckets.entry(syl * 256 + first).or_default().push(i as u32);
            if let Some(sk) = brain::skeleton(&w.text) {
                model.skel_words.entry(sk).or_default().push(i as u32);
            }
            if let Some(r) = brain::first_rime(&w.text) {
                model.rime_words.entry(((r as u32) << 8) | syl).or_default().push(i as u32);
            }
            model.exact.entry(w.text.to_lowercase()).or_insert(i as u32);
            model.phonemes.push(ph);
            model.words.push(w);
        }
        for (i, p) in phrases.into_iter().enumerate() {
            if let Some(sk) = brain::skeleton(&p.text) {
                model.skel_phrases.entry(sk).or_default().push(i as u32);
            }
            let joined: String = p.text.chars().filter(|c| !c.is_whitespace()).collect();
            let e = model.phrase_freq.entry(joined).or_insert(0);
            if p.freq > *e {
                *e = p.freq;
            }
            model.phrases.push(p);
        }
        if let Some(raw) = brain_raw {
            model.brain = brain::Brain::from_bytes(&raw);
        }
        for (i, a) in aliases.into_iter().enumerate() {
            model.alias_index.entry(phonetic::squash_key(&a.from)).or_default().push(i as u32);
            model.aliases.push(a);
        }
        for (a, b, c) in bigrams_raw {
            model.bigrams.insert(((a as u64) << 32) | b as u64, c);
        }
        for (a, b, c, n) in trigrams_raw {
            model.trigrams.insert((a, b, c), n);
        }
        Ok(model)
    }

    pub fn word(&self, id: u32) -> &Word {
        &self.words[id as usize]
    }

    pub fn exact_id(&self, text: &str) -> Option<u32> {
        self.exact.get(&text.to_lowercase()).copied()
    }

    pub fn contains(&self, text: &str) -> bool {
        self.exact_id(text).is_some()
    }

    /// 구(句)의 빈도 (공백 무시)
    pub fn phrase_freq(&self, joined: &str) -> u16 {
        self.phrase_freq.get(joined).copied().unwrap_or(0)
    }

    pub fn alias(&self, squash: &str) -> Option<&Alias> {
        let ids = self.alias_index.get(squash)?;
        let mut best: Option<&Alias> = None;
        for id in ids {
            let a = &self.aliases[*id as usize];
            if best.map(|b| a.weight > b.weight).unwrap_or(true) {
                best = Some(a);
            }
        }
        best
    }

    pub fn candidates(&self, syl: usize, first: u8) -> Vec<u32> {
        let mut out: Vec<u32> = Vec::new();
        for len in syl.saturating_sub(1)..=syl + 1 {
            if let Some(list) = self.buckets.get(&(((len as u32) << 8) | first as u32)) {
                out.extend_from_slice(list);
            }
        }
        out
    }

    pub fn bigram_count(&self, a: &str, b: &str) -> u16 {
        let key = ((token_hash(a) as u64) << 32) | token_hash(b) as u64;
        self.bigrams.get(&key).copied().unwrap_or(0)
    }

    pub fn trigram_count(&self, a: &str, b: &str, c: &str) -> u16 {
        self.trigrams
            .get(&(token_hash(a), token_hash(b), token_hash(c)))
            .copied()
            .unwrap_or(0)
    }

    pub fn info(&self) -> ModelInfo {
        ModelInfo {
            name: self.name.clone(),
            tier: self.tier,
            bytes: self.bytes,
            words: self.words.len(),
            aliases: self.aliases.len(),
            bigrams: self.bigrams.len(),
            trigrams: self.trigrams.len(),
            phrases: self.phrases.len(),
            brain: self.brain.is_some(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct ModelInfo {
    pub name: String,
    pub tier: u16,
    pub bytes: usize,
    pub words: usize,
    pub aliases: usize,
    pub bigrams: usize,
    pub trigrams: usize,
    pub phrases: usize,
    pub brain: bool,
}

impl ModelInfo {
    pub fn to_line(&self) -> String {
        format!(
            "{}\t{}\t{}\t{}\t{}\t{}\t{}",
            self.name, self.bytes, self.words, self.aliases, self.bigrams, self.trigrams, self.tier
        )
    }
}

/// 모델 파일 이름 (내장 4종)
pub fn tier_file_name(tier: u16) -> &'static str {
    match tier {
        1 => "kvf_100k.kvf",
        2 => "kvf_200k.kvf",
        3 => "kvf_1m.kvf",
        4 => "kvf_2m.kvf",
        _ => "unknown.kvf",
    }
}
