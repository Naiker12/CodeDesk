// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only
package com.naikercodes.codedesk.ui

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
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
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.*
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.naikercodes.codedesk.ConnectionUi
import com.naikercodes.codedesk.ConnectionViewModel
import com.naikercodes.codedesk.core.ConnectionPhase

private val Ink = Color(0xFF080E0B)
private val Surface = Color(0xFF101A14)
private val Outline = Color(0xFF2B3B30)
private val Muted = Color(0xFF9EAEA3)
private val Lime = Color(0xFFD9F24F)
private val Paper = Color(0xFFF1F4EE)
private val Red = Color(0xFFFF6B67)
private val Shape = RoundedCornerShape(14.dp)

@Composable
fun CodeDeskApp(ui: ConnectionUi, vm: ConnectionViewModel) {
    MaterialTheme(colorScheme = darkColorScheme(primary = Lime, onPrimary = Ink, background = Ink,
        surface = Surface, onSurface = Paper, onBackground = Paper, outline = Outline, error = Red)) {
        Surface(Modifier.fillMaxSize(), color = Ink) {
            Column(Modifier.safeDrawingPadding().imePadding()) {
                Header(ui.settings, ui.phase == null, { vm.settings(!ui.settings) })
                HorizontalDivider(color = Outline)
                Box(Modifier.weight(1f).fillMaxWidth(), contentAlignment = Alignment.TopCenter) {
                    when {
                        ui.settings -> Settings(ui, vm)
                        ui.phase != null -> ConnectionStatus(ui, vm)
                        else -> Connect(ui, vm)
                    }
                }
            }
        }
    }
    BackHandler(ui.settings || ui.phase != null) {
        if (ui.settings) vm.settings(false) else vm.disconnect()
    }
}

@Composable
private fun Header(settings: Boolean, enabled: Boolean, onSettings: () -> Unit) {
    Row(Modifier.fillMaxWidth().height(80.dp).padding(horizontal = 22.dp), verticalAlignment = Alignment.CenterVertically) {
        Icon(Icons.Outlined.Code, null, Modifier.size(34.dp), tint = Muted)
        Text("CodeDesk", Modifier.weight(1f).padding(start = 14.dp), fontSize = 24.sp, fontWeight = FontWeight.Medium)
        IconButton(onClick = onSettings, enabled = enabled) {
            Icon(if (settings) Icons.Outlined.Close else Icons.Outlined.Settings, if (settings) "Cerrar ajustes" else "Ajustes", tint = Muted)
        }
    }
}

@Composable
private fun Connect(ui: ConnectionUi, vm: ConnectionViewModel) {
    var visible by remember { mutableStateOf(false) }
    Column(Modifier.widthIn(max = 560.dp).fillMaxWidth().verticalScroll(rememberScrollState()).padding(22.dp)) {
        Spacer(Modifier.height(16.dp))
        Text("¿A qué PC te conectas?", fontSize = 29.sp, lineHeight = 35.sp, fontWeight = FontWeight.SemiBold)
        Spacer(Modifier.height(30.dp))
        Label("ID del equipo")
        OutlinedTextField(ui.id, vm::id, Modifier.fillMaxWidth(), singleLine = true, shape = Shape,
            placeholder = { Text("731 204 556", fontSize = 29.sp, color = Muted.copy(alpha = .5f)) },
            textStyle = TextStyle(fontSize = 30.sp, fontFamily = FontFamily.Monospace, color = Paper),
            visualTransformation = DeviceIdTransformation,
            keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number, imeAction = ImeAction.Next),
            colors = fieldColors())
        Spacer(Modifier.height(22.dp))
        Label("Contraseña del PC")
        OutlinedTextField(ui.password, vm::password, Modifier.fillMaxWidth(), singleLine = true, shape = Shape,
            textStyle = TextStyle(fontSize = 22.sp, color = Paper),
            visualTransformation = if (visible) VisualTransformation.None else PasswordVisualTransformation(),
            trailingIcon = {
                IconButton(onClick = { visible = !visible }) {
                    Icon(if (visible) Icons.Outlined.VisibilityOff else Icons.Outlined.Lock,
                        if (visible) "Ocultar contraseña" else "Mostrar contraseña", tint = Muted)
                }
            },
            keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Password, autoCorrectEnabled = false, imeAction = ImeAction.Go),
            keyboardActions = KeyboardActions(onGo = { vm.connect() }), colors = fieldColors())
        Spacer(Modifier.height(22.dp))
        Row(Modifier.fillMaxWidth().border(1.dp, Outline, Shape).padding(5.dp)) {
            listOf(true to "Control", false to "Solo ver").forEach { (control, label) ->
                val selected = ui.control == control
                TextButton(onClick = { vm.mode(control) }, modifier = Modifier.weight(1f).heightIn(min = 48.dp)
                    .background(if (selected) Color(0xFF24332A) else Color.Transparent, RoundedCornerShape(10.dp))) {
                    Text(label, color = if (selected) Paper else Muted, fontSize = 17.sp)
                }
            }
        }
        ui.error?.let { ErrorMessage(it) }
        Spacer(Modifier.height(22.dp))
        Button(vm::connect, Modifier.fillMaxWidth().heightIn(min = 60.dp), shape = Shape) {
            Text("Conectar", fontSize = 22.sp, fontWeight = FontWeight.Medium)
        }
        Spacer(Modifier.height(36.dp))
        Text("Recientes", fontSize = 23.sp, fontWeight = FontWeight.SemiBold)
        Spacer(Modifier.height(20.dp))
        if (ui.recents.isEmpty()) {
            Text("Los PC a los que te conectes aparecerán aquí.", color = Muted, fontSize = 15.sp, lineHeight = 23.sp)
        }
        ui.recents.forEach { pc ->
            HorizontalDivider(color = Outline)
            Row(Modifier.fillMaxWidth().clickable { vm.select(pc) }.heightIn(min = 88.dp).padding(vertical = 16.dp), verticalAlignment = Alignment.CenterVertically) {
                Icon(Icons.Outlined.DesktopWindows, null, Modifier.size(29.dp), tint = Muted)
                Column(Modifier.weight(1f).padding(horizontal = 16.dp)) {
                    Text("PC · ${formatId(pc.id)}", fontSize = 18.sp)
                    Text("Tocar para conectar", color = Muted, fontSize = 14.sp, modifier = Modifier.padding(top = 4.dp))
                }
                Icon(Icons.Outlined.ChevronRight, "Seleccionar PC ${formatId(pc.id)}", tint = Muted)
            }
        }
        Spacer(Modifier.height(18.dp))
    }
}

@Composable
private fun Settings(ui: ConnectionUi, vm: ConnectionViewModel) {
    var server by rememberSaveable(ui.server) { mutableStateOf(ui.server) }
    var relay by rememberSaveable(ui.relay) { mutableStateOf(ui.relay) }
    Column(Modifier.widthIn(max = 560.dp).fillMaxWidth().verticalScroll(rememberScrollState()).padding(22.dp)) {
        Text("Ajustes", fontSize = 29.sp, fontWeight = FontWeight.SemiBold)
        Spacer(Modifier.height(28.dp))
        Label("Servidor rendezvous")
        OutlinedTextField(server, { server = it }, Modifier.fillMaxWidth(), singleLine = true, shape = Shape,
            placeholder = { Text("http://192.168.1.10:21116", fontSize = 14.sp) },
            keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Uri, autoCorrectEnabled = false), colors = fieldColors())
        Text("Usa la misma dirección en el PC y en el teléfono. Para la primera prueba, conecta ambos a la misma Wi-Fi.", color = Muted, fontSize = 15.sp,
            lineHeight = 23.sp, modifier = Modifier.padding(vertical = 16.dp))
        Text("127.0.0.1 en el teléfono apunta al propio teléfono. Usa la IP local del PC. HTTP está habilitado para pruebas; para Internet, usa HTTPS.",
            color = Muted, fontSize = 14.sp, lineHeight = 22.sp)
        Spacer(Modifier.height(22.dp))
        Row(verticalAlignment = Alignment.CenterVertically) {
            Column(Modifier.weight(1f)) {
                Text("Permitir relay", fontSize = 18.sp)
                Text("Para redes distintas; actívalo también en el PC.", color = Muted, fontSize = 14.sp)
            }
            Switch(relay, { relay = it })
        }
        ui.error?.let { ErrorMessage(it) }
        Spacer(Modifier.height(28.dp))
        Button({ vm.saveSettings(server, relay) }, Modifier.fillMaxWidth().heightIn(min = 56.dp), shape = Shape) { Text("Guardar", fontSize = 18.sp) }
    }
}

@Composable
private fun ConnectionStatus(ui: ConnectionUi, vm: ConnectionViewModel) {
    val connected = ui.phase == ConnectionPhase.CONNECTED
    val waiting = ui.phase == ConnectionPhase.WAITING_FOR_CONSENT
    Column(Modifier.widthIn(max = 560.dp).fillMaxWidth().verticalScroll(rememberScrollState()).padding(26.dp),
        horizontalAlignment = Alignment.CenterHorizontally) {
        Spacer(Modifier.height(48.dp))
        Box(Modifier.size(100.dp).border(1.dp, Outline, CircleShape).background(Surface, CircleShape), contentAlignment = Alignment.Center) {
            Icon(if (connected) Icons.Outlined.Check else Icons.Outlined.DesktopWindows, null, Modifier.size(44.dp), tint = if (connected) Lime else Muted)
        }
        Spacer(Modifier.height(30.dp))
        Text(if (connected) "Conexión aceptada" else if (waiting) "Acepta la solicitud en tu PC" else "Conectando al PC…",
            fontSize = 27.sp, fontWeight = FontWeight.SemiBold, lineHeight = 34.sp)
        Text(formatId(ui.id), color = Muted, fontFamily = FontFamily.Monospace, fontSize = 24.sp, modifier = Modifier.padding(vertical = 20.dp))
        if (connected) {
            Text(if (ui.inputGranted) "El PC autorizó el modo Control." else "El PC autorizó el modo Solo ver.", color = Paper, fontSize = 17.sp)
            Text("La conexión está lista. Esta versión todavía no muestra el escritorio remoto.",
                color = Muted, fontSize = 15.sp, lineHeight = 23.sp, modifier = Modifier.padding(top = 16.dp))
        } else {
            CircularProgressIndicator(Modifier.size(25.dp), color = Lime, strokeWidth = 2.dp)
            Text(if (waiting) "CodeDesk está esperando tu autorización en el equipo remoto." else if (ui.phase == ConnectionPhase.RESOLVING)
                "Buscando el ID en tu servidor rendezvous…" else "Estableciendo una conexión segura…",
                color = Muted, fontSize = 16.sp, lineHeight = 24.sp, modifier = Modifier.padding(top = 22.dp))
        }
        Spacer(Modifier.height(40.dp))
        OutlinedButton(vm::disconnect, Modifier.fillMaxWidth().heightIn(min = 56.dp), shape = Shape, border = BorderStroke(1.dp, Outline)) {
            Text(if (connected) "Desconectar" else "Cancelar", color = if (connected) Red else Paper, fontSize = 18.sp)
        }
    }
}

@Composable private fun Label(text: String) { Text(text, color = Muted, fontSize = 17.sp, modifier = Modifier.padding(bottom = 10.dp)) }
@Composable private fun ErrorMessage(text: String) {
    Text(text, color = Red, fontSize = 14.sp, lineHeight = 21.sp, modifier = Modifier.fillMaxWidth().padding(top = 16.dp))
}
@Composable private fun fieldColors() = OutlinedTextFieldDefaults.colors(unfocusedBorderColor = Outline, focusedBorderColor = Lime,
    unfocusedContainerColor = Surface, focusedContainerColor = Surface, cursorColor = Lime)

internal fun formatId(value: String) = value.chunked(3).joinToString(" ")

internal object DeviceIdTransformation : VisualTransformation {
    override fun filter(text: AnnotatedString): TransformedText = TransformedText(AnnotatedString(formatId(text.text)), object : OffsetMapping {
        override fun originalToTransformed(offset: Int) = offset + ((offset - 1).coerceAtLeast(0) / 3)
        override fun transformedToOriginal(offset: Int) = (offset - (if (offset > 3) 1 else 0) - (if (offset > 7) 1 else 0)).coerceIn(0, text.length)
    })
}
