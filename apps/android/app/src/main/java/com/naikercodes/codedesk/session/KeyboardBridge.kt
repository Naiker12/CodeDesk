// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only
package com.naikercodes.codedesk.session

import com.naikercodes.codedesk.core.MobileInput

/** IBM PC Set-1 scan codes matching crates/infra-input on Windows. */
data class KeySpec(
    val id: String,
    val label: String,
    val scancode: UShort,
    val extended: Boolean = false,
    val modifier: Boolean = false,
)

object KeyboardBridge {
    const val IME_SENTINEL = "\u200B"

    val KEY_ESC = KeySpec("esc", "Esc", 0x01.toUShort())
    val KEY_TAB = KeySpec("tab", "Tab", 0x0F.toUShort())
    val KEY_CTRL = KeySpec("ctrl", "Ctrl", 0x1D.toUShort(), modifier = true)
    val KEY_ALT = KeySpec("alt", "Alt", 0x38.toUShort(), modifier = true)
    val KEY_WIN = KeySpec("win", "Win", 0x5B.toUShort(), extended = true, modifier = true)
    val KEY_LEFT = KeySpec("left", "←", 0x4B.toUShort(), extended = true)
    val KEY_UP = KeySpec("up", "↑", 0x48.toUShort(), extended = true)
    val KEY_DOWN = KeySpec("down", "↓", 0x50.toUShort(), extended = true)
    val KEY_RIGHT = KeySpec("right", "→", 0x4D.toUShort(), extended = true)
    val KEY_ENTER = KeySpec("enter", "Intro", 0x1C.toUShort())
    val KEY_BACKSPACE = KeySpec("backspace", "⌫", 0x0E.toUShort())

    val toolbarKeys = listOf(
        KEY_ESC, KEY_TAB, KEY_CTRL, KEY_ALT, KEY_WIN,
        KEY_LEFT, KEY_UP, KEY_DOWN, KEY_RIGHT, KEY_BACKSPACE, KEY_ENTER,
    )

    fun keyEvent(spec: KeySpec, pressed: Boolean): MobileInput.Key =
        MobileInput.Key(scancode = spec.scancode, extended = spec.extended, pressed = pressed)

    /**
     * Converts diffed text from a hidden IME bridge TextField into remote events.
     * Supports accented characters and emojis via Unicode Text, plus Enter/Backspace scan codes.
     */
    fun diffToInputs(previous: String, current: String): List<MobileInput> {
        if (previous == current) return emptyList()
        var common = 0
        val limit = minOf(previous.length, current.length)
        while (common < limit && previous[common] == current[common]) common++
        val deleted = previous.length - common
        val inserted = current.substring(common)
        val out = mutableListOf<MobileInput>()
        repeat(deleted.coerceAtMost(32)) {
            out += keyEvent(KEY_BACKSPACE, true)
            out += keyEvent(KEY_BACKSPACE, false)
        }
        val buffer = StringBuilder()
        fun flushText() {
            if (buffer.isNotEmpty()) {
                out += MobileInput.Text(buffer.toString())
                buffer.setLength(0)
            }
        }
        for (ch in inserted.take(64)) {
            when (ch) {
                '\n' -> {
                    flushText()
                    out += keyEvent(KEY_ENTER, true)
                    out += keyEvent(KEY_ENTER, false)
                }
                '\t' -> {
                    flushText()
                    out += keyEvent(KEY_TAB, true)
                    out += keyEvent(KEY_TAB, false)
                }
                else -> if (!ch.isISOControl()) buffer.append(ch)
            }
        }
        flushText()
        return out
    }

    /**
     * Wraps [diffToInputs] around [IME_SENTINEL] so pressing Backspace on an empty hidden
     * TextField still triggers `onValueChange` and sends a remote Backspace scan code.
     */
    fun imeChangeToInputs(previous: String, current: String): Pair<List<MobileInput>, String> {
        val sentinel = IME_SENTINEL[0]
        if (current.isEmpty()) {
            if (previous.isEmpty()) return emptyList<MobileInput>() to IME_SENTINEL
            val count = previous.count { it != sentinel }.coerceIn(1, 32)
            val deletes = buildList {
                repeat(count) {
                    add(keyEvent(KEY_BACKSPACE, true))
                    add(keyEvent(KEY_BACKSPACE, false))
                }
            }
            return deletes to IME_SENTINEL
        }
        val prevClean = previous.filterNot { it == sentinel }
        val nextClean = current.filterNot { it == sentinel }
        val inputs = diffToInputs(prevClean, nextClean)
        val trimmed = when {
            nextClean.endsWith('\n') -> ""
            nextClean.length > 64 -> nextClean.takeLast(16)
            else -> nextClean
        }
        return inputs to (IME_SENTINEL + trimmed)
    }
}
