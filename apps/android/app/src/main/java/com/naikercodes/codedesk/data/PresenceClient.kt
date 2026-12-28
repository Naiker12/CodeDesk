// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only
package com.naikercodes.codedesk.data

import com.naikercodes.codedesk.BuildConfig
import java.io.ByteArrayOutputStream
import java.net.HttpURLConnection
import java.net.URL

/**
 * Queries real device presence from the configured CodeDesk rendezvous server (`POST /v1/presence`).
 * Returns `null` when presence cannot be verified so callers never show stale or invented state.
 */
object PresenceClient {
    const val MAX_PRESENCE_IDS = 50
    private const val MAX_RESPONSE_BYTES = 8 * 1024
    private const val TIMEOUT_MS = 6_000

    fun checkPresence(
        serverUrl: String,
        ids: List<String>,
        allowCleartext: Boolean = BuildConfig.DEBUG,
    ): Map<String, Boolean>? {
        val base = validateBaseUrl(serverUrl, allowCleartext) ?: return null
        val validIds = ids.asSequence()
            .filter { isValidDeviceId(it) }
            .distinct()
            .toList()
        if (validIds.isEmpty()) return emptyMap()

        val result = mutableMapOf<String, Boolean>()
        val endpoint = "$base/v1/presence"
        for (chunk in validIds.chunked(MAX_PRESENCE_IDS)) {
            val bodyBytes = encodePresenceRequest(chunk).toByteArray(Charsets.UTF_8)
            val response = postJsonBounded(endpoint, bodyBytes) ?: return null
            val parsed = parsePresenceResponse(response, chunk) ?: return null
            result.putAll(parsed)
        }
        return result
    }

    internal fun validateBaseUrl(url: String, allowCleartext: Boolean): String? {
        val trimmed = url.trim().trimEnd('/')
        val rest = when {
            trimmed.startsWith("https://") -> trimmed.removePrefix("https://")
            allowCleartext && trimmed.startsWith("http://") -> trimmed.removePrefix("http://")
            else -> return null
        }
        if (rest.isEmpty() ||
            rest.contains('@') ||
            rest.contains('/') ||
            rest.contains('?') ||
            rest.contains('#') ||
            rest.any(Char::isWhitespace)
        ) {
            return null
        }
        return trimmed
    }

    internal fun isValidDeviceId(id: String): Boolean =
        id.length == 9 && id != "000000000" && id.all { it in '0'..'9' }

    internal fun encodePresenceRequest(ids: List<String>): String =
        ids.joinToString(separator = ",", prefix = "{\"ids\":[", postfix = "]}") { "\"$it\"" }

    /**
     * Strictly parses `{"online":["123456789", ...]}` without relying on Android `org.json`
     * stubs so host JVM unit tests exercise the exact production parser.
     */
    internal fun parsePresenceResponse(body: String, queriedIds: List<String>): Map<String, Boolean>? {
        val parser = JsonReader(body)
        if (!parser.expect('{')) return null
        var onlineSet: Set<String>? = null
        parser.skipWhitespace()
        if (parser.consume('}')) return null
        while (true) {
            val key = parser.readString() ?: return null
            if (!parser.expect(':')) return null
            if (key == "online") {
                if (onlineSet != null) return null
                onlineSet = parser.readStringArray() ?: return null
            } else {
                if (!parser.skipValue()) return null
            }
            parser.skipWhitespace()
            when {
                parser.consume(',') -> continue
                parser.consume('}') -> break
                else -> return null
            }
        }
        parser.skipWhitespace()
        if (!parser.isAtEnd()) return null
        val found = onlineSet ?: return null
        return queriedIds.associateWith { it in found }
    }

    private fun postJsonBounded(endpoint: String, bodyBytes: ByteArray): String? {
        var connection: HttpURLConnection? = null
        return try {
            val url = URL(endpoint)
            connection = (url.openConnection() as? HttpURLConnection) ?: return null
            connection.apply {
                requestMethod = "POST"
                connectTimeout = TIMEOUT_MS
                readTimeout = TIMEOUT_MS
                instanceFollowRedirects = false
                doOutput = true
                useCaches = false
                setRequestProperty("Content-Type", "application/json")
                setRequestProperty("Accept", "application/json")
                setFixedLengthStreamingMode(bodyBytes.size)
            }
            connection.outputStream.use { it.write(bodyBytes) }
            if (connection.responseCode != HttpURLConnection.HTTP_OK) return null
            connection.inputStream.use { stream ->
                val out = ByteArrayOutputStream(256)
                val buf = ByteArray(1024)
                while (true) {
                    val read = stream.read(buf)
                    if (read <= 0) break
                    if (out.size() + read > MAX_RESPONSE_BYTES) return null
                    out.write(buf, 0, read)
                }
                out.toString(Charsets.UTF_8.name())
            }
        } catch (_: Exception) {
            null
        } finally {
            connection?.disconnect()
        }
    }

    private class JsonReader(private val input: String) {
        private var pos = 0

        fun isAtEnd(): Boolean = pos >= input.length

        fun skipWhitespace() {
            while (pos < input.length && input[pos] in " \t\r\n") pos++
        }

        fun consume(ch: Char): Boolean {
            if (pos < input.length && input[pos] == ch) {
                pos++
                return true
            }
            return false
        }

        fun expect(ch: Char): Boolean {
            skipWhitespace()
            return consume(ch)
        }

        fun readString(): String? {
            skipWhitespace()
            if (!consume('"')) return null
            val sb = StringBuilder()
            while (pos < input.length) {
                val ch = input[pos++]
                when (ch) {
                    '"' -> return sb.toString()
                    '\\' -> {
                        if (pos >= input.length) return null
                        when (val esc = input[pos++]) {
                            '"', '\\', '/' -> sb.append(esc)
                            'b' -> sb.append('\b')
                            'f' -> sb.append('\u000C')
                            'n' -> sb.append('\n')
                            'r' -> sb.append('\r')
                            't' -> sb.append('\t')
                            'u' -> {
                                if (pos + 4 > input.length) return null
                                val code = input.substring(pos, pos + 4).toIntOrNull(16) ?: return null
                                sb.append(code.toChar())
                                pos += 4
                            }
                            else -> return null
                        }
                    }
                    else -> if (ch.code < 0x20) return null else sb.append(ch)
                }
            }
            return null
        }

        fun readStringArray(): Set<String>? {
            if (!expect('[')) return null
            val items = mutableSetOf<String>()
            skipWhitespace()
            if (consume(']')) return items
            while (true) {
                val item = readString() ?: return null
                items.add(item)
                skipWhitespace()
                when {
                    consume(',') -> continue
                    consume(']') -> return items
                    else -> return null
                }
            }
        }

        fun skipValue(depth: Int = 0): Boolean {
            if (depth > 8) return false
            skipWhitespace()
            if (pos >= input.length) return false
            return when (input[pos]) {
                '"' -> readString() != null
                '{' -> {
                    pos++
                    skipWhitespace()
                    if (consume('}')) return true
                    while (true) {
                        if (readString() == null || !expect(':') || !skipValue(depth + 1)) return false
                        skipWhitespace()
                        when {
                            consume(',') -> continue
                            consume('}') -> return true
                            else -> return false
                        }
                    }
                    false
                }
                '[' -> {
                    pos++
                    skipWhitespace()
                    if (consume(']')) return true
                    while (true) {
                        if (!skipValue(depth + 1)) return false
                        skipWhitespace()
                        when {
                            consume(',') -> continue
                            consume(']') -> return true
                            else -> return false
                        }
                    }
                    false
                }
                't' -> matchLiteral("true")
                'f' -> matchLiteral("false")
                'n' -> matchLiteral("null")
                '-', in '0'..'9' -> skipNumber()
                else -> false
            }
        }

        private fun matchLiteral(literal: String): Boolean {
            if (input.startsWith(literal, pos)) {
                pos += literal.length
                return true
            }
            return false
        }

        private fun skipNumber(): Boolean {
            val start = pos
            consume('-')
            if (pos >= input.length || input[pos] !in '0'..'9') return false
            if (input[pos] == '0') {
                pos++
            } else {
                while (pos < input.length && input[pos] in '0'..'9') pos++
            }
            if (consume('.')) {
                if (pos >= input.length || input[pos] !in '0'..'9') return false
                while (pos < input.length && input[pos] in '0'..'9') pos++
            }
            if (pos < input.length && (input[pos] == 'e' || input[pos] == 'E')) {
                pos++
                if (pos < input.length && (input[pos] == '+' || input[pos] == '-')) pos++
                if (pos >= input.length || input[pos] !in '0'..'9') return false
                while (pos < input.length && input[pos] in '0'..'9') pos++
            }
            return pos > start
        }
    }
}
