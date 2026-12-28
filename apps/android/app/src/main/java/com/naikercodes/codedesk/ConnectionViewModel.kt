// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only
package com.naikercodes.codedesk

import android.app.Application
import android.os.Build
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import com.naikercodes.codedesk.core.*
import com.naikercodes.codedesk.data.*
import kotlinx.coroutines.*
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update

data class ConnectionUi(
    val id: String = "",
    val password: String = "",
    val control: Boolean = true,
    val server: String = "",
    val relay: Boolean = false,
    val quality: VideoQuality = VideoQuality.BALANCED,
    val darkTheme: Boolean = true,
    val touchpadMode: Boolean = true,
    val settings: Boolean = false,
    val phase: ConnectionPhase? = null,
    val failure: ConnectionFailure? = null,
    val error: String? = null,
    val inlineError: String? = null,
    val peerId: String = "",
    val peerLabel: String = "",
    val inputGranted: Boolean = false,
    val videoWidth: Int = 0,
    val videoHeight: Int = 0,
    val activeMonitor: Int = 0,
    val monitors: List<MobileMonitor> = emptyList(),
    val rttMs: Int? = null,
    val pathKind: String = "unknown",
    val fps: Int = 0,
    val recents: List<RecentPc> = emptyList(),
    val networkKind: NetworkKind = NetworkKind.OTHER,
    val discovering: Boolean = false,
    val discoveredPcs: List<DiscoveredPc> = emptyList(),
    val discoveryNote: String? = null,
    val probing: Boolean = false,
    val probeResult: String? = null,
    val probeOk: Boolean? = null,
    val infoBanner: String? = null,
    val presence: Map<Pair<String, String>, Boolean> = emptyMap(),
    val page: AppPage = AppPage.HOME,
    val contacts: List<SavedContact> = emptyList(),
    val history: List<HistoryEntry> = emptyList(),
    val audit: List<AuditEntry> = emptyList(),
)

class ConnectionViewModel(application: Application) : AndroidViewModel(application) {
    private val preferences = Preferences(application)
    private val identity = DeviceIdentity(application)
    private val state = MutableStateFlow(
        ConnectionUi(
            server = preferences.server,
            relay = preferences.relay,
            quality = preferences.quality,
            darkTheme = preferences.darkTheme,
            touchpadMode = preferences.touchpadMode,
            recents = preferences.recents(),
            contacts = preferences.contacts(),
            history = preferences.history(),
            audit = preferences.audit(),
            networkKind = LanDiscovery.currentNetworkKind(application),
        ),
    )
    val ui = state.asStateFlow()
    private var job: Job? = null
    private var discoveryJob: Job? = null
    private var presenceJob: Job? = null
    private var lastPresenceRefreshMs = 0L
    @Volatile
    private var active: MobileConnection? = null

    init {
        if (state.value.recents.isNotEmpty() || state.value.contacts.isNotEmpty()) {
            refreshPresence(force = true)
        }
        if (state.value.server.isBlank()) {
            val kind = state.value.networkKind
            if (kind == NetworkKind.WIFI || kind == NetworkKind.ETHERNET) {
                autoDiscoverOnStartup()
            }
        }
    }

    private fun autoDiscoverOnStartup() {
        if (state.value.discovering) return
        state.update { it.copy(discovering = true, discoveryNote = null) }
        discoveryJob = viewModelScope.launch {
            val found = withContext(Dispatchers.IO) { LanDiscovery.discoverLanPcs(1400) }
            state.update { cur ->
                if (cur.server.isNotBlank()) {
                    cur.copy(discovering = false, discoveredPcs = found)
                } else if (found.size == 1) {
                    val pc = found.first()
                    preferences.server = pc.url
                    cur.copy(
                        discovering = false,
                        discoveredPcs = found,
                        server = pc.url,
                        id = if (cur.id.isBlank() && pc.id.length == 9) pc.id else cur.id,
                        infoBanner = "PC detectado en tu red: ${pc.name}. Escribe la contraseña OTP que muestra tu PC.",
                        discoveryNote = null,
                    )
                } else {
                    cur.copy(
                        discovering = false,
                        discoveredPcs = found,
                        discoveryNote = if (found.size > 1) {
                            "Se encontraron ${found.size} PCs en tu red. Elige uno para conectarte."
                        } else {
                            null
                        },
                    )
                }
            }
        }
    }

    fun currentConnection(): MobileConnection? = active

    fun id(value: String) {
        state.update { it.copy(id = sanitizeDeviceId(value), inlineError = null, failure = null, error = null) }
    }

    fun password(value: String) {
        state.update { it.copy(password = value.take(80), inlineError = null, failure = null, error = null) }
    }

    fun mode(control: Boolean) { state.update { it.copy(control = control) } }

    fun navigate(page: AppPage) {
        val kind = LanDiscovery.currentNetworkKind(getApplication())
        state.update {
            it.copy(
                page = page,
                settings = page == AppPage.SETTINGS,
                inlineError = null,
                failure = if (page == AppPage.HOME) it.failure else null,
                error = if (page == AppPage.HOME) it.error else null,
                probeResult = if (page == AppPage.SETTINGS) it.probeResult else null,
                probeOk = if (page == AppPage.SETTINGS) it.probeOk else null,
                networkKind = kind,
            )
        }
        if (page == AppPage.HOME || page == AppPage.CONTACTS) {
            refreshPresence()
        }
    }

    fun settings(open: Boolean) {
        navigate(if (open) AppPage.SETTINGS else AppPage.HOME)
    }

    fun saveContact(
        rawId: String,
        rawServer: String,
        alias: String,
        control: Boolean,
        favorite: Boolean,
    ): String? {
        val cleanId = sanitizeDeviceId(rawId)
        if (cleanId.length != 9 || cleanId == "000000000") {
            return "Escribe los 9 dígitos del ID del PC."
        }
        val serverInput = rawServer.ifBlank { state.value.server }
        val parsed = LanDiscovery.parsePairingInput(serverInput)
            ?: return "Escribe un servidor válido (http(s)://host:puerto)."
        val normalized = try {
            checkNative()
            normalizeConnectionTarget("123456789", parsed.url).rendezvousUrl
        } catch (_: Exception) {
            return "Escribe un servidor válido: http(s)://host:puerto, sin rutas ni credenciales."
        } catch (_: LinkageError) {
            return "No se pudo cargar el núcleo Android."
        }
        if (!LanDiscovery.isAllowedServerUrl(normalized, BuildConfig.DEBUG)) {
            return "Para Internet usa HTTPS. HTTP solo se permite en una red local privada."
        }
        val contact = SavedContact(
            id = cleanId,
            server = normalized,
            control = control,
            alias = alias.filterNot { it.isISOControl() }.trim().take(40),
            favorite = favorite,
        )
        preferences.saveContact(contact)
        val label = contact.alias.ifBlank { cleanId.chunked(3).joinToString(" ") }
        recordAudit(AuditCategory.CONTACTS, "Contacto guardado: $label")
        state.update { it.copy(contacts = preferences.contacts(), audit = preferences.audit()) }
        refreshPresence(force = true)
        return null
    }

    fun saveRecentAsContact(pc: RecentPc) {
        val existing = state.value.contacts.firstOrNull { it.id == pc.id && it.server == pc.server }
        val contact = SavedContact(
            id = pc.id,
            server = pc.server,
            control = pc.control,
            alias = pc.alias.ifBlank { existing?.alias.orEmpty() },
            favorite = existing?.favorite ?: false,
        )
        preferences.saveContact(contact)
        val label = contact.alias.ifBlank { pc.id.chunked(3).joinToString(" ") }
        recordAudit(AuditCategory.CONTACTS, "Guardado en Contactos: $label")
        state.update {
            it.copy(
                contacts = preferences.contacts(),
                audit = preferences.audit(),
                infoBanner = "$label guardado en Contactos.",
            )
        }
    }

    fun toggleContactFavorite(contact: SavedContact) {
        preferences.toggleContactFavorite(contact.id, contact.server)
        state.update { it.copy(contacts = preferences.contacts()) }
    }

    fun removeContact(contact: SavedContact) {
        preferences.removeContact(contact.id, contact.server)
        val label = contact.alias.ifBlank { contact.id.chunked(3).joinToString(" ") }
        recordAudit(AuditCategory.CONTACTS, "Contacto eliminado: $label")
        state.update {
            it.copy(
                contacts = preferences.contacts(),
                audit = preferences.audit(),
            )
        }
    }

    fun selectContact(contact: SavedContact) {
        preferences.server = contact.server
        state.update {
            it.copy(
                page = AppPage.HOME,
                settings = false,
                id = contact.id,
                server = contact.server,
                control = contact.control,
                password = "",
                inlineError = null,
                failure = null,
                error = null,
            )
        }
    }

    fun clearHistory() {
        preferences.clearHistory()
        recordAudit(AuditCategory.SESSION, "Historial de sesiones vaciado")
        state.update { it.copy(history = emptyList(), audit = preferences.audit()) }
    }

    fun clearAudit() {
        preferences.clearAudit()
        state.update { it.copy(audit = emptyList()) }
    }

    private fun recordAudit(category: AuditCategory, message: String) {
        preferences.addAudit(category, message)
    }

    private fun recordHistory(
        id: String,
        server: String,
        alias: String,
        control: Boolean,
        startedAtMs: Long,
        connectedAtMs: Long?,
        outcome: HistoryOutcome,
    ) {
        val now = System.currentTimeMillis()
        val elapsedSec = if (connectedAtMs != null) ((now - connectedAtMs) / 1000L).toInt().coerceAtLeast(0) else 0
        preferences.addHistory(
            HistoryEntry(
                id = id,
                server = server,
                alias = alias,
                control = control,
                startedAtMs = startedAtMs,
                durationSec = elapsedSec,
                outcome = outcome,
            ),
        )
        val label = alias.ifBlank { id.chunked(3).joinToString(" ") }
        val category = when (outcome) {
            HistoryOutcome.AUTH_FAILED, HistoryOutcome.REJECTED -> AuditCategory.SECURITY
            else -> AuditCategory.SESSION
        }
        recordAudit(category, "${outcome.label}: $label")
        state.update { it.copy(history = preferences.history(), audit = preferences.audit()) }
    }

    fun clearBanner() {
        state.update { it.copy(infoBanner = null) }
    }

    fun handleQrPairing(rawUri: String) {
        val parsed = LanDiscovery.parsePairingInput(rawUri) ?: return
        handleDeepLink(rawUri)
        if (LanDiscovery.isAllowedServerUrl(parsed.url, BuildConfig.DEBUG)) {
            recordAudit(AuditCategory.SETTINGS, "Servidor vinculado por QR: ${parsed.url}")
            state.update { it.copy(audit = preferences.audit()) }
            refreshPresence(force = true)
        }
    }

    fun handleDeepLink(rawUri: String?) {
        if (rawUri.isNullOrBlank()) return
        val parsed = LanDiscovery.parsePairingInput(rawUri) ?: return
        if (!LanDiscovery.isAllowedServerUrl(parsed.url, BuildConfig.DEBUG)) {
            state.update {
                it.copy(
                    inlineError = "Este enlace usa HTTP fuera de una red privada. Usa HTTPS para Internet.",
                    page = AppPage.SETTINGS,
                    settings = true,
                )
            }
            return
        }
        preferences.server = parsed.url
        val msg = if (parsed.id != null) {
            "PC vinculado desde enlace: ${parsed.id.chunked(3).joinToString(" ")}. Escribe la contraseña OTP que muestra tu PC."
        } else {
            "Servidor actualizado desde enlace: ${parsed.url}"
        }
        state.update {
            it.copy(
                server = parsed.url,
                id = parsed.id ?: it.id,
                password = "",
                page = AppPage.HOME,
                settings = false,
                failure = null,
                error = null,
                inlineError = null,
                infoBanner = msg,
                networkKind = LanDiscovery.currentNetworkKind(getApplication()),
            )
        }
    }

    fun discoverLan() {
        if (state.value.discovering) return
        val kind = LanDiscovery.currentNetworkKind(getApplication())
        if (kind == NetworkKind.NONE) {
            state.update {
                it.copy(
                    networkKind = kind,
                    discoveredPcs = emptyList(),
                    discoveryNote = "Sin conexión de red. Conecta tu celular al Wi-Fi del mismo router que el PC.",
                )
            }
            return
        }
        if (kind == NetworkKind.CELLULAR) {
            state.update {
                it.copy(
                    networkKind = kind,
                    discoveredPcs = emptyList(),
                    discoveryNote = "Estás en datos móviles. La búsqueda local solo funciona en Wi-Fi; usa un servidor HTTPS y activa Relay en ambos equipos.",
                )
            }
            return
        }
        state.update {
            it.copy(
                networkKind = kind,
                discovering = true,
                discoveryNote = null,
                discoveredPcs = emptyList(),
            )
        }
        discoveryJob = viewModelScope.launch {
            val found = withContext(Dispatchers.IO) { LanDiscovery.discoverLanPcs(1800) }
            state.update {
                it.copy(
                    discovering = false,
                    discoveredPcs = found,
                    discoveryNote = if (found.isEmpty()) {
                        "No se encontró ningún PC en esta red. En CodeDesk (PC) activa «Servidor local (LAN)», permite el Firewall local y verifica que el celular y el PC estén en el mismo router."
                    } else {
                        null
                    },
                )
            }
        }
    }

    fun selectDiscovered(pc: DiscoveredPc) {
        preferences.server = pc.url
        val relayHint = if (pc.relay && !state.value.relay) " El PC sugiere activar Relay en Ajustes." else ""
        state.update {
            val switchingPeer = pc.id.length == 9 && it.id.isNotBlank() && pc.id != it.id
            it.copy(
                server = pc.url,
                id = if (pc.id.length == 9) pc.id else it.id,
                password = if (switchingPeer) "" else it.password,
                page = AppPage.HOME,
                settings = false,
                inlineError = null,
                failure = null,
                error = null,
                infoBanner = "PC seleccionado: ${pc.name}. Escribe la contraseña OTP que muestra tu PC.$relayHint",
            )
        }
    }

    fun probeRendezvous(rawServer: String) {
        if (state.value.probing) return
        val kind = LanDiscovery.currentNetworkKind(getApplication())
        val parsed = LanDiscovery.parsePairingInput(rawServer)
        if (parsed == null) {
            state.update {
                it.copy(
                    networkKind = kind,
                    probeOk = false,
                    probeResult = "Dirección inválida. Usa http(s)://host:puerto o codedesk://server?url=…",
                )
            }
            return
        }
        if (LanDiscovery.isLoopbackHost(parsed.url)) {
            state.update {
                it.copy(
                    networkKind = kind,
                    probeOk = false,
                    probeResult = "127.0.0.1 apunta al propio teléfono. Para Wi-Fi usa la IP de tu PC (ej. http://192.168.1.212:21116).",
                )
            }
            return
        }
        state.update { it.copy(networkKind = kind, probing = true, probeOk = null, probeResult = null) }
        viewModelScope.launch {
            val probe = withContext(Dispatchers.IO) {
                runCatching {
                    checkNative()
                    probeServer(parsed.url)
                }.getOrNull()
            }
            state.update {
                if (probe == null) {
                    it.copy(
                        probing = false,
                        probeOk = false,
                        probeResult = "No se pudo cargar el núcleo Android.",
                    )
                } else {
                    val extra = if (!probe.ok && kind == NetworkKind.CELLULAR && LanDiscovery.isPrivateIpv4Host(parsed.url)) {
                        " Estás en datos móviles: una IP LAN solo responde desde el Wi-Fi de casa."
                    } else if (!probe.ok && LanDiscovery.isPrivateIpv4Host(parsed.url)) {
                        " Verifica que «Servidor LAN» esté encendido y que el Firewall de Windows permita red local."
                    } else {
                        ""
                    }
                    it.copy(
                        probing = false,
                        probeOk = probe.ok,
                        probeResult = probe.detail + extra,
                    )
                }
            }
        }
    }

    fun toggleTouchpadMode() {
        val next = !state.value.touchpadMode
        preferences.touchpadMode = next
        state.update { it.copy(touchpadMode = next) }
    }

    fun dismissError() {
        state.update { it.copy(failure = null, error = null) }
    }

    fun openSettingsFromError() {
        state.update { it.copy(failure = null, error = null, page = AppPage.SETTINGS, settings = true) }
    }

    fun saveSettings(
        server: String,
        relay: Boolean,
        quality: VideoQuality,
        darkTheme: Boolean,
        touchpadMode: Boolean,
    ) {
        try {
            val parsed = if (server.isBlank()) null else LanDiscovery.parsePairingInput(server)
            if (server.isNotBlank() && parsed == null) {
                state.update {
                    it.copy(inlineError = "Escribe una URL válida (http(s)://host:puerto) o un enlace codedesk://server?url=…")
                }
                return
            }
            val normalized = if (parsed == null) {
                ""
            } else {
                checkNative()
                normalizeConnectionTarget("123456789", parsed.url).rendezvousUrl
            }
            if (normalized.isNotEmpty() && !LanDiscovery.isAllowedServerUrl(normalized, BuildConfig.DEBUG)) {
                state.update {
                    it.copy(inlineError = "Para Internet usa HTTPS. HTTP solo se permite en IPs de red privada (192.168.x.x, 10.x.x.x, 172.16-31.x.x).")
                }
                return
            }
            preferences.server = normalized
            preferences.relay = relay
            preferences.quality = quality
            preferences.darkTheme = darkTheme
            preferences.touchpadMode = touchpadMode
            recordAudit(
                AuditCategory.SETTINGS,
                "Ajustes guardados · ${quality.label} · relay ${if (relay) "activo" else "apagado"}",
            )
            state.update {
                it.copy(
                    server = normalized,
                    id = parsed?.id ?: it.id,
                    relay = relay,
                    quality = quality,
                    darkTheme = darkTheme,
                    touchpadMode = touchpadMode,
                    page = AppPage.HOME,
                    settings = false,
                    audit = preferences.audit(),
                    inlineError = null,
                    probeResult = null,
                    probeOk = null,
                    infoBanner = if (parsed?.id != null) {
                        "PC vinculado: ${parsed.id.chunked(3).joinToString(" ")}. Escribe la contraseña OTP."
                    } else {
                        it.infoBanner
                    },
                )
            }
        } catch (_: Exception) {
            state.update {
                it.copy(inlineError = "Escribe un servidor válido: http(s)://host:puerto, sin rutas ni credenciales.")
            }
        } catch (_: LinkageError) {
            state.update { it.copy(inlineError = "No se pudo cargar el núcleo Android.") }
        }
    }

    fun select(pc: RecentPc) {
        preferences.server = pc.server
        state.update {
            it.copy(
                id = pc.id,
                server = pc.server,
                control = pc.control,
                password = "",
                inlineError = null,
                failure = null,
                error = null,
            )
        }
    }

    fun renameRecent(pc: RecentPc, alias: String) {
        preferences.renameRecent(pc.id, pc.server, alias)
        state.update { it.copy(recents = preferences.recents()) }
    }

    fun removeRecent(pc: RecentPc) {
        preferences.removeRecent(pc.id, pc.server)
        state.update {
            it.copy(
                recents = preferences.recents(),
                presence = it.presence - (pc.server to pc.id),
            )
        }
    }

    fun refreshPresence(force: Boolean = false) {
        val current = state.value
        if (current.phase != null) return
        val targets = (current.recents.map { it.server to it.id } + current.contacts.map { it.server to it.id }).distinct()
        if (targets.isEmpty()) {
            if (current.presence.isNotEmpty()) state.update { it.copy(presence = emptyMap()) }
            return
        }
        val now = System.currentTimeMillis()
        if (!force && (presenceJob?.isActive == true || now - lastPresenceRefreshMs < 3_000L)) return
        lastPresenceRefreshMs = now
        presenceJob?.cancel()
        val grouped = targets.groupBy({ it.first }, { it.second })
        presenceJob = viewModelScope.launch {
            val updates = withContext(Dispatchers.IO) {
                grouped.map { (server, ids) ->
                    server to queryPresenceViaCore(server, ids)
                }
            }
            if (!isActive) return@launch
            state.update { uiState ->
                val validKeys = (uiState.recents.map { it.server to it.id } + uiState.contacts.map { it.server to it.id })
                    .toHashSet()
                val next = uiState.presence.filterKeys { it in validKeys }.toMutableMap()
                for ((server, result) in updates) {
                    if (result == null) {
                        next.keys.removeAll { it.first == server }
                    } else {
                        for ((id, online) in result) {
                            val key = server to id
                            if (key in validKeys) next[key] = online
                        }
                    }
                }
                uiState.copy(presence = next)
            }
        }
    }

    /**
     * Queries presence through the Rust mobile-core client (same TLS/HTTP stack as P2P lookup)
     * so private LAN HTTP works in Release APKs without weakening Android's global cleartext policy.
     */
    private fun queryPresenceViaCore(server: String, ids: List<String>): Map<String, Boolean>? {
        val base = PresenceClient.validateBaseUrl(server, BuildConfig.DEBUG) ?: return null
        val validIds = ids.asSequence()
            .filter { PresenceClient.isValidDeviceId(it) }
            .distinct()
            .toList()
        if (validIds.isEmpty()) return emptyMap()
        return runCatching {
            checkNative()
            val response = checkServerPresence(base, validIds)
            if (!response.ok) return@runCatching null
            val onlineSet = response.onlineIds.toHashSet()
            validIds.associateWith { it in onlineSet }
        }.getOrNull()
    }

    fun sendInput(input: MobileInput) {
        if (!state.value.inputGranted) return
        active?.sendInput(input)
    }

    fun requestKeyframe() {
        active?.requestKeyframe()
    }

    fun switchMonitor(index: Int) {
        if (index in 0..255) active?.switchMonitor(index.toUByte())
    }

    fun updateVideoDimensions(width: Int, height: Int) {
        if (width > 0 && height > 0) {
            state.update {
                if (it.videoWidth == width && it.videoHeight == height) it
                else it.copy(videoWidth = width, videoHeight = height)
            }
        }
    }

    private fun checkNative() {
        val app = getApplication<CodeDeskApplication>()
        check(app.nativeError == null) { app.nativeError ?: "" }
    }

    fun connect() {
        if (job?.isActive == true) return
        val form = state.value
        val networkKind = LanDiscovery.currentNetworkKind(getApplication())
        if (form.id.length != 9 || form.id == "000000000") {
            state.update { it.copy(networkKind = networkKind, inlineError = "Escribe los 9 dígitos del ID del PC.") }
            return
        }
        if (form.password.filterNot { it.isWhitespace() || it == '-' }.length !in 6..64) {
            state.update {
                it.copy(
                    networkKind = networkKind,
                    inlineError = "Escribe la contraseña temporal que muestra CodeDesk en tu PC.",
                )
            }
            return
        }
        if (form.server.isBlank()) {
            if (networkKind == NetworkKind.WIFI || networkKind == NetworkKind.ETHERNET) {
                resolveServerOnLanAndConnect(form.id, form.password, networkKind)
            } else {
                state.update {
                    it.copy(
                        networkKind = networkKind,
                        page = AppPage.SETTINGS,
                        settings = true,
                        inlineError = if (networkKind == NetworkKind.CELLULAR) {
                            "Estás en datos móviles. Configura un servidor rendezvous HTTPS y activa Relay en ambos equipos."
                        } else {
                            "Sin conexión de red. Conecta tu celular al Wi-Fi del PC o configura un servidor HTTPS."
                        },
                    )
                }
            }
            return
        }
        startConnectionWithServer(form.server, form.id, form.password, networkKind)
    }

    private fun resolveServerOnLanAndConnect(
        targetId: String,
        password: String,
        networkKind: NetworkKind,
    ) {
        discoveryJob?.cancel()
        discoveryJob = null
        state.update {
            it.copy(
                networkKind = networkKind,
                discovering = true,
                inlineError = null,
                discoveryNote = null,
                infoBanner = "Buscando tu PC en la red local…",
            )
        }
        job = viewModelScope.launch {
            val found = withContext(Dispatchers.IO) { LanDiscovery.discoverLanPcs(1800) }
            val match = found.firstOrNull { it.id == targetId } ?: found.singleOrNull()
            if (match != null) {
                preferences.server = match.url
                state.update {
                    it.copy(
                        discovering = false,
                        discoveredPcs = found,
                        server = match.url,
                        infoBanner = null,
                    )
                }
                startConnectionWithServer(match.url, targetId, password, networkKind)
            } else if (found.size > 1) {
                state.update {
                    it.copy(
                        discovering = false,
                        discoveredPcs = found,
                        infoBanner = null,
                        discoveryNote = "Se encontraron varios PCs en tu red. Selecciona cuál quieres usar.",
                    )
                }
            } else {
                state.update {
                    it.copy(
                        discovering = false,
                        discoveredPcs = emptyList(),
                        infoBanner = null,
                        page = AppPage.SETTINGS,
                        settings = true,
                        inlineError = "No se detectó ningún PC en tu Wi-Fi. En el PC activa «Servidor local (LAN)», o escribe su dirección aquí y pulsa «Probar».",
                    )
                }
            }
        }
    }

    private fun startConnectionWithServer(
        serverUrl: String,
        targetId: String,
        rawPassword: String,
        networkKind: NetworkKind,
    ) {
        val form = state.value
        if (!LanDiscovery.isAllowedServerUrl(serverUrl, BuildConfig.DEBUG)) {
            state.update {
                it.copy(
                    networkKind = networkKind,
                    page = AppPage.SETTINGS,
                    settings = true,
                    inlineError = "Para Internet usa HTTPS. HTTP solo se permite en una red local privada.",
                )
            }
            return
        }
        val alias = form.contacts.firstOrNull { it.id == targetId && it.server == serverUrl }?.alias
            ?.takeIf { it.isNotBlank() }
            ?: form.recents.firstOrNull { it.id == targetId && it.server == serverUrl }?.alias.orEmpty()
        val label = alias.ifBlank { targetId.chunked(3).joinToString(" ") }
        val q = form.quality
        val startedAtMs = System.currentTimeMillis()
        state.update {
            it.copy(
                page = AppPage.HOME,
                settings = false,
                phase = ConnectionPhase.RESOLVING,
                password = "",
                inlineError = null,
                failure = null,
                error = null,
                peerLabel = label,
                videoWidth = 0,
                videoHeight = 0,
                activeMonitor = 0,
                monitors = emptyList(),
                rttMs = null,
                pathKind = "unknown",
                fps = 0,
            )
        }
        job = viewModelScope.launch {
            var handle: MobileConnection? = null
            var remembered = false
            var connectedAtMs: Long? = null
            var outcomeRecorded = false
            var prevFrames = 0UL
            var prevTimeMs = System.currentTimeMillis()
            try {
                withContext(Dispatchers.IO) {
                    checkNative()
                    val seed = identity.loadOrCreate()
                    try {
                        handle = startConnection(
                            ConnectRequest(
                                deviceId = targetId,
                                rendezvousUrl = serverUrl,
                                password = rawPassword,
                                control = form.control,
                                useRelay = form.relay,
                                maxWidth = q.maxWidth,
                                maxHeight = q.maxHeight,
                                maxFps = q.maxFps,
                                bitrateKbps = q.bitrateKbps,
                                deviceName = "${Build.MANUFACTURER} ${Build.MODEL}".take(60),
                                osVersion = "Android ${Build.VERSION.RELEASE}".take(45),
                                secretKey = seed,
                            ),
                        )
                    } finally {
                        seed.fill(0)
                    }
                }
                active = handle
                while (isActive) {
                    val snapshot = withContext(Dispatchers.IO) { requireNotNull(handle).snapshot() }
                    when (snapshot.phase) {
                        ConnectionPhase.FAILED -> {
                            val keepPassword = snapshot.failure == ConnectionFailure.NETWORK ||
                                snapshot.failure == ConnectionFailure.TIMEOUT
                            outcomeRecorded = true
                            val historyOutcome = when {
                                connectedAtMs != null -> HistoryOutcome.CLOSED
                                snapshot.failure == ConnectionFailure.AUTHENTICATION -> HistoryOutcome.AUTH_FAILED
                                snapshot.failure == ConnectionFailure.REJECTED -> HistoryOutcome.REJECTED
                                snapshot.failure == ConnectionFailure.NOT_FOUND -> HistoryOutcome.NOT_FOUND
                                snapshot.failure == ConnectionFailure.TIMEOUT -> HistoryOutcome.TIMEOUT
                                else -> HistoryOutcome.ERROR
                            }
                            recordHistory(targetId, serverUrl, alias, form.control, startedAtMs, connectedAtMs, historyOutcome)
                            state.update {
                                it.copy(
                                    phase = null,
                                    password = if (keepPassword && !remembered) rawPassword else "",
                                    failure = snapshot.failure ?: ConnectionFailure.NETWORK,
                                    error = failureMessage(snapshot.failure),
                                )
                            }
                            break
                        }
                        ConnectionPhase.CLOSED -> {
                            outcomeRecorded = true
                            recordHistory(
                                targetId,
                                serverUrl,
                                alias,
                                form.control,
                                startedAtMs,
                                connectedAtMs,
                                HistoryOutcome.CLOSED,
                            )
                            state.update {
                                it.copy(
                                    phase = null,
                                    failure = ConnectionFailure.NETWORK,
                                    error = "El PC cerró la conexión. Si seguía activo, vuelve a conectar con la contraseña vigente.",
                                )
                            }
                            break
                        }
                        ConnectionPhase.CANCELLED -> {
                            outcomeRecorded = true
                            recordHistory(
                                targetId,
                                serverUrl,
                                alias,
                                form.control,
                                startedAtMs,
                                connectedAtMs,
                                if (connectedAtMs != null) HistoryOutcome.CONNECTED else HistoryOutcome.CANCELLED,
                            )
                            state.update { it.copy(phase = null) }
                            break
                        }
                        else -> {
                            val nowMs = System.currentTimeMillis()
                            val elapsedMs = (nowMs - prevTimeMs).coerceAtLeast(1L)
                            val measuredFps = if (elapsedMs >= 900L && snapshot.framesReceived >= prevFrames) {
                                val delta = (snapshot.framesReceived - prevFrames).toLong()
                                prevFrames = snapshot.framesReceived
                                prevTimeMs = nowMs
                                ((delta * 1000L) / elapsedMs).toInt().coerceIn(0, 120)
                            } else {
                                state.value.fps
                            }
                            state.update {
                                it.copy(
                                    phase = snapshot.phase,
                                    peerId = snapshot.peerId,
                                    inputGranted = snapshot.inputGranted,
                                    videoWidth = if (snapshot.videoWidth > 0u) snapshot.videoWidth.toInt() else it.videoWidth,
                                    videoHeight = if (snapshot.videoHeight > 0u) snapshot.videoHeight.toInt() else it.videoHeight,
                                    activeMonitor = snapshot.activeMonitor.toInt(),
                                    monitors = snapshot.monitors,
                                    rttMs = snapshot.rttMs?.toInt(),
                                    pathKind = snapshot.pathKind,
                                    fps = measuredFps,
                                )
                            }
                        }
                    }
                    if (snapshot.phase == ConnectionPhase.CONNECTED && !remembered) {
                        connectedAtMs = System.currentTimeMillis()
                        preferences.remember(RecentPc(targetId, serverUrl, form.control))
                        state.update { it.copy(recents = preferences.recents()) }
                        remembered = true
                    }
                    delay(150)
                }
            } catch (cancelled: CancellationException) {
                if (!outcomeRecorded) {
                    recordHistory(
                        targetId,
                        serverUrl,
                        alias,
                        form.control,
                        startedAtMs,
                        connectedAtMs,
                        if (connectedAtMs != null) HistoryOutcome.CONNECTED else HistoryOutcome.CANCELLED,
                    )
                }
                throw cancelled
            } catch (_: LinkageError) {
                if (!outcomeRecorded) {
                    recordHistory(targetId, serverUrl, alias, form.control, startedAtMs, connectedAtMs, HistoryOutcome.ERROR)
                }
                state.update {
                    it.copy(
                        phase = null,
                        failure = ConnectionFailure.INTERNAL,
                        error = "El núcleo no coincide con la APK. Reinstala la versión completa.",
                    )
                }
            } catch (error: Exception) {
                if (!outcomeRecorded) {
                    recordHistory(targetId, serverUrl, alias, form.control, startedAtMs, connectedAtMs, HistoryOutcome.ERROR)
                }
                val isIdentityError = error is java.security.GeneralSecurityException ||
                    error.message?.contains("identidad", ignoreCase = true) == true
                state.update {
                    it.copy(
                        phase = null,
                        failure = if (isIdentityError) ConnectionFailure.INTERNAL else ConnectionFailure.NETWORK,
                        error = if (isIdentityError) {
                            "No se pudo leer la clave segura del teléfono (Android Keystore). Borra los datos de la app e inténtalo de nuevo."
                        } else {
                            "No se pudo iniciar la conexión segura. Revisa el servidor y la identidad del dispositivo."
                        },
                    )
                }
            } finally {
                handle?.cancel()
                handle?.destroy()
                if (active === handle) active = null
            }
        }
    }

    fun disconnect() {
        discoveryJob?.cancel()
        discoveryJob = null
        active?.cancel()
        job?.cancel()
        job = null
        state.update {
            it.copy(
                phase = null,
                discovering = false,
                password = "",
                peerId = "",
                inputGranted = false,
                fps = 0,
                rttMs = null,
                failure = null,
                error = null,
            )
        }
    }

    override fun onCleared() {
        active?.cancel()
        super.onCleared()
    }
}

internal fun sanitizeDeviceId(value: String): String =
    value.filter { it in '0'..'9' }.take(9)

internal fun failureTitle(failure: ConnectionFailure?): String = when (failure) {
    ConnectionFailure.NOT_FOUND -> "ID no encontrado"
    ConnectionFailure.AUTHENTICATION -> "Contraseña incorrecta"
    ConnectionFailure.REJECTED -> "Solicitud rechazada"
    ConnectionFailure.TIMEOUT -> "Tiempo de espera agotado"
    ConnectionFailure.INTERNAL -> "Error de la aplicación"
    else -> "No se pudo conectar"
}

internal fun failureMessage(failure: ConnectionFailure?): String = when (failure) {
    ConnectionFailure.NOT_FOUND -> "Comprueba que CodeDesk esté recibiendo conexiones en tu PC y que ambos usen el mismo servidor rendezvous."
    ConnectionFailure.AUTHENTICATION -> "Revisa la contraseña temporal que muestra CodeDesk en la pantalla de Inicio del PC."
    ConnectionFailure.REJECTED -> "El PC rechazó la solicitud o cerró el aviso de consentimiento."
    ConnectionFailure.TIMEOUT -> "El PC no respondió a tiempo. Comprueba que la pantalla esté encendida y vuelve a intentarlo."
    ConnectionFailure.INTERNAL -> "Reinstala la APK completa de CodeDesk y vuelve a intentarlo."
    else -> "Revisa la conexión Wi-Fi, la dirección del servidor rendezvous y el firewall privado del PC."
}
