package com.hsh.kovoicefix

import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.test.assert
import androidx.compose.ui.test.assertCountEquals
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.click
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTouchInput
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/**
 * 1.0.4 — 강조된 낱말을 실제로 눌렀을 때 대화상자가 열리고,
 * 세 가지 답("잘 바꿨어요 / 원래 말이 맞아요 / 직접 고쳐서 기억")이
 * 그 자리의 원문으로 엔진 콜백에 전달되는지 가상 폰에서 확인한다.
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34], qualifiers = "ko-rKR-w411dp-h915dp-xxhdpi")
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class DiffTapTest {

    @get:Rule
    val rule = createComposeRule()

    private val raw = "감사들 남기고 다시 감사들 남겼습니다"
    private val fixed = "감사를 남기고 다시 감사를 남겼습니다"

    private val learned = mutableListOf<Pair<String, String>>()
    private val kept = mutableListOf<String>()

    private fun showDiff() {
        rule.setContent {
            KvfTheme {
                DiffText(
                    raw = raw,
                    fixed = fixed,
                    onLearnWord = { original, correct -> learned += original to correct },
                    onKeepWord = { original -> kept += original },
                )
            }
        }
    }

    /** 바뀐 첫 낱말(줄 맨 앞 `감사를`)을 누른다 */
    private fun tapFirstChangedWord() {
        rule.onNodeWithText(fixed).performTouchInput { click(Offset(20f, 20f)) }
    }

    @Test
    fun tapping_a_changed_word_opens_the_original() {
        showDiff()
        rule.onNodeWithText("바뀐 낱말을 누르면 바뀌기 전 원문을 볼 수 있습니다").assertIsDisplayed()

        tapFirstChangedWord()

        rule.onNodeWithText("바뀐 낱말").assertIsDisplayed()
        rule.onNodeWithText("원문 (바뀌기 전)").assertIsDisplayed()
        rule.onNodeWithText("교정 (바뀐 후)").assertIsDisplayed()
        rule.onNodeWithText("다음엔 어떻게 할까요?").assertIsDisplayed()
        rule.onAllNodesWithText("감사들").assertCountEquals(1)
        rule.onNodeWithText("감사를").assertIsDisplayed()
    }

    @Test
    fun approve_learns_this_correction() {
        showDiff()
        tapFirstChangedWord()
        rule.onNodeWithText("잘 바꿨어요 (기억)").performClick()

        assertEquals(listOf("감사들" to "감사를"), learned)
        assertEquals("대화상자가 닫혀야 합니다", 0, rule.onAllNodesWithText("바뀐 낱말").fetchSemanticsNodes().size)
    }

    @Test
    fun keep_remembers_the_original_word() {
        showDiff()
        tapFirstChangedWord()
        rule.onNodeWithText("원래 말이 맞아요 (유지)").performClick()

        assertEquals(listOf("감사들"), kept)
        assertEquals(0, rule.onAllNodesWithText("바뀐 낱말").fetchSemanticsNodes().size)
    }

    /**
     * "직접 고쳐서 기억" 은 글자 입력칸을 펼치는데, Robolectric 에서는 커서 깜박임이 계속
     * 프레임을 요청해 Compose 가 idle 로 떨어지지 않는다. 그래서 순수 로직 시험으로만 둔다.
     */
    @Test
    fun edit_action_is_offered_and_learns_the_typed_word() {
        rule.setContent {
            KvfTheme {
                WordFeedbackContent(
                    change = DiffChange(original = "감사들", fixed = "감사를"),
                    onLearn = { original, correct -> learned += original to correct },
                    onKeep = { original -> kept += original },
                )
            }
        }
        rule.mainClock.autoAdvance = false
        rule.mainClock.advanceTimeBy(100)
        rule.onNodeWithText("직접 고쳐서 기억").performClick()
        rule.mainClock.advanceTimeBy(100)

        // 교정이 그대로 채워져 있다
        rule.onNodeWithTag("kvf-word-edit").assert(hasText("감사를"))
        rule.onNodeWithText("이대로 기억").performClick()
        rule.mainClock.advanceTimeBy(100)

        assertEquals(listOf("감사들" to "감사를"), learned)
        assertEquals("유지 쪽은 부르지 않아야 합니다", emptyList<String>(), kept)
    }

    /** 두 번째로 나온 바뀐 낱말을 누르면 그 자리의 원문이 나온다 */
    @Test
    fun second_occurrence_carries_its_own_original() {
        val r = "감사들 남기고 다시 추정되는 낱말입니다"
        val f = "감사를 남기고 다시 추천하는 낱말입니다"
        rule.setContent {
            KvfTheme {
                DiffText(
                    raw = r,
                    fixed = f,
                    onLearnWord = { original, correct -> learned += original to correct },
                )
            }
        }
        // 두 번째 바뀐 낱말(추천하는)의 첫 글자 근처를 누른다
        val at = f.indexOf("추천하는") + 1
        rule.onNodeWithText(f).performTouchInput {
            click(Offset(width * at.toFloat() / f.length, 20f))
        }

        rule.onAllNodesWithText("추정되는").assertCountEquals(1)
        assertEquals("아직 아무것도 배우지 않아야 합니다", 0, learned.size)
    }
}
