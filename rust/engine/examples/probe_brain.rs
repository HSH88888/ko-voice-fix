//! 두뇌 진단 — 한 문장의 낱말마다 후보·특징·여유를 찍어 본다.
use ko_voice_fix::brain;
use ko_voice_fix::tiers;

fn main() {
    let mut text = String::new();
    if let Some(a) = std::env::args().nth(1) {
        text = a;
    } else if let Ok(t) = std::fs::read_to_string("cases.txt") {
        text = t.lines().next().unwrap_or("").to_string();
    }
    let tier: u16 = std::env::args().nth(2).and_then(|s| s.parse().ok()).unwrap_or(4);
    let model = tiers::builtin(tier).unwrap();
    let toks: Vec<&str> = text.split_whitespace().collect();
    let cores: Vec<&str> = toks
        .iter()
        .map(|t| {
            let end = t
                .trim_end_matches(|c: char| !c.is_alphanumeric())
                .len();
            &t[..end]
        })
        .collect();
    println!("== {} 모델, 낱말 {} 개", tiers::label(tier), toks.len());
    for i in 0..cores.len() {
        let oov = !model.contains(cores[i]);
        if !oov && i + 1 < cores.len() && model.contains(cores[i + 1]) {
            continue;
        }
        println!("-- [{}] {} (사전에 {})", i, cores[i], if oov { "없음" } else { "있음" });
        for span in 1..=3usize {
            if i + span > cores.len() {
                break;
            }
            let a = brain::at(&model, &cores, i, span, 12);
            if a.cands.is_empty() {
                continue;
            }
            println!(
                "   span {} 그대로두기 logit {:.2} / 후보 {}",
                span,
                a.keep.logit,
                a.cands.len()
            );
            for c in a.cands.iter().take(6) {
                let toks2: Vec<&str> = cores.clone();
                let prev = if i > 0 { Some(toks2[i - 1]) } else { None };
                let next = toks2.get(i + span).copied();
                let cf = c.text.split_whitespace().next().unwrap_or("");
                let cl = c.text.split_whitespace().last().unwrap_or("");
                let bp = prev.map(|p| model.bigram_count(p, cf)).unwrap_or(0);
                let bn = next.map(|n| model.bigram_count(cl, n)).unwrap_or(0);
                println!(
                    "     {:>14}  sim {:.3}  freq {:>5}  logit {:.2}  여유 {:+.2}  cos {:.2}  bigr {} {}",
                    c.text,
                    c.sim,
                    c.freq,
                    c.score.logit,
                    c.score.logit - a.keep.logit,
                    c.feat[15],
                    bp,
                    bn
                );
            }
            if let Some(d) = brain::decide(&model, &cores, i) {
                if d.span == span {
                    println!("     => 고름: {} (여유 {:+.2})", d.text, d.margin);
                }
            }
        }
    }
}
