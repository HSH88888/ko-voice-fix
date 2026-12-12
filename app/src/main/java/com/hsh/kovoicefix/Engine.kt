package com.hsh.kovoicefix

/** 엔진을 감싸 쓰기 좋게 만든 층 — 화면은 여기만 본다. */

data class ModelInfo(
    val name: String,
    val bytes: Int,
    val words: Int,
    val aliases: Int,
    val bigrams: Int,
    val trigrams: Int,
    val tier: Int,
) {
    val sizeText: String get() = formatBytes(bytes)
    val perWordBytes: Int get() = if (words > 0) bytes / words else 0
}

data class FixResult(
    val text: String,
    val micros: Long,
    val changes: Int,
    val bytes: Int,
)

/** 용량 이름과 번호 */
enum class Tier(val id: Int, val label: String, val hint: String) {
    T100(1, "100KB", "가장 가볍다 · 흔한 말·핵심 오인 사전"),
    T200(2, "200KB", "가벼움 · 어미·조사 활용까지"),
    T1M(3, "1MB", "표준 · 긴 꼬리 어휘·깊은 문맥"),
    T2M(4, "2MB", "정확도 우선 · 5만+ 어휘"),
    ;

    companion object {
        fun byId(id: Int): Tier = entries.firstOrNull { it.id == id } ?: T100
    }
}

fun Int.comma(): String = String.format("%,d", this)

fun formatBytes(bytes: Int): String = when {
    bytes >= 1024 * 1024 -> String.format("%.2f MB", bytes / 1048576.0)
    bytes >= 1024 -> String.format("%.1f KB", bytes / 1024.0)
    else -> "$bytes B"
}

fun formatMicros(micros: Long): String = when {
    micros >= 1000 -> String.format("%.2f ms", micros / 1000.0)
    else -> "$micros µs"
}

object Engine {

    val available: Boolean get() = NativeVoiceFix.available

    fun version(): Int = if (available) NativeVoiceFix.version() else 0

    fun info(tier: Int): ModelInfo? = parseInfo(safe { NativeVoiceFix.modelInfo(tier) })

    fun customInfo(handle: Int): ModelInfo? = parseInfo(safe { NativeVoiceFix.customInfo(handle) })

    fun fix(tier: Int, text: String): FixResult? = parseFix(safe { NativeVoiceFix.fixInfo(tier, text) })

    fun fixCustom(handle: Int, text: String): FixResult? = parseFix(safe { NativeVoiceFix.fixCustom(handle, text) })

    fun loadModel(bytes: ByteArray): Int = safe { NativeVoiceFix.loadModel(bytes) } ?: 0

    fun freeModel(handle: Int) {
        safe { NativeVoiceFix.freeModel(handle) }
    }

    fun learn(wrong: String, correct: String): Boolean = safe { NativeVoiceFix.learn(wrong, correct) } == true

    fun learnRevision(raw: String, edited: String): Int = safe { NativeVoiceFix.learnRevision(raw, edited) } ?: 0

    /** 엔진이 바꾼 낱말을 사용자가 되돌린 경우까지 배운다 (그 낱말은 "그대로 두기"로 남는다) */
    fun learnRevision(raw: String, fixed: String, edited: String): Int =
        safe { NativeVoiceFix.learnRevisionAgainst(raw, fixed, edited) } ?: 0

    fun keepWord(word: String): Boolean = safe { NativeVoiceFix.keepWord(word) } == true

    fun learnCount(): Int = safe { NativeVoiceFix.learnCount() } ?: 0

    fun clearLearning() {
        safe { NativeVoiceFix.learnClear() }
    }

    fun loadLearning(path: String): Int = safe { NativeVoiceFix.learnLoad(path) } ?: -1

    fun saveLearning(path: String): Int = safe { NativeVoiceFix.learnSave(path) } ?: -1

    private fun <T> safe(block: () -> T): T? = try {
        if (available) block() else null
    } catch (t: Throwable) {
        null
    }

    private fun parseInfo(line: String?): ModelInfo? {
        if (line.isNullOrBlank() || line.startsWith("!")) return null
        val p = line.split('\t')
        if (p.size < 7) return null
        return ModelInfo(
            name = p[0],
            bytes = p[1].toIntOrNull() ?: return null,
            words = p[2].toIntOrNull() ?: 0,
            aliases = p[3].toIntOrNull() ?: 0,
            bigrams = p[4].toIntOrNull() ?: 0,
            trigrams = p[5].toIntOrNull() ?: 0,
            tier = p[6].toIntOrNull() ?: 0,
        )
    }

    private fun parseFix(line: String?): FixResult? {
        if (line.isNullOrBlank() || line.startsWith("!")) return null
        val p = line.split('\t', limit = 4)
        if (p.size < 4) return null
        return FixResult(
            micros = p[0].toLongOrNull() ?: 0L,
            changes = p[1].toIntOrNull() ?: 0,
            bytes = p[2].toIntOrNull() ?: 0,
            text = p[3],
        )
    }
}
