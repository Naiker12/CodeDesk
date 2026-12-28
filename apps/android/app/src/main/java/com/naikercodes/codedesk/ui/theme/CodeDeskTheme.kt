// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only
package com.naikercodes.codedesk.ui.theme

import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.dp

@Immutable
data class CodeDeskPalette(
    val bg: Color,
    val surface: Color,
    val surfaceRaised: Color,
    val selectedSegment: Color,
    val outline: Color,
    val text: Color,
    val muted: Color,
    val accent: Color,
    val accentInk: Color,
    val danger: Color,
    val warn: Color,
    val isDark: Boolean,
)

val DarkPalette = CodeDeskPalette(
    bg = Color(0xFF080E0B),
    surface = Color(0xFF101A14),
    surfaceRaised = Color(0xFF17231C),
    selectedSegment = Color(0xFF24332A),
    outline = Color(0xFF2B3B30),
    text = Color(0xFFF1F4EE),
    muted = Color(0xFF9EAEA3),
    accent = Color(0xFFD9F24F),
    accentInk = Color(0xFF080E0B),
    danger = Color(0xFFFF6B67),
    warn = Color(0xFFF0B429),
    isDark = true,
)

val LightPalette = CodeDeskPalette(
    bg = Color(0xFFF6F7F2),
    surface = Color(0xFFFDFEFB),
    surfaceRaised = Color(0xFFEDF1E9),
    selectedSegment = Color(0xFFDFE8DC),
    outline = Color(0xFFD2DACD),
    text = Color(0xFF18251D),
    muted = Color(0xFF5E6D61),
    accent = Color(0xFF19754A),
    accentInk = Color(0xFFFFFFFF),
    danger = Color(0xFFB93333),
    warn = Color(0xFF9A6700),
    isDark = false,
)

val LocalPalette = staticCompositionLocalOf { DarkPalette }
val FieldShape = RoundedCornerShape(14.dp)

@Composable
fun CodeDeskTheme(dark: Boolean, content: @Composable () -> Unit) {
    val palette = if (dark) DarkPalette else LightPalette
    val colors = if (dark) {
        darkColorScheme(
            primary = palette.accent,
            onPrimary = palette.accentInk,
            background = palette.bg,
            surface = palette.surface,
            onSurface = palette.text,
            onBackground = palette.text,
            outline = palette.outline,
            error = palette.danger,
        )
    } else {
        lightColorScheme(
            primary = palette.accent,
            onPrimary = palette.accentInk,
            background = palette.bg,
            surface = palette.surface,
            onSurface = palette.text,
            onBackground = palette.text,
            outline = palette.outline,
            error = palette.danger,
        )
    }
    androidx.compose.runtime.CompositionLocalProvider(LocalPalette provides palette) {
        MaterialTheme(colorScheme = colors, content = content)
    }
}
