package com.hsh.kovoicefix

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.AssistChip
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.FilterChip
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

@Composable
fun EngineMissingCard() {
    Card(
        colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.errorContainer),
        modifier = Modifier.fillMaxWidth(),
    ) {
        Column(Modifier.padding(16.dp)) {
            Text("엔진을 불러오지 못했습니다", fontWeight = FontWeight.Bold)
            Text(
                "이 기기의 CPU 용 엔진(libkvf.so)이 APK 에 없습니다. arm64-v8a 기기에서 실행해 주세요.",
                style = MaterialTheme.typography.bodySmall,
            )
        }
    }
}

@Composable
fun ModelPicker(selected: Int, onSelect: (Int) -> Unit) {
    Column {
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            Tier.entries.forEach { t ->
                FilterChip(
                    selected = t.id == selected,
                    onClick = { onSelect(t.id) },
                    label = { Text(t.label) },
                )
            }
        }
        val info = remember(selected) { Engine.info(selected) }
        Text(
            text = info?.let {
                "정확한 크기 ${it.bytes.comma()} bytes (${it.sizeText}) · 어휘 ${it.words.comma()} · 별칭 ${it.aliases} · 바이그램 ${it.bigrams.comma()}"
            } ?: "모델 정보를 읽을 수 없습니다",
            style = MaterialTheme.typography.labelSmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            modifier = Modifier.padding(top = 4.dp),
        )
    }
}

@Composable
private fun SectionLabel(text: String) {
    Text(
        text = text,
        style = MaterialTheme.typography.labelLarge,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
    )
}

@Composable
fun TextCard(
    label: String,
    text: String,
    raw: String,
    highlightDiff: Boolean,
    container: Color,
    onLearnWord: ((original: String, correct: String) -> Unit)? = null,
    onKeepWord: ((original: String) -> Unit)? = null,
) {
    Card(
        colors = CardDefaults.cardColors(containerColor = container),
        modifier = Modifier.fillMaxWidth(),
    ) {
        Column(Modifier.padding(14.dp)) {
            Text(
                text = label,
                style = MaterialTheme.typography.labelMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            Spacer(Modifier.height(6.dp))
            if (highlightDiff) {
                DiffText(
                    raw = raw,
                    fixed = text,
                    onLearnWord = onLearnWord,
                    onKeepWord = onKeepWord,
                )
            } else {
                Text(text = text.ifBlank { "(비어 있음)" }, style = MaterialTheme.typography.bodyLarge)
            }
        }
    }
}

@Composable
fun CompareTab(
    raw: String,
    onRawChange: (String) -> Unit,
    tier: Int,
    onTier: (Int) -> Unit,
    learnEpoch: Int,
    learnedCount: Int,
    listening: Boolean,
    onSpeak: () -> Unit,
    onLearned: (Int) -> Unit,
    onClearLearning: () -> Unit,
    onLearnWord: (original: String, correct: String) -> Unit = { _, _ -> },
    onKeepWord: (original: String) -> Unit = {},
) {
    // 처음 한 번은 JIT·모델 색인 때문에 느리다 — 한 번 데운 뒤의 시간을 보여 준다
    val result = remember(raw, tier, learnEpoch) {
        Engine.fix(tier, raw)
        Engine.fix(tier, raw)
    }
    var showLearn by remember { mutableStateOf(false) }

    if (!Engine.available) {
        Box(Modifier.padding(16.dp)) { EngineMissingCard() }
        return
    }

    LazyColumn(
        modifier = Modifier.fillMaxSize(),
        contentPadding = PaddingValues(16.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        item { ModelPicker(selected = tier, onSelect = onTier) }

        item {
            Column(
                modifier = Modifier.fillMaxWidth(),
                horizontalAlignment = Alignment.CenterHorizontally,
            ) {
                Box(
                    modifier = Modifier
                        .size(88.dp)
                        .clip(CircleShape)
                        .background(
                            if (listening) MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.primary
                        ),
                    contentAlignment = Alignment.Center,
                ) {
                    TextButton(onClick = onSpeak) {
                        Text(if (listening) "⏹" else "🎤", fontSize = 36.sp)
                    }
                }
                Spacer(Modifier.height(6.dp))
                Button(
                    onClick = onSpeak,
                    colors = if (listening) {
                        ButtonDefaults.buttonColors(containerColor = MaterialTheme.colorScheme.error)
                    } else {
                        ButtonDefaults.buttonColors()
                    },
                ) { Text(if (listening) "🎙️ 듣는 중... (누르면 중지)" else "🎤 구글 음성 입력 (ko-KR)") }
                Text(
                    if (listening) {
                        "듣는 중 — 멈출 때까지 계속 듣고, 말한 문장이 이어서 쌓입니다 (팝업 없음)"
                    } else {
                        "마이크를 누르면 팝업 없이 바로 듣습니다 · ⏹ 를 누를 때까지 계속 듣습니다 · 인식 앱이 없으면 아래 칸에 직접 입력하세요"
                    },
                    style = MaterialTheme.typography.labelSmall,
                    color = if (listening) {
                        MaterialTheme.colorScheme.error
                    } else {
                        MaterialTheme.colorScheme.onSurfaceVariant
                    },
                    modifier = Modifier.padding(top = 4.dp),
                )
            }
        }

        item {
            OutlinedTextField(
                value = raw,
                onValueChange = onRawChange,
                label = { Text("구글 입력 원문 (직접 고쳐도 됩니다)") },
                modifier = Modifier.fillMaxWidth(),
                minLines = 2,
            )
        }

        item {
            LazyRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                items(Presets.all) { p ->
                    AssistChip(onClick = { onRawChange(p.text) }, label = { Text(p.title) })
                }
            }
        }

        item { SectionLabel("교정 결과") }

        item {
            TextCard(
                label = "구글 입력 원문 (Raw)",
                text = raw,
                raw = raw,
                highlightDiff = false,
                container = MaterialTheme.colorScheme.surfaceVariant,
            )
        }

        item {
            TextCard(
                label = "교정 결과 (Fixed) — 바뀐 곳 강조",
                text = result?.text ?: raw,
                raw = raw,
                highlightDiff = true,
                container = MaterialTheme.colorScheme.surface,
                onLearnWord = onLearnWord,
                onKeepWord = onKeepWord,
            )
        }

        item {
            Row(
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                result?.let {
                    InfoChip("${formatMicros(it.micros)}")
                    InfoChip("${it.changes}곳 수정")
                    InfoChip("${Tier.byId(tier).label} · ${it.bytes.comma()} bytes")
                }
                if (result == null) InfoChip("엔진 오류", MaterialTheme.colorScheme.error)
            }
        }

        item {
            Row(
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Button(onClick = { showLearn = true }, enabled = raw.isNotBlank()) {
                    Text("직접 고쳐서 학습시키기")
                }
                Text(
                    "배운 것 ${learnedCount}개",
                    style = MaterialTheme.typography.labelMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                if (learnedCount > 0) {
                    TextButton(onClick = onClearLearning) { Text("지우기") }
                }
            }
        }

        item {
            Text(
                "학습은 모델과 따로 저장됩니다 — 한 번 가르친 말은 100KB 에서도 2MB 에서도 똑같이 고쳐집니다.",
                style = MaterialTheme.typography.labelSmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
    }

    if (showLearn) {
        LearnDialog(
            raw = raw,
            fixed = result?.text ?: raw,
            onDismiss = { showLearn = false },
            onLearn = { edited ->
                showLearn = false
                onLearned(Engine.learnRevision(raw, result?.text ?: raw, edited))
            },
        )
    }
}

@Composable
private fun LearnDialog(
    raw: String,
    fixed: String,
    onDismiss: () -> Unit,
    onLearn: (String) -> Unit,
) {
    var edited by remember { mutableStateOf(fixed) }
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text("직접 고쳐서 학습시키기") },
        text = {
            Column {
                Text(
                    "구글 원문: $raw",
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                Spacer(Modifier.height(8.dp))
                OutlinedTextField(
                    value = edited,
                    onValueChange = { edited = it },
                    label = { Text("바른 문장") },
                    modifier = Modifier.fillMaxWidth(),
                    minLines = 2,
                )
                Text(
                    "낱말 수가 같으면 낱말끼리, 띄어쓰기가 달라지면 문장 전체를 배웁니다.",
                    style = MaterialTheme.typography.labelSmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.padding(top = 6.dp),
                )
                Text(
                    "엔진이 잘못 바꿔 놓은 낱말을 원문대로 되돌려 두면, 그 낱말은 다시 건드리지 않도록 배웁니다.",
                    style = MaterialTheme.typography.labelSmall,
                    color = MaterialTheme.colorScheme.primary,
                    modifier = Modifier.padding(top = 4.dp),
                )
            }
        },
        confirmButton = {
            TextButton(onClick = { onLearn(edited) }, enabled = edited.isNotBlank()) { Text("학습") }
        },
        dismissButton = { TextButton(onClick = onDismiss) { Text("취소") } },
    )
}

@Composable
fun SimulatorTab(
    raw: String,
    onRawChange: (String) -> Unit,
    learnEpoch: Int,
    customModels: List<CustomModel>,
    listening: Boolean,
    onSpeak: () -> Unit,
    onLoadModel: () -> Unit,
    onRemoveModel: (CustomModel) -> Unit,
    onLearnWord: (original: String, correct: String) -> Unit = { _, _ -> },
    onKeepWord: (original: String) -> Unit = {},
) {
    val results = remember(raw, learnEpoch) {
        Tier.entries.associateWith { t ->
            Engine.fix(t.id, raw) // 워밍업
            Engine.fix(t.id, raw)
        }
    }
    val infos = remember { Tier.entries.associateWith { t -> Engine.info(t.id) } }

    LazyColumn(
        modifier = Modifier.fillMaxSize(),
        contentPadding = PaddingValues(16.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        item {
            Text(
                "같은 문장을 네 가지 크기(100KB · 200KB · 1MB · 2MB)로 한 번에 돌려 비교합니다. 불러온 .kvf 모델도 나란히 섞입니다.",
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        item {
            OutlinedTextField(
                value = raw,
                onValueChange = onRawChange,
                label = { Text("비교할 문장") },
                modifier = Modifier.fillMaxWidth(),
                minLines = 2,
            )
        }
        item {
            Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                Row(
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Button(
                        onClick = onSpeak,
                        colors = if (listening) {
                            ButtonDefaults.buttonColors(containerColor = MaterialTheme.colorScheme.error)
                        } else {
                            ButtonDefaults.buttonColors()
                        },
                    ) {
                        Text(if (listening) "🎙️ 듣는 중... (누르면 중지)" else "🎤 구글 음성 입력")
                    }
                    OutlinedButton(onClick = onLoadModel) { Text("외부 모델(.kvf)") }
                }
                if (listening) {
                    Text(
                        "듣는 중 — 멈출 때까지 계속 듣고, 네 가지 크기의 교정이 바로바로 바뀝니다 (팝업 없음)",
                        style = MaterialTheme.typography.labelSmall,
                        color = MaterialTheme.colorScheme.error,
                    )
                }
            }
        }
        item {
            LazyRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                items(Presets.all) { p ->
                    AssistChip(onClick = { onRawChange(p.text) }, label = { Text(p.title) })
                }
            }
        }

        items(Tier.entries.toList()) { t ->
            TierCard(
                title = "${t.label} — ${t.hint}",
                info = infos[t],
                result = results[t],
                raw = raw,
                accent = MaterialTheme.colorScheme.primary,
                onLearnWord = onLearnWord,
                onKeepWord = onKeepWord,
            )
        }

        if (customModels.isNotEmpty()) {
            item { SectionLabel("불러온 모델") }
            items(customModels) { m ->
                val res = remember(raw, learnEpoch, m.handle) { Engine.fixCustom(m.handle, raw) }
                Column {
                    TierCard(
                        title = "${m.info.name} — 사용자 모델",
                        info = m.info,
                        result = res,
                        raw = raw,
                        accent = MaterialTheme.colorScheme.tertiary,
                        onLearnWord = onLearnWord,
                        onKeepWord = onKeepWord,
                    )
                    TextButton(onClick = { onRemoveModel(m) }) { Text("이 모델 빼기") }
                }
            }
        }

        item {
            Text(
                "크기가 다르면 담긴 어휘·오인 사전·문맥이 다릅니다. 작은 모델이 못 고친 곳을 큰 모델이 고치는지 직접 비교해 보세요.",
                style = MaterialTheme.typography.labelSmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
    }
}

@Composable
private fun TierCard(
    title: String,
    info: ModelInfo?,
    result: FixResult?,
    raw: String,
    accent: Color,
    onLearnWord: ((original: String, correct: String) -> Unit)? = null,
    onKeepWord: ((original: String) -> Unit)? = null,
) {
    Card(
        colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surface),
        shape = RoundedCornerShape(14.dp),
        modifier = Modifier.fillMaxWidth(),
    ) {
        Column(Modifier.padding(14.dp)) {
            Text(title, style = MaterialTheme.typography.titleSmall, fontWeight = FontWeight.Bold)
            Text(
                info?.let { "정확한 크기 ${it.bytes.comma()} bytes (${it.sizeText}) · 어휘 ${it.words.comma()} · 별칭 ${it.aliases}" }
                    ?: "정보 없음",
                style = MaterialTheme.typography.labelSmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            Spacer(Modifier.height(8.dp))
            if (result == null) {
                Text("엔진 오류", color = MaterialTheme.colorScheme.error)
            } else {
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    InfoChip("추론 ${formatMicros(result.micros)}", accent)
                    InfoChip("${result.changes}곳 수정", accent)
                }
                Spacer(Modifier.height(8.dp))
                if (result.changes == 0) {
                    Text(
                        "바뀐 곳 없음 — " + result.text,
                        style = MaterialTheme.typography.bodyLarge,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                } else {
                    DiffText(
                        raw = raw,
                        fixed = result.text,
                        highlight = accent,
                        onLearnWord = onLearnWord,
                        onKeepWord = onKeepWord,
                    )
                }
            }
        }
    }
}
