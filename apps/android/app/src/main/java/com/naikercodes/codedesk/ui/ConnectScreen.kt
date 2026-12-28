// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only
package com.naikercodes.codedesk.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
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
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.naikercodes.codedesk.ConnectionUi
import com.naikercodes.codedesk.ConnectionViewModel
import com.naikercodes.codedesk.data.RecentPc
import com.naikercodes.codedesk.ui.theme.FieldShape
import com.naikercodes.codedesk.ui.theme.LocalPalette

@Composable
internal fun ConnectScreen(ui: ConnectionUi, vm: ConnectionViewModel) {
    val p = LocalPalette.current
    var visible by remember { mutableStateOf(false) }
    var renameTarget by remember { mutableStateOf<RecentPc?>(null) }
    var aliasDraft by remember { mutableStateOf("") }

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
        Spacer(Modifier.height(26.dp))
        FieldLabel("ID del equipo")
        OutlinedTextField(
            value = ui.id,
            onValueChange = vm::id,
            modifier = Modifier.fillMaxWidth(),
            singleLine = true,
            shape = FieldShape,
            placeholder = { Text("731 204 556", fontSize = 29.sp, color = p.muted.copy(alpha = 0.5f)) },
            textStyle = TextStyle(fontSize = 30.sp, fontFamily = FontFamily.Monospace, color = p.text),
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
        Spacer(Modifier.height(34.dp))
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
            var menuOpen by remember { mutableStateOf(false) }
            val title = pc.alias.ifBlank { "PC · ${formatId(pc.id)}" }
            val subtitle = if (pc.alias.isNotBlank()) {
                "${formatId(pc.id)} · ${if (pc.control) "Control" else "Solo ver"}"
            } else {
                if (pc.control) "Control · Tocar para usar" else "Solo ver · Tocar para usar"
            }
            HorizontalDivider(color = p.outline)
            Row(
                Modifier
                    .fillMaxWidth()
                    .clickable { vm.select(pc) }
                    .heightIn(min = 80.dp)
                    .padding(vertical = 12.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Icon(Icons.Outlined.DesktopWindows, null, Modifier.size(28.dp), tint = p.muted)
                Column(Modifier.weight(1f).padding(horizontal = 14.dp)) {
                    Text(title, fontSize = 18.sp, color = p.text, fontWeight = FontWeight.Medium)
                    Text(subtitle, color = p.muted, fontSize = 14.sp, modifier = Modifier.padding(top = 3.dp))
                }
                Box {
                    IconButton(onClick = { menuOpen = true }) {
                        Icon(Icons.Outlined.MoreVert, "Opciones de $title", tint = p.muted)
                    }
                    DropdownMenu(expanded = menuOpen, onDismissRequest = { menuOpen = false }) {
                        DropdownMenuItem(
                            text = { Text("Renombrar") },
                            leadingIcon = { Icon(Icons.Outlined.Edit, null) },
                            onClick = {
                                menuOpen = false
                                aliasDraft = pc.alias
                                renameTarget = pc
                            },
                        )
                        DropdownMenuItem(
                            text = { Text("Eliminar", color = p.danger) },
                            leadingIcon = { Icon(Icons.Outlined.Delete, null, tint = p.danger) },
                            onClick = {
                                menuOpen = false
                                vm.removeRecent(pc)
                            },
                        )
                    }
                }
                Icon(Icons.Outlined.ChevronRight, "Seleccionar $title", tint = p.muted)
            }
        }
        Spacer(Modifier.height(16.dp))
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
