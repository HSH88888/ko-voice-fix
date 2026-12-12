//! 넓은 안전 점검 — 말뭉치의 멀쩡한 문장이 바뀌지 않는지, STT 짝이 고쳐지는지.
use ko_voice_fix::{correct, learn::LearnTable, tiers};

fn read(path: &str) -> Vec<String> {
    std::fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .map(|l| l.trim().to_string())
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .collect()
}

fn main() {
    let clean: Vec<String> = read("modelgen/data/sentences.txt")
        .into_iter()
        .chain(read("modelgen/data/domain_sentences.txt"))
        .collect();
    let pairs: Vec<(String, String)> = read("modelgen/data/stt_pairs.txt")
        .into_iter()
        .filter_map(|l| {
            let (a, b) = l.split_once("=>")?;
            Some((a.trim().to_string(), b.trim().to_string()))
        })
        .collect();
    let learn = LearnTable::new();
    let mut total_fp = 0;
    for tier in tiers::TIERS {
        let m = tiers::builtin(tier).unwrap();
        let mut fp = 0;
        for s in &clean {
            let out = correct::fix(&m, &learn, s);
            if !out.changes.is_empty() {
                fp += 1;
                if fp <= 8 {
                    println!("[{}] FP: {}", tiers::label(tier), s);
                    for c in &out.changes {
                        println!("      {} → {} ({})", c.raw, c.fixed, c.kind);
                    }
                }
            }
        }
        let mut good = 0;
        for (raw, want) in &pairs {
            if correct::fix(&m, &learn, raw).text == *want {
                good += 1;
            }
        }
        println!(
            "== {}  멀쩡한 문장 {}개 중 바뀐 것 {}  ·  STT 짝 {}/{}",
            tiers::label(tier),
            clean.len(),
            fp,
            good,
            pairs.len()
        );
        total_fp += fp;
    }
    println!("총 오교정 {}", total_fp);
}
