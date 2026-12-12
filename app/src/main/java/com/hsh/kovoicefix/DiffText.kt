package com.hsh.kovoicefix

import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp

/** 바뀐 토막 하나 — 고친 글의 조각과, 그 자리에 있던 원문 조각을 함께 기억한다. */
data class DiffChange(
    val original: String,
    val fixed: String,
    /** 고친 글(한 칸 띄어쓰기로 다시 이은 글) 안에서의 글자 위치 */
    val start: Int = -1,
    val end: Int = -1,
) {
    /** 원문에 없던 말을 새로 넣은 경우 (되돌릴 원문이 없다) */
    val inserted: Boolean get() = original.isBlank()

    /** 화면에 보여 줄 원문 — 없으면 그렇다고 말해 준다 */
    val originalText: String get() = original.ifBlank { "(원문에 없던 말)" }
}

/** 고친 글의 낱말 하나. [changed] 면 [changeIndex] 번째 바뀐 토막에 속한다. */
data class DiffPart(
    val text: String,
    val changed: Boolean,
    val start: Int = -1,
    val end: Int = -1,
    val changeIndex: Int = -1,
)

/** 고친 글 전체 — 낱말 목록과 바뀐 토막 목록(글자 위치 포함) */
class DiffLayout(
    val parts: List<DiffPart>,
    val changes: List<DiffChange>,
) {
    /**
     * 탭한 글자 위치가 어느 바뀐 토막인지 찾는다.
     * 글자 오른쪽 절반을 누르면 다음 글자 위치가 오므로 한 칸 앞도 함께 본다.
     */
    fun changeAt(offset: Int): DiffChange? {
        changes.firstOrNull { offset >= it.start && offset < it.end }?.let { return it }
        val before = offset - 1
        return changes.firstOrNull { before >= it.start && before < it.end }
    }
}

/** 낱말 하나가 원문의 어느 조각에서 왔는지 (정렬의 중간 결과) */
private data class AlignedWord(val text: String, val span: Int, val original: String)

private fun words(s: String): List<String> = s.split(' ').filter { it.isNotEmpty() }

/** 낱말 단위 LCS — 양쪽에 그대로 남은 낱말의 자리 짝을 순서대로 돌려준다. */
private fun lcsMatches(a: List<String>, b: List<String>): List<Pair<Int, Int>> {
    if (a.isEmpty() || b.isEmpty()) return emptyList()
    val dp = Array(a.size + 1) { IntArray(b.size + 1) }
    for (i in a.indices.reversed()) {
        for (j in b.indices.reversed()) {
            dp[i][j] = if (a[i] == b[j]) dp[i + 1][j + 1] + 1 else maxOf(dp[i + 1][j], dp[i][j + 1])
        }
    }
    val out = mutableListOf<Pair<Int, Int>>()
    var i = 0
    var j = 0
    while (i < a.size && j < b.size) {
        when {
            a[i] == b[j] -> {
                out.add(i to j)
                i++
                j++
            }
            dp[i + 1][j] > dp[i][j + 1] -> i++
            else -> j++
        }
    }
    return out
}

/**
 * 원문과 고친 글을 낱말 단위로 맞춘다.
 *
 * 양쪽에 그대로 남은 낱말(LCS)을 닻으로 삼고, 닻 사이의 빈 자리마다 원문 조각을 붙인다.
 * - 빈 자리의 낱말 수가 같으면 낱말끼리 1:1 로 맞춘다 (`감사들`↔`감사를`, `추정되는`↔`추천하는`).
 *   같은 낱말이 여러 번 나와도 자리마다 따로 맞으므로 두 번째 `감사를` 도 제 원문을 갖는다.
 * - 수가 다르면 그 자리 전체를 한 토막으로 본다 (`코 보이스 픽스` → `ko-voice-fix`).
 * - 원문 쪽이 비어 있으면 새로 들어간 말이다 (original = "").
 */
private fun alignedWords(raw: String, fixed: String): List<AlignedWord> {
    val b = words(fixed)
    if (b.isEmpty()) return emptyList()
    val a = words(raw)
    if (a == b) return b.map { AlignedWord(it, -1, it) }

    val out = mutableListOf<AlignedWord>()
    var nextSpan = 0
    var ai = 0
    var bi = 0
    for ((ma, mb) in lcsMatches(a, b) + (a.size to b.size)) {
        val aGap = if (ai < ma) a.subList(ai, minOf(ma, a.size)) else emptyList()
        val bGap = if (bi < mb) b.subList(bi, minOf(mb, b.size)) else emptyList()
        if (bGap.isNotEmpty()) {
            if (aGap.size == bGap.size) {
                bGap.forEachIndexed { k, word ->
                    out.add(
                        if (word == aGap[k]) {
                            AlignedWord(text = word, span = -1, original = word)
                        } else {
                            AlignedWord(text = word, span = nextSpan++, original = aGap[k])
                        }
                    )
                }
            } else {
                val span = nextSpan++
                val original = aGap.joinToString(" ")
                bGap.forEach { word -> out.add(AlignedWord(text = word, span = span, original = original)) }
            }
        }
        ai = ma + 1
        bi = mb + 1
        // 닻이 된 낱말(양쪽에 그대로 있는 말)은 바뀌지 않은 낱말로 그대로 잇는다
        if (ma < a.size && mb < b.size) {
            out.add(AlignedWord(text = b[mb], span = -1, original = b[mb]))
        }
    }
    return out
}

/** 고친 글에서 바뀐 토막 목록 — 토막마다 원문 조각과 글자 위치가 붙는다. */
fun diffLayout(raw: String, fixed: String): DiffLayout {
    val aligned = alignedWords(raw, fixed)

    // 토막 번호 → 그 토막의 낱말들과 원문 조각 (나온 순서대로)
    val groups = LinkedHashMap<Int, MutableList<AlignedWord>>()
    aligned.forEach { w -> if (w.span >= 0) groups.getOrPut(w.span) { mutableListOf() }.add(w) }
    val changes = groups.values.map { g ->
        DiffChange(original = g.first().original, fixed = g.joinToString(" ") { it.text })
    }.toMutableList()
    val changeIndexOf = HashMap<Int, Int>()
    groups.keys.forEachIndexed { i, span -> changeIndexOf[span] = i }

    val parts = ArrayList<DiffPart>(aligned.size)
    var offset = 0
    aligned.forEachIndexed { index, w ->
        if (index > 0) offset += 1 // 낱말 사이 한 칸
        val start = offset
        val end = start + w.text.length
        offset = end
        val ci = if (w.span >= 0) changeIndexOf.getValue(w.span) else -1
        if (ci >= 0) {
            val c = changes[ci]
            changes[ci] = c.copy(
                start = if (c.start < 0) start else c.start,
                end = end,
            )
        }
        parts.add(DiffPart(text = w.text, changed = ci >= 0, start = start, end = end, changeIndex = ci))
    }
    return DiffLayout(parts = parts, changes = changes)
}

/** 바뀐 토막만 (원문 ↔ 고친 글) — 시험과 요약에 쓴다 */
fun diffChanges(raw: String, fixed: String): List<DiffChange> = diffLayout(raw, fixed).changes

/** 예전 이름 — 낱말 목록만 필요한 곳을 위해 남겨 둔다 */
fun diffParts(raw: String, fixed: String): List<DiffPart> = diffLayout(raw, fixed).parts

/**
 * 고친 글에서 바뀐 토막만 색으로 강조해 보여 준다.
 * [onLearnWord]·[onKeepWord] 를 주면 바뀐 낱말을 눌러 원문을 확인하고
 * "잘 바꿨어요 / 원래 말이 맞아요 / 직접 고쳐서 기억" 을 고를 수 있다.
 */
@Composable
fun DiffText(
    raw: String,
    fixed: String,
    modifier: Modifier = Modifier,
    highlight: Color = MaterialTheme.colorScheme.tertiary,
    onLearnWord: ((original: String, correct: String) -> Unit)? = null,
    onKeepWord: ((original: String) -> Unit)? = null,
) {
    val layout = remember(raw, fixed) { diffLayout(raw, fixed) }
    val annotated: AnnotatedString = remember(layout, highlight) {
        buildAnnotatedString {
            layout.parts.forEachIndexed { index, part ->
                if (index > 0) append(' ')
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
            }
        }
    }

    val tappable = onLearnWord != null || onKeepWord != null
    var textLayout by remember(layout) { mutableStateOf<TextLayoutResult?>(null) }
    var tapped by remember(layout) { mutableStateOf<DiffChange?>(null) }

    Column(modifier) {
        Text(
            text = annotated,
            style = MaterialTheme.typography.bodyLarge,
            onTextLayout = { textLayout = it },
            modifier = if (!tappable) {
                Modifier
            } else {
                Modifier.pointerInput(layout) {
                    detectTapGestures { pos ->
                        val tl = textLayout ?: return@detectTapGestures
                        val change = layout.changeAt(tl.getOffsetForPosition(pos))
                            ?: return@detectTapGestures
                        tapped = change
                    }
                }
            },
        )
        if (tappable && layout.changes.isNotEmpty()) {
            Text(
                text = "바뀐 낱말을 누르면 바뀌기 전 원문을 볼 수 있습니다",
                style = MaterialTheme.typography.labelSmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.padding(top = 6.dp),
            )
        }
    }

    val change = tapped
    if (change != null) {
        WordFeedbackDialog(
            change = change,
            onDismiss = { tapped = null },
            onLearn = { original, correct ->
                tapped = null
                onLearnWord?.invoke(original, correct)
            },
            onKeep = { original ->
                tapped = null
                onKeepWord?.invoke(original)
            },
        )
    }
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
