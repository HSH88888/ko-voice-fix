package com.hsh.kovoicefix

import android.graphics.Bitmap
import android.graphics.Canvas
import android.os.Looper
import android.view.View
import androidx.activity.ComponentActivity
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.ComposeView
import androidx.compose.ui.unit.dp
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import java.io.File
import java.io.FileOutputStream

/**
 * 가상 폰(Robolectric) 위에서 앱 화면을 실제로 그려 사진으로 남긴다.
 * 엔진은 컴퓨터용 .so(rust/build.sh --host)로 그대로 돌아간다 — 화면·JNI·교정이 한 번에 검증된다.
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34], qualifiers = "ko-rKR-w411dp-h915dp-xxhdpi")
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class PreviewTest {

    private val dir = System.getenv("KVF_PREVIEW_DIR") ?: "/workspace/downloads"

    private fun render(name: String, content: @androidx.compose.runtime.Composable () -> Unit) {
        val controller = Robolectric.buildActivity(ComponentActivity::class.java).setup()
        val activity = controller.get()
        val view = ComposeView(activity)
        activity.setContentView(view)
        view.setContent(content)

        val dm = activity.resources.displayMetrics
        val w = dm.widthPixels
        val h = dm.heightPixels
        for (i in 0 until 8) {
            shadowOf(Looper.getMainLooper()).idle()
            view.measure(
                View.MeasureSpec.makeMeasureSpec(w, View.MeasureSpec.EXACTLY),
                View.MeasureSpec.makeMeasureSpec(h, View.MeasureSpec.EXACTLY),
            )
            view.layout(0, 0, w, h)
        }
        view.setLayerType(View.LAYER_TYPE_SOFTWARE, null)
        val bitmap = Bitmap.createBitmap(w, h, Bitmap.Config.ARGB_8888)
        view.draw(Canvas(bitmap))
        shadowOf(Looper.getMainLooper()).idle()

        val out = File("$dir/$name")
        out.parentFile?.mkdirs()
        FileOutputStream(out).use { bitmap.compress(Bitmap.CompressFormat.PNG, 100, it) }
        println("SHOT=$out SIZE=${w}x$h BYTES=${out.length()}")
        assertTrue("화면이 비어 있습니다: $out", out.length() > 5000)
        controller.pause().stop().destroy()
    }

    @Test
    fun engineLoadsInTheApp() {
        assertTrue("컴퓨터용 libkvf.so 를 불러오지 못했습니다", Engine.available)
        assertTrue(Engine.version() >= 10000)
    }

    @Test
    fun compareTab() {
        render("ko-voice-fix-1.1.0-비교.png") {
            KvfTheme { KvfApp(learnPath = "/tmp/kvf-learn-preview.tsv") }
        }
    }

    /** 마이크를 누른 뒤(듣는 중) 화면 — 버튼이 붉은 '듣는 중' 상태로 바뀐다 */
    @Test
    fun listeningState() {
        render("ko-voice-fix-1.1.0-듣는중.png") {
            KvfTheme {
                androidx.compose.material3.Surface(
                    modifier = Modifier.fillMaxSize(),
                    color = androidx.compose.material3.MaterialTheme.colorScheme.background,
                ) {
                    CompareTab(
                        raw = "러스트 LMM 모델로 100kg짜리 만들어줘",
                        onRawChange = {},
                        tier = Tier.T100.id,
                        onTier = {},
                        learnEpoch = 0,
                        learnedCount = 0,
                        listening = true,
                        onSpeak = {},
                        onLearned = {},
                        onClearLearning = {},
                        onLearnWord = { _, _ -> },
                        onKeepWord = { },
                    )
                }
            }
        }
    }

    /** 바뀐 낱말을 눌렀을 때 뜨는 대화상자 내용 — 원문·교정과 "다음엔 어떻게 할까요?" 세 가지 */
    @Test
    fun changedWordDialog() {
        render("ko-voice-fix-1.1.0-바뀐낱말.png") {
            KvfTheme {
                androidx.compose.material3.Surface(
                    modifier = Modifier.fillMaxSize(),
                    color = androidx.compose.material3.MaterialTheme.colorScheme.background,
                ) {
                    androidx.compose.foundation.layout.Column(
                        modifier = Modifier.padding(16.dp),
                    ) {
                        WordFeedbackContent(
                            change = DiffChange(original = "감사들", fixed = "감사를"),
                            onLearn = { _, _ -> },
                            onKeep = { },
                        )
                    }
                }
            }
        }
    }

    @Test
    fun simulatorTab() {
        render("ko-voice-fix-1.1.0-시뮬레이터.png") {
            KvfTheme {
              androidx.compose.material3.Surface(
                modifier = Modifier.fillMaxSize(),
                color = androidx.compose.material3.MaterialTheme.colorScheme.background,
              ) {
                SimulatorTab(
                    raw = "원래 변압기 운영하고 하는 것은 너무 중요하다 왜냐하면 부활시설비에 비해 변압기 용량이 적다면 제대로 전력을 사용하기 어려울 것이고 구역량이 굉장히 참고로 변액증명은 수정 현빈은 용량과 같다",
                    onRawChange = {},
                    learnEpoch = 0,
                    customModels = emptyList(),
                    listening = false,
                    onSpeak = {},
                    onLoadModel = {},
                    onRemoveModel = {},
                    onLearnWord = { _, _ -> },
                    onKeepWord = { },
                )
              }
            }
        }
    }
}
