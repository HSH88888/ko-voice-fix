//! C-ABI 다리 — Kotlin(JNI) 쪽이 부르는 함수들.
//!
//! 글자는 UTF-16 으로 주고받는다. 한글·이모지가 깨지지 않고,
//! Java String ↔ jchar* 사이에 변환이 한 번이면 되기 때문이다.
//! 돌려준 메모리는 `kvf_free16` 이 푼다.

use std::slice;
use std::time::Instant;

use crate::correct;
use crate::learn;
use crate::model::Model;
use crate::tiers;

/// 문자열을 UTF-16 으로 넘겨준다 (호출한 쪽이 kvf_free16 으로 푼다)
fn to_u16(s: &str) -> (*mut u16, i32) {
    let mut v: Vec<u16> = s.encode_utf16().collect();
    let len = v.len() as i32;
    let ptr = v.as_mut_ptr();
    std::mem::forget(v);
    (ptr, len)
}

unsafe fn from_u16(ptr: *const u16, len: i32) -> String {
    if ptr.is_null() || len <= 0 {
        return String::new();
    }
    let s = slice::from_raw_parts(ptr, len as usize);
    String::from_utf16_lossy(s)
}

fn info_line(model: &Model, micros: u64, changes: usize, text: &str) -> String {
    format!("{}\t{}\t{}\t{}", micros, changes, model.bytes, text)
}

/// 모델을 얻는다 (내장 tier)
fn model_for(tier: i32) -> Result<std::sync::Arc<Model>, String> {
    if tier < 1 || tier > 4 {
        return Err(format!("없는 모델 번호: {}", tier));
    }
    tiers::builtin(tier as u16)
}

#[no_mangle]
pub extern "C" fn kvf_version() -> i32 {
    10_000
}

/// 교정 결과만: 고친 글
#[no_mangle]
pub unsafe extern "C" fn kvf_fix(
    tier: i32,
    text: *const u16,
    len: i32,
    out_len: *mut i32,
) -> *mut u16 {
    let input = from_u16(text, len);
    let (ptr, n) = match model_for(tier) {
        Ok(model) => {
            let learn = learn::snapshot();
            let out = correct::fix(&model, &learn, &input);
            to_u16(&out.text)
        }
        Err(e) => to_u16(&format!("!{}", e)),
    };
    if !out_len.is_null() {
        *out_len = n;
    }
    ptr
}

/// 교정 결과 + 걸린 시간(µs) + 바뀐 곳 수 + 모델 크기
/// `µs \t 바뀐곳 \t 모델바이트 \t 고친 글`
#[no_mangle]
pub unsafe extern "C" fn kvf_fix_info(
    tier: i32,
    text: *const u16,
    len: i32,
    out_len: *mut i32,
) -> *mut u16 {
    let input = from_u16(text, len);
    let (ptr, n) = match model_for(tier) {
        Ok(model) => {
            let learn = learn::snapshot();
            let t0 = Instant::now();
            let out = correct::fix(&model, &learn, &input);
            let micros = t0.elapsed().as_micros() as u64;
            to_u16(&info_line(&model, micros, out.changes.len(), &out.text))
        }
        Err(e) => to_u16(&format!("!{}", e)),
    };
    if !out_len.is_null() {
        *out_len = n;
    }
    ptr
}

/// 밖에서 불러온 모델로 교정
#[no_mangle]
pub unsafe extern "C" fn kvf_fix_custom(
    handle: i32,
    text: *const u16,
    len: i32,
    out_len: *mut i32,
) -> *mut u16 {
    let input = from_u16(text, len);
    let (ptr, n) = match tiers::custom(handle as u32) {
        Some(model) => {
            let learn = learn::snapshot();
            let t0 = Instant::now();
            let out = correct::fix(&model, &learn, &input);
            let micros = t0.elapsed().as_micros() as u64;
            to_u16(&info_line(&model, micros, out.changes.len(), &out.text))
        }
        None => to_u16(&format!("!없는 모델 손잡이: {}", handle)),
    };
    if !out_len.is_null() {
        *out_len = n;
    }
    ptr
}

/// 내장 모델 정보: `이름 \t 바이트 \t 단어수 \t 별칭수 \t 바이그램 \t 트라이그램 \t 번호`
#[no_mangle]
pub unsafe extern "C" fn kvf_model_info(tier: i32, out_len: *mut i32) -> *mut u16 {
    let (ptr, n) = match model_for(tier) {
        Ok(m) => to_u16(&m.info().to_line()),
        Err(e) => to_u16(&format!("!{}", e)),
    };
    if !out_len.is_null() {
        *out_len = n;
    }
    ptr
}

#[no_mangle]
pub unsafe extern "C" fn kvf_custom_info(handle: i32, out_len: *mut i32) -> *mut u16 {
    let (ptr, n) = match tiers::custom(handle as u32) {
        Some(m) => to_u16(&m.info().to_line()),
        None => to_u16("!"),
    };
    if !out_len.is_null() {
        *out_len = n;
    }
    ptr
}

/// .kvf 바이트를 등록한다. 1 이상 = 손잡이, 0 = 실패
#[no_mangle]
pub unsafe extern "C" fn kvf_custom_load(data: *const u8, len: i32) -> i32 {
    if data.is_null() || len <= 0 {
        return 0;
    }
    let bytes = slice::from_raw_parts(data, len as usize);
    match tiers::load_custom(bytes) {
        Ok(h) => h as i32,
        Err(_) => 0,
    }
}

#[no_mangle]
pub extern "C" fn kvf_custom_free(handle: i32) -> i32 {
    if tiers::free_custom(handle as u32) {
        1
    } else {
        0
    }
}

/// 자가학습: 오인 → 바른말
#[no_mangle]
pub unsafe extern "C" fn kvf_learn(
    wrong: *const u16,
    wrong_len: i32,
    right: *const u16,
    right_len: i32,
) -> i32 {
    let w = from_u16(wrong, wrong_len);
    let r = from_u16(right, right_len);
    match learn::table().lock() {
        Ok(mut t) => {
            if t.add(&w, &r) {
                1
            } else {
                0
            }
        }
        Err(_) => 0,
    }
}

/// 자가학습: 사용자가 고친 문장 전체에서 배운다. 배운 것(짝 + 그대로 두기) 수를 돌려준다.
#[no_mangle]
pub unsafe extern "C" fn kvf_learn_revision(
    raw: *const u16,
    raw_len: i32,
    edited: *const u16,
    edited_len: i32,
) -> i32 {
    let a = from_u16(raw, raw_len);
    let b = from_u16(edited, edited_len);
    match learn::table().lock() {
        Ok(mut t) => t.learn_revision(&a, &b) as i32,
        Err(_) => 0,
    }
}

/// 자가학습(엔진 출력까지 함께) — 원문과 같은데 엔진이 바꾼 낱말은 "그대로 두기"로 기억한다
#[no_mangle]
pub unsafe extern "C" fn kvf_learn_revision_fixed(
    raw: *const u16,
    raw_len: i32,
    fixed: *const u16,
    fixed_len: i32,
    edited: *const u16,
    edited_len: i32,
) -> i32 {
    let a = from_u16(raw, raw_len);
    let f = from_u16(fixed, fixed_len);
    let b = from_u16(edited, edited_len);
    match learn::table().lock() {
        Ok(mut t) => t.learn_revision_against(&a, Some(&f), &b) as i32,
        Err(_) => 0,
    }
}

/// "이 낱말은 그대로 두기" — 새로 기억했으면 1
#[no_mangle]
pub unsafe extern "C" fn kvf_learn_keep(word: *const u16, len: i32) -> i32 {
    let w = from_u16(word, len);
    match learn::table().lock() {
        Ok(mut t) => {
            if t.keep_word(&w) {
                1
            } else {
                0
            }
        }
        Err(_) => 0,
    }
}

#[no_mangle]
pub extern "C" fn kvf_learn_keep_count() -> i32 {
    learn::table().lock().map(|t| t.keep_len() as i32).unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn kvf_learn_count() -> i32 {
    learn::table().lock().map(|t| t.len() as i32).unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn kvf_learn_clear() -> i32 {
    match learn::table().lock() {
        Ok(mut t) => {
            t.clear();
            1
        }
        Err(_) => 0,
    }
}

#[no_mangle]
pub unsafe extern "C" fn kvf_learn_save_path(path: *const u16, len: i32) -> i32 {
    let p = from_u16(path, len);
    let table = learn::snapshot();
    match table.save(&p) {
        Ok(n) => n as i32,
        Err(_) => -1,
    }
}

#[no_mangle]
pub unsafe extern "C" fn kvf_learn_load_path(path: *const u16, len: i32) -> i32 {
    let p = from_u16(path, len);
    match learn::table().lock() {
        Ok(mut t) => match t.load(&p) {
            Ok(n) => n as i32,
            Err(_) => -1,
        },
        Err(_) => -1,
    }
}

#[no_mangle]
pub unsafe extern "C" fn kvf_free16(ptr: *mut u16, len: i32) {
    if ptr.is_null() {
        return;
    }
    drop(Vec::from_raw_parts(ptr, len.max(0) as usize, len.max(0) as usize));
}
