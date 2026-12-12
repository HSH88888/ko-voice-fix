package com.hsh.kovoicefix

import android.Manifest
import android.content.pm.PackageManager
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Scaffold
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Tab
import androidx.compose.material3.TabRow
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.launch

/** 밖에서 불러온 .kvf 모델 하나 */
data class CustomModel(val handle: Int, val info: ModelInfo)

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun KvfApp(learnPath: String) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val snackbar = remember { SnackbarHostState() }

    var tab by rememberSaveable { mutableIntStateOf(0) }
    var raw by rememberSaveable { mutableStateOf(Presets.all[0].text) }
    var tierId by rememberSaveable { mutableIntStateOf(Tier.T100.id) }
    var learnEpoch by remember { mutableIntStateOf(0) }
    var learnedCount by remember { mutableIntStateOf(Engine.learnCount()) }
    var customModels by remember { mutableStateOf<List<CustomModel>>(emptyList()) }
    var listening by remember { mutableStateOf(false) }

    // 팝업 창 없이 백그라운드에서 듣는다 — 들리는 말이 곧바로 원문(raw)으로 흘러 들어간다.
    // 1.0.3: Stop 을 누를 때까지 계속 듣고, 알아들은 문장은 이어서 쌓인다 (Voice.kt)
    val voice = remember {
        VoiceInput(
            context = context,
            onPartial = { heard -> raw = heard },
            onFinal = { heard -> raw = heard },
            onState = { on -> listening = on },
            onError = { msg ->
                if (msg.isNotBlank()) scope.launch { snackbar.showSnackbar(msg) }
            },
        )
    }

    val micPermission = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
        if (granted) {
            voice.start()
        } else {
            scope.launch {
                snackbar.showSnackbar("마이크 권한이 없으면 음성 입력을 쓸 수 없습니다 — 아래 칸에 직접 입력하세요")
            }
        }
    }

    fun onMic() {
        if (!voice.available) {
            scope.launch {
                snackbar.showSnackbar("이 기기에는 구글 음성 인식이 없습니다 — 아래 칸에 직접 입력하세요")
            }
            return
        }
        if (voice.running) {
            voice.finish()
            return
        }
        val granted = context.checkSelfPermission(Manifest.permission.RECORD_AUDIO) ==
            PackageManager.PERMISSION_GRANTED
        if (granted) voice.start() else micPermission.launch(Manifest.permission.RECORD_AUDIO)
    }

    // 화면을 떠나면 듣기를 취소한다
    DisposableEffect(Unit) {
        onDispose { voice.stop() }
    }

    val openModel = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        if (uri == null) return@rememberLauncherForActivityResult
        val bytes = runCatching {
            context.contentResolver.openInputStream(uri)?.use { it.readBytes() }
        }.getOrNull()
        if (bytes == null) {
            scope.launch { snackbar.showSnackbar("파일을 읽지 못했습니다") }
            return@rememberLauncherForActivityResult
        }
        val handle = Engine.loadModel(bytes)
        val info = if (handle > 0) Engine.customInfo(handle) else null
        if (handle <= 0 || info == null) {
            if (handle > 0) Engine.freeModel(handle)
            scope.launch { snackbar.showSnackbar("이 .kvf 파일은 읽을 수 없습니다 (KVFM 형식인지 확인하세요)") }
        } else {
            customModels = customModels + CustomModel(handle, info)
            tab = 1
            scope.launch { snackbar.showSnackbar("${info.name} (${info.sizeText}) 을(를) 불러왔습니다") }
        }
    }

    // 바뀐 낱말을 눌렀을 때 고른 답 — 학습 표에 남기고 모든 크기에 바로 적용한다
    fun learnWord(original: String, correct: String) {
        val learned = Engine.learn(original, correct)
        learnEpoch++
        learnedCount = Engine.learnCount()
        Engine.saveLearning(learnPath)
        scope.launch {
            snackbar.showSnackbar(
                if (learned) {
                    "‘$original’ → ‘$correct’ 로 배웠습니다 — 모든 크기에 똑같이 적용됩니다"
                } else {
                    "‘$original’ 은(는) 이미 다르게 배워 두었습니다 — 배운 것 ${Engine.learnCount()}개"
                }
            )
        }
    }

    fun keepWord(original: String) {
        val learned = Engine.keepWord(original)
        learnEpoch++
        learnedCount = Engine.learnCount()
        Engine.saveLearning(learnPath)
        scope.launch {
            snackbar.showSnackbar(
                if (learned) {
                    "‘$original’ 은(는) 앞으로 건드리지 않도록 배웠습니다"
                } else {
                    "‘$original’ 은(는) 이미 건드리지 않도록 배워 두었습니다 — 배운 것 ${Engine.learnCount()}개"
                }
            )
        }
    }

    Scaffold(
        snackbarHost = { SnackbarHost(snackbar) },
    ) { inner ->
        Column(modifier = Modifier.fillMaxSize().padding(inner)) {
            Column(modifier = Modifier.padding(horizontal = 16.dp, vertical = 8.dp)) {
                Text(
                    text = "ko-voice-fix",
                    style = MaterialTheme.typography.headlineSmall,
                    fontWeight = FontWeight.Bold,
                )
                Text(
                    text = if (listening) {
                        "🎙️ 듣는 중 — 멈출 때까지 계속 듣고, 말한 문장이 이어서 쌓입니다"
                    } else {
                        "구글 음성입력(STT) 한국어 사후 교정 · 순수 Rust 엔진"
                    },
                    style = MaterialTheme.typography.bodySmall,
                    color = if (listening) {
                        MaterialTheme.colorScheme.primary
                    } else {
                        MaterialTheme.colorScheme.onSurfaceVariant
                    },
                )
            }
            TabRow(selectedTabIndex = tab) {
                Tab(
                    selected = tab == 0,
                    onClick = { tab = 0 },
                    text = { Text("구글 음성 입력 비교") },
                )
                Tab(
                    selected = tab == 1,
                    onClick = { tab = 1 },
                    text = { Text("용량별 시뮬레이터") },
                )
            }
            if (tab == 0) {
                CompareTab(
                    raw = raw,
                    onRawChange = { raw = it },
                    tier = tierId,
                    onTier = { tierId = it },
                    learnEpoch = learnEpoch,
                    learnedCount = learnedCount,
                    listening = listening,
                    onSpeak = { onMic() },
                    onLearned = { learned ->
                        learnEpoch++
                        learnedCount = Engine.learnCount()
                        Engine.saveLearning(learnPath)
                        scope.launch {
                            snackbar.showSnackbar(if (learned > 0) "${learned}개를 배웠습니다 — 이제 모든 크기에서 똑같이 적용됩니다" else "배운 것이 없습니다")
                        }
                    },
                    onClearLearning = {
                        Engine.clearLearning()
                        Engine.saveLearning(learnPath)
                        learnEpoch++
                        learnedCount = Engine.learnCount()
                        scope.launch { snackbar.showSnackbar("배운 것을 지웠습니다") }
                    },
                    onLearnWord = { original, correct -> learnWord(original, correct) },
                    onKeepWord = { original -> keepWord(original) },
                )
            } else {
                SimulatorTab(
                    raw = raw,
                    onRawChange = { raw = it },
                    learnEpoch = learnEpoch,
                    customModels = customModels,
                    listening = listening,
                    onSpeak = { onMic() },
                    onLoadModel = { openModel.launch(arrayOf("*/*")) },
                    onRemoveModel = { m ->
                        Engine.freeModel(m.handle)
                        customModels = customModels.filterNot { it.handle == m.handle }
                    },
                    onLearnWord = { original, correct -> learnWord(original, correct) },
                    onKeepWord = { original -> keepWord(original) },
                )
            }
        }
    }
}
