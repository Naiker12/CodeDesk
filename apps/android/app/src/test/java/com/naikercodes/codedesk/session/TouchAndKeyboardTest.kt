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
        // Round-trip: normToView places (0, 0) and (65535, 65535) on the fitted video rect, not black bars.
        val rect = TouchMath.videoRect(2000f, 900f, 1920, 1080)
        assertEquals(200f, rect.offsetX, 0.5f)
        assertEquals(0f, rect.offsetY, 0.5f)
        assertEquals(1600f, rect.width, 0.5f)
        assertEquals(900f, rect.height, 0.5f)
        val topLeft = TouchMath.normToView(0f, 0f, 2000f, 900f, 1920, 1080)
        assertEquals(200f, topLeft.first, 0.5f)
        assertEquals(0f, topLeft.second, 0.5f)
        val bottomRight = TouchMath.normToView(TouchMath.MAX_NORM, TouchMath.MAX_NORM, 2000f, 900f, 1920, 1080)
        assertEquals(1800f, bottomRight.first, 0.5f)
        assertEquals(900f, bottomRight.second, 0.5f)
        // Portrait screen with 16:9 video -> vertical bars on top & bottom.
        val portraitRect = TouchMath.videoRect(1080f, 2400f, 1920, 1080)
        assertEquals(0f, portraitRect.offsetX, 0.5f)
        assertEquals(1080f, portraitRect.width, 0.5f)
        assertEquals(607.5f, portraitRect.height, 0.5f)
        assertEquals(896.25f, portraitRect.offsetY, 0.5f)
        val topEdge = TouchMath.normToView(0f, 0f, 1080f, 2400f, 1920, 1080)
        assertEquals(896.25f, topEdge.second, 0.5f)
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
        assertEquals(2f, TouchMath.toggleZoom(1f), 0.001f)
        assertEquals(1f, TouchMath.toggleZoom(2f), 0.001f)
        assertEquals(1f, TouchMath.toggleZoom(1.5f), 0.001f)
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

    @Test
    fun imeSentinelEmitsBackspaceWhenBufferIsEmptyAndStripsSentinel() {
        val (bsEvents, resetAfterBs) = KeyboardBridge.imeChangeToInputs(KeyboardBridge.IME_SENTINEL, "")
        assertEquals(
            listOf(
                KeyboardBridge.keyEvent(KeyboardBridge.KEY_BACKSPACE, true),
                KeyboardBridge.keyEvent(KeyboardBridge.KEY_BACKSPACE, false),
            ),
            bsEvents,
        )
        assertEquals(KeyboardBridge.IME_SENTINEL, resetAfterBs)

        val (typedEvents, afterTyped) = KeyboardBridge.imeChangeToInputs(
            KeyboardBridge.IME_SENTINEL,
            "a${KeyboardBridge.IME_SENTINEL}",
        )
        assertEquals(listOf(MobileInput.Text("a")), typedEvents)
        assertEquals("${KeyboardBridge.IME_SENTINEL}a", afterTyped)

        val (enterEvents, afterEnter) = KeyboardBridge.imeChangeToInputs(
            "${KeyboardBridge.IME_SENTINEL}hola",
            "${KeyboardBridge.IME_SENTINEL}hola\n",
        )
        assertEquals(
            listOf(
                KeyboardBridge.keyEvent(KeyboardBridge.KEY_ENTER, true),
                KeyboardBridge.keyEvent(KeyboardBridge.KEY_ENTER, false),
            ),
            enterEvents,
        )
        assertEquals(KeyboardBridge.IME_SENTINEL, afterEnter)
    }
}
