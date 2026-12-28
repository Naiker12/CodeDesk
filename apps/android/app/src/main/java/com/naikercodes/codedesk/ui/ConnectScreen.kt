// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only
package com.naikercodes.codedesk.ui

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.StartOffset
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.keyframes
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.expandVertically
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.shrinkVertically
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
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.text.style.TextAlign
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
    var idFocused by remember { mutableStateOf(false) }
    var actionsTarget by remember { mutableStateOf<RecentPc?>(null) }
    var renameTarget by remember { mutableStateOf<RecentPc?>(null) }
    var aliasDraft by remember { mutableStateOf("") }
    val visualState = remember(ui.id, ui.password, ui.inlineError, ui.discovering) {
        resolveConnectVisualState(ui.id, ui.password, ui.inlineError != null, ui.discovering)
    }
    val hasError = ui.inlineError != null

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
            .padding(horizontal = 20.dp, vertical = 14.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        // 2. "Este teléfono" block (honest status until host mode exists; no fake ID or password).
        Spacer(Modifier.height(4.dp))
        AnimatedPhoneHero(state = visualState)
        Spacer(Modifier.height(10.dp))
        Row(
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            PulsingStatusDot(
                color = when (visualState) {
                    ConnectionVisualState.READY -> p.online
                    ConnectionVisualState.CONNECTING -> p.accent
                    ConnectionVisualState.ERROR -> p.danger
                    else -> p.muted.copy(alpha = 0.55f)
                },
                size = 6.dp,
            )
            Text(
                "Este teléfono",
                color = p.text,
                fontSize = 15.sp,
                fontWeight = FontWeight.Medium,
            )
        }
        Spacer(Modifier.height(4.dp))
        Text(
            "Control de este teléfono: próximamente",
            color = p.muted,
            fontSize = 13.sp,
            textAlign = TextAlign.Center,
        )

        // 3. Vertical dashed connector line with animated beams and center node.
        Spacer(Modifier.height(10.dp))
        AnimatedLinkConnector(state = visualState, height = 44.dp)
        Spacer(Modifier.height(10.dp))

        // 4. "¿A cuál te conectas?", server status pill, and 9-box Device ID input (3:3:3).
        Text(
            "¿A cuál te conectas?",
            fontSize = 19.sp,
            fontWeight = FontWeight.Medium,
            color = p.text,
            textAlign = TextAlign.Center,
        )
        Spacer(Modifier.height(10.dp))
        ServerStatusPill(
            server = ui.server,
            discovering = ui.discovering,
            onDiscover = vm::discoverLan,
            onOpenSettings = { vm.settings(true) },
        )
        AnimatedVisibility(
            visible = ui.infoBanner != null,
            enter = fadeIn() + expandVertically(),
            exit = fadeOut() + shrinkVertically(),
        ) {
            ui.infoBanner?.let { banner ->
                Column {
                    Spacer(Modifier.height(12.dp))
                    Row(
                        Modifier
                            .fillMaxWidth()
                            .border(1.dp, p.accent.copy(alpha = 0.55f), FieldShape)
                            .background(p.surface, FieldShape)
                            .padding(horizontal = 14.dp, vertical = 10.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Icon(Icons.Outlined.Wifi, null, Modifier.size(18.dp), tint = p.accent)
                        Text(
                            banner,
                            color = p.text,
                            fontSize = 13.sp,
                            lineHeight = 18.sp,
                            modifier = Modifier.weight(1f).padding(horizontal = 10.dp),
                        )
                        IconButton(onClick = vm::clearBanner, modifier = Modifier.size(28.dp)) {
                            Icon(Icons.Outlined.Close, "Cerrar aviso", Modifier.size(16.dp), tint = p.muted)
                        }
                    }
                }
            }
        }
        Spacer(Modifier.height(14.dp))
        DeviceIdBoxesField(
            value = ui.id,
            onValueChange = vm::id,
            isFocused = idFocused,
            hasError = hasError,
            onFocusChanged = { idFocused = it },
        )

        // 5. "Contraseña del PC" field (required to authenticate against the remote PC).
        Spacer(Modifier.height(14.dp))
        OutlinedTextField(
            value = ui.password,
            onValueChange = vm::password,
            modifier = Modifier.fillMaxWidth(),
            singleLine = true,
            shape = RoundedCornerShape(12.dp),
            placeholder = {
                Text("Contraseña del PC", fontSize = 15.sp, color = p.muted.copy(alpha = 0.7f))
            },
            textStyle = TextStyle(fontSize = 17.sp, fontFamily = GeistMonoFontFamily, color = p.text),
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
        ui.inlineError?.let { InlineError(it) }

        // 6. Primary lime "Conectar" button with subtle rotating beam when ready.
        Spacer(Modifier.height(16.dp))
        val connectShape = RoundedCornerShape(12.dp)
        Button(
            onClick = vm::connect,
            modifier = Modifier
                .fillMaxWidth()
                .heightIn(min = 52.dp)
                .animatedBeamBorder(
                    active = visualState == ConnectionVisualState.READY,
                    shape = connectShape,
                    color = Color.White.copy(alpha = 0.85f),
                    softColor = p.online.copy(alpha = 0.45f),
                    strokeWidth = 1.75.dp,
                    durationMs = 2000,
                ),
            shape = connectShape,
            colors = ButtonDefaults.buttonColors(containerColor = p.accent, contentColor = p.accentInk),
        ) {
            Text("Conectar", fontSize = 18.sp, fontWeight = FontWeight.SemiBold)
        }

        // 7. Segmented mode selector: "Control", "Solo ver", "Archivos" (disabled until supported).
        Spacer(Modifier.height(14.dp))
        ModeSelector(
            control = ui.control,
            onSelect = vm::mode,
        )

        // 8. "Recientes" list (with LAN discovery action kept neatly in the header).
        Spacer(Modifier.height(20.dp))
        Row(
            Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.SpaceBetween,
        ) {
            Text("Recientes", fontSize = 19.sp, fontWeight = FontWeight.SemiBold, color = p.text)
            if (ui.server.isNotBlank()) {
                TextButton(
                    onClick = vm::discoverLan,
                    enabled = !ui.discovering,
                    contentPadding = PaddingValues(horizontal = 8.dp, vertical = 4.dp),
                ) {
                    if (ui.discovering) {
                        CircularProgressIndicator(Modifier.size(14.dp), color = p.accent, strokeWidth = 1.8.dp)
                        Spacer(Modifier.width(6.dp))
                        Text("Buscando…", color = p.muted, fontSize = 13.sp)
                    } else {
                        Icon(Icons.Outlined.WifiFind, null, Modifier.size(16.dp), tint = p.accent)
                        Spacer(Modifier.width(6.dp))
                        Text("Buscar en red", color = p.muted, fontSize = 13.sp)
                    }
                }
            }
        }
        ui.discoveredPcs.forEach { pc ->
            Spacer(Modifier.height(8.dp))
            Row(
                Modifier
                    .fillMaxWidth()
                    .border(1.dp, p.accent.copy(alpha = 0.5f), RoundedCornerShape(12.dp))
                    .background(p.surface, RoundedCornerShape(12.dp))
                    .clickable { vm.selectDiscovered(pc) }
                    .padding(horizontal = 14.dp, vertical = 12.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Icon(Icons.Outlined.DesktopWindows, null, Modifier.size(22.dp), tint = p.accent)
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
                modifier = Modifier.fillMaxWidth().padding(top = 6.dp, bottom = 4.dp),
            )
        }
        Spacer(Modifier.height(8.dp))
        HorizontalDivider(color = p.outline)
        if (ui.recents.isEmpty()) {
            Text(
                "Los PC a los que te conectes aparecerán aquí.",
                color = p.muted,
                fontSize = 14.sp,
                lineHeight = 21.sp,
                modifier = Modifier.fillMaxWidth().padding(vertical = 18.dp),
            )
        }
        ui.recents.forEach { pc ->
            val title = pc.alias.ifBlank { "PC · ${formatId(pc.id)}" }
            val isOnline = ui.presence[pc.server to pc.id]
            val subtitle = if (pc.alias.isNotBlank()) {
                "${formatId(pc.id)} · ${if (pc.control) "Control" else "Solo ver"}"
            } else {
                if (pc.control) "Control" else "Solo ver"
            }
            Row(
                Modifier
                    .fillMaxWidth()
                    .combinedClickable(
                        onClick = { vm.select(pc) },
                        onLongClick = { actionsTarget = pc },
                        onLongClickLabel = "Renombrar o eliminar $title",
                    )
                    .heightIn(min = 66.dp)
                    .padding(vertical = 10.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Column(Modifier.weight(1f).padding(end = 12.dp)) {
                    Text(
                        title,
                        fontSize = 16.sp,
                        color = p.text,
                        fontWeight = FontWeight.Medium,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    Text(
                        subtitle,
                        color = p.muted,
                        fontFamily = if (pc.alias.isNotBlank()) GeistMonoFontFamily else null,
                        fontSize = 12.sp,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.padding(top = 2.dp),
                    )
                }
                if (isOnline != null) {
                    Row(
                        modifier = Modifier.padding(end = 8.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(4.dp),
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
                            color = if (isOnline) p.online else p.muted,
                            fontSize = 12.sp,
                            fontWeight = FontWeight.Medium,
                            maxLines = 1,
                        )
                    }
                }
                Icon(Icons.Outlined.ChevronRight, "Seleccionar $title", tint = p.muted, modifier = Modifier.size(20.dp))
            }
            HorizontalDivider(color = p.outline)
        }
        Spacer(Modifier.height(78.dp))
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
                                vm.saveRecentAsContact(target)
                            }
                            .padding(vertical = 12.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(12.dp),
                    ) {
                        Icon(Icons.Outlined.PersonAddAlt, null, tint = p.text)
                        Text("Guardar en Contactos", fontSize = 16.sp, color = p.text)
                    }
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
                    placeholder = { Text("Nombre del equipo") },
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

@Composable
private fun ServerStatusPill(
    server: String,
    discovering: Boolean,
    onDiscover: () -> Unit,
    onOpenSettings: () -> Unit,
) {
    val p = LocalPalette.current
    if (server.isNotBlank()) {
        val hostLabel = remember(server) {
            server.removePrefix("https://").removePrefix("http://").trimEnd('/')
        }
        Surface(
            onClick = onOpenSettings,
            shape = RoundedCornerShape(999.dp),
            color = p.surface,
            border = BorderStroke(1.dp, p.outline),
        ) {
            Row(
                modifier = Modifier.padding(horizontal = 12.dp, vertical = 6.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                Box(Modifier.size(6.dp).background(p.accent, CircleShape))
                Text(
                    hostLabel,
                    color = p.muted,
                    fontFamily = GeistMonoFontFamily,
                    fontSize = 12.sp,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.widthIn(max = 220.dp),
                )
            }
        }
    } else {
        Surface(
            modifier = Modifier.fillMaxWidth(),
            shape = RoundedCornerShape(14.dp),
            color = p.surface,
            border = BorderStroke(1.dp, p.outline),
        ) {
            Column(
                modifier = Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 9.dp),
                horizontalAlignment = Alignment.CenterHorizontally,
                verticalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    Icon(Icons.Outlined.WifiFind, null, Modifier.size(14.dp), tint = p.muted)
                    Text(
                        "Sin servidor configurado",
                        color = p.muted,
                        fontSize = 12.sp,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(10.dp),
                ) {
                    Text(
                        if (discovering) "Buscando…" else "Buscar en red",
                        color = if (discovering) p.muted else p.accent,
                        fontSize = 12.sp,
                        fontWeight = FontWeight.Medium,
                        modifier = Modifier
                            .clip(RoundedCornerShape(999.dp))
                            .then(if (!discovering) Modifier.clickable(onClick = onDiscover) else Modifier)
                            .padding(horizontal = 10.dp, vertical = 4.dp),
                    )
                    Text(
                        "Configurar",
                        color = p.text,
                        fontSize = 12.sp,
                        fontWeight = FontWeight.Medium,
                        modifier = Modifier
                            .clip(RoundedCornerShape(999.dp))
                            .clickable(onClick = onOpenSettings)
                            .padding(horizontal = 10.dp, vertical = 4.dp),
                    )
                }
            }
        }
    }
}

@Composable
private fun DeviceIdBoxesField(
    value: String,
    onValueChange: (String) -> Unit,
    isFocused: Boolean,
    hasError: Boolean,
    onFocusChanged: (Boolean) -> Unit,
) {
    val p = LocalPalette.current
    val animationsEnabled = rememberAnimationsEnabled()
    val isReady = value.length == 9 && value != "000000000"
    val activeIndex = value.length.coerceAtMost(8)
    val caretTransition = rememberInfiniteTransition(label = "id-caret")
    val caretAlpha by if (isFocused && animationsEnabled) {
        caretTransition.animateFloat(
            initialValue = 1f,
            targetValue = 1f,
            animationSpec = infiniteRepeatable(
                animation = keyframes {
                    durationMillis = 1000
                    1f at 0
                    1f at 490
                    0f at 500
                    0f at 990
                },
                repeatMode = RepeatMode.Restart,
                initialStartOffset = StartOffset(0),
            ),
            label = "caret-alpha",
        )
    } else {
        remember { mutableFloatStateOf(1f) }
    }

    BasicTextField(
        value = value,
        onValueChange = onValueChange,
        singleLine = true,
        cursorBrush = SolidColor(Color.Transparent),
        textStyle = TextStyle(color = Color.Transparent, fontSize = 18.sp),
        keyboardOptions = KeyboardOptions(
            keyboardType = KeyboardType.Number,
            autoCorrectEnabled = false,
            imeAction = ImeAction.Next,
        ),
        modifier = Modifier
            .fillMaxWidth()
            .semantics { contentDescription = "ID del equipo" }
            .onFocusChanged { onFocusChanged(it.isFocused) },
        decorationBox = { innerTextField ->
            Box(Modifier.fillMaxWidth(), contentAlignment = Alignment.Center) {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(4.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    for (index in 0 until 9) {
                        val ch = value.getOrNull(index)
                        val isActive = isFocused && index == activeIndex
                        val boxBg = when {
                            isActive && hasError -> p.danger.copy(alpha = 0.08f)
                            isActive -> p.accent.copy(alpha = 0.08f)
                            isReady && ch != null -> p.online.copy(alpha = 0.07f)
                            else -> p.surface
                        }
                        val boxBorder = when {
                            isActive && hasError -> p.danger
                            isActive -> p.accent
                            hasError -> p.danger.copy(alpha = 0.65f)
                            isReady && ch != null -> p.online.copy(alpha = 0.68f)
                            ch != null -> p.muted.copy(alpha = 0.45f)
                            else -> p.outline
                        }
                        Box(
                            modifier = Modifier
                                .weight(1f)
                                .height(46.dp)
                                .background(boxBg, RoundedCornerShape(8.dp))
                                .border(
                                    width = if (isActive) 1.5.dp else 1.dp,
                                    color = boxBorder,
                                    shape = RoundedCornerShape(8.dp),
                                ),
                            contentAlignment = Alignment.Center,
                        ) {
                            when {
                                ch != null -> Text(
                                    ch.toString(),
                                    color = p.text,
                                    fontFamily = GeistMonoFontFamily,
                                    fontSize = 21.sp,
                                    fontWeight = FontWeight.SemiBold,
                                )
                                isFocused && index == value.length -> Box(
                                    Modifier
                                        .width(2.dp)
                                        .height(22.dp)
                                        .alpha(caretAlpha)
                                        .background(if (hasError) p.danger else p.accent, RoundedCornerShape(1.dp)),
                                )
                            }
                        }
                        if (index == 2 || index == 5) {
                            GroupSeparator(p.muted.copy(alpha = 0.55f))
                        }
                    }
                }
                // Keep the underlying BasicTextField present over the row for tap/focus/paste.
                Box(Modifier.matchParentSize(), contentAlignment = Alignment.Center) {
                    innerTextField()
                }
            }
        },
    )
}

@Composable
private fun GroupSeparator(color: Color) {
    Column(
        modifier = Modifier.padding(horizontal = 1.dp),
        verticalArrangement = Arrangement.spacedBy(5.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Box(Modifier.size(3.dp).background(color, CircleShape))
        Box(Modifier.size(3.dp).background(color, CircleShape))
    }
}

@Composable
private fun ModeSelector(control: Boolean, onSelect: (Boolean) -> Unit) {
    val p = LocalPalette.current
    Surface(
        shape = RoundedCornerShape(10.dp),
        color = p.bg,
        border = BorderStroke(1.dp, p.outline),
    ) {
        Row(
            modifier = Modifier.padding(3.dp),
            horizontalArrangement = Arrangement.spacedBy(2.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            ModeChip("Control", selected = control, enabled = true, onClick = { onSelect(true) })
            ModeChip("Solo ver", selected = !control, enabled = true, onClick = { onSelect(false) })
            ModeChip("Archivos", selected = false, enabled = false, onClick = {})
        }
    }
}

@Composable
private fun ModeChip(
    label: String,
    selected: Boolean,
    enabled: Boolean,
    onClick: () -> Unit,
) {
    val p = LocalPalette.current
    val bg = if (selected) p.selectedSegment else Color.Transparent
    val fg = when {
        !enabled -> p.muted.copy(alpha = 0.45f)
        selected -> p.text
        else -> p.muted
    }
    Box(
        modifier = Modifier
            .clip(RoundedCornerShape(7.dp))
            .background(bg)
            .then(if (enabled) Modifier.clickable(onClick = onClick) else Modifier)
            .padding(horizontal = 16.dp, vertical = 9.dp),
        contentAlignment = Alignment.Center,
    ) {
        Text(
            label,
            color = fg,
            fontSize = 14.sp,
            fontWeight = if (selected) FontWeight.Medium else FontWeight.Normal,
            maxLines = 1,
        )
    }
}
