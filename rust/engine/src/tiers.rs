//! 내장 모델 4종(100KB·200KB·1MB·2MB)과 밖에서 불러온 모델 관리.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use crate::model::Model;

pub const TIER_100K: u16 = 1;
pub const TIER_200K: u16 = 2;
pub const TIER_1M: u16 = 3;
pub const TIER_2M: u16 = 4;
pub const TIERS: [u16; 4] = [TIER_100K, TIER_200K, TIER_1M, TIER_2M];

#[cfg(feature = "bundled")]
mod bytes {
    pub static KV100: &[u8] = include_bytes!("../assets/kvf_100k.kvf");
    pub static KV200: &[u8] = include_bytes!("../assets/kvf_200k.kvf");
    pub static KV1M: &[u8] = include_bytes!("../assets/kvf_1m.kvf");
    pub static KV2M: &[u8] = include_bytes!("../assets/kvf_2m.kvf");
}

#[cfg(not(feature = "bundled"))]
mod bytes {
    pub static KV100: &[u8] = &[];
    pub static KV200: &[u8] = &[];
    pub static KV1M: &[u8] = &[];
    pub static KV2M: &[u8] = &[];
}

pub fn raw_bytes(tier: u16) -> &'static [u8] {
    match tier {
        TIER_100K => bytes::KV100,
        TIER_200K => bytes::KV200,
        TIER_1M => bytes::KV1M,
        TIER_2M => bytes::KV2M,
        _ => &[],
    }
}

/// 크기 이름
pub fn label(tier: u16) -> &'static str {
    match tier {
        TIER_100K => "100KB",
        TIER_200K => "200KB",
        TIER_1M => "1MB",
        TIER_2M => "2MB",
        _ => "?",
    }
}

type Cache = Mutex<HashMap<u16, Arc<Model>>>;

static BUILTIN: OnceLock<Cache> = OnceLock::new();
static CUSTOM: OnceLock<Mutex<HashMap<u32, Arc<Model>>>> = OnceLock::new();
static NEXT_HANDLE: OnceLock<Mutex<u32>> = OnceLock::new();

fn builtin_cache() -> &'static Cache {
    BUILTIN.get_or_init(|| Mutex::new(HashMap::new()))
}

fn custom_cache() -> &'static Mutex<HashMap<u32, Arc<Model>>> {
    CUSTOM.get_or_init(|| Mutex::new(HashMap::new()))
}

/// 내장 모델 (처음 한 번만 풀고 그다음은 나눠 쓴다)
pub fn builtin(tier: u16) -> Result<Arc<Model>, String> {
    {
        let cache = builtin_cache();
        let guard = cache.lock().map_err(|_| "모델 잠금 실패")?;
        if let Some(m) = guard.get(&tier) {
            return Ok(Arc::clone(m));
        }
    }
    let data = raw_bytes(tier);
    if data.is_empty() {
        return Err(format!("내장 모델({})이 없습니다", label(tier)));
    }
    let model = Arc::new(Model::from_bytes(data)?);
    let mut guard = builtin_cache().lock().map_err(|_| "모델 잠금 실패")?;
    guard.insert(tier, Arc::clone(&model));
    Ok(model)
}

/// 밖에서 온 .kvf 를 등록하고 손잡이(1 이상)를 돌려준다.
pub fn load_custom(data: &[u8]) -> Result<u32, String> {
    let model = Arc::new(Model::from_bytes(data)?);
    let mut h = NEXT_HANDLE
        .get_or_init(|| Mutex::new(100))
        .lock()
        .map_err(|_| "손잡이 잠금 실패")?;
    let handle = *h;
    *h += 1;
    custom_cache()
        .lock()
        .map_err(|_| "모델 잠금 실패")?
        .insert(handle, model);
    Ok(handle)
}

pub fn custom(handle: u32) -> Option<Arc<Model>> {
    custom_cache().lock().ok()?.get(&handle).map(Arc::clone)
}

pub fn free_custom(handle: u32) -> bool {
    custom_cache()
        .lock()
        .map(|mut m| m.remove(&handle).is_some())
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_four_builtin_models_load() {
        for t in TIERS {
            let m = builtin(t).expect("내장 모델");
            assert!(m.info().words > 0);
        }
    }

    #[test]
    fn custom_roundtrip() {
        let data = raw_bytes(TIER_100K);
        let h = load_custom(data).unwrap();
        assert!(custom(h).is_some());
        assert!(free_custom(h));
        assert!(custom(h).is_none());
    }
}
