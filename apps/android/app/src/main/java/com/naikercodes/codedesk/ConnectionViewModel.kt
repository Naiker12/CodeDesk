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
            networkKind = LanDiscovery.currentNetworkKind(application),
        ),
    )
    val ui = state.asStateFlow()
    private var job: Job? = null
    private var presenceJob: Job? = null
    private var lastPresenceRefreshMs = 0L
    @Volatile
    private var active: MobileConnection? = null

    init {
        if (state.value.recents.isNotEmpty()) {
            refreshPresence(force = true)
        }
    }

    fun currentConnection(): MobileConnection? = active

    fun id(value: String) {
        state.update { it.copy(id = value.filter { c -> c in '0'..'9' }.take(9), inlineError = null, failure = null, error = null) }
    }

    fun password(value: String) {
        state.update { it.copy(password = value.take(80), inlineError = null, failure = null, error = null) }
    }

    fun mode(control: Boolean) { state.update { it.copy(control = control) } }

    fun settings(open: Boolean) {
        val kind = LanDiscovery.currentNetworkKind(getApplication())
        state.update {
            it.copy(
                settings = open,
                inlineError = null,
                probeResult = if (open) it.probeResult else null,
                probeOk = if (open) it.probeOk else null,
                networkKind = kind,
            )
        }
    }

    fun clearBanner() {
        state.update { it.copy(infoBanner = null) }
    }

    fun handleDeepLink(rawUri: String?) {
        if (rawUri.isNullOrBlank()) return
        val parsed = LanDiscovery.parsePairingInput(rawUri) ?: return
        if (!LanDiscovery.isAllowedServerUrl(parsed.url, BuildConfig.DEBUG)) {
            state.update {
                it.copy(
                    inlineError = "Este enlace usa HTTP fuera de una red privada. Usa HTTPS para Internet.",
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
        viewModelScope.launch {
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
            it.copy(
                server = pc.url,
                id = if (pc.id.length == 9) pc.id else it.id,
                password = "",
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
        state.update { it.copy(failure = null, error = null, settings = true) }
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
            state.update {
                it.copy(
                    server = normalized,
                    id = parsed?.id ?: it.id,
                    relay = relay,
                    quality = quality,
                    darkTheme = darkTheme,
                    touchpadMode = touchpadMode,
                    settings = false,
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
        val recents = current.recents
        if (recents.isEmpty()) {
            if (current.presence.isNotEmpty()) state.update { it.copy(presence = emptyMap()) }
            return
        }
        val now = System.currentTimeMillis()
        if (!force && (presenceJob?.isActive == true || now - lastPresenceRefreshMs < 3_000L)) return
        lastPresenceRefreshMs = now
        presenceJob?.cancel()
        val grouped = recents.groupBy({ it.server }, { it.id })
        presenceJob = viewModelScope.launch {
            val updates = withContext(Dispatchers.IO) {
                grouped.map { (server, ids) ->
                    server to PresenceClient.checkPresence(server, ids)
                }
            }
            if (!isActive) return@launch
            state.update { uiState ->
                val validKeys = uiState.recents.mapTo(HashSet()) { it.server to it.id }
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
        if (form.server.isBlank()) {
            state.update {
                it.copy(
                    networkKind = networkKind,
                    settings = true,
                    inlineError = "Configura el servidor rendezvous de tu PC o usa «Buscar PC en mi red».",
                )
            }
            return
        }
        if (!LanDiscovery.isAllowedServerUrl(form.server, BuildConfig.DEBUG)) {
            state.update {
                it.copy(
                    networkKind = networkKind,
                    settings = true,
                    inlineError = "Para Internet usa HTTPS. HTTP solo se permite en una red local privada.",
                )
            }
            return
        }
        if (form.id.length != 9 || form.id == "000000000") {
            state.update { it.copy(inlineError = "Escribe los 9 dígitos del ID del PC.") }
            return
        }
        if (form.password.filterNot { it.isWhitespace() || it == '-' }.length !in 6..64) {
            state.update { it.copy(inlineError = "Escribe la contraseña temporal que muestra CodeDesk en tu PC.") }
            return
        }
        val alias = form.recents.firstOrNull { it.id == form.id && it.server == form.server }?.alias.orEmpty()
        val label = alias.ifBlank { form.id.chunked(3).joinToString(" ") }
        val q = form.quality
        state.update {
            it.copy(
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
            var prevFrames = 0UL
            var prevTimeMs = System.currentTimeMillis()
            try {
                withContext(Dispatchers.IO) {
                    checkNative()
                    val seed = identity.loadOrCreate()
                    try {
                        handle = startConnection(
                            ConnectRequest(
                                deviceId = form.id,
                                rendezvousUrl = form.server,
                                password = form.password,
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
                            state.update {
                                it.copy(
                                    phase = null,
                                    failure = snapshot.failure ?: ConnectionFailure.NETWORK,
                                    error = failureMessage(snapshot.failure),
                                )
                            }
                            break
                        }
                        ConnectionPhase.CLOSED -> {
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
                        preferences.remember(RecentPc(form.id, form.server, form.control))
                        state.update { it.copy(recents = preferences.recents()) }
                        remembered = true
                    }
                    delay(150)
                }
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (_: LinkageError) {
                state.update {
                    it.copy(
                        phase = null,
                        failure = ConnectionFailure.INTERNAL,
                        error = "El núcleo no coincide con la APK. Reinstala la versión completa.",
                    )
                }
            } catch (_: Exception) {
                state.update {
                    it.copy(
                        phase = null,
                        failure = ConnectionFailure.NETWORK,
                        error = "No se pudo iniciar la conexión segura. Revisa el servidor y la identidad del dispositivo.",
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
        active?.cancel()
        job?.cancel()
        job = null
        state.update {
            it.copy(
                phase = null,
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
