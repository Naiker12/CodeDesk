// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only
package com.naikercodes.codedesk

import android.app.Application
import android.content.Context

object NativeRuntime {
    @JvmStatic external fun initialize(context: Context)
}

class CodeDeskApplication : Application() {
    var nativeError: String? = null
        private set

    override fun onCreate() {
        super.onCreate()
        try {
            System.loadLibrary("codedesk_mobile_core")
            NativeRuntime.initialize(this)
        } catch (_: LinkageError) {
            nativeError = "No se pudo cargar el núcleo Android. Instala la APK para arm64-v8a."
        } catch (_: Exception) {
            nativeError = "No se pudo inicializar la conexión segura. Reinicia la aplicación."
        }
    }
}
