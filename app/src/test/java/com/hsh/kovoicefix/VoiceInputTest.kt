package com.hsh.kovoicefix

import android.os.Bundle
import android.os.Looper
import android.speech.RecognitionListener
import android.speech.RecognizerIntent
import android.speech.SpeechRecognizer
import androidx.test.core.app.ApplicationProvider
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotSame
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.shadow.api.Shadow
import org.robolectric.shadows.ShadowSpeechRecognizer
import org.robolectric.util.ReflectionHelpers
import java.time.Duration

/**
 * 1.0.3 연속 음성인식 — 가상 폰(Robolectric)의 음성 인식기를 붙잡고
 * "한 문장이 끝나도 계속 듣는가 / 쌓이는가 / Stop 에서 전체를 넘기는가"를 확인한다.
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34])
class VoiceInputTest {

    private class Recorder {
        val partials = mutableListOf<String>()
        val finals = mutableListOf<String>()
        val states = mutableListOf<Boolean>()
        val errors = mutableListOf<String>()
    }

    private fun voice(rec: Recorder) = VoiceInput(
        context = ApplicationProvider.getApplicationContext(),
        onPartial = { rec.partials += it },
        onFinal = { rec.finals += it },
        onState = { rec.states += it },
        onError = { rec.errors += it },
    )

    private fun results(vararg texts: String): Bundle = Bundle().apply {
        putStringArrayList(SpeechRecognizer.RESULTS_RECOGNITION, ArrayList(texts.toList()))
    }

    /**
     * 가장 최근에 만든 음성 인식기 — 재시작하면 새로 만들어질 수 있으니 그때마다 다시 얻는다.
     *
     * Robolectric 4.13 의 ShadowSpeechRecognizer 는 API 34 에서 setRecognitionListener 를
     * 가로채지 못해(state.recognitionListener 가 비어 있다) 리스너를 직접 붙여 준다.
     */
    private fun latest(voice: VoiceInput): ShadowSpeechRecognizer {
        val shadow = Shadow.extract<ShadowSpeechRecognizer>(ShadowSpeechRecognizer.getLatestSpeechRecognizer())
        val state = ReflectionHelpers.getField<Any>(shadow, "state")
        val listener = ReflectionHelpers.getField<RecognitionListener>(voice, "listener")
        ReflectionHelpers.setField(state, "recognitionListener", listener)
        return shadow
    }

    /** 150ms 뒤 다시 듣기까지 기다린다 */
    private fun waitRestart() {
        shadowOf(Looper.getMainLooper()).idleFor(Duration.ofMillis(400))
    }

    @Test
    fun keeps_listening_and_accumulates_until_stop() {
        val rec = Recorder()
        val v = voice(rec)
        v.start()
        assertTrue(v.running)
        assertEquals(listOf(true), rec.states)

        val shadow = latest(v)
        val firstIntent = shadow.lastRecognizerIntent
        assertEquals("ko-KR", firstIntent.getStringExtra(RecognizerIntent.EXTRA_LANGUAGE))
        assertTrue(firstIntent.getBooleanExtra(RecognizerIntent.EXTRA_PARTIAL_RESULTS, false))

        shadow.triggerOnPartialResults(results("안녕하세요"))
        assertEquals("안녕하세요", rec.partials.last())

        // 첫 문장이 확정돼도 멈추지 않는다
        shadow.triggerOnResults(results("안녕하세요"))
        assertTrue("한 문장이 끝났다고 듣기를 멈췄습니다", v.running)
        assertEquals("듣기 상태가 꺼졌다 켜졌습니다", listOf(true), rec.states)

        // 잠깐 뒤 스스로 다시 듣기 시작한다
        waitRestart()
        assertNotSame("다시 듣기를 시작하지 않았습니다", firstIntent, shadow.lastRecognizerIntent)

        shadow.triggerOnPartialResults(results("반갑습니다"))
        assertEquals("안녕하세요 반갑습니다", rec.partials.last())

        shadow.triggerOnResults(results("반갑습니다"))
        waitRestart()

        // Stop — 쌓인 말 전체를 최종 결과로 넘긴다
        v.finish()
        shadow.triggerOnResults(results("반갑습니다"))
        assertFalse(v.running)
        assertEquals(listOf("안녕하세요 반갑습니다"), rec.finals)
        assertEquals(listOf(true, false), rec.states)
    }

    @Test
    fun silence_timeout_restarts_instead_of_stopping() {
        val rec = Recorder()
        val v = voice(rec)
        v.start()
        val shadow = latest(v)
        val firstIntent = shadow.lastRecognizerIntent

        shadow.triggerOnError(SpeechRecognizer.ERROR_SPEECH_TIMEOUT)
        assertTrue("조용했다고 듣기를 멈췄습니다", v.running)
        assertTrue("조용했다는 이유로 안내를 띄웠습니다: ${rec.errors}", rec.errors.isEmpty())

        waitRestart()
        assertNotSame("다시 듣기를 시작하지 않았습니다", firstIntent, shadow.lastRecognizerIntent)

        shadow.triggerOnError(SpeechRecognizer.ERROR_NO_MATCH)
        assertTrue(v.running)
        waitRestart()
        assertTrue(v.running)

        v.stop()
        assertFalse(v.running)
        assertTrue("stop() 은 최종 결과를 넘기지 않습니다", rec.finals.isEmpty())
    }

    @Test
    fun heard_partial_survives_a_silence_timeout() {
        val rec = Recorder()
        val v = voice(rec)
        v.start()
        val shadow = latest(v)

        shadow.triggerOnPartialResults(results("회의는 세 시에"))
        shadow.triggerOnError(SpeechRecognizer.ERROR_NO_MATCH)
        waitRestart()

        // 들리던 말이 쌓여 화면에 남는다
        assertEquals("회의는 세 시에", rec.partials.last())

        v.finish()
        shadow.triggerOnResults(results())
        assertEquals(listOf("회의는 세 시에"), rec.finals)
    }

    @Test
    fun fatal_error_stops_but_keeps_what_was_heard() {
        val rec = Recorder()
        val v = voice(rec)
        v.start()
        val shadow = latest(v)

        shadow.triggerOnResults(results("첫 문장입니다"))
        waitRestart()

        shadow.triggerOnError(SpeechRecognizer.ERROR_NETWORK)
        assertFalse("이어 들을 수 없는 오류인데 듣고 있습니다", v.running)
        assertEquals(listOf("첫 문장입니다"), rec.finals)
        assertTrue(rec.errors.single().contains("인터넷"))
        assertEquals(listOf(true, false), rec.states)
    }

    @Test
    fun new_session_starts_clean() {
        val rec = Recorder()
        val v = voice(rec)
        v.start()
        val shadow = latest(v)
        shadow.triggerOnResults(results("첫 번째"))
        waitRestart()
        v.finish()
        shadow.triggerOnResults(results())
        assertEquals(listOf("첫 번째"), rec.finals)

        rec.finals.clear()
        v.start()
        val second = latest(v)
        second.triggerOnResults(results("두 번째"))
        waitRestart()
        second.triggerOnResults(results("두 번째"))
        v.finish()
        second.triggerOnResults(results())
        assertEquals("새 세션은 앞 세션의 말을 물고 오면 안 됩니다", listOf("두 번째"), rec.finals)
    }
}
