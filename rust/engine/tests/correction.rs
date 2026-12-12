//! 교정 품질 시험 — 실제 구글 음성입력이 틀린 문장, 사전에 없는 말, 자가학습.

use ko_voice_fix::correct;
use ko_voice_fix::learn::LearnTable;
use ko_voice_fix::model::Model;
use ko_voice_fix::phonetic;
use ko_voice_fix::tiers::{self, TIER_100K, TIER_1M, TIER_2M, TIER_200K, TIERS};

/// 사용자가 실제로 겪은 문장 — 1.0.1 은 여기서 `물자→문자`, `받은→버튼` 두 곳을 망쳤다.
const REAL_WORLD_SENTENCE: &str = "적극 행정 면책 신청 안내 국방부 주관 화생방 장비 물자 등 운영실태 감사를 받은 공무원 등에 감사 과정에서 지적된 사안 중 아래에 적극적 행정 면책 기준에 해당한다고 판단되는 사항";

fn fix(tier: u16, text: &str) -> String {
    let model = tiers::builtin(tier).unwrap();
    let learn = LearnTable::new();
    correct::fix(&model, &learn, text).text
}

/// 시험용 작은 모델 — 문맥(바이그램·트라이그램)이 후보 선택을 바꾸는지 보기 위한 것
fn context_model(
    bigrams: Vec<(u32, u32, u16)>,
    trigrams: Vec<(u32, u32, u32, u16)>,
) -> Model {
    use ko_voice_fix::model::{ModelSpec, Word};
    let spec = ModelSpec {
        name: "ctx".into(),
        tier: 0,
        words: vec![
            // 소리가 똑같이 비슷한 두 후보 — 하나는 아주 흔하고, 하나는 문맥에 맞는다
            Word { text: "보고서".into(), freq: 9000, flags: 0 },
            Word { text: "보고사".into(), freq: 900, flags: 0 },
            Word { text: "검토".into(), freq: 3000, flags: 0 },
            Word { text: "제출".into(), freq: 3000, flags: 0 },
        ],
        aliases: vec![],
        bigrams,
        trigrams,
        phrases: vec![],
        brain: None,
        reserve: 0,
        include_phonemes: false,
    };
    Model::from_bytes(&spec.to_bytes()).expect("시험용 모델")
}

#[test]
fn google_stt_typos_are_corrected() {
    let cases = [
        ("내 네프릿 레포지트리에 있는 거", "내 레포지터리에 있는 거"),
        ("러스트 LMM 모델로 100kg짜리 만들어줘", "러스트 LLM 모델로 100KB짜리 만들어줘"),
        ("K-코어 보이스 픽스", "ko-voice-fix"),
        ("코 보이스 픽스 빌드 돌려줘", "ko-voice-fix 빌드 돌려줘"),
        ("깃헙 액션스 워크플로 고쳐줘", "깃헙 액션 워크플로 고쳐줘"),
        ("쿠버네티스 인그레수 설정 확인해줘", "쿠버네티스 인그레스 설정 확인해줘"),
        ("그라파나 대쉬보드 열어줘", "그라파나 대시보드 열어줘"),
        ("프로비져닝 자동화 해줘", "프로비저닝 자동화 해줘"),
    ];
    for tier in TIERS {
        for (raw, want) in cases {
            assert_eq!(fix(tier, raw), want, "{} 모델: {}", tiers::label(tier), raw);
        }
    }
}

#[test]
fn deep_phrases_need_the_bigger_models() {
    // "선호종" 은 긴 꼬리 오인 표기다 — 작은 모델(100·200KB)은 모르고, 1MB·2MB 는 안다
    let raw = "샘플 사진으로 선호종 만들어 봐";
    let want = "샘플 사진으로 서너 종 만들어 봐";
    assert_ne!(fix(TIER_100K, raw), want, "100KB 가 알면 안 됩니다");
    assert_ne!(fix(TIER_200K, raw), want, "200KB 가 알면 안 됩니다");
    assert_eq!(fix(TIER_1M, raw), want);
    assert_eq!(fix(TIER_2M, raw), want);
}

#[test]
fn each_tier_adds_capability() {
    // 용량을 키울수록 아는 오인 표기가 늘어난다: 100KB → 200KB → 1MB → 2MB
    assert_eq!(fix(TIER_100K, "리팩토링 좀 해줘"), "리팩토링 좀 해줘");
    assert_eq!(fix(TIER_200K, "리팩토링 좀 해줘"), "리팩터링 좀 해줘");
    assert_eq!(fix(TIER_200K, "시멘틱 버전 올려줘"), "시멘틱 버전 올려줘");
    assert_eq!(fix(TIER_2M, "시멘틱 버전 올려줘"), "시맨틱 버전 올려줘");
}

#[test]
fn lives_inside_small_model_differ_from_big() {
    // 작은 모델은 어휘가 적어 긴 꼬리 낱말을 못 고친다 — 큰 모델은 고친다
    let raw = "옵저버빌리티 대쉬보드에 텔레메트리 스팬 추가해줘";
    let big = fix(TIER_2M, raw);
    assert!(big.contains("대시보드"));
    let small_words = tiers::builtin(TIER_100K).unwrap().info().words;
    let big_words = tiers::builtin(TIER_2M).unwrap().info().words;
    assert!(big_words > small_words * 10, "{} vs {}", big_words, small_words);
}

#[test]
fn phonetic_typos_are_fixed_without_alias_table() {
    // 별칭 표에 없는, 소리만 비슷한 오타
    let cases = [
        ("네임스패이스 목록 확인해줘", "네임스페이스 목록 확인해줘"),
        ("레포지트리에 커밋했어", "레포지터리에 커밋했어"),
        ("코틀린 컴포저 미리보기", "코틀린 컴포즈 미리보기"),
    ];
    for (raw, want) in cases {
        assert_eq!(fix(TIER_2M, raw), want, "{}", raw);
    }
}

#[test]
fn clean_sentences_are_not_touched() {
    // 교정의 절반은 "멀쩡한 말은 건드리지 않는다" 이다
    let clean = [
        "오늘 점심 뭐 먹을까",
        "내일 오전 열 시에 회의 잡아줘",
        "이 코드 리뷰 부탁해",
        "아이폰 배터리가 빨리 닳아",
        "엄마한테 전화해줘",
        "레포지터리 만들고 커밋 메시지 정리해줘",
        "모바일 화면에서 버튼이 안 눌려",
        "이번 스프린트에 쿠버네티스 설정 자동화 하자",
        "몸무게 100kg 줄이기",
        "샘플 사진 세 장 보내줘",
        "회의는 세 시에 시작합니다",
        "그 사람은 선생님이에요",
        "주말에 가족과 여행을 가요",
        "빌드가 자꾸 실패해서 로그를 봤어",
        "구글 음성 입력이 자꾸 틀려요",
    ];
    for tier in TIERS {
        for s in clean {
            assert_eq!(fix(tier, s), s, "{} 모델이 멀쩡한 문장을 건드렸습니다: {}", tiers::label(tier), s);
        }
    }
}

#[test]
fn unit_rule_requires_it_context() {
    assert_eq!(fix(TIER_2M, "러스트 모델로 100kg짜리 만들어줘"), "러스트 모델로 100KB짜리 만들어줘");
    assert_eq!(fix(TIER_2M, "몸무게 100kg 줄이기"), "몸무게 100kg 줄이기");
    assert_eq!(fix(TIER_2M, "짐이 20kg 나가"), "짐이 20kg 나가");
}

#[test]
fn changes_are_reported_with_positions() {
    let model = tiers::builtin(TIER_2M).unwrap();
    let learn = LearnTable::new();
    let out = correct::fix(&model, &learn, "러스트 LMM 모델로 100kg짜리 만들어줘");
    assert_eq!(out.text, "러스트 LLM 모델로 100KB짜리 만들어줘");
    assert_eq!(out.changes.len(), 2);
    assert_eq!(out.changes[0].raw, "LMM");
    assert_eq!(out.changes[0].fixed, "LLM");
    assert_eq!(out.changes[1].raw, "100kg짜리");
    assert_eq!(out.changes[1].fixed, "100KB짜리");
}

#[test]
fn self_learning_applies_to_every_tier() {
    // 모델에 없는 고유명사도 한 번 배우면 모든 크기에서 고쳐진다
    let mut learn = LearnTable::new();
    assert_eq!(learn.learn_revision("내 홍보탑 디자인 봐줘", "내 홍보탑 디자인 봐줘"), 0);
    let mut learn2 = LearnTable::new();
    learn2.add("홍보탑", "홍보탑Tower");
    for tier in TIERS {
        let model = tiers::builtin(tier).unwrap();
        let out = correct::fix(&model, &learn2, "내 홍보탑 디자인 봐줘");
        assert_eq!(out.text, "내 홍보탑Tower 디자인 봐줘", "{}", tiers::label(tier));
    }
    // 배운 것이 없으면 아무 일도 없다
    let model = tiers::builtin(TIER_2M).unwrap();
    assert_eq!(correct::fix(&model, &learn, "내 홍보탑 디자인 봐줘").text, "내 홍보탑 디자인 봐줘");
}

#[test]
fn self_learning_survives_save_and_load() {
    let dir = std::env::temp_dir().join(format!("kvf-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("learn.txt");
    let path = path.to_str().unwrap();

    let mut t = LearnTable::new();
    t.add("네프릿", "레포지터리");
    t.add("코보이스픽스", "ko-voice-fix");
    assert_eq!(t.save(path).unwrap(), 2);

    let mut loaded = LearnTable::new();
    assert_eq!(loaded.load(path).unwrap(), 2);
    let model = tiers::builtin(TIER_100K).unwrap();
    let out = correct::fix(&model, &loaded, "네프릿 정리해줘");
    assert_eq!(out.text, "레포지터리 정리해줘");
    std::fs::remove_file(path).ok();
}

#[test]
fn learned_correction_beats_model_alias() {
    // 사용자가 다른 답을 가르치면 그것을 따른다
    let mut learn = LearnTable::new();
    learn.add("네프릿", "내 저장소");
    let model = tiers::builtin(TIER_2M).unwrap();
    let out = correct::fix(&model, &learn, "네프릿 좀 봐줘");
    assert_eq!(out.text, "내 저장소 좀 봐줘");
}

#[test]
fn latency_is_small() {
    let text = "이번 스프린트에 쿠버네티스 인그레수 설정이랑 그라파나 대쉬보드 프로비져닝 자동화 하자";
    for tier in TIERS {
        let model = tiers::builtin(tier).unwrap();
        let learn = LearnTable::new();
        let mut worst = 0u128;
        for _ in 0..20 {
            let t0 = std::time::Instant::now();
            let _ = correct::fix(&model, &learn, text);
            worst = worst.max(t0.elapsed().as_micros());
        }
        assert!(worst < 20_000, "{} 모델이 {}µs 걸렸습니다", tiers::label(tier), worst);
    }
}

#[test]
fn punctuation_and_particles_survive() {
    // 별칭이 문장부호나 조사를 삼키면 안 된다
    assert_eq!(
        fix(TIER_100K, "내 네프릿 레포지트리에 있는 거 푸쉬해줄래?"),
        "내 레포지터리에 있는 거 푸시해줄래?"
    );
    assert_eq!(
        fix(TIER_100K, "구글 보이스 인풋이 자꾸 틀려서 교정기 만들었어"),
        "구글 음성 입력이 자꾸 틀려서 교정기 만들었어"
    );
    assert_eq!(fix(TIER_100K, "그라파나 대쉬보드에 알림 추가해줘"), "그라파나 대시보드에 알림 추가해줘");
    assert_eq!(fix(TIER_2M, "선호종은 샘플 사진이야"), "서너 종은 샘플 사진이야");
}

#[test]
fn empty_and_odd_input_is_safe() {
    let model = tiers::builtin(TIER_100K).unwrap();
    let learn = LearnTable::new();
    assert_eq!(correct::fix(&model, &learn, "").text, "");
    assert_eq!(correct::fix(&model, &learn, "   ").text, "");
    assert_eq!(correct::fix(&model, &learn, "123 456").text, "123 456");
    assert_eq!(correct::fix(&model, &learn, "🙂 이모지").text, "🙂 이모지");
}

// ── 1.0.2: 과교정 잠금 ─────────────────────────────────────────────────────

#[test]
fn real_world_sentence_is_left_untouched_on_every_tier() {
    // 1.0.1: 물자→문자, 받은→버튼. 1.0.2: 한 곳도 바뀌지 않아야 한다.
    for tier in TIERS {
        let model = tiers::builtin(tier).unwrap();
        let learn = LearnTable::new();
        let out = correct::fix(&model, &learn, REAL_WORLD_SENTENCE);
        assert_eq!(out.changes.len(), 0, "{} 모델이 바꿨습니다: {:?}", tiers::label(tier), out.changes);
        assert_eq!(out.text, REAL_WORLD_SENTENCE, "{} 모델", tiers::label(tier));
    }
}

#[test]
fn short_words_are_not_hijacked_by_common_dictionary_words() {
    // 1~2음절 낱말은 배운 것·별칭·아주 단단한 문맥이 아니면 건드리지 않는다
    let pairs = [
        "화생방 장비 물자 등 운영실태",
        "감사를 받은 공무원 등에",
        "문자 메시지로 안내를 받은 분들",
        "장비 목록과 물자 현황",
    ];
    for tier in TIERS {
        for s in pairs {
            assert_eq!(fix(tier, s), s, "{} 모델: {}", tiers::label(tier), s);
        }
    }
}

#[test]
fn ministry_sentence_survives_even_after_other_learning() {
    // 다른 낱말을 배운 뒤에도 이 문장은 그대로다
    let mut learn = LearnTable::new();
    learn.add("네프릿", "레포지터리");
    learn.keep_word("물자");
    for tier in TIERS {
        let model = tiers::builtin(tier).unwrap();
        let out = correct::fix(&model, &learn, REAL_WORLD_SENTENCE);
        assert_eq!(out.changes.len(), 0, "{} 모델: {:?}", tiers::label(tier), out.changes);
    }
}

// ── 1.0.3: 서술어 끝 잠금 ───────────────────────────────────────────────

/// 1.0.2 의 25문장 시험에서 남은 오교정 — 모두 멀쩡한 서술어였다
const PREDICATE_FALSE_POSITIVES: &[&str] = &[
    "바랍니다",
    "많습니다",
    "조정하겠습니다",
    "보고한다",
];

#[test]
fn predicate_endings_are_left_alone_on_every_tier() {
    // 바랍니다→빠릅니다, 많습니다→맞습니다, 조정하겠습니다→추천하겠습니다, 보고한다→비교한다
    for tier in TIERS {
        for w in PREDICATE_FALSE_POSITIVES {
            let model = tiers::builtin(tier).unwrap();
            let learn = LearnTable::new();
            let out = correct::fix(&model, &learn, w);
            assert_eq!(out.changes.len(), 0, "{} 모델이 서술어를 바꿨습니다: {:?}", tiers::label(tier), out.changes);
            assert_eq!(out.text, *w, "{} 모델", tiers::label(tier));
        }
    }
}

#[test]
fn predicate_sentences_survive_on_every_tier() {
    // 행정 문서 말투 그대로 — 어떤 크기에서도 한 곳도 바뀌지 않는다
    let sentences = [
        "그렇게 하시기 바랍니다",
        "참석해 주시기 바랍니다",
        "검토 결과를 보고한다",
        "일정을 조정하겠습니다",
        "예산이 많이 부족합니다",
        "보고서를 제출했습니다",
        "회의는 세 시에 시작합니다",
        "담당자에게 전달하겠습니다",
        "이의가 있으면 알려 주세요",
        "지침을 준수해야 합니다",
        "결과를 정리했습니다",
        "추가 자료를 요청합니다",
        "그렇게 결정되었습니다",
        "예산을 배정했습니다",
        "위 사항을 검토했습니다",
        "내용을 확인한다",
        "계획을 수정했다",
        "보고서를 작성하세요",
        "일정을 확인하세요",
        "자료를 보내 주세요",
        "이렇게 하면 됩니다",
        "그건 아닙니다",
        "먼저 가겠습니다",
        "많이 먹어요",
        "내일 봐요",
    ];
    for tier in TIERS {
        for s in sentences {
            let model = tiers::builtin(tier).unwrap();
            let learn = LearnTable::new();
            let out = correct::fix(&model, &learn, s);
            assert_eq!(out.changes.len(), 0, "{} 모델이 바꿨습니다: {:?}", tiers::label(tier), out.changes);
        }
    }
}

#[test]
fn learning_still_beats_the_predicate_lock() {
    // 사용자가 "부작드립니다 는 부탁드립니다" 라고 가르치면 서술어라도 고친다
    let mut learn = LearnTable::new();
    learn.add("부작드립니다", "부탁드립니다");
    for tier in TIERS {
        let model = tiers::builtin(tier).unwrap();
        assert_eq!(
            correct::fix(&model, &learn, "확인 후 회신 부작드립니다").text,
            "확인 후 회신 부탁드립니다",
            "{} 모델",
            tiers::label(tier)
        );
    }
}

#[test]
fn confusion_alias_still_beats_the_predicate_lock() {
    // 별칭 표에 있는 오인 표기는 서술어 꼴이어도 고친다
    use ko_voice_fix::model::{Alias, ModelSpec, Word};
    let spec = ModelSpec {
        name: "pred".into(),
        tier: 0,
        words: vec![Word { text: "보고서".into(), freq: 9000, flags: 0 }],
        aliases: vec![Alias {
            from: "보고합니당".into(),
            to: "보고합니다".into(),
            weight: 9000,
        }],
        bigrams: vec![],
        trigrams: vec![],
        phrases: vec![],
        brain: None,
        reserve: 0,
        include_phonemes: false,
    };
    let model = Model::from_bytes(&spec.to_bytes()).expect("시험용 모델");
    let learn = LearnTable::new();
    assert_eq!(
        correct::fix(&model, &learn, "결과를 보고합니당").text,
        "결과를 보고합니다"
    );
}

#[test]
fn exact_context_can_still_unlock_a_predicate() {
    // 소리가 거의 같고(0.92 이상) 문맥이 실제로 그 짝을 쓴 적이 있으면 바꾼다
    use ko_voice_fix::model::{token_hash, ModelSpec, Word};
    let spec = ModelSpec {
        name: "pred-ctx".into(),
        tier: 0,
        words: vec![Word { text: "보관한다".into(), freq: 2000, flags: 0 }],
        aliases: vec![],
        bigrams: vec![(token_hash("검토"), token_hash("보관한다"), 3)],
        trigrams: vec![],
        phrases: vec![],
        brain: None,
        reserve: 0,
        include_phonemes: false,
    };
    let model = Model::from_bytes(&spec.to_bytes()).expect("시험용 모델");
    let learn = LearnTable::new();
    // 보고한다 → 보관한다 (소리 0.940), 앞말 "검토" 와 함께 쓰인 적이 있다
    assert_eq!(correct::fix(&model, &learn, "검토 보고한다").text, "검토 보관한다");
    // 문맥이 없는 자리에서는 잠긴다
    assert_eq!(correct::fix(&model, &learn, "그냥 보고한다").text, "그냥 보고한다");
}

#[test]
fn predicate_lock_does_not_stop_domain_corrections() {
    // 서술어 잠금이 IT 오인 표기 교정을 막지 않는다
    let model = tiers::builtin(TIER_2M).unwrap();
    let learn = LearnTable::new();
    assert_eq!(
        correct::fix(&model, &learn, "러스트 LMM 모델로 100kg짜리 만들어줘").text,
        "러스트 LLM 모델로 100KB짜리 만들어줘"
    );
    assert_eq!(
        correct::fix(&model, &learn, "내 네프릿 레포지트리에 있는 거").text,
        "내 레포지터리에 있는 거"
    );
}

// ── 1.0.2: 문맥 가중 ───────────────────────────────────────────────────────

#[test]
fn context_picks_the_fitting_word_over_a_more_frequent_one() {
    use ko_voice_fix::model::token_hash;
    // 보고수 → 두 후보의 소리 비슷함은 같다(0.833). 흔한 쪽은 "보고서"(9000),
    // 문맥에 맞는 쪽은 "보고사"(900). 문맥이 이겨야 한다.
    let model = context_model(
        vec![
            (token_hash("검토"), token_hash("보고사"), 3),
            (token_hash("보고사"), token_hash("제출"), 3),
        ],
        vec![],
    );
    let learn = LearnTable::new();
    let out = correct::fix(&model, &learn, "검토 보고수 제출");
    assert_eq!(out.text, "검토 보고사 제출", "문맥에 맞는 후보가 이겨야 합니다: {:?}", out.changes);
    // 문맥이 없으면 소리가 더 비슷하고 흔한 쪽(보고서)이 이긴다 — 문맥이 선택을 바꿔 놓았다
    assert_eq!(correct::fix(&model, &learn, "그냥 보고수").text, "그냥 보고서");
}

#[test]
fn trigram_context_also_counts() {
    use ko_voice_fix::model::token_hash;
    let model = context_model(
        vec![],
        vec![(token_hash("검토"), token_hash("보고사"), token_hash("제출"), 2)],
    );
    let learn = LearnTable::new();
    let out = correct::fix(&model, &learn, "검토 보고수 제출");
    assert_eq!(out.text, "검토 보고사 제출", "트라이그램만으로도 문맥이 서야 합니다: {:?}", out.changes);
}

// ── 1.0.2: "그대로 두기" 자가학습 ──────────────────────────────────────────

#[test]
fn restoring_a_word_the_engine_changed_teaches_keep() {
    // 엔진이 네임스패이스를 네임스페이스로 고쳤는데, 사용자가 원문대로 되돌렸다
    let model = tiers::builtin(TIER_2M).unwrap();
    let raw = "네임스패이스 목록 확인해줘";
    let mut learn = LearnTable::new();
    let fixed = correct::fix(&model, &learn, raw);
    assert!(
        fixed.changes.iter().any(|c| c.raw == "네임스패이스"),
        "사전 조건: 엔진이 이 낱말을 고쳐야 합니다 ({:?})",
        fixed.changes
    );

    let learned = learn.learn_revision_against(raw, Some(&fixed.text), raw);
    assert!(learned >= 1, "되돌린 낱말을 배우지 못했습니다");
    assert!(learn.is_kept(&phonetic::squash_key("네임스패이스")));
    // 위험한 거꾸로 별칭(네임스페이스 → 네임스패이스)은 만들지 않는다
    assert!(learn.get(&phonetic::squash_key("네임스페이스")).is_none());
    assert!(learn.get(&phonetic::squash_key("네임스패이스")).is_none());

    // 이제 어떤 크기에서도 그 낱말은 그대로 둔다
    for tier in TIERS {
        let m = tiers::builtin(tier).unwrap();
        assert_eq!(correct::fix(&m, &learn, raw).text, raw, "{} 모델", tiers::label(tier));
    }

    // 다른 낱말 고치기는 여전히 된다 (학습이 교정기를 망가뜨리지 않았다)
    assert_eq!(
        correct::fix(&model, &learn, "러스트 LMM 모델로 100kg짜리 만들어줘").text,
        "러스트 LLM 모델로 100KB짜리 만들어줘"
    );
    assert_eq!(correct::fix(&model, &learn, "그라파나 대쉬보드 열어줘").text, "그라파나 대시보드 열어줘");
}

#[test]
fn keep_learning_can_be_recorded_without_the_engine_output() {
    // 엔진 출력을 함께 주지 않아도, 엔진이 건드릴 만한 낱말을 되돌렸으면 지킨다
    let mut learn = LearnTable::new();
    let n = learn.learn_revision("네임스패이스 목록 확인해줘", "네임스패이스 목록 확인해줘");
    assert!(n >= 1, "되돌린 낱말을 배우지 못했습니다");
    assert!(learn.is_kept(&phonetic::squash_key("네임스패이스")));
    let model = tiers::builtin(TIER_2M).unwrap();
    assert_eq!(
        correct::fix(&model, &learn, "네임스패이스 목록 확인해줘").text,
        "네임스패이스 목록 확인해줘"
    );
}

#[test]
fn keep_survives_save_and_load() {
    let dir = std::env::temp_dir().join(format!("kvf-keep-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("learn.txt");
    let path = path.to_str().unwrap();

    let mut t = LearnTable::new();
    t.add("네프릿", "레포지터리");
    assert!(t.keep_word("물자"));
    assert!(t.keep_word("받은"));
    assert_eq!(t.save(path).unwrap(), 3);

    let mut loaded = LearnTable::new();
    assert_eq!(loaded.load(path).unwrap(), 3);
    assert!(loaded.is_kept(&phonetic::squash_key("물자")));
    assert!(loaded.is_kept(&phonetic::squash_key("받은")));
    for tier in TIERS {
        let model = tiers::builtin(tier).unwrap();
        assert_eq!(correct::fix(&model, &loaded, REAL_WORLD_SENTENCE).changes.len(), 0);
        assert_eq!(correct::fix(&model, &loaded, "네프릿 정리해줘").text, "레포지터리 정리해줘");
    }
    std::fs::remove_file(path).ok();
}

// ── 1.1.0: 4세대 두뇌 (Engram + Sparse Attention + MoE) ───────────────────

/// 사용자가 실제로 구글 음성입력으로 말한 전기·설비 문장 — 1.0.4 는 0곳 수정이었다.
const ELECTRIC_STT: &str = "원래 변압기 운영하고 하는 것은 너무 중요하다 왜냐하면 부활시설비에 비해 변압기 용량이 적다면 제대로 전력을 사용하기 어려울 것이고 구역량이 굉장히 참고로 변액증명은 수정 현빈은 용량과 같다";
const ELECTRIC_FIX: &str = "원래 변압기 운영하고 하는 것은 너무 중요하다 왜냐하면 부하설비에 비해 변압기 용량이 적다면 제대로 전력을 사용하기 어려울 것이고 전력량이 굉장히 참고로 변압기 명판은 수전 설비는 용량과 같다";

#[test]
fn fourth_gen_brain_fixes_the_electrical_dictation() {
    // 부활시설비에 → 부하설비에, 구역량이 → 전력량이,
    // 변액증명은 → 변압기 명판은, 수정 현빈은 → 수전 설비는 — 네 군데 모두.
    for tier in TIERS {
        let model = tiers::builtin(tier).unwrap();
        assert!(model.info().brain, "{} 모델에 두뇌가 없습니다", tiers::label(tier));
        let learn = LearnTable::new();
        let out = correct::fix(&model, &learn, ELECTRIC_STT);
        assert_eq!(out.text, ELECTRIC_FIX, "{} 모델: {:?}", tiers::label(tier), out.changes);
        assert_eq!(out.changes.len(), 4, "{} 모델: {:?}", tiers::label(tier), out.changes);
    }
}

#[test]
fn brain_repairs_misheard_domain_words_where_context_supports_them() {
    let cases = [
        (
            "변압기 용량이 부활시설비에 비해 적다면 전력 사용이 어렵다",
            "변압기 용량이 부하설비에 비해 적다면 전력 사용이 어렵다",
        ),
        ("구역량이 갑자기 올라갔다", "전력량이 갑자기 올라갔다"),
        ("변액증명은 보여줘", "변압기 명판은 보여줘"),
        ("수정 현빈은 용량을 확인해라", "수전 설비는 용량을 확인해라"),
    ];
    for tier in TIERS {
        for (raw, want) in cases {
            assert_eq!(fix(tier, raw), want, "{} 모델: {}", tiers::label(tier), raw);
        }
    }
}

#[test]
fn brain_leaves_clean_domain_sentences_alone() {
    // 두뇌가 분야를 알아도, 멀쩡한 문장은 건드리지 않는다.
    let clean = [
        "변압기 용량은 부하설비 용량보다 커야 한다",
        "수전 설비는 변압기 명판에 적힌 용량과 같다",
        "차단기와 배전반 상태를 점검한다",
        "전기실에서 부하 설비의 전력량을 계량한다",
        "전력량이 갑자기 올라가면 변압기 부하가 커진다",
        "부하설비 용량을 계산해서 변압기를 고른다",
        "수변전 설비의 안전 점검을 실시한다",
        "전력량이 적으면 설비를 제대로 돌리기 어렵다",
        "배관과 밸브에서 누수가 없는지 확인한다",
        "서버 로그를 확인해서 오류 원인을 찾는다",
        "매출과 원가를 비교해 손익을 계산한다",
        "주말에 가족과 여행을 간다",
    ];
    for tier in TIERS {
        for s in clean {
            assert_eq!(fix(tier, s), s, "{} 모델이 멀쩡한 분야 문장을 건드렸습니다: {}", tiers::label(tier), s);
        }
    }
}

#[test]
fn keep_learning_overrides_the_brain() {
    // 사용자가 "부활시설비에"를 그대로 두라고 하면 두뇌도 손대지 않는다
    let mut learn = LearnTable::new();
    assert!(learn.keep_word("부활시설비에"));
    for tier in TIERS {
        let model = tiers::builtin(tier).unwrap();
        let out = correct::fix(&model, &learn, ELECTRIC_STT);
        assert!(
            !out.changes.iter().any(|c| c.raw.contains("부활시설비")),
            "{} 모델이 지키라는 낱말을 바꿨습니다: {:?}",
            tiers::label(tier),
            out.changes
        );
        // 나머지 세 곳은 그대로 고친다
        assert!(out.text.contains("전력량이"));
        assert!(out.text.contains("수전 설비는"));
    }
}

#[test]
fn brain_models_carry_lexicon_phrases() {
    for tier in TIERS {
        let m = tiers::builtin(tier).unwrap();
        let info = m.info();
        assert!(info.brain, "{}", tiers::label(tier));
        assert!(info.phrases >= 40, "{}: {}", tiers::label(tier), info.phrases);
        // 사전 구(句)가 후보 찾기에 실제로 쓰인다
        assert!(m.skel_phrases.keys().count() > 10);
    }
}
