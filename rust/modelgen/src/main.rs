//! kvf-modelgen — ko-voice-fix 모델(.kvf) 생성기.
//!
//! `data/` 의 한국어 자료에서 어휘·문맥을 모아, 100KB / 200KB / 1MB / 2MB 네 가지
//! 크기의 모델을 만든다. 크기는 "대략"이 아니라 **정확히** 맞춘다: 마지막 몇 바이트는
//! RESV(정렬 여유)로 채워 목표 바이트 수와 같게 한다.
//!
//! 실행: `cargo run -p kvf-modelgen` (또는 `sh rust/build.sh --models`)

use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;

use ko_voice_fix::model::{Alias, ModelSpec, Word, FLAG_INFLECTED, FLAG_LATIN, FLAG_PROPER};
use ko_voice_fix::phonetic;

const TARGETS: [(u16, usize, &str); 4] = [
    (1, 100 * 1024, "kvf_100k.kvf"),
    (2, 200 * 1024, "kvf_200k.kvf"),
    (3, 1024 * 1024, "kvf_1m.kvf"),
    (4, 2 * 1024 * 1024, "kvf_2m.kvf"),
];

fn data_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("data")
}

/// "#band 9000" 줄로 빈도 띠를 바꾸는 자료 파일 읽기
fn read_banded(name: &str) -> Vec<(String, u16)> {
    let path = data_dir().join(name);
    let text = fs::read_to_string(&path).unwrap_or_else(|e| panic!("{} 읽기 실패: {}", path.display(), e));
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
    let text = fs::read_to_string(&path).unwrap_or_else(|e| panic!("{} 읽기 실패: {}", path.display(), e));
    text.lines()
        .map(|l| l.trim())
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(|l| l.to_string())
        .collect()
}

/// 마지막 글자의 받침 번호 (없으면 0). 한글이 아니면 None.
fn last_jong(s: &str) -> Option<usize> {
    let c = s.chars().last()?;
    ko_voice_fix::hangul::decompose(c).map(|(_, _, jong)| jong)
}

/// 받침에 맞는 조사 꼴 고르기 ("은/는" → 은 또는 는)
fn particle_form(noun: &str, pair: &str) -> String {
    if let Some((a, b)) = pair.split_once('/') {
        let jong = last_jong(noun).unwrap_or(0);
        // 으로/로 는 받침이 없거나 ㄹ 일 때 '로'
        if a == "으로" {
            return format!("{}{}", noun, if jong == 0 || jong == 8 { b } else { a });
        }
        return format!("{}{}", noun, if jong == 0 { b } else { a });
    }
    format!("{}{}", noun, pair)
}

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

fn band_scale(freq: u16, num: u32, den: u32) -> u16 {
    ((freq as u32 * num / den).max(60)).min(60_000) as u16
}

fn read_aliases(name: &str, weight: u16) -> Vec<Alias> {
    let path = data_dir().join(name);
    let text = fs::read_to_string(&path).unwrap_or_else(|e| panic!("{} 읽기 실패: {}", path.display(), e));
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
    let phrases = read_banded("phrases.txt");
    let sentences = read_plain("sentences.txt");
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
            let form = format!("{}{}", w, e);
            pool.add(&form, band_scale(*f, 1, 3), FLAG_INFLECTED);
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
    // 복합어: 수식어 + 머리말 (음성 + 인식 → 음성인식) 과 그 조사 꼴
    for m in &modifiers {
        for h in &heads {
            let word = format!("{}{}", m, h);
            let f = 900;
            pool.add(&word, f, FLAG_INFLECTED);
            for p in &particles {
                pool.add(&particle_form(&word, p), band_scale(f, 1, 6), FLAG_INFLECTED);
            }
        }
    }

    // ── 문맥(바이그램·트라이그램) ───────────────────────────────────────────
    let mut bigrams: HashMap<(String, String), u16> = HashMap::new();
    let mut trigrams: HashMap<(String, String, String), u16> = HashMap::new();
    let mut add_bigram = |a: &str, b: &str| {
        if a.is_empty() || b.is_empty() {
            return;
        }
        let e = bigrams.entry((a.to_string(), b.to_string())).or_insert(0);
        *e = e.saturating_add(1);
    };
    // 문장에서 센 것 + 그 문장에 나온 단어는 빈도를 올린다
    for s in &sentences {
        let toks: Vec<&str> = s.split_whitespace().collect();
        for t in &toks {
            // 문장에 나온 낱말은 그대로 사전에도 넣는다 (실제 쓰이는 꼴 그대로)
            pool.add(t, 300, 0);
            pool.bump(t, 120);
        }
        for i in 0..toks.len() {
            if i + 1 < toks.len() {
                add_bigram(toks[i], toks[i + 1]);
            }
            if i + 2 < toks.len() {
                let e = trigrams
                    .entry((toks[i].to_string(), toks[i + 1].to_string(), toks[i + 2].to_string()))
                    .or_insert(0);
                *e = e.saturating_add(1);
            }
        }
    }
    // 구(句)와 복합어에서도 이웃 말 쌍을 얻는다
    for (p, f) in &phrases {
        let toks: Vec<&str> = p.split_whitespace().collect();
        for t in &toks {
            pool.add(t, 200, 0);
            pool.bump(t, 60);
        }
        for w in toks.windows(2) {
            add_bigram(w[0], w[1]);
        }
        let _ = f;
    }
    for m in &modifiers {
        for h in &heads {
            add_bigram(m, h);
        }
    }

    let mut words: Vec<Word> = pool.items;
    words.sort_by(|a, b| b.freq.cmp(&a.freq).then_with(|| a.text.cmp(&b.text)));
    // 발음 열 크기는 단어마다 한 번만 계산한다
    let phon_sizes: Vec<usize> = words
        .iter()
        .map(|w| ModelSpec::phon_item_size(&phonetic::to_phonemes(&w.text)))
        .collect();

    let mut bigrams: Vec<(String, String, u16)> =
        bigrams.into_iter().map(|((a, b), c)| (a, b, c.min(65_000))).collect();
    bigrams.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| a.0.cmp(&b.0)).then_with(|| a.1.cmp(&b.1)));
    let mut trigrams: Vec<(String, String, String, u16)> =
        trigrams.into_iter().map(|((a, b, c), n)| (a, b, c, n.min(65_000))).collect();
    // 같은 횟수일 때도 순서가 늘 같도록 글자까지 견준다 (모델 파일이 결정적으로 나온다)
    trigrams.sort_by(|a, b| {
        b.3.cmp(&a.3)
            .then_with(|| a.0.cmp(&b.0))
            .then_with(|| a.1.cmp(&b.1))
            .then_with(|| a.2.cmp(&b.2))
    });

    println!("어휘 후보 {} 개, 바이그램 {} 개, 트라이그램 {} 개", words.len(), bigrams.len(), trigrams.len());

    let out_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../engine/assets");
    fs::create_dir_all(&out_dir).expect("assets 폴더");
    let mut report = String::new();
    for (tier, target, file) in TARGETS {
        let name = format!("ko-voice-fix {}", match tier {
            1 => "100KB",
            2 => "200KB",
            3 => "1MB",
            _ => "2MB",
        });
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
        let mut spec = ModelSpec {
            name,
            tier,
            words: Vec::new(),
            aliases,
            bigrams: Vec::new(),
            trigrams: Vec::new(),
            reserve: 0,
            include_phonemes: true,
        };
        // 문맥 표 — 목표 크기의 약 1/3 을 나눠 갖는다
        let want_bigrams = (target / 34).min(bigrams.len());
        for (a, b, c) in bigrams.iter().take(want_bigrams) {
            spec.bigrams.push((ko_voice_fix::model::token_hash(a), ko_voice_fix::model::token_hash(b), *c));
        }
        let want_trigrams = (target / 150).min(trigrams.len());
        for (a, b, c, n) in trigrams.iter().take(want_trigrams) {
            spec.trigrams.push((
                ko_voice_fix::model::token_hash(a),
                ko_voice_fix::model::token_hash(b),
                ko_voice_fix::model::token_hash(c),
                *n,
            ));
        }
        // 어휘 — 빈도 높은 것부터, 목표에 닿을 때까지 (크기는 더해 가며 센다)
        let mut size = spec.size();
        for (w, phon_size) in words.iter().zip(phon_sizes.iter()) {
            let add = ModelSpec::word_item_size(w) + phon_size;
            if size + add > target {
                break;
            }
            spec.words.push(w.clone());
            size += add;
        }
        // 그래도 모자라면 남은 문맥 표를 더 넣는다
        let mut bi = want_bigrams;
        while size < target && bi < bigrams.len() {
            let (a, b, c) = &bigrams[bi];
            spec.bigrams.push((ko_voice_fix::model::token_hash(a), ko_voice_fix::model::token_hash(b), *c));
            bi += 1;
            size += ModelSpec::bigram_item_size();
        }
        let mut ti = want_trigrams;
        while size < target && ti < trigrams.len() {
            let (a, b, c, n) = &trigrams[ti];
            spec.trigrams.push((
                ko_voice_fix::model::token_hash(a),
                ko_voice_fix::model::token_hash(b),
                ko_voice_fix::model::token_hash(c),
                *n,
            ));
            ti += 1;
            size += ModelSpec::trigram_item_size();
        }
        // 남은 몇 바이트는 RESV(정렬 여유)로 채워 목표 크기와 정확히 맞춘다
        let short = target as i64 - spec.size() as i64;
        assert!(short >= 0, "{} 목표 초과", file);
        spec.reserve = short as usize;
        let bytes = spec.to_bytes();
        assert_eq!(bytes.len(), target, "{} 크기 {} != {}", file, bytes.len(), target);
        // 스스로 읽어 확인한다
        let model = ko_voice_fix::model::Model::from_bytes(&bytes).expect("만든 모델 읽기");
        let info = model.info();
        fs::write(out_dir.join(file), &bytes).expect("모델 쓰기");
        println!(
            "{:>8}  {:>9} bytes  단어 {:>6}  별칭 {:>4}  바이그램 {:>6}  트라이그램 {:>6}  (여유 {} bytes)",
            file, bytes.len(), info.words, info.aliases, info.bigrams, info.trigrams, spec.reserve
        );
        report.push_str(&format!(
            "{}|{}|{}|{}|{}|{}\n",
            file, bytes.len(), info.words, info.aliases, info.bigrams, info.trigrams
        ));
    }
    fs::write(out_dir.join("model_info.txt"), report).ok();
    println!("==> {}", out_dir.display());
}
