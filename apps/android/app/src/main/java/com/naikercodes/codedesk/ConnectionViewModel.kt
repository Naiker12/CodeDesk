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
    val settings: Boolean = false,
    val phase: ConnectionPhase? = null,
    val error: String? = null,
    val peerId: String = "",
    val inputGranted: Boolean = false,
    val recents: List<RecentPc> = emptyList(),
)

class ConnectionViewModel(application: Application) : AndroidViewModel(application) {
    private val preferences = Preferences(application)
    private val identity = DeviceIdentity(application)
    private val state = MutableStateFlow(ConnectionUi(server = preferences.server, relay = preferences.relay, recents = preferences.recents()))
    val ui = state.asStateFlow()
    private var job: Job? = null
    private var active: MobileConnection? = null

    fun id(value: String) { state.update { it.copy(id = value.filter { c -> c in '0'..'9' }.take(9), error = null) } }
    fun password(value: String) { state.update { it.copy(password = value.take(80), error = null) } }
    fun mode(control: Boolean) { state.update { it.copy(control = control) } }
    fun settings(open: Boolean) { state.update { it.copy(settings = open, error = null) } }

    fun saveSettings(server: String, relay: Boolean) {
        try {
            checkNative()
            val normalized = normalizeConnectionTarget("123456789", server).rendezvousUrl
            if (!BuildConfig.DEBUG && !normalized.startsWith("https://")) {
                state.update { it.copy(error = "Usa HTTPS en esta versión de la aplicación.") }; return
            }
            preferences.server = normalized
            preferences.relay = relay
            state.update { it.copy(server = normalized, relay = relay, settings = false, error = null) }
        } catch (_: Exception) {
            state.update { it.copy(error = "Escribe un servidor válido: http(s)://host:puerto, sin rutas ni credenciales.") }
        } catch (_: LinkageError) { state.update { it.copy(error = "No se pudo cargar el núcleo Android.") } }
    }

    fun select(pc: RecentPc) {
        preferences.server = pc.server
        state.update { it.copy(id = pc.id, server = pc.server, control = pc.control, password = "", error = null) }
    }

    private fun checkNative() {
        val app = getApplication<CodeDeskApplication>()
        check(app.nativeError == null) { app.nativeError ?: "" }
    }

    fun connect() {
        if (job?.isActive == true) return
        val form = state.value
        if (form.server.isBlank()) {
            state.update { it.copy(settings = true, error = "Configura el servidor rendezvous de tu PC para continuar.") }; return
        }
        if (!BuildConfig.DEBUG && !form.server.startsWith("https://")) {
            state.update { it.copy(settings = true, error = "Usa HTTPS en esta versión de la aplicación.") }; return
        }
        if (form.id.length != 9 || form.id == "000000000") {
            state.update { it.copy(error = "Escribe los 9 dígitos del ID del PC.") }; return
        }
        if (form.password.filterNot { it.isWhitespace() || it == '-' }.length !in 6..64) {
            state.update { it.copy(error = "Escribe la contraseña temporal que muestra CodeDesk en tu PC.") }; return
        }
        state.update { it.copy(phase = ConnectionPhase.RESOLVING, password = "", error = null) }
        job = viewModelScope.launch {
            var handle: MobileConnection? = null
            var remembered = false
            try {
                withContext(Dispatchers.IO) {
                    checkNative()
                    val seed = identity.loadOrCreate()
                    try {
                        handle = startConnection(ConnectRequest(form.id, form.server, form.password, form.control, form.relay,
                            "${Build.MANUFACTURER} ${Build.MODEL}".take(60), "Android ${Build.VERSION.RELEASE}".take(45), seed))
                    } finally { seed.fill(0) }
                }
                active = handle
                while (isActive) {
                    val snapshot = withContext(Dispatchers.IO) { requireNotNull(handle).snapshot() }
                    when (snapshot.phase) {
                        ConnectionPhase.FAILED -> {
                            state.update { it.copy(phase = null, error = failureMessage(snapshot.failure)) }; break
                        }
                        ConnectionPhase.CLOSED -> {
                            state.update { it.copy(phase = null, error = "El PC cerró la conexión.") }; break
                        }
                        ConnectionPhase.CANCELLED -> { state.update { it.copy(phase = null) }; break }
                        else -> state.update { it.copy(phase = snapshot.phase, peerId = snapshot.peerId, inputGranted = snapshot.inputGranted) }
                    }
                    if (snapshot.phase == ConnectionPhase.CONNECTED && !remembered) {
                        preferences.remember(RecentPc(form.id, form.server, form.control))
                        state.update { it.copy(recents = preferences.recents()) }
                        remembered = true
                    }
                    delay(150)
                }
            } catch (cancelled: CancellationException) { throw cancelled }
            catch (_: LinkageError) { state.update { it.copy(phase = null, error = "El núcleo no coincide con la APK. Reinstala la versión completa.") } }
            catch (_: Exception) { state.update { it.copy(phase = null, error = "No se pudo iniciar la conexión segura. Revisa el servidor y la identidad del dispositivo.") } }
            finally {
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
        state.update { it.copy(phase = null, password = "", peerId = "", error = null) }
    }

    override fun onCleared() { active?.cancel(); super.onCleared() }
}

internal fun failureMessage(failure: ConnectionFailure?): String = when (failure) {
    ConnectionFailure.NOT_FOUND -> "ID no encontrado. Comprueba que CodeDesk esté recibiendo conexiones en tu PC."
    ConnectionFailure.AUTHENTICATION -> "Contraseña incorrecta. Revisa la contraseña temporal del PC."
    ConnectionFailure.REJECTED -> "El PC rechazó la solicitud o no otorgó consentimiento."
    ConnectionFailure.TIMEOUT -> "Se agotó el tiempo de espera. Revisa el PC y vuelve a intentarlo."
    else -> "No se pudo conectar. Revisa la red, el servidor y el firewall del PC."
}
