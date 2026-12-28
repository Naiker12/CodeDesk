// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only
package com.naikercodes.codedesk.ui

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.naikercodes.codedesk.ConnectionUi
import com.naikercodes.codedesk.ConnectionViewModel
import com.naikercodes.codedesk.core.ConnectionPhase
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

    val visualState = if (waiting) ConnectionVisualState.WAITING else ConnectionVisualState.CONNECTING

    Column(
        Modifier
            .widthIn(max = 560.dp)
            .fillMaxSize()
            .padding(horizontal = 24.dp, vertical = 20.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Column(
            Modifier
                .weight(1f)
                .fillMaxWidth()
                .verticalScroll(rememberScrollState()),
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.Center,
        ) {
            Spacer(Modifier.height(16.dp))
            Column(horizontalAlignment = Alignment.CenterHorizontally) {
                PhoneDiagramIcon(color = if (waiting) p.text else p.muted)
                AnimatedLinkConnector(
                    state = visualState,
                    height = 148.dp,
                    modifier = Modifier.padding(vertical = 8.dp),
                )
                MonitorDiagramIcon(color = p.muted)
            }
            Spacer(Modifier.height(32.dp))
            Text(
                headline,
                fontSize = 25.sp,
                fontWeight = FontWeight.SemiBold,
                lineHeight = 32.sp,
                color = p.text,
                textAlign = TextAlign.Center,
            )
            Text(
                detail,
                color = p.muted,
                fontSize = 15.sp,
                lineHeight = 23.sp,
                textAlign = TextAlign.Center,
                modifier = Modifier.padding(top = 14.dp, start = 8.dp, end = 8.dp),
            )
            if (ui.id.isNotBlank()) {
                Text(
                    formatId(ui.id),
                    color = p.muted.copy(alpha = 0.85f),
                    fontFamily = GeistMonoFontFamily,
                    fontSize = 14.sp,
                    modifier = Modifier.padding(top = 18.dp),
                )
            }
            Text(
                buildAnnotatedString {
                    withStyle(SpanStyle(color = p.muted)) { append("Modo solicitado: ") }
                    withStyle(SpanStyle(color = p.text, fontWeight = FontWeight.Medium)) {
                        append(if (ui.control) "Control" else "Solo ver")
                    }
                },
                fontSize = 14.sp,
                modifier = Modifier.padding(top = 10.dp),
            )
            Spacer(Modifier.height(24.dp))
        }
        Spacer(Modifier.height(12.dp))
        OutlinedButton(
            onClick = vm::disconnect,
            modifier = Modifier.fillMaxWidth().heightIn(min = 52.dp),
            shape = RoundedCornerShape(12.dp),
            border = BorderStroke(1.dp, p.outline),
        ) {
            Text("Cancelar", color = p.text, fontSize = 17.sp, fontWeight = FontWeight.Medium)
        }
    }
}

@Composable
internal fun PhoneDiagramIcon(color: Color, modifier: Modifier = Modifier) {
    Canvas(modifier.size(width = 46.dp, height = 70.dp)) {
        val stroke = 2.5.dp.toPx()
        val inset = stroke / 2f
        drawRoundRect(
            color = color,
            topLeft = Offset(inset, inset),
            size = Size(size.width - stroke, size.height - stroke),
            cornerRadius = CornerRadius(9.dp.toPx(), 9.dp.toPx()),
            style = Stroke(width = stroke),
        )
        val barW = 11.dp.toPx()
        val barY = size.height - 9.dp.toPx()
        drawLine(
            color = color,
            start = Offset((size.width - barW) / 2f, barY),
            end = Offset((size.width + barW) / 2f, barY),
            strokeWidth = 2.dp.toPx(),
            cap = StrokeCap.Round,
        )
    }
}

@Composable
internal fun MonitorDiagramIcon(color: Color, modifier: Modifier = Modifier) {
    Canvas(modifier.size(width = 58.dp, height = 46.dp)) {
        val stroke = 2.5.dp.toPx()
        val inset = stroke / 2f
        val screenH = size.height * 0.78f
        drawRoundRect(
            color = color,
            topLeft = Offset(inset, inset),
            size = Size(size.width - stroke, screenH - stroke),
            cornerRadius = CornerRadius(7.dp.toPx(), 7.dp.toPx()),
            style = Stroke(width = stroke),
        )
        val cx = size.width / 2f
        val neckBottom = size.height - stroke
        drawLine(
            color = color,
            start = Offset(cx, screenH),
            end = Offset(cx, neckBottom),
            strokeWidth = stroke,
            cap = StrokeCap.Round,
        )
        drawLine(
            color = color,
            start = Offset(cx - 12.dp.toPx(), neckBottom),
            end = Offset(cx + 12.dp.toPx(), neckBottom),
            strokeWidth = stroke,
            cap = StrokeCap.Round,
        )
    }
}
