package com.hsh.kovoicefix

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * 1.0.4 — 바뀐 낱말을 누르면 그 자리의 원문을 보여 주기 위한 정렬 시험.
 *
 * 낱말 하나짜리 교체, 여러 낱말이 한 낱말로 바뀌는 경우, 같은 낱말이 문장에 두 번 나오는
 * 경우, 원문에 없던 말이 끼어든 경우를 모두 확인한다. (Robolectric 없이 순수 JVM 시험)
 */
class DiffAlignTest {

    private fun pairs(raw: String, fixed: String): List<Pair<String, String>> =
        diffChanges(raw, fixed).map { it.original to it.fixed }

    @Test
    fun same_text_has_no_change() {
        assertTrue(diffChanges("오늘 회의는 세 시에 시작합니다", "오늘 회의는 세 시에 시작합니다").isEmpty())
        assertTrue(diffChanges("", "").isEmpty())
    }

    @Test
    fun single_word_replacement_keeps_its_original() {
        val raw = "회의록에 감사들 남겨 주세요"
        val fixed = "회의록에 감사를 남겨 주세요"
        assertEquals(listOf("감사들" to "감사를"), pairs(raw, fixed))
    }

    @Test
    fun two_separate_replacements_each_keep_their_own_original() {
        val raw = "감사들 드리고 추정되는 말씀도 드립니다"
        val fixed = "감사를 드리고 추천하는 말씀도 드립니다"
        assertEquals(
            listOf("감사들" to "감사를", "추정되는" to "추천하는"),
            pairs(raw, fixed),
        )
    }

    /** 사용자 사진의 문장 — 같은 `감사를`·`추천함` 이 여러 번 나와도 자리마다 제 원문을 갖는다 */
    @Test
    fun repeated_changed_words_map_to_their_own_positions() {
        val raw = "감사들 남기고 다시 감사들 남겼습니다 추정되는 부분과 또 추정되는 부분입니다"
        val fixed = "감사를 남기고 다시 감사를 남겼습니다 추천하는 부분과 또 추천하는 부분입니다"
        val changes = diffChanges(raw, fixed)

        assertEquals(
            listOf(
                "감사들" to "감사를",
                "감사들" to "감사를",
                "추정되는" to "추천하는",
                "추정되는" to "추천하는",
            ),
            changes.map { it.original to it.fixed },
        )
        // 글자 위치가 서로 겹치지 않고 앞에서 뒤로 간다
        changes.zipWithNext { a, b -> assertTrue("토막 위치가 겹칩니다: $a / $b", a.end <= b.start) }
        changes.forEach { assertTrue("위치가 비어 있습니다: $it", it.start in 0 until it.end) }
    }

    @Test
    fun multi_word_replacement_becomes_one_span() {
        val raw = "코 보이스 픽스 앱을 설치했습니다"
        val fixed = "ko-voice-fix 앱을 설치했습니다"
        assertEquals(listOf("코 보이스 픽스" to "ko-voice-fix"), pairs(raw, fixed))
    }

    @Test
    fun pure_insertion_has_no_original() {
        val raw = "러스트 모델로 만들어줘"
        val fixed = "러스트 LMM 모델로 만들어줘"
        val change = diffChanges(raw, fixed).single()
        assertEquals("", change.original)
        assertEquals("LMM", change.fixed)
        assertTrue(change.inserted)
        assertEquals("(원문에 없던 말)", change.originalText)
    }

    @Test
    fun removed_words_do_not_create_a_tappable_span() {
        val raw = "그 부분은 잠시 빼고 진행합니다"
        val fixed = "그 부분은 진행합니다"
        assertTrue("고친 글에 없는 말은 누를 수 없습니다", diffChanges(raw, fixed).isEmpty())
    }

    @Test
    fun parts_cover_the_whole_fixed_text_and_offsets_match() {
        val raw = "회의록에 감사들 남겨 주세요"
        val fixed = "회의록에 감사를 남겨 주세요"
        val layout = diffLayout(raw, fixed)
        assertEquals(fixed, layout.parts.joinToString(" ") { it.text })

        layout.parts.forEach { part ->
            assertTrue("낱말 위치가 어긋납니다: $part", part.end - part.start == part.text.length)
        }
        val change = layout.changes.single()
        val sliced = fixed.substring(change.start, change.end)
        assertEquals("감사를", sliced)
        assertEquals(change, layout.changeAt(change.start))
        assertEquals(change, layout.changeAt(change.end - 1))
        // 글자 오른쪽 절반을 누르면 다음 글자 위치가 오므로 한 칸 앞도 같은 토막이다
        assertEquals(change, layout.changeAt(change.end))
        assertNull(layout.changeAt(0))
    }

    @Test
    fun tapping_second_occurrence_gives_the_second_change() {
        val raw = "감사들 남기고 다시 감사들 남겼습니다"
        val fixed = "감사를 남기고 다시 감사를 남겼습니다"
        val layout = diffLayout(raw, fixed)
        assertEquals(2, layout.changes.size)
        val second = layout.changes[1]
        assertEquals(second, layout.changeAt(second.start))
        assertEquals("감사를", fixed.substring(second.start, second.end))
        val first = layout.changes[0]
        assertEquals("첫 번째 토막을 눌렀는데 다른 토막이 잡혔습니다", first, layout.changeAt(first.start))
        assertEquals("감사를", fixed.substring(first.start, first.end))
    }
}
