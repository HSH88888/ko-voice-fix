//! 시간 재기 — 실제 잡음 문장과 긴 문장에서 교정이 얼마나 걸리는가.
use ko_voice_fix::{correct, learn::LearnTable, tiers};

fn main() {
    let noisy = "원래 변압기 운영하고 하는 것은 너무 중요하다 왜냐하면 부활시설비에 비해 변압기 용량이 적다면 제대로 전력을 사용하기 어려울 것이고 구역량이 굉장히 참고로 변액증명은 수정 현빈은 용량과 같다";
    let long = "이번 스프린트에 쿠버네티스 인그레수 설정이랑 그라파나 대쉬보드 프로비져닝 자동화 하자 그리고 모델 용량도 100kg짜리로 줄이고 배포 로그도 확인해줘";
    let learn = LearnTable::new();
    for tier in tiers::TIERS {
        let m = tiers::builtin(tier).unwrap();
        for (name, s) in [("잡음", noisy), ("긴 글", long)] {
            let mut worst = 0u128;
            for _ in 0..30 {
                let t0 = std::time::Instant::now();
                let _ = correct::fix(&m, &learn, s);
                worst = worst.max(t0.elapsed().as_micros());
            }
            println!("{} {:>4} 최악 {} µs", tiers::label(tier), name, worst);
        }
    }
}
