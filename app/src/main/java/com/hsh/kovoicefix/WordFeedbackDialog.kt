package com.hsh.kovoicefix

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp

/**
 * 바뀐 낱말을 눌렀을 때 — 원문과 교정을 나란히 보여 주고,
 * "다음엔 이 낱말을 어떻게 다룰지" 세 가지 중에 고르게 한다.
 */
@Composable
fun WordFeedbackDialog(
    change: DiffChange,
    onDismiss: () -> Unit,
    onLearn: (original: String, correct: String) -> Unit,
    onKeep: (original: String) -> Unit,
) {
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text("바뀐 낱말", fontWeight = FontWeight.Bold) },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState())) {
                WordFeedbackContent(
                    change = change,
                    onLearn = onLearn,
                    onKeep = onKeep,
                )
            }
        },
        confirmButton = { TextButton(onClick = onDismiss) { Text("닫기") } },
    )
}

/** 대화상자 속 내용 — 화면 시험(사진)에서도 그대로 그려 본다 */
@Composable
fun WordFeedbackContent(
    change: DiffChange,
    onLearn: (original: String, correct: String) -> Unit,
    onKeep: (original: String) -> Unit,
    modifier: Modifier = Modifier,
) {
    var editing by remember(change) { mutableStateOf(false) }
    var edited by remember(change) { mutableStateOf(change.fixed) }
    val canRevert = !change.inserted

    Column(modifier) {
        WordBlock(
            label = "원문 (바뀌기 전)",
            text = change.originalText,
            container = MaterialTheme.colorScheme.tertiaryContainer,
            content = MaterialTheme.colorScheme.onTertiaryContainer,
        )
        Text(
            "↓",
            style = MaterialTheme.typography.titleMedium,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            modifier = Modifier.padding(start = 6.dp, top = 2.dp, bottom = 2.dp),
        )
        WordBlock(
            label = "교정 (바뀐 후)",
            text = change.fixed,
            container = MaterialTheme.colorScheme.surfaceVariant,
            content = MaterialTheme.colorScheme.onSurfaceVariant,
        )

        Spacer(Modifier.height(16.dp))
        Text(
            "다음엔 어떻게 할까요?",
            style = MaterialTheme.typography.titleSmall,
            fontWeight = FontWeight.Bold,
            color = MaterialTheme.colorScheme.primary,
        )
        Text(
            "고른 답은 학습 표(learn.tsv)에 남아, 100KB·200KB·1MB·2MB 어느 크기에서든 똑같이 적용됩니다.",
            style = MaterialTheme.typography.labelSmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            modifier = Modifier.padding(top = 2.dp),
        )

        Spacer(Modifier.height(10.dp))
        WordAction(
            title = "잘 바꿨어요 (기억)",
            detail = "이 교정을 앞으로도 모든 크기에서 다시 씁니다",
            enabled = canRevert,
            onClick = { onLearn(change.original, change.fixed) },
        )
        Spacer(Modifier.height(8.dp))
        WordAction(
            title = "원래 말이 맞아요 (유지)",
            detail = "‘${change.original}’ 은(는) 앞으로 건드리지 않습니다",
            enabled = canRevert,
            onClick = { onKeep(change.original) },
        )
        Spacer(Modifier.height(8.dp))

        if (!editing) {
            WordAction(
                title = "직접 고쳐서 기억",
                detail = "바른 말을 직접 적어서 가르칩니다",
                enabled = canRevert,
                onClick = { editing = true },
            )
        } else {
            Surface(
                color = MaterialTheme.colorScheme.surfaceVariant,
                shape = RoundedCornerShape(12.dp),
                modifier = Modifier.fillMaxWidth(),
            ) {
                Column(Modifier.padding(10.dp)) {
                    Text(
                        "‘${change.original}’ 의 바른 말",
                        style = MaterialTheme.typography.labelMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    OutlinedTextField(
                        value = edited,
                        onValueChange = { edited = it },
                        label = { Text("바른 말") },
                        singleLine = true,
                        modifier = Modifier.fillMaxWidth().testTag("kvf-word-edit"),
                    )
                    Row(
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                        modifier = Modifier.padding(top = 6.dp),
                    ) {
                        Button(
                            onClick = { onLearn(change.original, edited.trim()) },
                            enabled = edited.isNotBlank() && edited.trim() != change.original.trim(),
                        ) { Text("이대로 기억") }
                        OutlinedButton(onClick = { editing = false }) { Text("취소") }
                    }
                }
            }
        }

        if (!canRevert) {
            Text(
                "원문에 없던 말이라 되돌릴 원문이 없습니다 — 직접 고쳐서 기억만 쓸 수 있습니다.",
                style = MaterialTheme.typography.labelSmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.padding(top = 8.dp),
            )
        }
    }
}

@Composable
private fun WordBlock(label: String, text: String, container: Color, content: Color) {
    Surface(
        color = container,
        contentColor = content,
        shape = RoundedCornerShape(12.dp),
        modifier = Modifier.fillMaxWidth(),
    ) {
        Column(Modifier.padding(horizontal = 12.dp, vertical = 8.dp)) {
            Text(
                label,
                style = MaterialTheme.typography.labelMedium,
                color = content.copy(alpha = 0.75f),
            )
            Text(
                text,
                style = MaterialTheme.typography.titleMedium,
                fontWeight = FontWeight.Bold,
            )
        }
    }
}

@Composable
private fun WordAction(
    title: String,
    detail: String,
    enabled: Boolean,
    onClick: () -> Unit,
) {
    Surface(
        color = MaterialTheme.colorScheme.surface,
        shape = RoundedCornerShape(12.dp),
        border = BorderStroke(1.dp, MaterialTheme.colorScheme.outlineVariant),
        modifier = Modifier
            .fillMaxWidth()
            .clickable(enabled = enabled, onClick = onClick),
    ) {
        Column(Modifier.padding(horizontal = 12.dp, vertical = 10.dp)) {
            Text(
                title,
                style = MaterialTheme.typography.titleSmall,
                fontWeight = FontWeight.SemiBold,
                color = if (enabled) MaterialTheme.colorScheme.onSurface else MaterialTheme.colorScheme.onSurface.copy(alpha = 0.38f),
            )
            Text(
                detail,
                style = MaterialTheme.typography.labelSmall,
                color = if (enabled) MaterialTheme.colorScheme.onSurfaceVariant else MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = 0.38f),
            )
        }
    }
}
