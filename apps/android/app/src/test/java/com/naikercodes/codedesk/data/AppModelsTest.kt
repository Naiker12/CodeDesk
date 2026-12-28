// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only
package com.naikercodes.codedesk.data

import org.junit.Assert.assertEquals
import org.junit.Test

class AppModelsTest {
    @Test
    fun formatsElapsedDurationsClearly() {
        assertEquals("0 s", formatDurationSec(-5))
        assertEquals("42 s", formatDurationSec(42))
        assertEquals("2 min", formatDurationSec(120))
        assertEquals("2 min 15 s", formatDurationSec(135))
        assertEquals("1 h 05 min", formatDurationSec(3900))
    }

    @Test
    fun filtersAndSortsContactsWithFavoritesFirst() {
        val list = listOf(
            SavedContact("731204556", "http://192.168.1.10:21116", true, "Oficina", favorite = false),
            SavedContact("482917305", "http://192.168.1.11:21116", false, "Casa", favorite = true),
            SavedContact("111222333", "https://rv.example.com", true, "Laptop", favorite = false),
        )
        val all = filterContacts(list, "", favoritesOnly = false)
        assertEquals(listOf("482917305", "111222333", "731204556"), all.map { it.id })
        val favs = filterContacts(list, "", favoritesOnly = true)
        assertEquals(listOf("482917305"), favs.map { it.id })
        val byFormattedId = filterContacts(list, "731 204", favoritesOnly = false)
        assertEquals(listOf("731204556"), byFormattedId.map { it.id })
        val byServer = filterContacts(list, "example.com", favoritesOnly = false)
        assertEquals(listOf("111222333"), byServer.map { it.id })
    }

    @Test
    fun filtersAuditEntriesByCategory() {
        val entries = listOf(
            AuditEntry(1L, AuditCategory.SESSION, "Conectada: Oficina"),
            AuditEntry(2L, AuditCategory.SECURITY, "Rechazada: Casa"),
            AuditEntry(3L, AuditCategory.SETTINGS, "Ajustes guardados"),
        )
        assertEquals(3, filterAudit(entries, null).size)
        assertEquals(listOf("Rechazada: Casa"), filterAudit(entries, AuditCategory.SECURITY).map { it.message })
    }
}
