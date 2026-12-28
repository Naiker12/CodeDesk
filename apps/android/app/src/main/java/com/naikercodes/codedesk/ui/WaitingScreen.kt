// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only
package com.naikercodes.codedesk.ui

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.DesktopWindows
import androidx.compose.material3.*
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.naikercodes.codedesk.ConnectionUi
import com.naikercodes.codedesk.ConnectionViewModel
import com.naikercodes.codedesk.core.ConnectionPhase
import com.naikercodes.codedesk.ui.theme.FieldShape
import com.naikercodes.codedesk.ui.theme.GeistMonoFontFamily
import com.naikercodes.codedesk.ui.theme.LocalPalette

@Composable
internal fun WaitingScreen(ui: ConnectionUi, vm: ConnectionViewModel) {
    val p = LocalPalette.current
    val waiting = ui.phase == ConnectionPhase.WAITING_FOR_CONSENT
    val headline = when {
        waiting -> "Acepta la solicitud en tu PC"
        ui.phase == ConnectionPhase.RESOLVING -> "Buscando el equipo…"
        else -> "Conectando al PC…"
    }
    val detail = when {
        waiting -> "Pulsa Aceptar en la ventana de CodeDesk del equipo remoto para empezar la sesión."
        ui.phase == ConnectionPhase.RESOLVING -> "Consultando tu servidor rendezvous configurado."
        else -> "Estableciendo un canal P2P cifrado y verificando la contraseña."
    }

    Column(
        Modifier
            .widthIn(max = 560.dp)
            .fillMaxWidth()
            .verticalScroll(rememberScrollState())
            .padding(26.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Spacer(Modifier.height(48.dp))
        Box(
            Modifier
                .size(104.dp)
                .border(1.5.dp, if (waiting) p.accent else p.outline, CircleShape)
                .background(p.surface, CircleShape),
            contentAlignment = Alignment.Center,
        ) {
            Icon(
                Icons.Outlined.DesktopWindows,
                null,
                Modifier.size(44.dp),
                tint = if (waiting) p.accent else p.muted,
            )
        }
        Spacer(Modifier.height(28.dp))
        Text(
            headline,
            fontSize = 27.sp,
            fontWeight = FontWeight.SemiBold,
            lineHeight = 34.sp,
            color = p.text,
            textAlign = TextAlign.Center,
        )
        Text(
            formatId(ui.id),
            color = p.muted,
            fontFamily = GeistMonoFontFamily,
            fontSize = 24.sp,
            modifier = Modifier.padding(top = 14.dp, bottom = 10.dp),
        )
        Text(
            if (ui.control) "Modo solicitado: Control" else "Modo solicitado: Solo ver",
            color = p.muted,
            fontSize = 14.sp,
        )
        Spacer(Modifier.height(24.dp))
        CircularProgressIndicator(Modifier.size(28.dp), color = p.accent, strokeWidth = 2.5.dp)
        Text(
            detail,
            color = p.muted,
            fontSize = 16.sp,
            lineHeight = 24.sp,
            textAlign = TextAlign.Center,
            modifier = Modifier.padding(top = 20.dp),
        )
        Spacer(Modifier.height(42.dp))
        OutlinedButton(
            onClick = vm::disconnect,
            modifier = Modifier.fillMaxWidth().heightIn(min = 56.dp),
            shape = FieldShape,
            border = BorderStroke(1.dp, p.outline),
        ) {
            Text("Cancelar", color = p.text, fontSize = 18.sp)
        }
    }
}
