package com.hsh.kovoicefix

import android.content.Context
import android.content.Intent
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.speech.RecognitionListener
import android.speech.RecognizerIntent
import android.speech.SpeechRecognizer

/**
 * 마이크로 말하기 — 화면을 띄우지 않고(팝업 창 없이) 구글 음성을 그 자리에서 받아 적는다.
 *
 *  · 마이크를 한 번 누르면 듣기 시작 — 1.0.3 부터는 **멈출 때까지 계속 듣는다**
 *      - 한 문장을 알아들으면(onResults) 곧바로 다시 듣기 시작한다
 *      - 잠깐 조용해서 인식기가 끝내도(ERROR_NO_MATCH / ERROR_SPEECH_TIMEOUT) 150ms 뒤 다시 듣는다
 *      - 알아들은 문장은 [committed] 에 차곡차곡 쌓인다 — 앞에서 말한 문장이 지워지지 않는다
 *  · 다시 누르면(Stop) 듣기를 멈추고, 그때까지 쌓인 말 **전체**를 최종 결과로 넘긴다
 *  · 듣는 동안 [onPartial] 로 "지금까지 쌓인 말 + 지금 말하는 토막"이 실시간으로 들어온다
 *  · 마이크 권한·인터넷·인식기 고장처럼 이어 들을 수 없는 오류에서만 스스로 멈춘다
 *
 * 인식기가 없는 폰이면 [available] 이 false — 부르는 쪽에서 안내 문구를 띄운다.
 */
class VoiceInput(
    private val context: Context,
    /** 듣는 중 들리는 말 (말하는 대로 바로) — 쌓인 앞 문장 + 지금 토막 */
    private val onPartial: (String) -> Unit,
    /** 최종으로 알아들은 말 — Stop 을 눌렀을 때 쌓인 말 전체 */
    private val onFinal: (String) -> Unit,
    /** 듣기 시작(true) / 끝(false) */
    private val onState: (listening: Boolean) -> Unit,
    /** 사람에게 보여 줄 짧은 안내 — 없으면 빈 문자열 */
    private val onError: (String) -> Unit,
) {
    private companion object {
        /** 한 토막이 끝난 뒤 다시 듣기까지 쉬는 시간 */
        const val RESTART_DELAY_MS = 150L

        /** 아무 말도 못 들은 채 끝난 뒤 — 다시 듣기까지의 최대 쉼 (배터리·마이크를 아낀다) */
        const val MAX_RESTART_DELAY_MS = 1200L

        /** Stop 을 눌렀는데 최종 결과가 끝내 오지 않는 폰을 위한 안전장치 */
        const val STOP_FALLBACK_MS = 3000L
    }

    private var recognizer: SpeechRecognizer? = null
    private val mainHandler = Handler(Looper.getMainLooper())
    private var restartTask: Runnable? = null
    private var stopFallbackTask: Runnable? = null

    private var startedAt = 0L
    private var heardSpeech = false
    /** 아무 말도 못 듣고 끝난 횟수 — 다시 들을 때마다 조금씩 더 쉰다 */
    private var silentFails = 0
    /** 이번 토막에서 들리는 말 */
    private var lastPartial = ""
    /** 이번 듣기 세션에서 확정된 앞 문장들 */
    private var committed = ""
    private var userStopped = false
    /** Stop 을 누르기 전까지는 계속 듣는다 */
    private var keepListening = false

    /** 듣는 중인지 */
    var running = false
        private set

    /** 이 폰에 구글 음성 인식이 있는지 */
    val available: Boolean
        get() = runCatching { SpeechRecognizer.isRecognitionAvailable(context) }.getOrDefault(false)

    /** 마이크 누르기 — 듣는 중이면 멈추고, 아니면 듣기 시작 */
    fun toggle() {
        if (running) finish() else start()
    }

    /** 듣기 시작 — 새 세션이므로 쌓인 말은 비운다 */
    fun start() {
        if (running) return
        cancelTasks()
        committed = ""
        lastPartial = ""
        userStopped = false
        silentFails = 0
        keepListening = true
        begin()
    }

    private fun begin() {
        val r = recognizer ?: newRecognizer()
        if (r == null) {
            fail("음성 인식을 시작하지 못했습니다 — 아래 칸에 직접 입력하세요")
            return
        }
        listen(r)
    }

    private fun newRecognizer(): SpeechRecognizer? {
        val r = try {
            SpeechRecognizer.createSpeechRecognizer(context)
        } catch (t: Throwable) {
            return null
        }
        r.setRecognitionListener(listener)
        recognizer = r
        return r
    }

    /** 한 토막 듣기 시작 — 계속 듣는 동안에는 같은 인식기를 다시 쓴다 */
    private fun listen(r: SpeechRecognizer) {
        cancelRestart()
        heardSpeech = false
        startedAt = SystemClock.elapsedRealtime()
        lastPartial = ""
        setRunning(true)
        try {
            r.startListening(intent())
        } catch (t: Throwable) {
            // 인식기가 이미 죽었으면 새로 만들어 한 번 더 해 본다
            release()
            val fresh = newRecognizer()
            if (fresh == null) {
                fail("음성 인식을 시작하지 못했습니다 — 아래 칸에 직접 입력하세요")
                return
            }
            try {
                fresh.startListening(intent())
            } catch (t2: Throwable) {
                fail("음성 인식을 시작하지 못했습니다 — 아래 칸에 직접 입력하세요")
            }
        }
    }

    private fun intent(): Intent = Intent(RecognizerIntent.ACTION_RECOGNIZE_SPEECH).apply {
        putExtra(RecognizerIntent.EXTRA_LANGUAGE_MODEL, RecognizerIntent.LANGUAGE_MODEL_FREE_FORM)
        putExtra(RecognizerIntent.EXTRA_LANGUAGE, "ko-KR")
        putExtra(RecognizerIntent.EXTRA_MAX_RESULTS, 5)
        putExtra(RecognizerIntent.EXTRA_PARTIAL_RESULTS, true)
        putExtra(RecognizerIntent.EXTRA_CALLING_PACKAGE, context.packageName)
        // 말을 멈추고 이만큼 조용하면 한 토막이 끝난다 — 끝나면 바로 다시 듣는다
        putExtra(RecognizerIntent.EXTRA_SPEECH_INPUT_COMPLETE_SILENCE_LENGTH_MILLIS, 2000L)
        putExtra(RecognizerIntent.EXTRA_SPEECH_INPUT_POSSIBLY_COMPLETE_SILENCE_LENGTH_MILLIS, 2000L)
    }

    private val listener = object : RecognitionListener {
        override fun onReadyForSpeech(params: Bundle?) {
            setRunning(true)
        }

        override fun onBeginningOfSpeech() {
            heardSpeech = true
            silentFails = 0
        }

        override fun onRmsChanged(rmsdB: Float) {}
        override fun onBufferReceived(buffer: ByteArray?) {}
        override fun onEndOfSpeech() {}

        override fun onError(error: Int) {
            if (!running) return
            val quick = SystemClock.elapsedRealtime() - startedAt < 1200
            val noMatch = error == SpeechRecognizer.ERROR_NO_MATCH ||
                error == SpeechRecognizer.ERROR_SPEECH_TIMEOUT

            if (userStopped) {
                // 멈춘 뒤 마지막 토막의 확정 결과를 못 받았으면, 들리던 말로 마무리한다
                commit(lastPartial)
                finishUp()
                return
            }
            if (noMatch) {
                // 조용해서 끝났을 뿐이다 — 들리던 말은 버리지 않고 쌓아 두고 다시 듣는다
                commit(lastPartial)
                if (!keepListening) {
                    finishUp()
                    return
                }
                if (quick && !heardSpeech) silentFails++ else silentFails = 0
                scheduleRestart()
                return
            }
            // 이어 들을 수 없는 오류 — 쌓인 말은 살리고 멈춘다
            fail(errorMessage(error))
        }

        override fun onResults(results: Bundle?) {
            if (!running) return
            val list = results?.getStringArrayList(SpeechRecognizer.RESULTS_RECOGNITION).orEmpty()
            val text = list.firstOrNull { it.isNotBlank() }?.trim() ?: lastPartial.trim()
            commit(text)
            silentFails = 0
            if (!keepListening || userStopped) {
                finishUp()
            } else {
                scheduleRestart()
            }
        }

        override fun onPartialResults(partialResults: Bundle?) {
            val t = partialResults?.getStringArrayList(SpeechRecognizer.RESULTS_RECOGNITION)
                ?.firstOrNull { it.isNotBlank() }?.trim().orEmpty()
            if (t.isNotEmpty()) {
                lastPartial = t
                silentFails = 0
                onPartial(join(committed, t))
            }
        }

        override fun onEvent(eventType: Int, params: Bundle?) {}
    }

    /** 다시 눌렀을 때 — 듣기를 멈추고, 그때까지 쌓인 말 전체를 확정 */
    fun finish() {
        if (!running) return
        userStopped = true
        keepListening = false
        cancelRestart()
        armStopFallback()
        try {
            recognizer?.stopListening()
        } catch (t: Throwable) {
            commit(lastPartial)
            finishUp()
        }
    }

    /** 화면을 떠날 때 — 듣기를 취소 (확정 결과를 넘기지 않는다) */
    fun stop() {
        userStopped = true
        keepListening = false
        committed = ""
        lastPartial = ""
        end()
    }

    // ── 이어 듣기 ────────────────────────────────────────────────────────

    /** 한 토막이 끝났으니 잠깐 쉬었다가 다시 듣는다 */
    private fun scheduleRestart() {
        cancelRestart()
        if (!keepListening || userStopped) return
        val delay = if (silentFails <= 0) {
            RESTART_DELAY_MS
        } else {
            (RESTART_DELAY_MS shl silentFails.coerceAtMost(3)).coerceAtMost(MAX_RESTART_DELAY_MS)
        }
        val task = Runnable {
            restartTask = null
            if (!keepListening || userStopped || !running) return@Runnable
            begin()
        }
        restartTask = task
        mainHandler.postDelayed(task, delay)
    }

    /** Stop 뒤 최종 결과가 오지 않는 폰을 위한 안전장치 */
    private fun armStopFallback() {
        cancelStopFallback()
        val task = Runnable {
            stopFallbackTask = null
            if (running) {
                commit(lastPartial)
                finishUp()
            }
        }
        stopFallbackTask = task
        mainHandler.postDelayed(task, STOP_FALLBACK_MS)
    }

    private fun cancelRestart() {
        restartTask?.let { mainHandler.removeCallbacks(it) }
        restartTask = null
    }

    private fun cancelStopFallback() {
        stopFallbackTask?.let { mainHandler.removeCallbacks(it) }
        stopFallbackTask = null
    }

    private fun cancelTasks() {
        cancelRestart()
        cancelStopFallback()
    }

    // ── 결과 모으기 ──────────────────────────────────────────────────────

    /** 알아들은 토막을 쌓는다 — 이미 들어간 말을 두 번 쌓지 않는다 */
    private fun commit(segment: String) {
        val t = segment.trim()
        lastPartial = ""
        if (t.isEmpty()) return
        committed = when {
            committed.isEmpty() -> t
            committed == t || committed.endsWith(t) -> return
            else -> "${committed} ${t}"
        }
        onPartial(committed)
    }

    private fun join(head: String, tail: String): String = when {
        head.isEmpty() -> tail
        tail.isEmpty() -> head
        else -> "$head $tail"
    }

    private fun errorMessage(error: Int): String = when (error) {
        SpeechRecognizer.ERROR_INSUFFICIENT_PERMISSIONS -> "마이크 권한이 필요합니다"
        SpeechRecognizer.ERROR_NETWORK,
        SpeechRecognizer.ERROR_NETWORK_TIMEOUT ->
            "인터넷에 연결되어 있지 않습니다 — 구글 음성 인식은 인터넷이 필요합니다"
        SpeechRecognizer.ERROR_RECOGNIZER_BUSY -> "인식기가 바쁩니다 — 잠시 뒤에 다시 눌러 주세요"
        SpeechRecognizer.ERROR_AUDIO -> "마이크 소리를 받지 못했습니다"
        else -> "목소리를 듣지 못했습니다 — 다시 눌러 말해 보세요"
    }

    private fun finishUp() {
        val text = committed.trim()
        committed = ""
        lastPartial = ""
        end()
        if (text.isNotEmpty()) onFinal(text)
    }

    private fun fail(message: String) {
        // 이어 들을 수 없는 오류 — 그때까지 쌓인 말은 잃지 않는다
        val text = committed.trim()
        committed = ""
        lastPartial = ""
        end()
        if (text.isNotEmpty()) onFinal(text)
        if (message.isNotBlank()) onError(message)
    }

    private fun setRunning(value: Boolean) {
        if (running == value) return
        running = value
        onState(value)
    }

    private fun end() {
        keepListening = false
        cancelTasks()
        setRunning(false)
        release()
    }

    private fun release() {
        val r = recognizer ?: return
        recognizer = null
        runCatching { r.cancel() }
        runCatching { r.destroy() }
    }
}
