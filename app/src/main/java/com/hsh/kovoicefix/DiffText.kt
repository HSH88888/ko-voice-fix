package com.hsh.kovoicefix

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp

/** 바뀐 토막 하나 */
data class DiffPart(val text: String, val changed: Boolean)

/**
 * 낱말 단위 LCS 로 "무엇이 바뀌었나" 를 표시한다.
 * 원문에 없던 토막(고친 결과 기준)을 바뀐 곳으로 본다.
 */
fun diffParts(raw: String, fixed: String): List<DiffPart> {
    if (raw == fixed) return listOf(DiffPart(fixed, false))
    val a = raw.split(' ').filter { it.isNotEmpty() }
    val b = fixed.split(' ').filter { it.isNotEmpty() }
    // LCS 표
    val dp = Array(a.size + 1) { IntArray(b.size + 1) }
    for (i in a.indices.reversed()) {
        for (j in b.indices.reversed()) {
            dp[i][j] = if (a[i] == b[j]) dp[i + 1][j + 1] + 1 else maxOf(dp[i + 1][j], dp[i][j + 1])
        }
    }
    // LCS 에 들어간 b 의 자리 표시
    val kept = BooleanArray(b.size)
    var i = 0
    var j = 0
    while (i < a.size && j < b.size) {
        when {
            a[i] == b[j] -> {
                kept[j] = true
                i++
                j++
            }
            dp[i + 1][j] >= dp[i][j + 1] -> i++
            else -> j++
        }
    }
    val parts = mutableListOf<DiffPart>()
    for (k in b.indices) {
        parts.add(DiffPart(b[k], !kept[k]))
    }
    return parts
}

/** 고친 글에서 바뀐 토막만 색으로 강조해 보여 준다 */
@Composable
fun DiffText(
    raw: String,
    fixed: String,
    modifier: Modifier = Modifier,
    highlight: Color = MaterialTheme.colorScheme.tertiary,
) {
    val parts = diffParts(raw, fixed)
    val annotated: AnnotatedString = buildAnnotatedString {
        parts.forEachIndexed { index, part ->
            if (part.changed) {
                withStyle(
                    SpanStyle(
                        color = highlight,
                        fontWeight = FontWeight.SemiBold,
                        background = highlight.copy(alpha = 0.12f),
                    )
                ) { append(part.text) }
            } else {
                append(part.text)
            }
            if (index != parts.lastIndex) append(" ")
        }
    }
    Text(
        text = annotated,
        style = MaterialTheme.typography.bodyLarge,
        modifier = modifier,
    )
}

/** "1곳 수정" 같은 작은 정보 칩 */
@Composable
fun InfoChip(text: String, tint: Color = MaterialTheme.colorScheme.secondary) {
    Surface(
        color = tint.copy(alpha = 0.12f),
        contentColor = tint,
        shape = RoundedCornerShape(50),
    ) {
        Text(
            text = text,
            style = MaterialTheme.typography.labelMedium,
            modifier = Modifier.padding(horizontal = 10.dp, vertical = 4.dp),
        )
    }
}

@Composable
fun ChipRow(vararg labels: String) {
    Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
        labels.forEach { InfoChip(it) }
    }
}
