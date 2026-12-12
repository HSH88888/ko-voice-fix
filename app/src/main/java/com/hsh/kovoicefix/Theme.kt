package com.hsh.kovoicefix

import android.app.Activity
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Typography
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.SideEffect
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.platform.LocalView
import androidx.core.view.WindowCompat

private val Ink = Color(0xFF101418)
private val Mint = Color(0xFF22C39A)
private val MintDark = Color(0xFF0E8F72)
private val Amber = Color(0xFFF2B441)
private val Paper = Color(0xFFF7F8F7)

private val DarkScheme = darkColorScheme(
    primary = Mint,
    onPrimary = Ink,
    secondary = Color(0xFF8FD8C6),
    tertiary = Amber,
    background = Ink,
    onBackground = Color(0xFFE9EDEA),
    surface = Color(0xFF171C21),
    onSurface = Color(0xFFE9EDEA),
    surfaceVariant = Color(0xFF222A31),
    onSurfaceVariant = Color(0xFFB8C2BD),
    outline = Color(0xFF3B464F),
)

private val LightScheme = lightColorScheme(
    primary = MintDark,
    onPrimary = Color.White,
    secondary = Color(0xFF2F6B5C),
    tertiary = Color(0xFFB4791A),
    background = Paper,
    onBackground = Ink,
    surface = Color.White,
    onSurface = Ink,
    surfaceVariant = Color(0xFFECEFEC),
    onSurfaceVariant = Color(0xFF48524D),
    outline = Color(0xFFC7CFCA),
)

@Composable
fun KvfTheme(content: @Composable () -> Unit) {
    val dark = isSystemInDarkTheme()
    val scheme = if (dark) DarkScheme else LightScheme
    val view = LocalView.current
    if (!view.isInEditMode) {
        SideEffect {
            val window = (view.context as? Activity)?.window ?: return@SideEffect
            window.statusBarColor = scheme.background.toArgb()
            window.navigationBarColor = scheme.background.toArgb()
            WindowCompat.getInsetsController(window, view).isAppearanceLightStatusBars = !dark
        }
    }
    MaterialTheme(colorScheme = scheme, typography = Typography(), content = content)
}
