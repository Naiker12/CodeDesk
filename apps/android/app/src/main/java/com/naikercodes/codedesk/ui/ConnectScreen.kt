// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only
package com.naikercodes.codedesk.ui

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.naikercodes.codedesk.ConnectionUi
import com.naikercodes.codedesk.ConnectionViewModel
import com.naikercodes.codedesk.data.RecentPc
import com.naikercodes.codedesk.ui.theme.FieldShape
import com.naikercodes.codedesk.ui.theme.GeistMonoFontFamily
import com.naikercodes.codedesk.ui.theme.LocalPalette
import kotlinx.coroutines.delay

@OptIn(ExperimentalFoundationApi::class)
@Composable
internal fun ConnectScreen(ui: ConnectionUi, vm: ConnectionViewModel) {
    val p = LocalPalette.current
    var visible by remember { mutableStateOf(false) }
    var actionsTarget by remember { mutableStateOf<RecentPc?>(null) }
    var renameTarget by remember { mutableStateOf<RecentPc?>(null) }
    var aliasDraft by remember { mutableStateOf("") }

    val recentsKey = remember(ui.recents) { ui.recents.map { it.server to it.id } }
    LaunchedEffect(recentsKey) {
        if (recentsKey.isEmpty()) return@LaunchedEffect
        while (true) {
            vm.refreshPresence()
            delay(30_000L)
        }
    }

    Column(
        Modifier
            .widthIn(max = 560.dp)
            .fillMaxWidth()
            .verticalScroll(rememberScrollState())
            .padding(22.dp),
    ) {
        Spacer(Modifier.height(12.dp))
        Text(
            "¿A qué PC te conectas?",
            fontSize = 29.sp,
            lineHeight = 35.sp,
            fontWeight = FontWeight.SemiBold,
            color = p.text,
        )
        ui.infoBanner?.let { banner ->
            Spacer(Modifier.height(14.dp))
            Row(
                Modifier
                    .fillMaxWidth()
                    .border(1.dp, p.accent.copy(alpha = 0.55f), FieldShape)
                    .background(p.surface, FieldShape)
                    .padding(horizontal = 14.dp, vertical = 12.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Icon(Icons.Outlined.Wifi, null, Modifier.size(18.dp), tint = p.accent)
                Text(
                    banner,
                    color = p.text,
                    fontSize = 13.sp,
                    lineHeight = 19.sp,
                    modifier = Modifier.weight(1f).padding(horizontal = 10.dp),
                )
                IconButton(onClick = vm::clearBanner, modifier = Modifier.size(30.dp)) {
                    Icon(Icons.Outlined.Close, "Cerrar aviso", Modifier.size(16.dp), tint = p.muted)
                }
            }
        }
        Spacer(Modifier.height(26.dp))
        FieldLabel("ID del equipo")
        OutlinedTextField(
            value = ui.id,
            onValueChange = vm::id,
            modifier = Modifier.fillMaxWidth(),
            singleLine = true,
            shape = FieldShape,
            placeholder = { Text("731 204 556", fontSize = 29.sp, color = p.muted.copy(alpha = 0.5f)) },
            textStyle = TextStyle(fontSize = 30.sp, fontFamily = GeistMonoFontFamily, color = p.text),
            visualTransformation = DeviceIdTransformation,
            keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number, imeAction = ImeAction.Next),
            colors = codeDeskFieldColors(),
        )
        Spacer(Modifier.height(20.dp))
        FieldLabel("Contraseña del PC")
        OutlinedTextField(
            value = ui.password,
            onValueChange = vm::password,
            modifier = Modifier.fillMaxWidth(),
            singleLine = true,
            shape = FieldShape,
            textStyle = TextStyle(fontSize = 22.sp, color = p.text),
            visualTransformation = if (visible) VisualTransformation.None else PasswordVisualTransformation(),
            trailingIcon = {
                IconButton(onClick = { visible = !visible }) {
                    Icon(
                        if (visible) Icons.Outlined.VisibilityOff else Icons.Outlined.Lock,
                        if (visible) "Ocultar contraseña" else "Mostrar contraseña",
                        tint = p.muted,
                    )
                }
            },
            keyboardOptions = KeyboardOptions(
                keyboardType = KeyboardType.Password,
                autoCorrectEnabled = false,
                imeAction = ImeAction.Go,
            ),
            keyboardActions = KeyboardActions(onGo = { vm.connect() }),
            colors = codeDeskFieldColors(),
        )
        Spacer(Modifier.height(20.dp))
        Row(Modifier.fillMaxWidth().border(1.dp, p.outline, FieldShape).padding(5.dp)) {
            listOf(true to "Control", false to "Solo ver").forEach { (control, label) ->
                val selected = ui.control == control
                TextButton(
                    onClick = { vm.mode(control) },
                    modifier = Modifier
                        .weight(1f)
                        .heightIn(min = 48.dp)
                        .background(
                            if (selected) p.selectedSegment else Color.Transparent,
                            RoundedCornerShape(10.dp),
                        ),
                ) {
                    Text(label, color = if (selected) p.text else p.muted, fontSize = 17.sp)
                }
            }
        }
        ui.inlineError?.let { InlineError(it) }
        Spacer(Modifier.height(20.dp))
        Button(
            onClick = vm::connect,
            modifier = Modifier.fillMaxWidth().heightIn(min = 58.dp),
            shape = FieldShape,
            colors = ButtonDefaults.buttonColors(containerColor = p.accent, contentColor = p.accentInk),
        ) {
            Text("Conectar", fontSize = 21.sp, fontWeight = FontWeight.Medium)
        }
        Spacer(Modifier.height(14.dp))
        OutlinedButton(
            onClick = vm::discoverLan,
            enabled = !ui.discovering,
            modifier = Modifier.fillMaxWidth().heightIn(min = 50.dp),
            shape = FieldShape,
            border = BorderStroke(1.dp, p.outline),
        ) {
            if (ui.discovering) {
                CircularProgressIndicator(Modifier.size(18.dp), color = p.accent, strokeWidth = 2.dp)
                Spacer(Modifier.width(10.dp))
                Text("Buscando PC en Wi-Fi / LAN…", color = p.text, fontSize = 15.sp)
            } else {
                Icon(Icons.Outlined.WifiFind, null, Modifier.size(19.dp), tint = p.accent)
                Spacer(Modifier.width(8.dp))
                Text("Buscar PC en mi red", color = p.text, fontSize = 15.sp)
            }
        }
        ui.discoveredPcs.forEach { pc ->
            Spacer(Modifier.height(8.dp))
            Row(
                Modifier
                    .fillMaxWidth()
                    .border(1.dp, p.accent.copy(alpha = 0.5f), FieldShape)
                    .background(p.surface, FieldShape)
                    .clickable { vm.selectDiscovered(pc) }
                    .padding(horizontal = 14.dp, vertical = 12.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Icon(Icons.Outlined.DesktopWindows, null, Modifier.size(24.dp), tint = p.accent)
                Column(Modifier.weight(1f).padding(horizontal = 12.dp)) {
                    val label = if (pc.id.isNotBlank()) "${pc.name} · ${formatId(pc.id)}" else pc.name
                    Text(label, fontSize = 15.sp, color = p.text, fontWeight = FontWeight.Medium)
                    Text(pc.url, fontSize = 12.sp, color = p.muted)
                }
                Icon(Icons.Outlined.ChevronRight, "Usar ${pc.name}", tint = p.accent)
            }
        }
        ui.discoveryNote?.let { note ->
            Text(
                note,
                color = p.muted,
                fontSize = 13.sp,
                lineHeight = 19.sp,
                modifier = Modifier.padding(top = 10.dp),
            )
        }
        Spacer(Modifier.height(28.dp))
        Text("Recientes", fontSize = 22.sp, fontWeight = FontWeight.SemiBold, color = p.text)
        Spacer(Modifier.height(14.dp))
        if (ui.recents.isEmpty()) {
            Text(
                "Los PC a los que te conectes aparecerán aquí.",
                color = p.muted,
                fontSize = 15.sp,
                lineHeight = 23.sp,
            )
        }
        ui.recents.forEach { pc ->
            val title = pc.alias.ifBlank { "PC · ${formatId(pc.id)}" }
            val subtitle = if (pc.alias.isNotBlank()) {
                "${formatId(pc.id)} · ${if (pc.control) "Control" else "Solo ver"}"
            } else {
                if (pc.control) "Control" else "Solo ver"
            }
            val isOnline = ui.presence[pc.server to pc.id]
            HorizontalDivider(color = p.outline)
            Row(
                Modifier
                    .fillMaxWidth()
                    .combinedClickable(
                        onClick = { vm.select(pc) },
                        onLongClick = { actionsTarget = pc },
                        onLongClickLabel = "Renombrar o eliminar $title",
                    )
                    .heightIn(min = 80.dp)
                    .padding(vertical = 12.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Icon(Icons.Outlined.DesktopWindows, null, Modifier.size(28.dp), tint = p.muted)
                Column(Modifier.weight(1f).padding(horizontal = 14.dp)) {
                    Text(
                        title,
                        fontSize = 18.sp,
                        color = p.text,
                        fontWeight = FontWeight.Medium,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    Text(
                        subtitle,
                        color = p.muted,
                        fontSize = 14.sp,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.padding(top = 3.dp),
                    )
                }
                if (isOnline != null) {
                    Row(
                        modifier = Modifier.padding(end = 8.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        Box(
                            Modifier
                                .size(7.dp)
                                .background(
                                    if (isOnline) p.online else p.muted.copy(alpha = 0.55f),
                                    CircleShape,
                                ),
                        )
                        Text(
                            if (isOnline) "En línea" else "Desconectado",
                            color = if (isOnline) p.online else p.muted,
                            fontSize = 13.sp,
                            fontWeight = FontWeight.Medium,
                            maxLines = 1,
                        )
                    }
                }
                Icon(Icons.Outlined.ChevronRight, "Seleccionar $title", tint = p.muted)
            }
        }
        Spacer(Modifier.height(16.dp))
    }

    actionsTarget?.let { target ->
        val title = target.alias.ifBlank { "PC · ${formatId(target.id)}" }
        AlertDialog(
            onDismissRequest = { actionsTarget = null },
            containerColor = p.surface,
            titleContentColor = p.text,
            textContentColor = p.text,
            title = { Text(title, maxLines = 1, overflow = TextOverflow.Ellipsis) },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                    Row(
                        Modifier
                            .fillMaxWidth()
                            .clickable {
                                actionsTarget = null
                                aliasDraft = target.alias
                                renameTarget = target
                            }
                            .padding(vertical = 12.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(12.dp),
                    ) {
                        Icon(Icons.Outlined.Edit, null, tint = p.text)
                        Text("Renombrar", fontSize = 16.sp, color = p.text)
                    }
                    Row(
                        Modifier
                            .fillMaxWidth()
                            .clickable {
                                actionsTarget = null
                                vm.removeRecent(target)
                            }
                            .padding(vertical = 12.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(12.dp),
                    ) {
                        Icon(Icons.Outlined.Delete, null, tint = p.danger)
                        Text("Eliminar", fontSize = 16.sp, color = p.danger)
                    }
                }
            },
            confirmButton = {},
            dismissButton = {
                TextButton(onClick = { actionsTarget = null }) { Text("Cancelar", color = p.muted) }
            },
        )
    }

    renameTarget?.let { target ->
        AlertDialog(
            onDismissRequest = { renameTarget = null },
            containerColor = p.surface,
            titleContentColor = p.text,
            textContentColor = p.text,
            title = { Text("Nombre del PC") },
            text = {
                OutlinedTextField(
                    value = aliasDraft,
                    onValueChange = { aliasDraft = it.take(40) },
                    singleLine = true,
                    shape = FieldShape,
                    placeholder = { Text("PC-Oficina") },
                    colors = codeDeskFieldColors(),
                )
            },
            confirmButton = {
                TextButton(onClick = {
                    vm.renameRecent(target, aliasDraft)
                    renameTarget = null
                }) { Text("Guardar", color = p.accent) }
            },
            dismissButton = {
                TextButton(onClick = { renameTarget = null }) { Text("Cancelar", color = p.muted) }
            },
        )
    }
}
