// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only
package com.naikercodes.codedesk.ui.theme

import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Typography
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import com.naikercodes.codedesk.R

val GeistFontFamily = FontFamily(
    Font(R.font.geist_regular, FontWeight.Normal),
    Font(R.font.geist_medium, FontWeight.Medium),
    Font(R.font.geist_semibold, FontWeight.SemiBold),
    Font(R.font.geist_bold, FontWeight.Bold),
)

val GeistMonoFontFamily = FontFamily(
    Font(R.font.geist_mono_regular, FontWeight.Normal),
    Font(R.font.geist_mono_medium, FontWeight.Medium),
    Font(R.font.geist_mono_semibold, FontWeight.SemiBold),
)

private val BaseTypography = Typography()
val CodeDeskTypography = Typography(
    displayLarge = BaseTypography.displayLarge.copy(fontFamily = GeistFontFamily),
    displayMedium = BaseTypography.displayMedium.copy(fontFamily = GeistFontFamily),
    displaySmall = BaseTypography.displaySmall.copy(fontFamily = GeistFontFamily),
    headlineLarge = BaseTypography.headlineLarge.copy(fontFamily = GeistFontFamily),
    headlineMedium = BaseTypography.headlineMedium.copy(fontFamily = GeistFontFamily),
    headlineSmall = BaseTypography.headlineSmall.copy(fontFamily = GeistFontFamily),
    titleLarge = BaseTypography.titleLarge.copy(fontFamily = GeistFontFamily),
    titleMedium = BaseTypography.titleMedium.copy(fontFamily = GeistFontFamily),
    titleSmall = BaseTypography.titleSmall.copy(fontFamily = GeistFontFamily),
    bodyLarge = BaseTypography.bodyLarge.copy(fontFamily = GeistFontFamily),
    bodyMedium = BaseTypography.bodyMedium.copy(fontFamily = GeistFontFamily),
    bodySmall = BaseTypography.bodySmall.copy(fontFamily = GeistFontFamily),
    labelLarge = BaseTypography.labelLarge.copy(fontFamily = GeistFontFamily),
    labelMedium = BaseTypography.labelMedium.copy(fontFamily = GeistFontFamily),
    labelSmall = BaseTypography.labelSmall.copy(fontFamily = GeistFontFamily),
)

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
    val online: Color,
    val danger: Color,
    val warn: Color,
    val isDark: Boolean,
)

val DarkPalette = CodeDeskPalette(
    bg = Color(0xFF0A0D0B),
    surface = Color(0xFF111813),
    surfaceRaised = Color(0xFF17201A),
    selectedSegment = Color(0xFF223028),
    outline = Color(0xFF223028),
    text = Color(0xFFF2F5F0),
    muted = Color(0xFFA9BBB0),
    accent = Color(0xFFD9F24F),
    accentInk = Color(0xFF0A0D0B),
    online = Color(0xFF2FA664),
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
    online = Color(0xFF218453),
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
        MaterialTheme(colorScheme = colors, typography = CodeDeskTypography, content = content)
    }
}
