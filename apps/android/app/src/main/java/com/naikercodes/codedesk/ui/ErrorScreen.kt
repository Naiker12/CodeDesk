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
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.naikercodes.codedesk.ConnectionUi
import com.naikercodes.codedesk.ConnectionViewModel
import com.naikercodes.codedesk.failureTitle
import com.naikercodes.codedesk.ui.theme.GeistMonoFontFamily
import com.naikercodes.codedesk.ui.theme.LocalPalette

@Composable
internal fun ErrorScreen(ui: ConnectionUi, vm: ConnectionViewModel) {
    val p = LocalPalette.current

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
            BrokenLinkDiagram(deviceColor = p.text, dangerColor = p.danger)
            Spacer(Modifier.height(32.dp))
            Text(
                failureTitle(ui.failure),
                fontSize = 26.sp,
                fontWeight = FontWeight.SemiBold,
                color = p.text,
                textAlign = TextAlign.Center,
            )
            if (ui.id.isNotBlank()) {
                Text(
                    formatId(ui.id),
                    color = p.muted.copy(alpha = 0.85f),
                    fontFamily = GeistMonoFontFamily,
                    fontSize = 14.sp,
                    modifier = Modifier.padding(top = 10.dp),
                )
            }
            Text(
                ui.error.orEmpty(),
                color = p.muted,
                fontSize = 15.sp,
                lineHeight = 23.sp,
                textAlign = TextAlign.Center,
                modifier = Modifier.padding(top = 14.dp, start = 8.dp, end = 8.dp),
            )
            Spacer(Modifier.height(24.dp))
        }
        Spacer(Modifier.height(12.dp))
        Button(
            onClick = vm::dismissError,
            modifier = Modifier.fillMaxWidth().heightIn(min = 52.dp),
            shape = RoundedCornerShape(12.dp),
            colors = ButtonDefaults.buttonColors(containerColor = p.accent, contentColor = p.accentInk),
        ) {
            Text("Volver a intentar", fontSize = 17.sp, fontWeight = FontWeight.SemiBold)
        }
        Spacer(Modifier.height(12.dp))
        OutlinedButton(
            onClick = vm::openSettingsFromError,
            modifier = Modifier.fillMaxWidth().heightIn(min = 52.dp),
            shape = RoundedCornerShape(12.dp),
            border = BorderStroke(1.dp, p.outline),
        ) {
            Text("Revisar ajustes", color = p.text, fontSize = 17.sp, fontWeight = FontWeight.Medium)
        }
    }
}

@Composable
private fun BrokenLinkDiagram(deviceColor: Color, dangerColor: Color) {
    Column(horizontalAlignment = Alignment.CenterHorizontally) {
        PhoneDiagramIcon(color = deviceColor)
        Canvas(Modifier.size(width = 24.dp, height = 148.dp).padding(vertical = 8.dp)) {
            val cx = size.width / 2f
            val mid = size.height / 2f
            val stroke = 2.5.dp.toPx()
            val gap = 7.dp.toPx()
            val bend = 6.dp.toPx()
            val bendH = 6.dp.toPx()
            // Upper red segment ending with a broken diagonal tip.
            drawLine(
                color = dangerColor,
                start = Offset(cx, 0f),
                end = Offset(cx, mid - gap - bendH),
                strokeWidth = stroke,
                cap = StrokeCap.Round,
            )
            drawLine(
                color = dangerColor,
                start = Offset(cx, mid - gap - bendH),
                end = Offset(cx + bend, mid - gap),
                strokeWidth = stroke,
                cap = StrokeCap.Round,
            )
            // Lower red segment starting with an opposing broken diagonal tip.
            drawLine(
                color = dangerColor,
                start = Offset(cx - bend, mid + gap),
                end = Offset(cx, mid + gap + bendH),
                strokeWidth = stroke,
                cap = StrokeCap.Round,
            )
            drawLine(
                color = dangerColor,
                start = Offset(cx, mid + gap + bendH),
                end = Offset(cx, size.height),
                strokeWidth = stroke,
                cap = StrokeCap.Round,
            )
        }
        MonitorDiagramIcon(color = deviceColor)
    }
}
