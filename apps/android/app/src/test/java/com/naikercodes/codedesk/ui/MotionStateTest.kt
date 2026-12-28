// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only
package com.naikercodes.codedesk.ui

import org.junit.Assert.assertEquals
import org.junit.Test

class MotionStateTest {
    @Test
    fun mapsFormInputsToConnectionVisualStates() {
        assertEquals(ConnectionVisualState.IDLE, resolveConnectVisualState("", "", hasError = false, discovering = false))
        assertEquals(ConnectionVisualState.TYPING, resolveConnectVisualState("482", "", hasError = false, discovering = false))
        assertEquals(ConnectionVisualState.TYPING, resolveConnectVisualState("000000000", "ABC123", hasError = false, discovering = false))
        assertEquals(ConnectionVisualState.TYPING, resolveConnectVisualState("482 917 305", "AB", hasError = false, discovering = false))
        assertEquals(ConnectionVisualState.READY, resolveConnectVisualState("482 917 305", "AB12CD", hasError = false, discovering = false))
        assertEquals(ConnectionVisualState.CONNECTING, resolveConnectVisualState("482", "", hasError = false, discovering = true))
        assertEquals(ConnectionVisualState.ERROR, resolveConnectVisualState("482 917 305", "AB12CD", hasError = true, discovering = true))
    }
}
