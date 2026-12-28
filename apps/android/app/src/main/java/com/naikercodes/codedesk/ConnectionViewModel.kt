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
        ),
    )
    val ui = state.asStateFlow()
    private var job: Job? = null
    @Volatile
    private var active: MobileConnection? = null

    fun currentConnection(): MobileConnection? = active

    fun id(value: String) {
        state.update { it.copy(id = value.filter { c -> c in '0'..'9' }.take(9), inlineError = null, failure = null, error = null) }
    }

    fun password(value: String) {
        state.update { it.copy(password = value.take(80), inlineError = null, failure = null, error = null) }
    }

    fun mode(control: Boolean) { state.update { it.copy(control = control) } }

    fun settings(open: Boolean) { state.update { it.copy(settings = open, inlineError = null) } }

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
            val normalized = if (server.isBlank()) {
                ""
            } else {
                checkNative()
                normalizeConnectionTarget("123456789", server).rendezvousUrl
            }
            if (normalized.isNotEmpty() && !BuildConfig.DEBUG && !normalized.startsWith("https://")) {
                state.update { it.copy(inlineError = "Usa HTTPS en esta versión de la aplicación.") }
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
                    relay = relay,
                    quality = quality,
                    darkTheme = darkTheme,
                    touchpadMode = touchpadMode,
                    settings = false,
                    inlineError = null,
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
        state.update { it.copy(recents = preferences.recents()) }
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
        if (form.server.isBlank()) {
            state.update {
                it.copy(settings = true, inlineError = "Configura el servidor rendezvous de tu PC para continuar.")
            }
            return
        }
        if (!BuildConfig.DEBUG && !form.server.startsWith("https://")) {
            state.update { it.copy(settings = true, inlineError = "Usa HTTPS en esta versión de la aplicación.") }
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
