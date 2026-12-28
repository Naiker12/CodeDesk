// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only
package com.naikercodes.codedesk.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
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
        Spacer(Modifier.height(24.dp))

        FieldLabel("Servidor rendezvous")
        OutlinedTextField(
            value = server,
            onValueChange = { server = it },
            modifier = Modifier.fillMaxWidth(),
            singleLine = true,
            shape = FieldShape,
            placeholder = { Text("http://192.168.1.10:21116", fontSize = 14.sp, color = p.muted) },
            keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Uri, autoCorrectEnabled = false),
            colors = codeDeskFieldColors(),
        )
        Text(
            "Usa la misma dirección en el PC y en el teléfono. En LAN usa la IP local del PC; para Internet, HTTPS.",
            color = p.muted,
            fontSize = 14.sp,
            lineHeight = 21.sp,
            modifier = Modifier.padding(top = 10.dp),
        )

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
