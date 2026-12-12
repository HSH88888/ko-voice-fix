//! 빠르기 측정 — 모델별 평균·최악 추론 시간(µs)
use ko_voice_fix::{correct, learn, tiers};
use std::time::Instant;

fn main() {
    let texts = [
        "내 네프릿 레포지트리에 있는 거 푸쉬해줄래?",
        "러스트 LMM 모델로 100kg짜리 만들어줘",
        "쿠버네티스 인그레수 설정이랑 그라파나 대쉬보드 프로비져닝 자동화 하자",
        "이번 스프린트에 코틀린 컴포저 미리보기 화면이 자꾸 깨져서 로그를 확인했는데도 원인을 모르겠어",
        "오늘 점심 뭐 먹을까",
    ];
    let learn = learn::LearnTable::new();
    for t in tiers::TIERS {
        let m = tiers::builtin(t).unwrap();
        let info = m.info();
        let mut sum = 0u128;
        let mut worst = 0u128;
        let mut n = 0u128;
        for text in texts.iter() {
            for _ in 0..200 {
                let t0 = Instant::now();
                let _ = correct::fix(&m, &learn, text);
                let us = t0.elapsed().as_micros();
                sum += us;
                worst = worst.max(us);
                n += 1;
            }
        }
        println!(
            "{}: {} bytes · 단어 {} · 별칭 {} · 바이그램 {} · 트라이그램 {} · 평균 {} µs · 최악 {} µs",
            info.name,
            info.bytes,
            info.words,
            info.aliases,
            info.bigrams,
            info.trigrams,
            sum / n,
            worst
        );
    }
}
