package com.hsh.kovoicefix

/**
 * Rust 엔진(libkvf.so)과의 JNI 다리.
 *
 * 글자는 UTF-16 으로 오간다 (한글·이모지 안전).
 * 엔진이 없는 CPU 에서는 [available] 이 false 가 되고, 화면은 그 사실을 알려 준다.
 */
object NativeVoiceFix {

    val available: Boolean = try {
        System.loadLibrary("kvf")
        true
    } catch (t: Throwable) {
        false
    }

    /** 1.0.0 → 10000 */
    external fun version(): Int

    /** 모델 번호(1=100KB 2=200KB 3=1MB 4=2MB)로 교정한 글 */
    external fun fix(tier: Int, text: String): String

    /** "µs \t 바뀐곳 \t 모델바이트 \t 고친 글" */
    external fun fixInfo(tier: Int, text: String): String

    /** 밖에서 불러온 모델(손잡이)로 교정 — 같은 형식 */
    external fun fixCustom(handle: Int, text: String): String

    /** "이름 \t 바이트 \t 단어수 \t 별칭수 \t 바이그램 \t 트라이그램 \t 번호" */
    external fun modelInfo(tier: Int): String

    external fun customInfo(handle: Int): String

    /** .kvf 바이트 → 손잡이 (0 = 실패) */
    external fun loadModel(data: ByteArray): Int

    external fun freeModel(handle: Int): Boolean

    external fun learn(wrong: String, correct: String): Boolean

    /** 고친 문장 전체에서 배운다 — 배운 짝 수 */
    external fun learnRevision(raw: String, edited: String): Int

    /** 엔진 출력까지 함께 보고 배운다 — 되돌린 낱말은 "그대로 두기"로 기억한다 */
    external fun learnRevisionAgainst(raw: String, fixed: String, edited: String): Int

    /** "이 낱말은 그대로 두기" */
    external fun keepWord(word: String): Boolean

    external fun learnCount(): Int

    external fun learnClear(): Int

    external fun learnSave(path: String): Int

    external fun learnLoad(path: String): Int
}
