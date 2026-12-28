// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only
package com.naikercodes.codedesk.ui

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.NetworkCheck
import androidx.compose.material.icons.outlined.Wifi
import androidx.compose.material.icons.outlined.WifiFind
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.naikercodes.codedesk.ConnectionUi
import com.naikercodes.codedesk.ConnectionViewModel
import com.naikercodes.codedesk.data.LanDiscovery
import com.naikercodes.codedesk.data.NetworkKind
import com.naikercodes.codedesk.data.VideoQuality
import com.naikercodes.codedesk.ui.theme.FieldShape
import com.naikercodes.codedesk.ui.theme.LocalPalette

@Composable
internal fun SettingsScreen(ui: ConnectionUi, vm: ConnectionViewModel) {
    val p = LocalPalette.current
    var server by rememberSaveable(ui.server) { mutableStateOf(ui.server) }
    var relay by rememberSaveable(ui.relay) { mutableStateOf(ui.relay) }
    var qualityId by rememberSaveable(ui.quality.id) { mutableStateOf(ui.quality.id) }
    var darkTheme by rememberSaveable(ui.darkTheme) { mutableStateOf(ui.darkTheme) }
    var touchpadMode by rememberSaveable(ui.touchpadMode) { mutableStateOf(ui.touchpadMode) }
    val selectedQuality = VideoQuality.fromId(qualityId)

    Column(
        Modifier
            .widthIn(max = 560.dp)
            .fillMaxWidth()
            .verticalScroll(rememberScrollState())
            .padding(22.dp),
    ) {
        Text("Ajustes", fontSize = 29.sp, fontWeight = FontWeight.SemiBold, color = p.text)
        Spacer(Modifier.height(14.dp))
        Row(
            Modifier
                .fillMaxWidth()
                .border(1.dp, p.outline, FieldShape)
                .background(p.surface, FieldShape)
                .padding(horizontal = 14.dp, vertical = 10.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Icon(Icons.Outlined.Wifi, null, Modifier.size(18.dp), tint = p.accent)
            Text(
                when (ui.networkKind) {
                    NetworkKind.CELLULAR -> "Red actual: Datos móviles (usa HTTPS y activa Relay)"
                    NetworkKind.NONE -> "Sin conexión de red"
                    else -> "Red actual: ${ui.networkKind.label} (ideal para PC por Ethernet)"
                },
                color = p.muted,
                fontSize = 13.sp,
                modifier = Modifier.padding(start = 10.dp),
            )
        }
        Spacer(Modifier.height(20.dp))

        FieldLabel("Servidor rendezvous")
        OutlinedTextField(
            value = server,
            onValueChange = { server = it },
            modifier = Modifier.fillMaxWidth(),
            singleLine = true,
            shape = FieldShape,
            placeholder = { Text("http://192.168.1.212:21116 o codedesk://…", fontSize = 13.sp, color = p.muted) },
            keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Uri, autoCorrectEnabled = false),
            colors = codeDeskFieldColors(),
        )
        if (LanDiscovery.isLoopbackHost(server)) {
            Text(
                "127.0.0.1 apunta al propio teléfono (solo funciona con adb reverse por USB). Para Wi-Fi usa la IP de tu PC.",
                color = p.danger,
                fontSize = 13.sp,
                lineHeight = 19.sp,
                modifier = Modifier.padding(top = 8.dp),
            )
        }
        Text(
            "Puedes pegar una URL o un enlace codedesk://server?url=…. En red local privada se permite HTTP (la sesión sigue cifrada con QUIC + SPAKE2); para Internet usa HTTPS.",
            color = p.muted,
            fontSize = 13.sp,
            lineHeight = 20.sp,
            modifier = Modifier.padding(top = 10.dp),
        )
        Spacer(Modifier.height(12.dp))
        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            OutlinedButton(
                onClick = { vm.discoverLan() },
                enabled = !ui.discovering,
                modifier = Modifier.weight(1f).heightIn(min = 46.dp),
                shape = FieldShape,
                border = BorderStroke(1.dp, p.outline),
            ) {
                Icon(Icons.Outlined.WifiFind, null, Modifier.size(17.dp), tint = p.accent)
                Spacer(Modifier.width(6.dp))
                Text(if (ui.discovering) "Buscando…" else "Buscar LAN", color = p.text, fontSize = 14.sp)
            }
            OutlinedButton(
                onClick = { vm.probeRendezvous(server) },
                enabled = !ui.probing && server.isNotBlank(),
                modifier = Modifier.weight(1f).heightIn(min = 46.dp),
                shape = FieldShape,
                border = BorderStroke(1.dp, p.outline),
            ) {
                Icon(Icons.Outlined.NetworkCheck, null, Modifier.size(17.dp), tint = p.text)
                Spacer(Modifier.width(6.dp))
                Text(if (ui.probing) "Probando…" else "Probar", color = p.text, fontSize = 14.sp)
            }
        }
        ui.probeResult?.let { msg ->
            Text(
                msg,
                color = if (ui.probeOk == true) p.accent else p.danger,
                fontSize = 13.sp,
                lineHeight = 19.sp,
                modifier = Modifier.padding(top = 8.dp),
            )
        }
        ui.discoveredPcs.forEach { pc ->
            Spacer(Modifier.height(8.dp))
            Row(
                Modifier
                    .fillMaxWidth()
                    .border(1.dp, p.accent.copy(alpha = 0.5f), FieldShape)
                    .background(p.surface, FieldShape)
                    .clickable {
                        server = pc.url
                        vm.selectDiscovered(pc)
                    }
                    .padding(horizontal = 12.dp, vertical = 10.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Column(Modifier.weight(1f)) {
                    Text(
                        if (pc.id.isNotBlank()) "${pc.name} · ${formatId(pc.id)}" else pc.name,
                        fontSize = 14.sp,
                        color = p.text,
                        fontWeight = FontWeight.Medium,
                    )
                    Text(pc.url, fontSize = 12.sp, color = p.muted)
                }
                Text("Usar", color = p.accent, fontSize = 13.sp, fontWeight = FontWeight.Medium)
            }
        }
        ui.discoveryNote?.let { note ->
            Text(
                note,
                color = p.muted,
                fontSize = 13.sp,
                lineHeight = 19.sp,
                modifier = Modifier.padding(top = 8.dp),
            )
        }

        Spacer(Modifier.height(22.dp))
        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
            Column(Modifier.weight(1f).padding(end = 12.dp)) {
                Text("Permitir relay", fontSize = 17.sp, color = p.text, fontWeight = FontWeight.Medium)
                Text("Para redes distintas; actívalo también en el PC.", color = p.muted, fontSize = 13.sp)
            }
            Switch(checked = relay, onCheckedChange = { relay = it })
        }

        Spacer(Modifier.height(24.dp))
        FieldLabel("Calidad de video")
        Column(Modifier.fillMaxWidth().border(1.dp, p.outline, FieldShape).padding(4.dp)) {
            VideoQuality.entries.forEach { q ->
                val selected = q == selectedQuality
                Row(
                    Modifier
                        .fillMaxWidth()
                        .clickable { qualityId = q.id }
                        .background(
                            if (selected) p.selectedSegment else Color.Transparent,
                            RoundedCornerShape(10.dp),
                        )
                        .padding(horizontal = 14.dp, vertical = 12.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    RadioButton(selected = selected, onClick = { qualityId = q.id })
                    Column(Modifier.padding(start = 8.dp)) {
                        Text(q.label, fontSize = 16.sp, color = p.text, fontWeight = FontWeight.Medium)
                        Text(q.detail, fontSize = 13.sp, color = p.muted)
                    }
                }
            }
        }

        Spacer(Modifier.height(24.dp))
        FieldLabel("Modo táctil inicial")
        Row(Modifier.fillMaxWidth().border(1.dp, p.outline, FieldShape).padding(5.dp)) {
            listOf(true to "Panel táctil", false to "Directo").forEach { (touchpad, label) ->
                val selected = touchpadMode == touchpad
                TextButton(
                    onClick = { touchpadMode = touchpad },
                    modifier = Modifier
                        .weight(1f)
                        .heightIn(min = 48.dp)
                        .background(
                            if (selected) p.selectedSegment else Color.Transparent,
                            RoundedCornerShape(10.dp),
                        ),
                ) {
                    Text(label, color = if (selected) p.text else p.muted, fontSize = 16.sp)
                }
            }
        }

        Spacer(Modifier.height(24.dp))
        FieldLabel("Tema")
        Row(Modifier.fillMaxWidth().border(1.dp, p.outline, FieldShape).padding(5.dp)) {
            listOf(true to "Oscuro", false to "Claro").forEach { (dark, label) ->
                val selected = darkTheme == dark
                TextButton(
                    onClick = { darkTheme = dark },
                    modifier = Modifier
                        .weight(1f)
                        .heightIn(min = 48.dp)
                        .background(
                            if (selected) p.selectedSegment else Color.Transparent,
                            RoundedCornerShape(10.dp),
                        ),
                ) {
                    Text(label, color = if (selected) p.text else p.muted, fontSize = 16.sp)
                }
            }
        }

        ui.inlineError?.let { InlineError(it) }
        Spacer(Modifier.height(28.dp))
        Button(
            onClick = { vm.saveSettings(server, relay, selectedQuality, darkTheme, touchpadMode) },
            modifier = Modifier.fillMaxWidth().heightIn(min = 56.dp),
            shape = FieldShape,
            colors = ButtonDefaults.buttonColors(containerColor = p.accent, contentColor = p.accentInk),
        ) {
            Text("Guardar", fontSize = 18.sp, fontWeight = FontWeight.Medium)
        }
        Spacer(Modifier.height(16.dp))
    }
}
