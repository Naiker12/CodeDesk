// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only
package com.naikercodes.codedesk.data

import java.util.Locale

enum class AppPage(val label: String) {
    HOME("Inicio"),
    CONTACTS("Contactos"),
    HISTORY("Historial"),
    AUDIT("Auditoría"),
    FILES("Archivos"),
    HELP("Ayuda"),
    QR_SCANNER("Escanear QR"),
    SETTINGS("Ajustes"),
}

data class SavedContact(
    val id: String,
    val server: String,
    val control: Boolean,
    val alias: String = "",
    val favorite: Boolean = false,
)

enum class HistoryOutcome(val label: String) {
    CONNECTED("Conectada"),
    REJECTED("Rechazada"),
    AUTH_FAILED("Contraseña incorrecta"),
    NOT_FOUND("No encontrado"),
    TIMEOUT("Sin respuesta"),
    CANCELLED("Cancelada"),
    CLOSED("Finalizada"),
    ERROR("Error");

    companion object {
        fun fromName(raw: String?): HistoryOutcome =
            entries.firstOrNull { it.name == raw } ?: ERROR
    }
}

data class HistoryEntry(
    val id: String,
    val server: String,
    val alias: String,
    val control: Boolean,
    val startedAtMs: Long,
    val durationSec: Int,
    val outcome: HistoryOutcome,
)

enum class AuditCategory(val label: String) {
    SESSION("Sesión"),
    SECURITY("Seguridad"),
    SETTINGS("Ajustes"),
    CONTACTS("Contactos");

    companion object {
        fun fromName(raw: String?): AuditCategory =
            entries.firstOrNull { it.name == raw } ?: SESSION
    }
}

data class AuditEntry(
    val timestampMs: Long,
    val category: AuditCategory,
    val message: String,
)

/** Formats elapsed seconds concisely for session history rows. */
fun formatDurationSec(seconds: Int): String {
    val safe = seconds.coerceAtLeast(0)
    return when {
        safe < 60 -> "$safe s"
        safe < 3600 -> {
            val m = safe / 60
            val s = safe % 60
            if (s == 0) "$m min" else "$m min $s s"
        }
        else -> {
            val h = safe / 3600
            val m = (safe % 3600) / 60
            String.format(Locale.ROOT, "%d h %02d min", h, m)
        }
    }
}

/** Filters and sorts saved contacts with favorites first. */
fun filterContacts(
    contacts: List<SavedContact>,
    query: String,
    favoritesOnly: Boolean,
): List<SavedContact> {
    val needle = query.trim().lowercase(Locale.ROOT)
    val digits = query.filter { it in '0'..'9' }
    return contacts
        .asSequence()
        .filter { !favoritesOnly || it.favorite }
        .filter { c ->
            needle.isEmpty() ||
                c.alias.lowercase(Locale.ROOT).contains(needle) ||
                c.server.lowercase(Locale.ROOT).contains(needle) ||
                (digits.isNotEmpty() && c.id.contains(digits))
        }
        .sortedWith(
            compareByDescending<SavedContact> { it.favorite }
                .thenBy { it.alias.ifBlank { it.id }.lowercase(Locale.ROOT) },
        )
        .toList()
}

/** Filters local audit events by optional category. */
fun filterAudit(
    entries: List<AuditEntry>,
    category: AuditCategory?,
): List<AuditEntry> =
    if (category == null) entries else entries.filter { it.category == category }
