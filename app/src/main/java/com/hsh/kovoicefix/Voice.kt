package com.hsh.kovoicefix

import android.content.Context
import android.content.Intent
import android.os.Bundle
import android.os.SystemClock
import android.speech.RecognitionListener
import android.speech.RecognizerIntent
import android.speech.SpeechRecognizer

/**
 * 마이크로 말하기 — 화면을 띄우지 않고(팝업 창 없이) 구글 음성을 그 자리에서 받아 적는다.
 *
 *  · 마이크를 한 번 누르면 듣기 시작 (버튼이 '듣는 중'으로 바뀜)
 *  · 다시 누르면 듣기를 멈추고, 그때까지 들은 말을 최종 결과로 확정
 *  · 말을 멈추고 조용하면 저절로 끝남 (폰의 인식기가 최종으로 정함)
 *  · 듣는 동안 [onPartial] 로 들리는 말이 실시간으로 들어온다 — 화면의 원문·교정이 말하는 대로 바뀐다
 *  · 시작하자마자(말하기 전) 오는 '알아들은 말 없음'은 안드로이드 인식기의 알려진 오류라 한 번 다시 듣는다
 *
 * 인식기가 없는 폰이면 [available] 이 false — 부르는 쪽에서 안내 문구를 띄운다.
 */
class VoiceInput(
    private val context: Context,
    /** 듣는 중 들리는 말 (말하는 대로 바로) */
    private val onPartial: (String) -> Unit,
    /** 최종으로 알아들은 말 */
    private val onFinal: (String) -> Unit,
    /** 듣기 시작(true) / 끝(false) */
    private val onState: (listening: Boolean) -> Unit,
    /** 사람에게 보여 줄 짧은 안내 — 없으면 빈 문자열 */
    private val onError: (String) -> Unit,
) {
    private var recognizer: SpeechRecognizer? = null

    private var startedAt = 0L
    private var heardSpeech = false
    private var retried = false
    private var lastPartial = ""
    private var userStopped = false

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

    /** 듣기 시작 */
    fun start() {
        if (running) return
        retried = false
        lastPartial = ""
        userStopped = false
        begin()
    }

    private fun begin() {
        release()
        heardSpeech = false
        startedAt = SystemClock.elapsedRealtime()
        val r = try {
            SpeechRecognizer.createSpeechRecognizer(context)
        } catch (t: Throwable) {
            fail("음성 인식을 시작하지 못했습니다 — 아래 칸에 직접 입력하세요")
            return
        }
        recognizer = r
        r.setRecognitionListener(object : RecognitionListener {
            override fun onReadyForSpeech(params: Bundle?) {
                running = true
                onState(true)
            }

            override fun onBeginningOfSpeech() {
                heardSpeech = true
            }

            override fun onRmsChanged(rmsdB: Float) {}
            override fun onBufferReceived(buffer: ByteArray?) {}
            override fun onEndOfSpeech() {}

            override fun onError(error: Int) {
                val quick = SystemClock.elapsedRealtime() - startedAt < 1200
                val noMatch = error == SpeechRecognizer.ERROR_NO_MATCH || error == SpeechRecognizer.ERROR_SPEECH_TIMEOUT
                // 말하기도 전에 바로 온 '알아들은 말 없음' — 한 번 다시 듣는다
                if (noMatch && quick && !heardSpeech && !retried && !userStopped) {
                    retried = true
                    begin()
                    return
                }
                // 다시 눌러 멈췄는데 들은 말(중간 결과)이 있으면 그걸로 확정
                if (userStopped && lastPartial.isNotBlank()) {
                    done(lastPartial)
                    return
                }
                if (userStopped) {
                    end()
                    return
                }
                fail(
                    when (error) {
                        SpeechRecognizer.ERROR_NO_MATCH,
                        SpeechRecognizer.ERROR_SPEECH_TIMEOUT -> "못 알아들었습니다 — 다시 눌러 말해 보세요"
                        SpeechRecognizer.ERROR_INSUFFICIENT_PERMISSIONS -> "마이크 권한이 필요합니다"
                        SpeechRecognizer.ERROR_NETWORK,
                        SpeechRecognizer.ERROR_NETWORK_TIMEOUT -> "인터넷에 연결되어 있지 않습니다 — 구글 음성 인식은 인터넷이 필요합니다"
                        SpeechRecognizer.ERROR_RECOGNIZER_BUSY -> "인식기가 바쁩니다 — 잠시 뒤에 다시 눌러 주세요"
                        SpeechRecognizer.ERROR_AUDIO -> "마이크 소리를 받지 못했습니다"
                        else -> "목소리를 듣지 못했습니다 — 다시 눌러 말해 보세요"
                    },
                )
            }

            override fun onResults(results: Bundle?) {
                val list = results?.getStringArrayList(SpeechRecognizer.RESULTS_RECOGNITION).orEmpty()
                val text = list.firstOrNull { it.isNotBlank() }?.trim() ?: lastPartial.trim()
                if (text.isNotEmpty()) {
                    done(text)
                } else if (userStopped) {
                    end()
                } else {
                    fail("못 알아들었습니다 — 다시 눌러 말해 보세요")
                }
            }

            override fun onPartialResults(partialResults: Bundle?) {
                val t = partialResults?.getStringArrayList(SpeechRecognizer.RESULTS_RECOGNITION)
                    ?.firstOrNull { it.isNotBlank() }?.trim().orEmpty()
                if (t.isNotEmpty()) {
                    lastPartial = t
                    onPartial(t)
                }
            }

            override fun onEvent(eventType: Int, params: Bundle?) {}
        })
        val intent = Intent(RecognizerIntent.ACTION_RECOGNIZE_SPEECH).apply {
            putExtra(RecognizerIntent.EXTRA_LANGUAGE_MODEL, RecognizerIntent.LANGUAGE_MODEL_FREE_FORM)
            putExtra(RecognizerIntent.EXTRA_LANGUAGE, "ko-KR")
            putExtra(RecognizerIntent.EXTRA_MAX_RESULTS, 5)
            putExtra(RecognizerIntent.EXTRA_PARTIAL_RESULTS, true)
            putExtra(RecognizerIntent.EXTRA_CALLING_PACKAGE, context.packageName)
            // 말을 멈추고 이만큼 조용하면 끝
            putExtra(RecognizerIntent.EXTRA_SPEECH_INPUT_COMPLETE_SILENCE_LENGTH_MILLIS, 2000L)
            putExtra(RecognizerIntent.EXTRA_SPEECH_INPUT_POSSIBLY_COMPLETE_SILENCE_LENGTH_MILLIS, 2000L)
        }
        try {
            running = true
            onState(true)
            r.startListening(intent)
        } catch (t: Throwable) {
            fail("음성 인식을 시작하지 못했습니다 — 아래 칸에 직접 입력하세요")
        }
    }

    /** 다시 눌렀을 때 — 듣기를 멈추고 확정 */
    fun finish() {
        if (!running) return
        userStopped = true
        try {
            recognizer?.stopListening()
        } catch (t: Throwable) {
            if (lastPartial.isNotBlank()) done(lastPartial) else end()
        }
    }

    private fun done(text: String) {
        end()
        onFinal(text)
    }

    private fun fail(message: String) {
        end()
        if (message.isNotBlank()) onError(message)
    }

    private fun end() {
        val was = running
        running = false
        release()
        if (was) onState(false)
    }

    /** 화면을 떠날 때 — 듣기를 취소 */
    fun stop() {
        userStopped = true
        end()
    }

    private fun release() {
        val r = recognizer ?: return
        recognizer = null
        runCatching { r.cancel() }
        runCatching { r.destroy() }
    }
}
