// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only
package com.naikercodes.codedesk.data

import android.content.Context
import android.net.ConnectivityManager
import android.net.NetworkCapabilities
import java.net.DatagramPacket
import java.net.DatagramSocket
import java.net.Inet4Address
import java.net.InetAddress
import java.net.NetworkInterface
import java.net.SocketTimeoutException
import java.net.URI
import java.net.URLDecoder
import java.nio.charset.StandardCharsets

const val LAN_DISCOVERY_PORT = 21117
private const val DISCOVER_PROBE = "CODEDESK_DISCOVER_V1"
private const val MAX_PACKET_BYTES = 1024

enum class NetworkKind(val label: String) {
    WIFI("Wi-Fi"),
    ETHERNET("Ethernet"),
    CELLULAR("Datos móviles"),
    OTHER("Otra red"),
    NONE("Sin conexión"),
}

data class DiscoveredPc(
    val id: String,
    val name: String,
    val url: String,
    val relay: Boolean,
)

data class PairingLink(
    val url: String,
    val id: String? = null,
)

object LanDiscovery {
    fun currentNetworkKind(context: Context): NetworkKind {
        val cm = context.getSystemService(Context.CONNECTIVITY_SERVICE) as? ConnectivityManager
            ?: return NetworkKind.OTHER
        val network = cm.activeNetwork ?: return NetworkKind.NONE
        val caps = cm.getNetworkCapabilities(network) ?: return NetworkKind.NONE
        return when {
            caps.hasTransport(NetworkCapabilities.TRANSPORT_WIFI) -> NetworkKind.WIFI
            caps.hasTransport(NetworkCapabilities.TRANSPORT_ETHERNET) -> NetworkKind.ETHERNET
            caps.hasTransport(NetworkCapabilities.TRANSPORT_CELLULAR) -> NetworkKind.CELLULAR
            else -> NetworkKind.OTHER
        }
    }

    fun isPrivateIpv4Host(url: String): Boolean {
        val host = extractHost(url) ?: return false
        val octets = parseIpv4Octets(host) ?: return false
        val a = octets[0]
        val b = octets[1]
        return a == 10 || (a == 172 && b in 16..31) || (a == 192 && b == 168)
    }

    fun isLoopbackHost(url: String): Boolean {
        val host = extractHost(url)?.lowercase() ?: return false
        if (host == "localhost" || host == "::1") return true
        val octets = parseIpv4Octets(host) ?: return false
        return octets[0] == 127
    }

    /** HTTPS is always allowed; HTTP is allowed in debug builds or strictly for RFC1918 LAN IPs. */
    fun isAllowedServerUrl(url: String, debugBuild: Boolean): Boolean {
        val clean = normalizeHttpBase(url) ?: return false
        if (clean.startsWith("https://")) return true
        if (debugBuild) return true
        return isPrivateIpv4Host(clean)
    }

    fun normalizeHttpBase(raw: String): String? {
        val trimmed = raw.trim().trimEnd('/')
        if (trimmed.isEmpty() || trimmed.length > 256) return null
        if (trimmed.any { it.isWhitespace() || it.isISOControl() }) return null
        val uri = runCatching { URI(trimmed) }.getOrNull() ?: return null
        val scheme = uri.scheme?.lowercase() ?: return null
        if (scheme != "http" && scheme != "https") return null
        if (uri.userInfo != null || uri.host.isNullOrBlank()) return null
        val path = uri.rawPath.orEmpty()
        if (path.isNotEmpty() && path != "/") return null
        if (uri.rawQuery != null || uri.rawFragment != null) return null
        val port = uri.port
        if (port != -1 && port !in 1..65535) return null
        val host = if (':' in uri.host && !uri.host.startsWith("[")) "[${uri.host}]" else uri.host
        return if (port == -1) "$scheme://$host" else "$scheme://$host:$port"
    }

    fun parsePairingInput(raw: String): PairingLink? {
        val trimmed = raw.trim()
        if (trimmed.isEmpty() || trimmed.length > 512) return null
        if (trimmed.startsWith("http://", ignoreCase = true) ||
            trimmed.startsWith("https://", ignoreCase = true)
        ) {
            return normalizeHttpBase(trimmed)?.let { PairingLink(url = it) }
        }
        val prefix = "codedesk://server?"
        if (!trimmed.startsWith(prefix, ignoreCase = true)) return null
        val query = trimmed.substring(prefix.length)
        if (query.isEmpty() || '#' in query) return null
        val params = mutableMapOf<String, String>()
        for (pair in query.split('&')) {
            val eq = pair.indexOf('=')
            if (eq <= 0) continue
            val k = pair.substring(0, eq).lowercase()
            val v = runCatching {
                URLDecoder.decode(pair.substring(eq + 1), StandardCharsets.UTF_8.name())
            }.getOrNull() ?: return null
            params[k] = v
        }
        val url = params["url"]?.let(::normalizeHttpBase) ?: return null
        val rawId = params["id"].orEmpty().filter { it in '0'..'9' }
        val id = if (rawId.length == 9 && rawId != "000000000") rawId else null
        return PairingLink(url = url, id = id)
    }

    /** Pure JSON parser for bounded discovery replies without relying on Android org.json stubs. */
    fun parseDiscoveryPacket(raw: String): DiscoveredPc? {
        if (raw.length > MAX_PACKET_BYTES) return null
        val trimmed = raw.trim()
        if (!trimmed.startsWith('{') || !trimmed.endsWith('}')) return null
        val version = Regex(""""v"\s*:\s*(\d+)""").find(trimmed)?.groupValues?.get(1)?.toIntOrNull()
        if (version != 1) return null
        val rawUrl = extractJsonString(trimmed, "url") ?: return null
        val url = normalizeHttpBase(rawUrl) ?: return null
        if (!url.startsWith("http://") || !isPrivateIpv4Host(url)) return null
        val rawId = extractJsonString(trimmed, "id").orEmpty().filter { it in '0'..'9' }
        val id = if (rawId.length == 9 && rawId != "000000000") rawId else ""
        val name = extractJsonString(trimmed, "name")
            .orEmpty()
            .filterNot { it.isISOControl() }
            .trim()
            .ifBlank { "CodeDesk PC" }
            .take(60)
        val relay = Regex(""""relay"\s*:\s*(true|false)""")
            .find(trimmed)
            ?.groupValues
            ?.get(1)
            ?.toBooleanStrictOrNull() ?: false
        return DiscoveredPc(id = id, name = name, url = url, relay = relay)
    }

    fun discoverLanPcs(timeoutMs: Int = 1800): List<DiscoveredPc> {
        val found = linkedMapOf<String, DiscoveredPc>()
        val probeBytes = DISCOVER_PROBE.toByteArray(StandardCharsets.US_ASCII)
        runCatching {
            DatagramSocket().use { socket ->
                socket.broadcast = true
                socket.soTimeout = 300
                val targets = broadcastTargets()
                fun sendProbe() {
                    for (target in targets) {
                        runCatching {
                            socket.send(DatagramPacket(probeBytes, probeBytes.size, target, LAN_DISCOVERY_PORT))
                        }
                    }
                }
                sendProbe()
                val buf = ByteArray(MAX_PACKET_BYTES)
                val start = System.currentTimeMillis()
                val deadline = start + timeoutMs.coerceIn(500, 4000)
                var sentRetry = false
                while (System.currentTimeMillis() < deadline) {
                    if (!sentRetry && found.isEmpty() && System.currentTimeMillis() - start >= 450L) {
                        sendProbe()
                        sentRetry = true
                    }
                    val packet = DatagramPacket(buf, buf.size)
                    try {
                        socket.receive(packet)
                    } catch (_: SocketTimeoutException) {
                        continue
                    }
                    val text = String(packet.data, 0, packet.length, StandardCharsets.UTF_8)
                    val pc = parseDiscoveryPacket(text) ?: continue
                    found.putIfAbsent("${pc.id}|${pc.url}", pc)
                }
            }
        }
        return found.values.toList()
    }

    private fun broadcastTargets(): List<InetAddress> {
        val targets = linkedSetOf<InetAddress>()
        runCatching {
            val interfaces = NetworkInterface.getNetworkInterfaces() ?: return@runCatching
            while (interfaces.hasMoreElements()) {
                val iface = interfaces.nextElement()
                if (!iface.isUp || iface.isLoopback) continue
                for (addr in iface.interfaceAddresses) {
                    val ip = addr.address
                    val bcast = addr.broadcast
                    if (ip is Inet4Address && bcast != null) {
                        targets.add(bcast)
                    }
                }
            }
        }
        runCatching { targets.add(InetAddress.getByName("255.255.255.255")) }
        return targets.toList()
    }

    private fun extractHost(url: String): String? =
        runCatching { URI(url).host?.trim('[', ']') }.getOrNull()

    private fun parseIpv4Octets(host: String): IntArray? {
        val parts = host.split('.')
        if (parts.size != 4) return null
        val out = IntArray(4)
        for (i in 0..3) {
            val p = parts[i]
            if (p.isEmpty() || !p.all { it in '0'..'9' }) return null
            val v = p.toIntOrNull() ?: return null
            if (v !in 0..255) return null
            out[i] = v
        }
        return out
    }

    private fun extractJsonString(json: String, key: String): String? {
        val marker = Regex(""""${Regex.escape(key)}"\s*:\s*"""").find(json) ?: return null
        val sb = StringBuilder()
        var i = marker.range.last + 1
        while (i < json.length) {
            val c = json[i]
            if (c == '\\' && i + 1 < json.length) {
                val next = json[i + 1]
                when (next) {
                    '"', '\\', '/' -> sb.append(next)
                    'n' -> sb.append(' ')
                    'r', 't' -> sb.append(' ')
                    'u' -> {
                        if (i + 5 < json.length) {
                            val code = json.substring(i + 2, i + 6).toIntOrNull(16)
                            if (code != null) sb.append(code.toChar())
                            i += 4
                        }
                    }
                    else -> sb.append(next)
                }
                i += 2
                continue
            }
            if (c == '"') return sb.toString()
            sb.append(c)
            i++
        }
        return null
    }
}
