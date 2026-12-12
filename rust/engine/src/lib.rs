//! ko-voice-fix 엔진 — 한국어 구글 음성입력(STT) 사후 교정기.
//!
//! 순수 Rust(std 만), 외부 크레이트 0개. 안드로이드 폰에서도, 컴퓨터에서도 같은 코드가 돈다.
//!
//! ```no_run
//! let model = ko_voice_fix::tiers::builtin(1).unwrap();
//! let learn = ko_voice_fix::learn::snapshot();
//! let out = ko_voice_fix::correct::fix(&model, &learn, "내 네프릿 레포지트리에 있는 거");
//! println!("{}", out.text);
//! ```

pub mod brain;
pub mod correct;
pub mod ffi;
pub mod hangul;
pub mod learn;
pub mod model;
pub mod phonetic;
pub mod tiers;

pub const VERSION: &str = "1.1.0";

/// 모델 번호 + 원문 → 고친 글
pub fn fix_text(tier: u16, text: &str) -> Result<correct::FixOutcome, String> {
    let model = tiers::builtin(tier)?;
    let learn = learn::snapshot();
    Ok(correct::fix(&model, &learn, text))
}

/// 모델 번호 + 원문 → (고친 글, 걸린 시간 µs, 바뀐 곳 수)
pub fn fix_text_timed(tier: u16, text: &str) -> Result<(String, u64, usize), String> {
    let model = tiers::builtin(tier)?;
    let learn = learn::snapshot();
    let t0 = std::time::Instant::now();
    let out = correct::fix(&model, &learn, text);
    let micros = t0.elapsed().as_micros() as u64;
    Ok((out.text, micros, out.changes.len()))
}
