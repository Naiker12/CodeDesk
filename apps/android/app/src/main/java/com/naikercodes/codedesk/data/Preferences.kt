// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only
package com.naikercodes.codedesk.data

import android.content.Context
import androidx.core.content.edit
import org.json.JSONArray
import org.json.JSONObject

enum class VideoQuality(
    val id: String,
    val label: String,
    val detail: String,
    val maxWidth: UInt,
    val maxHeight: UInt,
    val maxFps: UInt,
    val bitrateKbps: UInt,
) {
    HIGH("high", "Alta", "1080p · 30 FPS · 6 Mbps", 1920u, 1080u, 30u, 6000u),
    BALANCED("balanced", "Equilibrada", "720p · 30 FPS · 3 Mbps", 1280u, 720u, 30u, 3000u),
    SAVER("saver", "Ahorro de datos", "540p · 24 FPS · 1.5 Mbps", 960u, 540u, 24u, 1500u);

    companion object {
        fun fromId(id: String?): VideoQuality = entries.firstOrNull { it.id == id } ?: BALANCED
    }
}

data class RecentPc(
    val id: String,
    val server: String,
    val control: Boolean,
    val alias: String = "",
)

class Preferences(context: Context) {
    private val prefs = context.getSharedPreferences("connection", Context.MODE_PRIVATE)

    var server: String
        get() = prefs.getString("server", "") ?: ""
        set(value) { prefs.edit { putString("server", value) } }

    var relay: Boolean
        get() = prefs.getBoolean("relay", false)
        set(value) { prefs.edit { putBoolean("relay", value) } }

    var quality: VideoQuality
        get() = VideoQuality.fromId(prefs.getString("quality", VideoQuality.BALANCED.id))
        set(value) { prefs.edit { putString("quality", value.id) } }

    var darkTheme: Boolean
        get() = prefs.getBoolean("dark_theme", true)
        set(value) { prefs.edit { putBoolean("dark_theme", value) } }

    var touchpadMode: Boolean
        get() = prefs.getBoolean("touchpad_mode", true)
        set(value) { prefs.edit { putBoolean("touchpad_mode", value) } }

    fun recents(): List<RecentPc> = runCatching {
        val array = JSONArray(prefs.getString("recents", "[]"))
        (0 until array.length()).map { array.getJSONObject(it) }.map {
            RecentPc(
                id = it.getString("id"),
                server = it.getString("server"),
                control = it.getBoolean("control"),
                alias = it.optString("alias", "").take(40),
            )
        }
    }.getOrDefault(emptyList())

    fun remember(pc: RecentPc) {
        val existingAlias = recents()
            .firstOrNull { it.id == pc.id && it.server == pc.server }
            ?.alias
            .orEmpty()
        val entry = pc.copy(alias = pc.alias.ifBlank { existingAlias }.trim().take(40))
        val list = (listOf(entry) + recents().filterNot { it.id == entry.id && it.server == entry.server }).take(10)
        persist(list)
    }

    fun renameRecent(id: String, server: String, alias: String) {
        val clean = alias.filterNot { it.isISOControl() }.trim().take(40)
        val updated = recents().map {
            if (it.id == id && it.server == server) it.copy(alias = clean) else it
        }
        persist(updated)
    }

    fun removeRecent(id: String, server: String) {
        persist(recents().filterNot { it.id == id && it.server == server })
    }

    fun contacts(): List<SavedContact> = runCatching {
        val array = JSONArray(prefs.getString("contacts", "[]"))
        (0 until array.length()).map { array.getJSONObject(it) }.map {
            SavedContact(
                id = it.getString("id"),
                server = it.getString("server"),
                control = it.getBoolean("control"),
                alias = it.optString("alias", "").take(40),
                favorite = it.optBoolean("favorite", false),
            )
        }
    }.getOrDefault(emptyList())

    fun saveContact(contact: SavedContact) {
        val clean = contact.copy(
            alias = contact.alias.filterNot { it.isISOControl() }.trim().take(40),
        )
        val updated = (listOf(clean) + contacts().filterNot { it.id == clean.id && it.server == clean.server })
            .take(50)
        persistContacts(updated)
    }

    fun toggleContactFavorite(id: String, server: String) {
        val updated = contacts().map {
            if (it.id == id && it.server == server) it.copy(favorite = !it.favorite) else it
        }
        persistContacts(updated)
    }

    fun removeContact(id: String, server: String) {
        persistContacts(contacts().filterNot { it.id == id && it.server == server })
    }

    fun history(): List<HistoryEntry> = runCatching {
        val array = JSONArray(prefs.getString("history", "[]"))
        (0 until array.length()).map { array.getJSONObject(it) }.map {
            HistoryEntry(
                id = it.getString("id"),
                server = it.getString("server"),
                alias = it.optString("alias", "").take(40),
                control = it.getBoolean("control"),
                startedAtMs = it.optLong("started_at_ms", 0L),
                durationSec = it.optInt("duration_sec", 0).coerceAtLeast(0),
                outcome = HistoryOutcome.fromName(it.optString("outcome")),
            )
        }
    }.getOrDefault(emptyList())

    fun addHistory(entry: HistoryEntry) {
        val updated = (listOf(entry) + history()).take(50)
        val array = JSONArray()
        updated.forEach {
            array.put(
                JSONObject()
                    .put("id", it.id)
                    .put("server", it.server)
                    .put("alias", it.alias)
                    .put("control", it.control)
                    .put("started_at_ms", it.startedAtMs)
                    .put("duration_sec", it.durationSec)
                    .put("outcome", it.outcome.name),
            )
        }
        prefs.edit { putString("history", array.toString()) }
    }

    fun clearHistory() {
        prefs.edit { remove("history") }
    }

    fun audit(): List<AuditEntry> = runCatching {
        val array = JSONArray(prefs.getString("audit", "[]"))
        (0 until array.length()).map { array.getJSONObject(it) }.map {
            AuditEntry(
                timestampMs = it.optLong("ts_ms", 0L),
                category = AuditCategory.fromName(it.optString("category")),
                message = it.optString("message", "").take(180),
            )
        }
    }.getOrDefault(emptyList())

    fun addAudit(category: AuditCategory, message: String) {
        val entry = AuditEntry(
            timestampMs = System.currentTimeMillis(),
            category = category,
            message = message.filterNot { it.isISOControl() }.trim().take(180),
        )
        val updated = (listOf(entry) + audit()).take(100)
        val array = JSONArray()
        updated.forEach {
            array.put(
                JSONObject()
                    .put("ts_ms", it.timestampMs)
                    .put("category", it.category.name)
                    .put("message", it.message),
            )
        }
        prefs.edit { putString("audit", array.toString()) }
    }

    fun clearAudit() {
        prefs.edit { remove("audit") }
    }

    private fun persistContacts(list: List<SavedContact>) {
        val array = JSONArray()
        list.forEach {
            array.put(
                JSONObject()
                    .put("id", it.id)
                    .put("server", it.server)
                    .put("control", it.control)
                    .put("alias", it.alias)
                    .put("favorite", it.favorite),
            )
        }
        prefs.edit { putString("contacts", array.toString()) }
    }

    private fun persist(list: List<RecentPc>) {
        val array = JSONArray()
        list.forEach {
            array.put(
                JSONObject()
                    .put("id", it.id)
                    .put("server", it.server)
                    .put("control", it.control)
                    .put("alias", it.alias),
            )
        }
        prefs.edit { putString("recents", array.toString()) }
    }
}
