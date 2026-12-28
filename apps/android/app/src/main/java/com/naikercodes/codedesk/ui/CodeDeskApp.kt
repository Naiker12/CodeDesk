// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only
package com.naikercodes.codedesk.ui

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.Image
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Close
import androidx.compose.material.icons.outlined.Settings
import androidx.compose.material3.*
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.OffsetMapping
import androidx.compose.ui.text.input.TransformedText
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.naikercodes.codedesk.ConnectionUi
import com.naikercodes.codedesk.ConnectionViewModel
import com.naikercodes.codedesk.R
import com.naikercodes.codedesk.core.ConnectionPhase
import com.naikercodes.codedesk.ui.theme.CodeDeskTheme
import com.naikercodes.codedesk.ui.theme.LocalPalette

@Composable
fun CodeDeskApp(ui: ConnectionUi, vm: ConnectionViewModel) {
    CodeDeskTheme(dark = ui.darkTheme) {
        val p = LocalPalette.current
        val inSession = ui.phase == ConnectionPhase.CONNECTED
        Surface(Modifier.fillMaxSize(), color = p.bg) {
            if (inSession) {
                SessionScreen(ui, vm)
            } else {
                Column(Modifier.safeDrawingPadding().imePadding()) {
                    Header(
                        settings = ui.settings,
                        enabled = ui.phase == null,
                        onSettings = { vm.settings(!ui.settings) },
                    )
                    HorizontalDivider(color = p.outline)
                    Box(Modifier.weight(1f).fillMaxWidth(), contentAlignment = Alignment.TopCenter) {
                        when {
                            ui.settings -> SettingsScreen(ui, vm)
                            ui.phase != null -> WaitingScreen(ui, vm)
                            ui.failure != null -> ErrorScreen(ui, vm)
                            else -> ConnectScreen(ui, vm)
                        }
                    }
                }
            }
        }
    }
    BackHandler(ui.settings || ui.phase != null || ui.failure != null) {
        when {
            ui.settings -> vm.settings(false)
            ui.phase != null -> vm.disconnect()
            ui.failure != null -> vm.dismissError()
        }
    }
}

@Composable
private fun Header(settings: Boolean, enabled: Boolean, onSettings: () -> Unit) {
    val p = LocalPalette.current
    Row(
        Modifier.fillMaxWidth().height(76.dp).padding(horizontal = 22.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Image(
            painter = painterResource(R.drawable.ic_codedesk),
            contentDescription = null,
            modifier = Modifier.size(32.dp).clip(RoundedCornerShape(8.dp)),
        )
        Text(
            "CodeDesk",
            Modifier.weight(1f).padding(start = 12.dp),
            fontSize = 23.sp,
            fontWeight = FontWeight.Medium,
            color = p.text,
        )
        IconButton(onClick = onSettings, enabled = enabled) {
            Icon(
                if (settings) Icons.Outlined.Close else Icons.Outlined.Settings,
                if (settings) "Cerrar ajustes" else "Ajustes",
                tint = p.muted,
            )
        }
    }
}

@Composable
internal fun FieldLabel(text: String) {
    val p = LocalPalette.current
    Text(text, color = p.muted, fontSize = 16.sp, modifier = Modifier.padding(bottom = 10.dp))
}

@Composable
internal fun InlineError(text: String) {
    val p = LocalPalette.current
    Text(
        text,
        color = p.danger,
        fontSize = 14.sp,
        lineHeight = 21.sp,
        modifier = Modifier.fillMaxWidth().padding(top = 14.dp),
    )
}

@Composable
internal fun codeDeskFieldColors(): TextFieldColors {
    val p = LocalPalette.current
    return OutlinedTextFieldDefaults.colors(
        unfocusedBorderColor = p.outline,
        focusedBorderColor = p.accent,
        unfocusedContainerColor = p.surface,
        focusedContainerColor = p.surface,
        focusedTextColor = p.text,
        unfocusedTextColor = p.text,
        cursorColor = p.accent,
    )
}

internal fun formatId(value: String) = value.chunked(3).joinToString(" ")

internal object DeviceIdTransformation : VisualTransformation {
    override fun filter(text: AnnotatedString): TransformedText =
        TransformedText(
            AnnotatedString(formatId(text.text)),
            object : OffsetMapping {
                override fun originalToTransformed(offset: Int) = offset + ((offset - 1).coerceAtLeast(0) / 3)
                override fun transformedToOriginal(offset: Int) =
                    (offset - (if (offset > 3) 1 else 0) - (if (offset > 7) 1 else 0)).coerceIn(0, text.length)
            },
        )
}
