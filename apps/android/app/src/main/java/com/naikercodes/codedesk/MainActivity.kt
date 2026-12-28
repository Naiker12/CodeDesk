// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only
package com.naikercodes.codedesk

import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.viewModels
import androidx.compose.runtime.getValue
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.naikercodes.codedesk.ui.CodeDeskApp

class MainActivity : ComponentActivity() {
    private val viewModel: ConnectionViewModel by viewModels()
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        setContent {
            val ui by viewModel.ui.collectAsStateWithLifecycle()
            CodeDeskApp(ui, viewModel)
        }
    }
    override fun onStop() {
        super.onStop()
        // No invisible remote session or consent request after leaving the app.
        if (!isChangingConfigurations) viewModel.disconnect()
    }
}
