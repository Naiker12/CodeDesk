// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only
package com.naikercodes.codedesk.data

import android.content.Context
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
        set(value) { prefs.edit().putString("server", value).apply() }

    var relay: Boolean
        get() = prefs.getBoolean("relay", false)
        set(value) { prefs.edit().putBoolean("relay", value).apply() }

    var quality: VideoQuality
        get() = VideoQuality.fromId(prefs.getString("quality", VideoQuality.BALANCED.id))
        set(value) { prefs.edit().putString("quality", value.id).apply() }

    var darkTheme: Boolean
        get() = prefs.getBoolean("dark_theme", true)
        set(value) { prefs.edit().putBoolean("dark_theme", value).apply() }

    var touchpadMode: Boolean
        get() = prefs.getBoolean("touchpad_mode", true)
        set(value) { prefs.edit().putBoolean("touchpad_mode", value).apply() }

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
        prefs.edit().putString("recents", array.toString()).apply()
    }
}
