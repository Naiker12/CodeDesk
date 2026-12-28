// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only
package com.naikercodes.codedesk.ui

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.ReceiptLong
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.naikercodes.codedesk.ConnectionUi
import com.naikercodes.codedesk.ConnectionViewModel
import com.naikercodes.codedesk.data.*
import com.naikercodes.codedesk.sanitizeDeviceId
import com.naikercodes.codedesk.ui.theme.FieldShape
import com.naikercodes.codedesk.ui.theme.GeistMonoFontFamily
import com.naikercodes.codedesk.ui.theme.LocalPalette
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

private val BOTTOM_FAB_CLEARANCE = 88.dp

@Composable
private fun ScreenHeading(title: String, subtitle: String, trailing: @Composable (() -> Unit)? = null) {
    val p = LocalPalette.current
    Row(
        Modifier.fillMaxWidth(),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.SpaceBetween,
    ) {
        Column(Modifier.weight(1f).padding(end = if (trailing != null) 12.dp else 0.dp)) {
            Text(title, fontSize = 27.sp, fontWeight = FontWeight.SemiBold, color = p.text)
            Text(subtitle, fontSize = 13.sp, lineHeight = 19.sp, color = p.muted, modifier = Modifier.padding(top = 4.dp))
        }
        trailing?.invoke()
    }
}

@Composable
private fun EmptyCard(icon: ImageVector, title: String, detail: String, actionLabel: String? = null, onAction: (() -> Unit)? = null) {
    val p = LocalPalette.current
    Column(
        Modifier
            .fillMaxWidth()
            .border(1.dp, p.outline, RoundedCornerShape(14.dp))
            .background(p.surface, RoundedCornerShape(14.dp))
            .padding(horizontal = 24.dp, vertical = 34.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Icon(icon, null, Modifier.size(34.dp), tint = p.muted)
        Spacer(Modifier.height(14.dp))
        Text(title, fontSize = 17.sp, fontWeight = FontWeight.SemiBold, color = p.text, textAlign = TextAlign.Center)
        Spacer(Modifier.height(6.dp))
        Text(detail, fontSize = 13.sp, lineHeight = 20.sp, color = p.muted, textAlign = TextAlign.Center)
        if (actionLabel != null && onAction != null) {
            Spacer(Modifier.height(18.dp))
            OutlinedButton(
                onClick = onAction,
                shape = RoundedCornerShape(10.dp),
                border = BorderStroke(1.dp, p.outline),
            ) {
                Text(actionLabel, color = p.text, fontSize = 14.sp, fontWeight = FontWeight.Medium)
            }
        }
    }
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
internal fun ContactsScreen(ui: ConnectionUi, vm: ConnectionViewModel) {
    val p = LocalPalette.current
    var query by remember { mutableStateOf("") }
    var favoritesOnly by remember { mutableStateOf(false) }
    var dialogOpen by remember { mutableStateOf(false) }
    var editing by remember { mutableStateOf<SavedContact?>(null) }
    var actionsTarget by remember { mutableStateOf<SavedContact?>(null) }

    val filtered = remember(ui.contacts, query, favoritesOnly) {
        filterContacts(ui.contacts, query, favoritesOnly)
    }

    Column(
        Modifier
            .widthIn(max = 560.dp)
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(horizontal = 20.dp, vertical = 18.dp)
            .padding(bottom = BOTTOM_FAB_CLEARANCE),
    ) {
        ScreenHeading(
            title = "Contactos",
            subtitle = "Equipos guardados localmente en este teléfono.",
            trailing = {
                OutlinedButton(
                    onClick = {
                        editing = null
                        dialogOpen = true
                    },
                    shape = RoundedCornerShape(10.dp),
                    border = BorderStroke(1.dp, p.accent.copy(alpha = 0.6f)),
                    contentPadding = PaddingValues(horizontal = 12.dp, vertical = 8.dp),
                ) {
                    Icon(Icons.Outlined.Add, null, Modifier.size(16.dp), tint = p.accent)
                    Spacer(Modifier.width(4.dp))
                    Text("Agregar", color = p.text, fontSize = 13.sp, fontWeight = FontWeight.Medium)
                }
            },
        )
        Spacer(Modifier.height(16.dp))
        if (ui.contacts.isNotEmpty()) {
            OutlinedTextField(
                value = query,
                onValueChange = { query = it },
                modifier = Modifier.fillMaxWidth(),
                singleLine = true,
                shape = RoundedCornerShape(12.dp),
                leadingIcon = { Icon(Icons.Outlined.Search, null, Modifier.size(18.dp), tint = p.muted) },
                placeholder = { Text("Buscar por nombre, ID o servidor", fontSize = 14.sp, color = p.muted.copy(alpha = 0.65f)) },
                colors = codeDeskFieldColors(),
            )
            Spacer(Modifier.height(10.dp))
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                FilterChipButton("Todos (${ui.contacts.size})", !favoritesOnly) { favoritesOnly = false }
                FilterChipButton("Favoritos (${ui.contacts.count { it.favorite }})", favoritesOnly) { favoritesOnly = true }
            }
            Spacer(Modifier.height(14.dp))
        }

        if (ui.contacts.isEmpty()) {
            EmptyCard(
                icon = Icons.Outlined.PeopleOutline,
                title = "No hay equipos guardados",
                detail = "Guarda tus PC frecuentes aquí o usa «Guardar en Contactos» con pulsación larga en Recientes.",
                actionLabel = "Agregar equipo",
                onAction = {
                    editing = null
                    dialogOpen = true
                },
            )
        } else if (filtered.isEmpty()) {
            EmptyCard(
                icon = Icons.Outlined.SearchOff,
                title = "Sin coincidencias",
                detail = "Prueba otro nombre, ID o quita el filtro de favoritos.",
            )
        } else {
            HorizontalDivider(color = p.outline)
            filtered.forEach { contact ->
                val title = contact.alias.ifBlank { "PC · ${formatId(contact.id)}" }
                val isOnline = ui.presence[contact.server to contact.id]
                Row(
                    Modifier
                        .fillMaxWidth()
                        .combinedClickable(
                            onClick = { vm.selectContact(contact) },
                            onLongClick = { actionsTarget = contact },
                            onLongClickLabel = "Editar o eliminar $title",
                        )
                        .padding(vertical = 12.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    IconButton(onClick = { vm.toggleContactFavorite(contact) }, modifier = Modifier.size(36.dp)) {
                        Icon(
                            if (contact.favorite) Icons.Outlined.Star else Icons.Outlined.StarBorder,
                            if (contact.favorite) "Quitar favorito" else "Marcar favorito",
                            tint = if (contact.favorite) p.accent else p.muted,
                            modifier = Modifier.size(20.dp),
                        )
                    }
                    Column(Modifier.weight(1f).padding(horizontal = 8.dp)) {
                        Text(title, fontSize = 16.sp, fontWeight = FontWeight.Medium, color = p.text, maxLines = 1, overflow = TextOverflow.Ellipsis)
                        Text(
                            "${formatId(contact.id)} · ${if (contact.control) "Control" else "Solo ver"}",
                            fontSize = 12.sp,
                            fontFamily = GeistMonoFontFamily,
                            color = p.muted,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                            modifier = Modifier.padding(top = 2.dp),
                        )
                    }
                    if (isOnline != null) {
                        Row(
                            modifier = Modifier.padding(end = 6.dp),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(3.dp),
                        ) {
                            if (isOnline) {
                                PulsingStatusDot(color = p.online, size = 6.dp)
                            } else {
                                Box(
                                    Modifier
                                        .padding(horizontal = 3.dp)
                                        .size(6.dp)
                                        .background(p.muted.copy(alpha = 0.55f), CircleShape),
                                )
                            }
                            Text(
                                if (isOnline) "En línea" else "Desconectado",
                                fontSize = 12.sp,
                                color = if (isOnline) p.online else p.muted,
                                fontWeight = FontWeight.Medium,
                                maxLines = 1,
                            )
                        }
                    }
                    Icon(Icons.Outlined.ChevronRight, "Usar $title", tint = p.muted, modifier = Modifier.size(20.dp))
                }
                HorizontalDivider(color = p.outline)
            }
        }
    }

    if (dialogOpen) {
        ContactEditorDialog(
            initial = editing,
            defaultServer = ui.server,
            onDismiss = { dialogOpen = false },
            onSave = { id, server, alias, control, fav ->
                vm.saveContact(id, server, alias, control, fav)
            },
        )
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
                                editing = target
                                dialogOpen = true
                            }
                            .padding(vertical = 12.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(12.dp),
                    ) {
                        Icon(Icons.Outlined.Edit, null, tint = p.text)
                        Text("Editar", fontSize = 16.sp, color = p.text)
                    }
                    Row(
                        Modifier
                            .fillMaxWidth()
                            .clickable {
                                actionsTarget = null
                                vm.removeContact(target)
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
}

@Composable
private fun ContactEditorDialog(
    initial: SavedContact?,
    defaultServer: String,
    onDismiss: () -> Unit,
    onSave: (id: String, server: String, alias: String, control: Boolean, favorite: Boolean) -> String?,
) {
    val p = LocalPalette.current
    var id by remember { mutableStateOf(initial?.id.orEmpty()) }
    var server by remember { mutableStateOf(initial?.server ?: defaultServer) }
    var alias by remember { mutableStateOf(initial?.alias.orEmpty()) }
    var control by remember { mutableStateOf(initial?.control ?: true) }
    var favorite by remember { mutableStateOf(initial?.favorite ?: false) }
    var error by remember { mutableStateOf<String?>(null) }

    AlertDialog(
        onDismissRequest = onDismiss,
        containerColor = p.surface,
        titleContentColor = p.text,
        textContentColor = p.text,
        title = { Text(if (initial == null) "Agregar equipo" else "Editar equipo") },
        text = {
            Column(
                Modifier.verticalScroll(rememberScrollState()),
                verticalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                OutlinedTextField(
                    value = alias,
                    onValueChange = { alias = it.take(40); error = null },
                    singleLine = true,
                    shape = FieldShape,
                    label = { Text("Nombre (opcional)") },
                    placeholder = { Text("Nombre del equipo") },
                    colors = codeDeskFieldColors(),
                )
                OutlinedTextField(
                    value = id,
                    onValueChange = { id = sanitizeDeviceId(it); error = null },
                    singleLine = true,
                    shape = FieldShape,
                    label = { Text("ID del equipo") },
                    placeholder = { Text("000 000 000") },
                    textStyle = TextStyle(fontFamily = GeistMonoFontFamily, color = p.text),
                    visualTransformation = DeviceIdTransformation,
                    keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number),
                    colors = codeDeskFieldColors(),
                )
                OutlinedTextField(
                    value = server,
                    onValueChange = { server = it; error = null },
                    singleLine = true,
                    shape = FieldShape,
                    label = { Text("Servidor rendezvous") },
                    placeholder = { Text("http://192.168.1.212:21116") },
                    textStyle = TextStyle(fontSize = 13.sp, fontFamily = GeistMonoFontFamily, color = p.text),
                    keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Uri, autoCorrectEnabled = false),
                    colors = codeDeskFieldColors(),
                )
                Row(
                    Modifier.fillMaxWidth(),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.SpaceBetween,
                ) {
                    Text("Modo Control", color = p.text, fontSize = 14.sp)
                    Switch(
                        checked = control,
                        onCheckedChange = { control = it },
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
                Row(
                    Modifier.fillMaxWidth(),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.SpaceBetween,
                ) {
                    Text("Favorito", color = p.text, fontSize = 14.sp)
                    Switch(
                        checked = favorite,
                        onCheckedChange = { favorite = it },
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
                error?.let { Text(it, color = p.danger, fontSize = 12.sp, lineHeight = 17.sp) }
            }
        },
        confirmButton = {
            TextButton(onClick = {
                val err = onSave(id, server, alias, control, favorite)
                if (err == null) onDismiss() else error = err
            }) { Text("Guardar", color = p.accent, fontWeight = FontWeight.SemiBold) }
        },
        dismissButton = {
            TextButton(onClick = onDismiss) { Text("Cancelar", color = p.muted) }
        },
    )
}

@Composable
internal fun HistoryScreen(ui: ConnectionUi, vm: ConnectionViewModel) {
    val p = LocalPalette.current
    var confirmClear by remember { mutableStateOf(false) }

    Column(
        Modifier
            .widthIn(max = 560.dp)
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(horizontal = 20.dp, vertical = 18.dp)
            .padding(bottom = BOTTOM_FAB_CLEARANCE),
    ) {
        ScreenHeading(
            title = "Historial",
            subtitle = "Registro real de sesiones iniciadas desde este teléfono.",
            trailing = if (ui.history.isNotEmpty()) {
                {
                    TextButton(onClick = { confirmClear = true }) {
                        Text("Vaciar", color = p.danger, fontSize = 13.sp, fontWeight = FontWeight.Medium)
                    }
                }
            } else null,
        )
        Spacer(Modifier.height(16.dp))
        if (ui.history.isEmpty()) {
            EmptyCard(
                icon = Icons.Outlined.History,
                title = "Sin sesiones registradas",
                detail = "Cuando intentes o completes una sesión remota, aparecerá aquí con fecha, duración y resultado.",
                actionLabel = "Ir a Inicio",
                onAction = { vm.navigate(AppPage.HOME) },
            )
        } else {
            HorizontalDivider(color = p.outline)
            ui.history.forEach { entry ->
                val title = entry.alias.ifBlank { "PC · ${formatId(entry.id)}" }
                val badgeColor = when (entry.outcome) {
                    HistoryOutcome.CONNECTED, HistoryOutcome.CLOSED -> p.online
                    HistoryOutcome.CANCELLED -> p.muted
                    else -> p.danger
                }
                Row(
                    Modifier
                        .fillMaxWidth()
                        .clickable {
                            vm.select(RecentPc(entry.id, entry.server, entry.control, entry.alias))
                            vm.navigate(AppPage.HOME)
                        }
                        .padding(vertical = 12.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Column(Modifier.weight(1f).padding(end = 10.dp)) {
                        Text(title, fontSize = 15.sp, fontWeight = FontWeight.Medium, color = p.text, maxLines = 1, overflow = TextOverflow.Ellipsis)
                        Text(
                            "${formatTimestamp(entry.startedAtMs)} · ${if (entry.control) "Control" else "Solo ver"}" +
                                if (entry.durationSec > 0) " · ${formatDurationSec(entry.durationSec)}" else "",
                            fontSize = 12.sp,
                            fontFamily = GeistMonoFontFamily,
                            color = p.muted,
                            modifier = Modifier.padding(top = 3.dp),
                        )
                    }
                    Surface(
                        shape = RoundedCornerShape(999.dp),
                        color = badgeColor.copy(alpha = 0.14f),
                        border = BorderStroke(1.dp, badgeColor.copy(alpha = 0.45f)),
                    ) {
                        Text(
                            entry.outcome.label,
                            color = badgeColor,
                            fontSize = 11.sp,
                            fontWeight = FontWeight.Medium,
                            modifier = Modifier.padding(horizontal = 9.dp, vertical = 4.dp),
                            maxLines = 1,
                        )
                    }
                }
                HorizontalDivider(color = p.outline)
            }
        }
    }

    if (confirmClear) {
        ConfirmClearDialog(
            title = "Vaciar historial",
            body = "Se eliminarán las ${ui.history.size} entradas guardadas en este teléfono.",
            onConfirm = {
                confirmClear = false
                vm.clearHistory()
            },
            onDismiss = { confirmClear = false },
        )
    }
}

@Composable
internal fun AuditScreen(ui: ConnectionUi, vm: ConnectionViewModel) {
    val p = LocalPalette.current
    var category by remember { mutableStateOf<AuditCategory?>(null) }
    var confirmClear by remember { mutableStateOf(false) }
    val filtered = remember(ui.audit, category) { filterAudit(ui.audit, category) }

    Column(
        Modifier
            .widthIn(max = 560.dp)
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(horizontal = 20.dp, vertical = 18.dp)
            .padding(bottom = BOTTOM_FAB_CLEARANCE),
    ) {
        ScreenHeading(
            title = "Auditoría",
            subtitle = "Eventos locales de seguridad, sesiones y ajustes. Nunca guarda contraseñas.",
            trailing = if (ui.audit.isNotEmpty()) {
                {
                    TextButton(onClick = { confirmClear = true }) {
                        Text("Vaciar", color = p.danger, fontSize = 13.sp, fontWeight = FontWeight.Medium)
                    }
                }
            } else null,
        )
        Spacer(Modifier.height(14.dp))
        Row(
            Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            FilterChipButton("Todas", category == null) { category = null }
            AuditCategory.entries.forEach { cat ->
                FilterChipButton(cat.label, category == cat) { category = cat }
            }
        }
        Spacer(Modifier.height(14.dp))
        if (filtered.isEmpty()) {
            EmptyCard(
                icon = Icons.AutoMirrored.Outlined.ReceiptLong,
                title = "Sin eventos registrados",
                detail = "Los inicios de sesión, rechazos, cambios de ajustes y contactos se registrarán aquí localmente.",
            )
        } else {
            HorizontalDivider(color = p.outline)
            filtered.forEach { event ->
                val catColor = when (event.category) {
                    AuditCategory.SECURITY -> p.danger
                    AuditCategory.SESSION -> p.online
                    AuditCategory.SETTINGS -> p.accent
                    AuditCategory.CONTACTS -> p.muted
                }
                Column(Modifier.fillMaxWidth().padding(vertical = 11.dp)) {
                    Row(
                        Modifier.fillMaxWidth(),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.SpaceBetween,
                    ) {
                        Text(
                            event.category.label.uppercase(Locale.ROOT),
                            color = catColor,
                            fontSize = 10.sp,
                            fontWeight = FontWeight.SemiBold,
                            letterSpacing = 0.8.sp,
                        )
                        Text(
                            formatTimestamp(event.timestampMs),
                            color = p.muted,
                            fontSize = 11.sp,
                            fontFamily = GeistMonoFontFamily,
                        )
                    }
                    Text(
                        event.message,
                        color = p.text,
                        fontSize = 14.sp,
                        lineHeight = 20.sp,
                        modifier = Modifier.padding(top = 4.dp),
                    )
                }
                HorizontalDivider(color = p.outline)
            }
        }
    }

    if (confirmClear) {
        ConfirmClearDialog(
            title = "Vaciar auditoría",
            body = "Se borrarán todos los eventos locales de auditoría en este teléfono.",
            onConfirm = {
                confirmClear = false
                vm.clearAudit()
            },
            onDismiss = { confirmClear = false },
        )
    }
}

@Composable
internal fun FilesUnavailableScreen(vm: ConnectionViewModel) {
    val p = LocalPalette.current
    Column(
        Modifier
            .widthIn(max = 560.dp)
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(horizontal = 20.dp, vertical = 18.dp)
            .padding(bottom = BOTTOM_FAB_CLEARANCE),
    ) {
        ScreenHeading(
            title = "Archivos",
            subtitle = "Transferencia cifrada entre el PC y el teléfono.",
        )
        Spacer(Modifier.height(22.dp))
        EmptyCard(
            icon = Icons.Outlined.FolderOpen,
            title = "Próximamente en Android",
            detail = "La transferencia de archivos requiere soporte en mobile-core y confirmación explícita en ambos equipos. Mientras tanto puedes ver y controlar tu PC desde Inicio.",
            actionLabel = "Volver a Inicio",
            onAction = { vm.navigate(AppPage.HOME) },
        )
        Spacer(Modifier.height(14.dp))
        Surface(
            modifier = Modifier.fillMaxWidth(),
            shape = RoundedCornerShape(12.dp),
            color = p.surface,
            border = BorderStroke(1.dp, p.outline),
        ) {
            Row(Modifier.padding(14.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                Icon(Icons.Outlined.Lock, null, Modifier.size(18.dp), tint = p.online)
                Text(
                    "Los archivos nunca se comparten sin que el dueño del equipo remoto apruebe el permiso explícitamente.",
                    color = p.muted,
                    fontSize = 12.sp,
                    lineHeight = 18.sp,
                )
            }
        }
    }
}

@Composable
internal fun HelpScreen(vm: ConnectionViewModel) {
    val p = LocalPalette.current
    val steps = listOf(
        Triple("01", "Enciende CodeDesk en tu PC", "Activa «Recibir conexiones» y ten a mano el ID de 9 dígitos y la contraseña temporal (OTP)."),
        Triple("02", "Conecta ambos a la misma red", "En casa o la oficina usa el mismo Wi-Fi y pulsa «Buscar en red» en Inicio, o abre el enlace codedesk:// generado por el PC."),
        Triple("03", "Desde fuera de casa", "Configura un servidor rendezvous con HTTPS y activa «Permitir relay» tanto en el PC como en Ajustes del teléfono."),
        Triple("04", "Privacidad y control", "Cada sesión pide aprobación explícita en el PC. Al terminar o salir de la app la sesión se cierra automáticamente."),
    )

    Column(
        Modifier
            .widthIn(max = 560.dp)
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(horizontal = 20.dp, vertical = 18.dp)
            .padding(bottom = BOTTOM_FAB_CLEARANCE),
    ) {
        ScreenHeading(
            title = "Ayuda",
            subtitle = "Cómo conectar tu teléfono a un PC con CodeDesk.",
        )
        Spacer(Modifier.height(18.dp))
        steps.forEachIndexed { idx, (num, title, body) ->
            Row(Modifier.fillMaxWidth().padding(vertical = 12.dp), verticalAlignment = Alignment.Top) {
                Text(
                    num,
                    color = p.accent,
                    fontFamily = GeistMonoFontFamily,
                    fontSize = 13.sp,
                    fontWeight = FontWeight.SemiBold,
                    modifier = Modifier.padding(top = 2.dp, end = 14.dp),
                )
                Column(Modifier.weight(1f)) {
                    Text(title, color = p.text, fontSize = 16.sp, fontWeight = FontWeight.Medium)
                    Text(body, color = p.muted, fontSize = 13.sp, lineHeight = 20.sp, modifier = Modifier.padding(top = 4.dp))
                }
            }
            if (idx < steps.lastIndex) HorizontalDivider(color = p.outline)
        }
        Spacer(Modifier.height(22.dp))
        Button(
            onClick = { vm.navigate(AppPage.SETTINGS) },
            modifier = Modifier.fillMaxWidth().heightIn(min = 50.dp),
            shape = RoundedCornerShape(12.dp),
            colors = ButtonDefaults.buttonColors(containerColor = p.accent, contentColor = p.accentInk),
        ) {
            Text("Abrir Ajustes", fontSize = 16.sp, fontWeight = FontWeight.SemiBold)
        }
        Spacer(Modifier.height(10.dp))
        OutlinedButton(
            onClick = { vm.navigate(AppPage.HOME) },
            modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp),
            shape = RoundedCornerShape(12.dp),
            border = BorderStroke(1.dp, p.outline),
        ) {
            Text("Ir a Inicio", color = p.text, fontSize = 15.sp, fontWeight = FontWeight.Medium)
        }
    }
}

@Composable
private fun FilterChipButton(label: String, selected: Boolean, onClick: () -> Unit) {
    val p = LocalPalette.current
    Box(
        Modifier
            .clip(RoundedCornerShape(999.dp))
            .background(if (selected) p.selectedSegment else p.surface)
            .border(1.dp, if (selected) p.accent.copy(alpha = 0.6f) else p.outline, RoundedCornerShape(999.dp))
            .clickable(onClick = onClick)
            .padding(horizontal = 13.dp, vertical = 7.dp),
    ) {
        Text(
            label,
            color = if (selected) p.text else p.muted,
            fontSize = 12.sp,
            fontWeight = if (selected) FontWeight.Medium else FontWeight.Normal,
            maxLines = 1,
        )
    }
}

@Composable
private fun ConfirmClearDialog(
    title: String,
    body: String,
    onConfirm: () -> Unit,
    onDismiss: () -> Unit,
) {
    val p = LocalPalette.current
    AlertDialog(
        onDismissRequest = onDismiss,
        containerColor = p.surface,
        titleContentColor = p.text,
        textContentColor = p.text,
        title = { Text(title) },
        text = { Text(body, color = p.muted, fontSize = 14.sp, lineHeight = 20.sp) },
        confirmButton = {
            TextButton(onClick = onConfirm) {
                Text("Vaciar", color = p.danger, fontWeight = FontWeight.SemiBold)
            }
        },
        dismissButton = {
            TextButton(onClick = onDismiss) { Text("Cancelar", color = p.muted) }
        },
    )
}

private fun formatTimestamp(ms: Long): String {
    if (ms <= 0L) return "—"
    return SimpleDateFormat("dd/MM HH:mm", Locale.getDefault()).format(Date(ms))
}
