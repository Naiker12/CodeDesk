// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only
package com.naikercodes.codedesk.ui

import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.Image
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.HelpOutline
import androidx.compose.material.icons.automirrored.outlined.ReceiptLong
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.OffsetMapping
import androidx.compose.ui.text.input.TransformedText
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.naikercodes.codedesk.ConnectionUi
import com.naikercodes.codedesk.ConnectionViewModel
import com.naikercodes.codedesk.R
import com.naikercodes.codedesk.core.ConnectionPhase
import com.naikercodes.codedesk.data.AppPage
import com.naikercodes.codedesk.ui.theme.CodeDeskTheme
import com.naikercodes.codedesk.ui.theme.LocalPalette

@Composable
fun CodeDeskApp(ui: ConnectionUi, vm: ConnectionViewModel) {
    var navOpen by remember { mutableStateOf(false) }

    CodeDeskTheme(dark = ui.darkTheme) {
        val p = LocalPalette.current
        val inSession = ui.phase == ConnectionPhase.CONNECTED
        val showNavFab = ui.phase == null &&
            ui.failure == null &&
            ui.page != AppPage.SETTINGS &&
            ui.page != AppPage.QR_SCANNER

        Surface(Modifier.fillMaxSize(), color = p.bg) {
            if (inSession) {
                SessionScreen(ui, vm)
            } else {
                Box(Modifier.fillMaxSize().safeDrawingPadding().imePadding()) {
                    Column(Modifier.fillMaxSize()) {
                        Header(
                            isSubPage = ui.page != AppPage.HOME,
                            enabled = ui.phase == null,
                            onAction = {
                                navOpen = false
                                if (ui.page != AppPage.HOME) vm.navigate(AppPage.HOME)
                                else vm.navigate(AppPage.SETTINGS)
                            },
                        )
                        HorizontalDivider(color = p.outline)
                        Box(Modifier.weight(1f).fillMaxWidth(), contentAlignment = Alignment.TopCenter) {
                            val activeSlot = when {
                                ui.phase != null -> "waiting"
                                ui.failure != null -> "error"
                                else -> ui.page.name
                            }
                            AnimatedContent(
                                targetState = activeSlot,
                                transitionSpec = {
                                    (fadeIn(tween(180)) + slideInVertically(tween(180)) { it / 28 })
                                        .togetherWith(fadeOut(tween(130)))
                                },
                                label = "page-transition",
                            ) { slot ->
                                when (slot) {
                                    "waiting" -> WaitingScreen(ui, vm)
                                    "error" -> ErrorScreen(ui, vm)
                                    AppPage.SETTINGS.name -> SettingsScreen(ui, vm)
                                    AppPage.CONTACTS.name -> ContactsScreen(ui, vm)
                                    AppPage.HISTORY.name -> HistoryScreen(ui, vm)
                                    AppPage.AUDIT.name -> AuditScreen(ui, vm)
                                    AppPage.FILES.name -> FilesUnavailableScreen(vm)
                                    AppPage.HELP.name -> HelpScreen(vm)
                                    AppPage.QR_SCANNER.name -> QrScannerScreen(vm)
                                    else -> ConnectScreen(ui, vm)
                                }
                            }
                        }
                    }

                    if (showNavFab) {
                        val radialPages = remember(ui.page) {
                            listOf(
                                listOf(
                                    RadialMenuItem("home", "Inicio", Icons.Outlined.Home, active = ui.page == AppPage.HOME) {
                                        vm.navigate(AppPage.HOME)
                                    },
                                    RadialMenuItem("contacts", "Contactos", Icons.Outlined.PeopleOutline, active = ui.page == AppPage.CONTACTS) {
                                        vm.navigate(AppPage.CONTACTS)
                                    },
                                    RadialMenuItem("qr", "Escanear QR", Icons.Outlined.QrCodeScanner, active = ui.page == AppPage.QR_SCANNER) {
                                        vm.navigate(AppPage.QR_SCANNER)
                                    },
                                ),
                                listOf(
                                    RadialMenuItem("history", "Historial", Icons.Outlined.History, active = ui.page == AppPage.HISTORY) {
                                        vm.navigate(AppPage.HISTORY)
                                    },
                                    RadialMenuItem("audit", "Auditoría", Icons.AutoMirrored.Outlined.ReceiptLong, active = ui.page == AppPage.AUDIT) {
                                        vm.navigate(AppPage.AUDIT)
                                    },
                                    RadialMenuItem("settings", "Ajustes", Icons.Outlined.Settings, active = ui.page == AppPage.SETTINGS) {
                                        vm.navigate(AppPage.SETTINGS)
                                    },
                                ),
                                listOf(
                                    RadialMenuItem("help", "Ayuda", Icons.AutoMirrored.Outlined.HelpOutline, active = ui.page == AppPage.HELP) {
                                        vm.navigate(AppPage.HELP)
                                    },
                                    RadialMenuItem("files", "Archivos", Icons.Outlined.FolderOpen, active = ui.page == AppPage.FILES) {
                                        vm.navigate(AppPage.FILES)
                                    },
                                ),
                            )
                        }
                        HalfMoonRadialMenu(
                            expanded = navOpen,
                            onExpandedChange = { navOpen = it },
                            pages = radialPages,
                            defaultAnchorFraction = 0.72f,
                            openDescription = "Abrir vistas de CodeDesk",
                        )
                    }
                }
            }
        }
    }

    BackHandler(navOpen || ui.page != AppPage.HOME || ui.phase != null || ui.failure != null) {
        when {
            navOpen -> navOpen = false
            ui.phase != null -> vm.disconnect()
            ui.failure != null -> vm.dismissError()
            ui.page != AppPage.HOME -> vm.navigate(AppPage.HOME)
        }
    }
}

@Composable
private fun Header(isSubPage: Boolean, enabled: Boolean, onAction: () -> Unit) {
    val p = LocalPalette.current
    Row(
        Modifier.fillMaxWidth().height(64.dp).padding(horizontal = 20.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Image(
            painter = painterResource(R.drawable.ic_codedesk),
            contentDescription = null,
            modifier = Modifier.size(32.dp).clip(RoundedCornerShape(8.dp)),
        )
        Text(
            "CodeDesk",
            Modifier.weight(1f).padding(start = 12.dp),
            fontSize = 23.sp,
            fontWeight = FontWeight.Medium,
            color = p.text,
        )
        IconButton(onClick = onAction, enabled = enabled) {
            Icon(
                if (isSubPage) Icons.Outlined.Close else Icons.Outlined.Settings,
                if (isSubPage) "Volver a Inicio" else "Ajustes",
                tint = p.muted,
            )
        }
    }
}

@Composable
internal fun FieldLabel(text: String) {
    val p = LocalPalette.current
    Text(text, color = p.muted, fontSize = 16.sp, modifier = Modifier.padding(bottom = 10.dp))
}

@Composable
internal fun InlineError(text: String) {
    val p = LocalPalette.current
    Text(
        text,
        color = p.danger,
        fontSize = 14.sp,
        lineHeight = 21.sp,
        modifier = Modifier.fillMaxWidth().padding(top = 14.dp),
    )
}

@Composable
internal fun codeDeskFieldColors(): TextFieldColors {
    val p = LocalPalette.current
    return OutlinedTextFieldDefaults.colors(
        unfocusedBorderColor = p.outline,
        focusedBorderColor = p.accent,
        unfocusedContainerColor = p.surface,
        focusedContainerColor = p.surface,
        focusedTextColor = p.text,
        unfocusedTextColor = p.text,
        cursorColor = p.accent,
    )
}

internal fun formatId(value: String) = value.chunked(3).joinToString(" ")

internal object DeviceIdTransformation : VisualTransformation {
    override fun filter(text: AnnotatedString): TransformedText =
        TransformedText(
            AnnotatedString(formatId(text.text)),
            object : OffsetMapping {
                override fun originalToTransformed(offset: Int) = offset + ((offset - 1).coerceAtLeast(0) / 3)
                override fun transformedToOriginal(offset: Int) =
                    (offset - (if (offset > 3) 1 else 0) - (if (offset > 7) 1 else 0)).coerceIn(0, text.length)
            },
        )
}
