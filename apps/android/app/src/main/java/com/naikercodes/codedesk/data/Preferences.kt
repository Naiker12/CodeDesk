// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only
package com.naikercodes.codedesk.data

import android.content.Context
import org.json.JSONArray
import org.json.JSONObject

data class RecentPc(val id: String, val server: String, val control: Boolean)

class Preferences(context: Context) {
    private val prefs = context.getSharedPreferences("connection", Context.MODE_PRIVATE)
    var server: String
        get() = prefs.getString("server", "") ?: ""
        set(value) { prefs.edit().putString("server", value).apply() }
    var relay: Boolean
        get() = prefs.getBoolean("relay", false)
        set(value) { prefs.edit().putBoolean("relay", value).apply() }

    fun recents(): List<RecentPc> = runCatching {
        val array = JSONArray(prefs.getString("recents", "[]"))
        (0 until array.length()).map { array.getJSONObject(it) }.map {
            RecentPc(it.getString("id"), it.getString("server"), it.getBoolean("control"))
        }
    }.getOrDefault(emptyList())

    fun remember(pc: RecentPc) {
        val list = (listOf(pc) + recents().filterNot { it.id == pc.id && it.server == pc.server }).take(10)
        val array = JSONArray()
        list.forEach { array.put(JSONObject().put("id", it.id).put("server", it.server).put("control", it.control)) }
        prefs.edit().putString("recents", array.toString()).apply()
    }
}
