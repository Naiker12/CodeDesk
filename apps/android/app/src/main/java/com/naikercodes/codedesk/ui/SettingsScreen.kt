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
import androidx.compose.material.icons.outlined.QrCodeScanner
import androidx.compose.material.icons.outlined.Wifi
import androidx.compose.material.icons.outlined.WifiFind
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.naikercodes.codedesk.ConnectionUi
import com.naikercodes.codedesk.ConnectionViewModel
import com.naikercodes.codedesk.data.AppPage
import com.naikercodes.codedesk.data.LanDiscovery
import com.naikercodes.codedesk.data.NetworkKind
import com.naikercodes.codedesk.data.VideoQuality
import com.naikercodes.codedesk.ui.theme.FieldShape
import com.naikercodes.codedesk.ui.theme.GeistMonoFontFamily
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

    Column(Modifier.widthIn(max = 560.dp).fillMaxSize()) {
        Column(
            Modifier
                .weight(1f)
                .fillMaxWidth()
                .verticalScroll(rememberScrollState())
                .padding(horizontal = 22.dp, vertical = 18.dp),
        ) {
            Text("Ajustes", fontSize = 27.sp, fontWeight = FontWeight.SemiBold, color = p.text)
            Spacer(Modifier.height(18.dp))

            FieldLabel("Servidor rendezvous")
            OutlinedTextField(
                value = server,
                onValueChange = { server = it },
                modifier = Modifier.fillMaxWidth(),
                singleLine = true,
                shape = RoundedCornerShape(12.dp),
                textStyle = TextStyle(fontSize = 15.sp, fontFamily = GeistMonoFontFamily, color = p.text),
                placeholder = {
                    Text(
                        "http://192.168.1.212:21116",
                        fontSize = 14.sp,
                        fontFamily = GeistMonoFontFamily,
                        color = p.muted.copy(alpha = 0.6f),
                    )
                },
                keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Uri, autoCorrectEnabled = false),
                colors = codeDeskFieldColors(),
            )
            ui.inlineError?.let { InlineError(it) }
            if (LanDiscovery.isLoopbackHost(server)) {
                Text(
                    "127.0.0.1 apunta al propio teléfono (solo funciona con adb reverse por USB). Para Wi-Fi usa la IP de tu PC.",
                    color = p.danger,
                    fontSize = 12.sp,
                    lineHeight = 18.sp,
                    modifier = Modifier.padding(top = 8.dp),
                )
            }
            Text(
                "Usa la misma dirección en el PC y en el teléfono.",
                color = p.muted,
                fontSize = 13.sp,
                lineHeight = 19.sp,
                modifier = Modifier.padding(top = 8.dp),
            )
            Spacer(Modifier.height(10.dp))
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                Icon(Icons.Outlined.Wifi, null, Modifier.size(14.dp), tint = p.muted)
                Text(
                    when (ui.networkKind) {
                        NetworkKind.CELLULAR -> "Datos móviles · usa HTTPS y activa Relay"
                        NetworkKind.NONE -> "Sin conexión de red"
                        else -> "${ui.networkKind.label} · HTTPS o IP privada (mismo Wi-Fi)"
                    },
                    color = p.muted,
                    fontSize = 12.sp,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
            Spacer(Modifier.height(10.dp))
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                OutlinedButton(
                    onClick = { vm.discoverLan() },
                    enabled = !ui.discovering,
                    modifier = Modifier.weight(1f).heightIn(min = 42.dp),
                    shape = RoundedCornerShape(10.dp),
                    border = BorderStroke(1.dp, p.outline),
                    contentPadding = PaddingValues(horizontal = 12.dp, vertical = 6.dp),
                ) {
                    if (ui.discovering) {
                        CircularProgressIndicator(Modifier.size(14.dp), color = p.accent, strokeWidth = 1.8.dp)
                    } else {
                        Icon(Icons.Outlined.WifiFind, null, Modifier.size(16.dp), tint = p.accent)
                    }
                    Spacer(Modifier.width(6.dp))
                    Text(if (ui.discovering) "Buscando…" else "Buscar LAN", color = p.text, fontSize = 13.sp)
                }
                OutlinedButton(
                    onClick = { vm.probeRendezvous(server) },
                    enabled = !ui.probing && server.isNotBlank(),
                    modifier = Modifier.weight(1f).heightIn(min = 42.dp),
                    shape = RoundedCornerShape(10.dp),
                    border = BorderStroke(1.dp, p.outline),
                    contentPadding = PaddingValues(horizontal = 12.dp, vertical = 6.dp),
                ) {
                    if (ui.probing) {
                        CircularProgressIndicator(Modifier.size(14.dp), color = p.accent, strokeWidth = 1.8.dp)
                    } else {
                        Icon(Icons.Outlined.NetworkCheck, null, Modifier.size(16.dp), tint = p.text)
                    }
                    Spacer(Modifier.width(6.dp))
                    Text(if (ui.probing) "Probando…" else "Probar", color = p.text, fontSize = 13.sp)
                }
            }
            Spacer(Modifier.height(8.dp))
            OutlinedButton(
                onClick = { vm.navigate(AppPage.QR_SCANNER) },
                modifier = Modifier.fillMaxWidth().heightIn(min = 42.dp),
                shape = RoundedCornerShape(10.dp),
                border = BorderStroke(1.dp, p.outline),
                contentPadding = PaddingValues(horizontal = 12.dp, vertical = 6.dp),
            ) {
                Icon(Icons.Outlined.QrCodeScanner, null, Modifier.size(16.dp), tint = p.accent)
                Spacer(Modifier.width(8.dp))
                Text("Escanear QR del PC", color = p.text, fontSize = 13.sp, fontWeight = FontWeight.Medium)
            }
            ui.probeResult?.let { msg ->
                Text(
                    msg,
                    color = if (ui.probeOk == true) p.online else p.danger,
                    fontSize = 12.sp,
                    lineHeight = 18.sp,
                    modifier = Modifier.padding(top = 8.dp),
                )
            }
            ui.discoveredPcs.forEach { pc ->
                Spacer(Modifier.height(8.dp))
                Row(
                    Modifier
                        .fillMaxWidth()
                        .border(1.dp, p.accent.copy(alpha = 0.5f), RoundedCornerShape(10.dp))
                        .background(p.surface, RoundedCornerShape(10.dp))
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
                        Text(pc.url, fontSize = 12.sp, fontFamily = GeistMonoFontFamily, color = p.muted)
                    }
                    Text("Usar", color = p.accent, fontSize = 13.sp, fontWeight = FontWeight.Medium)
                }
            }
            ui.discoveryNote?.let { note ->
                Text(
                    note,
                    color = p.muted,
                    fontSize = 12.sp,
                    lineHeight = 18.sp,
                    modifier = Modifier.padding(top = 8.dp),
                )
            }

            Spacer(Modifier.height(18.dp))
            HorizontalDivider(color = p.outline)
            Row(
                Modifier.fillMaxWidth().padding(vertical = 12.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Column(Modifier.weight(1f).padding(end = 12.dp)) {
                    Text("Permitir relay", fontSize = 16.sp, color = p.text, fontWeight = FontWeight.Medium)
                    Text("Para redes distintas; actívalo también en el PC.", color = p.muted, fontSize = 12.sp)
                }
                Switch(
                    checked = relay,
                    onCheckedChange = { relay = it },
                    colors = SwitchDefaults.colors(
                        checkedThumbColor = p.accentInk,
                        checkedTrackColor = p.accent,
                        checkedBorderColor = p.accent,
                        uncheckedThumbColor = p.muted,
                        uncheckedTrackColor = p.surfaceRaised,
                        uncheckedBorderColor = p.outline,
                    ),
                )
            }
            HorizontalDivider(color = p.outline)

            Spacer(Modifier.height(20.dp))
            FieldLabel("Calidad de video")
            VideoQuality.entries.forEachIndexed { index, q ->
                val selected = q == selectedQuality
                Row(
                    Modifier
                        .fillMaxWidth()
                        .clickable { qualityId = q.id }
                        .padding(vertical = 10.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Column(Modifier.weight(1f).padding(end = 12.dp)) {
                        Text(q.label, fontSize = 16.sp, color = p.text, fontWeight = FontWeight.Medium)
                        Text(q.detail, fontSize = 12.sp, color = p.muted)
                    }
                    RadioButton(
                        selected = selected,
                        onClick = { qualityId = q.id },
                        colors = RadioButtonDefaults.colors(
                            selectedColor = p.accent,
                            unselectedColor = p.muted.copy(alpha = 0.65f),
                        ),
                    )
                }
                if (index < VideoQuality.entries.lastIndex) {
                    HorizontalDivider(color = p.outline)
                }
            }

            Spacer(Modifier.height(20.dp))
            FieldLabel("Modo táctil inicial")
            SettingsSegmentRow(
                options = listOf(true to "Panel táctil", false to "Directo"),
                selectedValue = touchpadMode,
                onSelect = { touchpadMode = it },
            )

            Spacer(Modifier.height(20.dp))
            FieldLabel("Tema")
            SettingsSegmentRow(
                options = listOf(true to "Oscuro", false to "Claro"),
                selectedValue = darkTheme,
                onSelect = { darkTheme = it },
            )

            Spacer(Modifier.height(12.dp))
        }

        HorizontalDivider(color = p.outline)
        Box(
            Modifier
                .fillMaxWidth()
                .background(p.bg)
                .padding(horizontal = 22.dp, vertical = 14.dp),
        ) {
            Button(
                onClick = { vm.saveSettings(server, relay, selectedQuality, darkTheme, touchpadMode) },
                modifier = Modifier.fillMaxWidth().heightIn(min = 52.dp),
                shape = FieldShape,
                colors = ButtonDefaults.buttonColors(containerColor = p.accent, contentColor = p.accentInk),
            ) {
                Text("Guardar", fontSize = 17.sp, fontWeight = FontWeight.SemiBold)
            }
        }
    }
}

@Composable
private fun <T> SettingsSegmentRow(
    options: List<Pair<T, String>>,
    selectedValue: T,
    onSelect: (T) -> Unit,
) {
    val p = LocalPalette.current
    Surface(
        modifier = Modifier.fillMaxWidth(),
        shape = RoundedCornerShape(12.dp),
        color = p.bg,
        border = BorderStroke(1.dp, p.outline),
    ) {
        Row(
            modifier = Modifier.padding(4.dp),
            horizontalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            options.forEach { (value, label) ->
                val selected = selectedValue == value
                Box(
                    modifier = Modifier
                        .weight(1f)
                        .heightIn(min = 42.dp)
                        .clip(RoundedCornerShape(9.dp))
                        .background(if (selected) p.selectedSegment else Color.Transparent)
                        .clickable { onSelect(value) },
                    contentAlignment = Alignment.Center,
                ) {
                    Text(
                        label,
                        color = if (selected) p.text else p.muted,
                        fontSize = 15.sp,
                        fontWeight = if (selected) FontWeight.Medium else FontWeight.Normal,
                        maxLines = 1,
                    )
                }
            }
        }
    }
}
