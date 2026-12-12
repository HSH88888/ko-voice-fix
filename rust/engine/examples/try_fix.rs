use ko_voice_fix::{correct, learn, tiers};

fn main() {
    let mut cases: Vec<String> = vec![
        "내 네프릿 레포지트리에 있는 거 푸쉬해줄래?".into(),
        "러스트로 만든 LMM 모델 100kg짜리로 줄여줘".into(),
        "구글 보이스 인풋이 자꾸 틀려서 교정기 만들었어".into(),
        "이번 스프린트에 쿠버네티스 인그레수 설정이랑 그라파나 대쉬보드 프로비져닝 자동화 하자".into(),
        "깃헙 액션스 워크플로가 자꾸 실패해서 로그 확인해줘".into(),
        "코틀린 컴포저 미리보기 화면이 깨졌어".into(),
        "코 보이스 픽스 초경량 교정기 앱 만들어줘".into(),
        "선호종 샘플 사진 넣어서 돌려봐".into(),
        "오늘 점심 뭐 먹을까".into(),
        "내일 오전 열 시에 회의 잡아줘".into(),
        "이 코드 리뷰 부탁해".into(),
        "아이폰 배터리가 빨리 닳아".into(),
        "엄마한테 전화해줘".into(),
        "레포지터리 만들고 커밋 메시지 정리해줘".into(),
        "모바일 화면에서 버튼이 안 눌려".into(),
    ];
    if let Ok(text) = std::fs::read_to_string("cases.txt") {
        cases = text.lines().filter(|l| !l.trim().is_empty()).map(|s| s.to_string()).collect();
    }
    let lean = learn::LearnTable::new();
    let only: Vec<u16> = std::env::args().skip(1).filter_map(|a| a.parse().ok()).collect();
    for t in tiers::TIERS {
        if !only.is_empty() && !only.contains(&t) {
            continue;
        }
        let m = tiers::builtin(t).unwrap();
        println!("== {}", tiers::label(t));
        for c in &cases {
            let out = correct::fix(&m, &lean, c);
            let mark = if out.text == *c { " " } else { "*" };
            println!("{} {}\n   => {}", mark, c, out.text);
        }
    }
}
