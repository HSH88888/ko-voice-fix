//! 모델(.kvf) 크기·불러오기 시험 — 4가지 크기가 진짜 그 크기인지, 밖의 모델을 읽는지.

use ko_voice_fix::correct;
use ko_voice_fix::learn::LearnTable;
use ko_voice_fix::model::Model;
use ko_voice_fix::tiers;

const NOMINAL: [(u16, usize, usize); 4] = [
    // (번호, 목표 바이트, ±5% 허용)
    (1, 100 * 1024, 5),
    (2, 200 * 1024, 5),
    (3, 1024 * 1024, 5),
    (4, 2 * 1024 * 1024, 5),
];

#[test]
fn four_models_exist_at_their_sizes() {
    for (tier, target, pct) in NOMINAL {
        let bytes = tiers::raw_bytes(tier);
        assert!(!bytes.is_empty(), "{} 모델이 비었습니다", tiers::label(tier));
        let lo = target * (100 - pct) / 100;
        let hi = target * (100 + pct) / 100;
        assert!(
            (lo..=hi).contains(&bytes.len()),
            "{} 모델 {} 바이트 (허용 {}~{}), 실제 파일 크기가 목표와 다릅니다",
            tiers::label(tier),
            bytes.len(),
            lo,
            hi
        );
    }
}

#[test]
fn model_info_reports_real_byte_sizes() {
    let mut seen = Vec::new();
    for (tier, target, _) in NOMINAL {
        let m = tiers::builtin(tier).expect("내장 모델");
        let info = m.info();
        assert_eq!(info.bytes, m.bytes);
        assert_eq!(info.bytes, tiers::raw_bytes(tier).len());
        assert_eq!(info.tier, tier);
        // info() 가 말하는 크기 = 실제 파일 크기 = 목표의 ±5%
        assert_eq!(info.bytes, target, "{} 는 정확히 {} 바이트여야 합니다", info.name, target);
        assert!(info.words > 0 && info.bigrams > 0);
        seen.push(info.bytes);
    }
    // 네 모델이 서로 다른 크기다 (같은 파일을 돌려 쓰지 않는다)
    seen.sort_unstable();
    seen.dedup();
    assert_eq!(seen.len(), 4);
}

#[test]
fn bigger_models_hold_more_words() {
    let mut prev = 0usize;
    for (tier, _, _) in NOMINAL {
        let n = tiers::builtin(tier).unwrap().info().words;
        assert!(n > prev, "{} 의 단어 수 {} 가 이전 {} 보다 많아야 합니다", tiers::label(tier), n, prev);
        prev = n;
    }
    // 2MB 모델은 5만 어휘 이상
    assert!(prev >= 50_000, "2MB 어휘 수 {}", prev);
}

#[test]
fn external_kvf_can_be_loaded_and_used() {
    // 사용자가 밖에서 가져온 .kvf 를 그대로 등록해 쓸 수 있어야 한다
    let data = tiers::raw_bytes(1);
    let handle = tiers::load_custom(data).expect("불러오기");
    let model = tiers::custom(handle).expect("등록된 모델");
    assert_eq!(model.bytes, data.len());
    let learn = LearnTable::new();
    let out = correct::fix(&model, &learn, "내 네프릿 레포지트리에 있는 거");
    assert_eq!(out.text, "내 레포지터리에 있는 거");
    assert!(tiers::free_custom(handle));
    assert!(tiers::custom(handle).is_none());
}

#[test]
fn broken_files_are_rejected() {
    assert!(Model::from_bytes(b"").is_err());
    assert!(Model::from_bytes(b"NOPE1234").is_err());
    assert!(tiers::load_custom(b"KVFM\x02\x00\x01\x00").is_err(), "깨진 머리는 거부해야 합니다");
}

#[test]
fn spec_roundtrip_keeps_words_aliases_and_context() {
    use ko_voice_fix::model::{Alias, ModelSpec, Word, FLAG_LATIN, token_hash};
    let spec = ModelSpec {
        name: "test".into(),
        tier: 9,
        words: vec![
            Word { text: "레포지터리".into(), freq: 1200, flags: 0 },
            Word { text: "LLM".into(), freq: 9000, flags: FLAG_LATIN },
        ],
        aliases: vec![Alias { from: "네프릿".into(), to: "레포지터리".into(), weight: 900 }],
        bigrams: vec![(token_hash("러스트"), token_hash("LLM"), 7)],
        trigrams: vec![(token_hash("러스트"), token_hash("LLM"), token_hash("모델로"), 3)],
        phrases: vec![],
        brain: None,
        reserve: 5,
        include_phonemes: true,
    };
    let bytes = spec.to_bytes();
    assert_eq!(&bytes[0..4], b"KVFM");
    assert_eq!(bytes.len() as u32, u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]));
    let m = Model::from_bytes(&bytes).expect("읽기");
    assert_eq!(m.bytes, bytes.len());
    assert_eq!(m.info().words, 2);
    assert_eq!(m.info().aliases, 1);
    assert_eq!(m.bigram_count("러스트", "LLM"), 7);
    assert_eq!(m.trigram_count("러스트", "LLM", "모델로"), 3);
    assert_eq!(m.alias("네프릿").unwrap().to, "레포지터리");
}
