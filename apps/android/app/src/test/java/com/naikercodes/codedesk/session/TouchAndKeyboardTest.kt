// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only
package com.naikercodes.codedesk.session

import com.naikercodes.codedesk.core.MobileInput
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class TouchAndKeyboardTest {
    @Test
    fun directToNormAccountsForLetterboxingAndClamps() {
        // 16:9 video in a wider 20:9 screen -> horizontal bars on left & right.
        val center = TouchMath.directToNorm(1000f, 450f, 2000f, 900f, 1920, 1080)
        assertTrue(center.first.toInt() in 32700..32835)
        assertTrue(center.second.toInt() in 32700..32835)
        // Left bar clamps to 0.
        val leftBar = TouchMath.directToNorm(10f, 450f, 2000f, 900f, 1920, 1080)
        assertEquals(0, leftBar.first.toInt())
        // Right bar clamps to 65535.
        val rightBar = TouchMath.directToNorm(1990f, 450f, 2000f, 900f, 1920, 1080)
        assertEquals(65535, rightBar.first.toInt())
    }

    @Test
    fun relativeMoveAndWheelNotchesClampProperly() {
        val moved = TouchMath.relativeMove(32768f, 32768f, 200f, -100f, 1000f, 1000f, 1f)
        assertTrue(moved.first > 32768f)
        assertTrue(moved.second < 32768f)
        val clamped = TouchMath.relativeMove(65000f, 100f, 1000f, -1000f, 1000f, 1000f, 2f)
        assertEquals(65535f, clamped.first, 0.01f)
        assertEquals(0f, clamped.second, 0.01f)
        assertEquals(2, TouchMath.dragToWheelNotches(80f, 36f))
        assertEquals(-1, TouchMath.dragToWheelNotches(-40f, 36f))
    }

    @Test
    fun keyboardDiffEmitsUnicodeAndControlScancodes() {
        val inserted = KeyboardBridge.diffToInputs("ho", "hola ñ\n")
        assertEquals(
            listOf(
                MobileInput.Text("la ñ"),
                KeyboardBridge.keyEvent(KeyboardBridge.KEY_ENTER, true),
                KeyboardBridge.keyEvent(KeyboardBridge.KEY_ENTER, false),
            ),
            inserted,
        )
        val deleted = KeyboardBridge.diffToInputs("abc", "a")
        assertEquals(4, deleted.size)
        assertEquals(KeyboardBridge.keyEvent(KeyboardBridge.KEY_BACKSPACE, true), deleted[0])
    }
}
