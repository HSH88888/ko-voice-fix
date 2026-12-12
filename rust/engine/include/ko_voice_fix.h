/* ko-voice-fix 엔진 — Rust 가 내보내는 C 함수 (jni_shim.c 가 부른다)
 *
 * 글자는 UTF-16 으로 넘긴다: 한글·이모지가 깨지지 않고, Java String 과 바로 맞물린다.
 * 돌려받은 문자열은 반드시 kvf_free16 으로 푼다.
 */
#ifndef KO_VOICE_FIX_H
#define KO_VOICE_FIX_H
#include <stdint.h>
#include <stddef.h>

/* 버전 (1.0.0 → 10000) */
int32_t kvf_version(void);

/* 교정 결과만. 모델 번호 1=100KB 2=200KB 3=1MB 4=2MB */
uint16_t *kvf_fix(int32_t tier, const uint16_t *text, int32_t len, int32_t *out_len);

/* 교정 결과 + 걸린 시간 + 바뀐 곳 수 + 모델 크기
 * "µs \t 바뀐곳 \t 모델바이트 \t 고친 글" */
uint16_t *kvf_fix_info(int32_t tier, const uint16_t *text, int32_t len, int32_t *out_len);

/* 밖에서 불러온 .kvf 로 교정 (같은 형식의 문자열) */
uint16_t *kvf_fix_custom(int32_t handle, const uint16_t *text, int32_t len, int32_t *out_len);

/* 모델 정보: "이름 \t 바이트 \t 단어수 \t 별칭수 \t 바이그램 \t 트라이그램 \t 번호" */
uint16_t *kvf_model_info(int32_t tier, int32_t *out_len);
uint16_t *kvf_custom_info(int32_t handle, int32_t *out_len);

/* .kvf 바이트 등록 → 1 이상 손잡이, 0 = 실패 */
int32_t kvf_custom_load(const uint8_t *data, int32_t len);
int32_t kvf_custom_free(int32_t handle);

/* 자가학습 */
int32_t kvf_learn(const uint16_t *wrong, int32_t wrong_len, const uint16_t *right, int32_t right_len);
int32_t kvf_learn_revision(const uint16_t *raw, int32_t raw_len, const uint16_t *edited, int32_t edited_len);
int32_t kvf_learn_revision_fixed(const uint16_t *raw, int32_t raw_len,
                                 const uint16_t *fixed, int32_t fixed_len,
                                 const uint16_t *edited, int32_t edited_len);
int32_t kvf_learn_keep(const uint16_t *word, int32_t len);
int32_t kvf_learn_keep_count(void);
int32_t kvf_learn_count(void);
int32_t kvf_learn_clear(void);
int32_t kvf_learn_save_path(const uint16_t *path, int32_t len);
int32_t kvf_learn_load_path(const uint16_t *path, int32_t len);

void kvf_free16(uint16_t *ptr, int32_t len);

#endif
