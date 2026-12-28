// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only
package com.naikercodes.codedesk.session

import kotlin.math.roundToInt

/** Pure normalized-coordinate math (0..65535) decoupled from Android MotionEvent for unit tests. */
object TouchMath {
    const val MAX_NORM = 65535f

    fun clampNorm(value: Float): UShort =
        value.coerceIn(0f, MAX_NORM).roundToInt().toUShort()

    /**
     * Maps a touch point inside a view of (viewW, viewH) displaying a video fitted with
     * aspect-ratio letterboxing into normalized remote desktop coordinates (0..65535).
     */
    fun directToNorm(
        x: Float,
        y: Float,
        viewW: Float,
        viewH: Float,
        videoW: Int,
        videoH: Int,
    ): Pair<UShort, UShort> {
        if (viewW <= 0f || viewH <= 0f) return 0.toUShort() to 0.toUShort()
        if (videoW <= 0 || videoH <= 0) {
            return clampNorm((x / viewW) * MAX_NORM) to clampNorm((y / viewH) * MAX_NORM)
        }
        val viewAspect = viewW / viewH
        val videoAspect = videoW.toFloat() / videoH.toFloat()
        val drawW: Float
        val drawH: Float
        val offsetX: Float
        val offsetY: Float
        if (viewAspect > videoAspect) {
            drawH = viewH
            drawW = viewH * videoAspect
            offsetX = (viewW - drawW) / 2f
            offsetY = 0f
        } else {
            drawW = viewW
            drawH = viewW / videoAspect
            offsetX = 0f
            offsetY = (viewH - drawH) / 2f
        }
        val nx = ((x - offsetX) / drawW).coerceIn(0f, 1f) * MAX_NORM
        val ny = ((y - offsetY) / drawH).coerceIn(0f, 1f) * MAX_NORM
        return clampNorm(nx) to clampNorm(ny)
    }

    /** Applies relative touchpad drag delta in pixels scaled by sensitivity. */
    fun relativeMove(
        currentX: Float,
        currentY: Float,
        dxPx: Float,
        dyPx: Float,
        viewW: Float,
        viewH: Float,
        sensitivity: Float = 1.4f,
    ): Pair<Float, Float> {
        val normDx = if (viewW > 0f) (dxPx * sensitivity / viewW) * MAX_NORM else 0f
        val normDy = if (viewH > 0f) (dyPx * sensitivity / viewH) * MAX_NORM else 0f
        return (currentX + normDx).coerceIn(0f, MAX_NORM) to (currentY + normDy).coerceIn(0f, MAX_NORM)
    }

    /** Converts accumulated two-finger vertical/horizontal drag into discrete wheel notches. */
    fun dragToWheelNotches(accumulatedPx: Float, pixelsPerNotch: Float = 36f): Int =
        if (pixelsPerNotch <= 0f) 0 else (accumulatedPx / pixelsPerNotch).toInt()
}
