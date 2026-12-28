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
import androidx.compose.material.icons.outlined.*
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
import com.naikercodes.codedesk.core.ConnectionFailure
import com.naikercodes.codedesk.data.LanDiscovery
import com.naikercodes.codedesk.data.NetworkKind
import com.naikercodes.codedesk.failureTitle
import com.naikercodes.codedesk.ui.theme.FieldShape
import com.naikercodes.codedesk.ui.theme.GeistMonoFontFamily
import com.naikercodes.codedesk.ui.theme.LocalPalette

@Composable
internal fun ErrorScreen(ui: ConnectionUi, vm: ConnectionViewModel) {
    val p = LocalPalette.current
    val icon = when (ui.failure) {
        ConnectionFailure.NOT_FOUND -> Icons.Outlined.DesktopWindows
        ConnectionFailure.AUTHENTICATION -> Icons.Outlined.LockOpen
        ConnectionFailure.REJECTED -> Icons.Outlined.Block
        ConnectionFailure.TIMEOUT -> Icons.Outlined.Schedule
        else -> Icons.Outlined.WifiOff
    }

    Column(
        Modifier
            .widthIn(max = 560.dp)
            .fillMaxWidth()
            .verticalScroll(rememberScrollState())
            .padding(26.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Spacer(Modifier.height(44.dp))
        Box(
            Modifier
                .size(96.dp)
                .border(1.5.dp, p.danger.copy(alpha = 0.6f), CircleShape)
                .background(p.surface, CircleShape),
            contentAlignment = Alignment.Center,
        ) {
            Icon(icon, null, Modifier.size(42.dp), tint = p.danger)
        }
        Spacer(Modifier.height(26.dp))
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
                color = p.muted,
                fontFamily = GeistMonoFontFamily,
                fontSize = 20.sp,
                modifier = Modifier.padding(top = 10.dp),
            )
        }
        Text(
            ui.error.orEmpty(),
            color = p.muted,
            fontSize = 16.sp,
            lineHeight = 24.sp,
            textAlign = TextAlign.Center,
            modifier = Modifier.padding(top = 18.dp),
        )
        val networkHint = when {
            ui.networkKind == NetworkKind.CELLULAR && LanDiscovery.isPrivateIpv4Host(ui.server) ->
                "Estás usando datos móviles: no puedes alcanzar una IP LAN (${ui.server}). Conéctate al Wi-Fi de casa o usa un servidor HTTPS y activa Relay."
            LanDiscovery.isLoopbackHost(ui.server) ->
                "127.0.0.1 solo funciona con adb reverse por cable USB. Para Wi-Fi usa «Buscar PC en mi red» o la IP Ethernet de tu PC."
            ui.failure == ConnectionFailure.NETWORK || ui.failure == ConnectionFailure.TIMEOUT ->
                "Si tu PC usa cable Ethernet y el celular Wi-Fi, activa «Servidor LAN» en CodeDesk (PC) y permite el acceso en Firewall (solo red local)."
            else -> null
        }
        networkHint?.let { hint ->
            Text(
                hint,
                color = p.accent,
                fontSize = 13.sp,
                lineHeight = 20.sp,
                textAlign = TextAlign.Center,
                modifier = Modifier
                    .padding(top = 14.dp)
                    .fillMaxWidth()
                    .border(1.dp, p.outline, FieldShape)
                    .background(p.surface, FieldShape)
                    .padding(12.dp),
            )
        }
        Spacer(Modifier.height(32.dp))
        Button(
            onClick = vm::dismissError,
            modifier = Modifier.fillMaxWidth().heightIn(min = 56.dp),
            shape = FieldShape,
            colors = ButtonDefaults.buttonColors(containerColor = p.accent, contentColor = p.accentInk),
        ) {
            Icon(Icons.Outlined.Refresh, null, Modifier.size(20.dp))
            Spacer(Modifier.width(8.dp))
            Text("Volver a intentar", fontSize = 18.sp, fontWeight = FontWeight.Medium)
        }
        Spacer(Modifier.height(12.dp))
        OutlinedButton(
            onClick = vm::openSettingsFromError,
            modifier = Modifier.fillMaxWidth().heightIn(min = 52.dp),
            shape = FieldShape,
            border = BorderStroke(1.dp, p.outline),
        ) {
            Icon(Icons.Outlined.Settings, null, Modifier.size(19.dp), tint = p.text)
            Spacer(Modifier.width(8.dp))
            Text("Revisar ajustes", color = p.text, fontSize = 17.sp)
        }
    }
}
