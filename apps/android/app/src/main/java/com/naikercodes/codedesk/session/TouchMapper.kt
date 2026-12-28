// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only
package com.naikercodes.codedesk.session

import kotlin.math.roundToInt

/** Fitted video rectangle inside the host view coordinates (in pixels). */
data class VideoRect(
    val offsetX: Float,
    val offsetY: Float,
    val width: Float,
    val height: Float,
)

/** Pure normalized-coordinate math (0..65535) decoupled from Android MotionEvent for unit tests. */
object TouchMath {
    const val MAX_NORM = 65535f

    fun clampNorm(value: Float): UShort =
        value.coerceIn(0f, MAX_NORM).roundToInt().toUShort()

    /** Computes the aspect-ratio-fitted rectangle where the video is drawn inside (viewW, viewH). */
    fun videoRect(viewW: Float, viewH: Float, videoW: Int, videoH: Int): VideoRect {
        if (viewW <= 0f || viewH <= 0f) return VideoRect(0f, 0f, 0f, 0f)
        if (videoW <= 0 || videoH <= 0) return VideoRect(0f, 0f, viewW, viewH)
        val viewAspect = viewW / viewH
        val videoAspect = videoW.toFloat() / videoH.toFloat()
        return if (viewAspect > videoAspect) {
            val drawW = viewH * videoAspect
            VideoRect(offsetX = (viewW - drawW) / 2f, offsetY = 0f, width = drawW, height = viewH)
        } else {
            val drawH = viewW / videoAspect
            VideoRect(offsetX = 0f, offsetY = (viewH - drawH) / 2f, width = viewW, height = drawH)
        }
    }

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
        val rect = videoRect(viewW, viewH, videoW, videoH)
        if (rect.width <= 0f || rect.height <= 0f) return 0.toUShort() to 0.toUShort()
        val nx = ((x - rect.offsetX) / rect.width).coerceIn(0f, 1f) * MAX_NORM
        val ny = ((y - rect.offsetY) / rect.height).coerceIn(0f, 1f) * MAX_NORM
        return clampNorm(nx) to clampNorm(ny)
    }

    /** Maps normalized remote desktop coordinates (0..65535) onto the fitted video rectangle. */
    fun normToView(
        normX: Float,
        normY: Float,
        viewW: Float,
        viewH: Float,
        videoW: Int,
        videoH: Int,
    ): Pair<Float, Float> {
        val rect = videoRect(viewW, viewH, videoW, videoH)
        val vx = rect.offsetX + (normX / MAX_NORM).coerceIn(0f, 1f) * rect.width
        val vy = rect.offsetY + (normY / MAX_NORM).coerceIn(0f, 1f) * rect.height
        return vx to vy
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

    /** Toggles quick session zoom between 100 % (1x) and 200 % (2x). */
    fun toggleZoom(currentZoom: Float): Float =
        if (currentZoom > 1.05f) 1f else 2f
}
