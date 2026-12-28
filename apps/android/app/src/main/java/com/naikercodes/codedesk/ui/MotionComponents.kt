// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only
package com.naikercodes.codedesk.ui

import android.provider.Settings
import androidx.compose.animation.core.CubicBezierEasing
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.PathEffect
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawOutline
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.clipRect
import androidx.compose.ui.graphics.drawscope.rotate
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import com.naikercodes.codedesk.ui.theme.LocalPalette

/** Visual state mirroring the desktop connection-visual data-state machine. */
enum class ConnectionVisualState {
    IDLE,
    TYPING,
    READY,
    CONNECTING,
    WAITING,
    ERROR,
}

/** Pure state mapper from form fields to the animated connector/device visual state. */
fun resolveConnectVisualState(
    id: String,
    password: String,
    hasError: Boolean,
    discovering: Boolean,
): ConnectionVisualState {
    val cleanId = id.filter { it in '0'..'9' }
    val cleanOtp = password.filterNot { it.isWhitespace() || it == '-' }
    return when {
        hasError -> ConnectionVisualState.ERROR
        discovering -> ConnectionVisualState.CONNECTING
        cleanId.length == 9 && cleanId != "000000000" && cleanOtp.length in 6..64 -> ConnectionVisualState.READY
        cleanId.isNotEmpty() || cleanOtp.isNotEmpty() -> ConnectionVisualState.TYPING
        else -> ConnectionVisualState.IDLE
    }
}

/** Respects Android's system "Remove animations" / animator duration scale accessibility setting. */
@Composable
fun rememberAnimationsEnabled(): Boolean {
    val context = LocalContext.current
    return remember(context) {
        runCatching {
            Settings.Global.getFloat(
                context.contentResolver,
                Settings.Global.ANIMATOR_DURATION_SCALE,
                1f,
            ) > 0f
        }.getOrDefault(true)
    }
}

/**
 * Vertical adaptation of PC's animated dashed wire (`wire-march`, `wire-pulse-left/right`,
 * `wire-node-ripple`, `wire-node-glow`) reactive to the current connection state.
 */
@Composable
fun AnimatedLinkConnector(
    state: ConnectionVisualState,
    height: Dp,
    modifier: Modifier = Modifier,
) {
    val p = LocalPalette.current
    val animationsEnabled = rememberAnimationsEnabled()

    val cycleMs = when (state) {
        ConnectionVisualState.CONNECTING -> 1050
        ConnectionVisualState.READY -> 1450
        ConnectionVisualState.WAITING -> 1900
        ConnectionVisualState.TYPING -> 1950
        ConnectionVisualState.ERROR -> 3400
        ConnectionVisualState.IDLE -> 2800
    }
    val marchMs = when (state) {
        ConnectionVisualState.CONNECTING -> 480
        ConnectionVisualState.READY -> 720
        ConnectionVisualState.WAITING -> 950
        ConnectionVisualState.TYPING -> 900
        ConnectionVisualState.ERROR -> 3000
        ConnectionVisualState.IDLE -> 1250
    }

    val dashColor = when (state) {
        ConnectionVisualState.READY -> p.online.copy(alpha = 0.7f)
        ConnectionVisualState.CONNECTING, ConnectionVisualState.WAITING -> p.accent.copy(alpha = 0.65f)
        ConnectionVisualState.ERROR -> p.danger.copy(alpha = 0.55f)
        ConnectionVisualState.TYPING -> p.muted.copy(alpha = 0.58f)
        ConnectionVisualState.IDLE -> p.muted.copy(alpha = 0.45f)
    }
    val beamColor = when (state) {
        ConnectionVisualState.CONNECTING, ConnectionVisualState.WAITING -> p.accent
        ConnectionVisualState.ERROR -> p.danger
        else -> p.online
    }
    val nodeBorderColor = when (state) {
        ConnectionVisualState.CONNECTING, ConnectionVisualState.WAITING -> p.accent
        ConnectionVisualState.READY -> p.online
        ConnectionVisualState.ERROR -> p.danger.copy(alpha = 0.75f)
        ConnectionVisualState.TYPING -> p.muted.copy(alpha = 0.85f)
        ConnectionVisualState.IDLE -> p.muted.copy(alpha = 0.7f)
    }

    val transition = rememberInfiniteTransition(label = "link-connector-$state")
    val cycle by if (animationsEnabled) {
        transition.animateFloat(
            initialValue = 0f,
            targetValue = 1f,
            animationSpec = infiniteRepeatable(
                animation = tween(durationMillis = cycleMs, easing = CubicBezierEasing(0.4f, 0f, 0.2f, 1f)),
                repeatMode = RepeatMode.Restart,
            ),
            label = "link-cycle",
        )
    } else {
        remember { androidx.compose.runtime.mutableFloatStateOf(0.5f) }
    }
    val march by if (animationsEnabled) {
        transition.animateFloat(
            initialValue = 0f,
            targetValue = 1f,
            animationSpec = infiniteRepeatable(
                animation = tween(durationMillis = marchMs, easing = LinearEasing),
                repeatMode = RepeatMode.Restart,
            ),
            label = "link-march",
        )
    } else {
        remember { androidx.compose.runtime.mutableFloatStateOf(0f) }
    }

    Canvas(modifier.size(width = 36.dp, height = height)) {
        val cx = size.width / 2f
        val cy = size.height / 2f
        val nodeRadius = 5.dp.toPx()
        val lineW = 1.75.dp.toPx()
        val dashLen = 4.dp.toPx()
        val gapLen = 4.dp.toPx()
        val period = dashLen + gapLen
        val phase = -march * period
        val dash = PathEffect.dashPathEffect(floatArrayOf(dashLen, gapLen), phase)

        val upperEnd = (cy - nodeRadius - 3.dp.toPx()).coerceAtLeast(0f)
        val lowerStart = (cy + nodeRadius + 3.dp.toPx()).coerceAtMost(size.height)

        // Upper dashed / solid rail
        if (state == ConnectionVisualState.WAITING) {
            drawLine(
                color = p.accent,
                start = Offset(cx, 0f),
                end = Offset(cx, upperEnd),
                strokeWidth = 2.dp.toPx(),
                cap = StrokeCap.Round,
            )
        } else {
            drawLine(
                color = dashColor,
                start = Offset(cx, 0f),
                end = Offset(cx, upperEnd),
                strokeWidth = lineW,
                cap = StrokeCap.Round,
                pathEffect = dash,
            )
        }

        // Lower dashed rail
        drawLine(
            color = if (state == ConnectionVisualState.WAITING) p.muted.copy(alpha = 0.45f) else dashColor,
            start = Offset(cx, lowerStart),
            end = Offset(cx, size.height),
            strokeWidth = lineW,
            cap = StrokeCap.Round,
            pathEffect = dash,
        )

        // Traveling beam pulses mirroring wire-pulse-left (0..0.44) & wire-pulse-right (0.54..0.96).
        if (animationsEnabled && state != ConnectionVisualState.ERROR) {
            val beamLen = (size.height * 0.28f).coerceIn(10.dp.toPx(), 28.dp.toPx())
            if (cycle <= 0.44f && upperEnd > 2f) {
                val t = (cycle / 0.44f).coerceIn(0f, 1f)
                val alpha = when {
                    t < 0.14f -> t / 0.14f
                    t > 0.85f -> (1f - t) / 0.15f
                    else -> 1f
                }
                val headY = -beamLen + t * (upperEnd + beamLen)
                clipRect(left = 0f, top = 0f, right = size.width, bottom = upperEnd) {
                    drawLine(
                        brush = Brush.verticalGradient(
                            colors = listOf(Color.Transparent, beamColor.copy(alpha = alpha * 0.35f), beamColor.copy(alpha = alpha)),
                            startY = headY,
                            endY = headY + beamLen,
                        ),
                        start = Offset(cx, headY),
                        end = Offset(cx, headY + beamLen),
                        strokeWidth = 2.4.dp.toPx(),
                        cap = StrokeCap.Round,
                    )
                }
            }
            if (state != ConnectionVisualState.WAITING && cycle in 0.54f..0.96f && size.height - lowerStart > 2f) {
                val t = ((cycle - 0.54f) / 0.42f).coerceIn(0f, 1f)
                val alpha = when {
                    t < 0.14f -> t / 0.14f
                    t > 0.85f -> (1f - t) / 0.15f
                    else -> 1f
                }
                val span = size.height - lowerStart
                val headY = lowerStart - beamLen + t * (span + beamLen)
                clipRect(left = 0f, top = lowerStart, right = size.width, bottom = size.height) {
                    drawLine(
                        brush = Brush.verticalGradient(
                            colors = listOf(Color.Transparent, beamColor.copy(alpha = alpha * 0.35f), beamColor.copy(alpha = alpha)),
                            startY = headY,
                            endY = headY + beamLen,
                        ),
                        start = Offset(cx, headY),
                        end = Offset(cx, headY + beamLen),
                        strokeWidth = 2.4.dp.toPx(),
                        cap = StrokeCap.Round,
                    )
                }
            }
        }

        // Expanding ripple around center node (wire-node-ripple).
        if (animationsEnabled && state != ConnectionVisualState.ERROR && cycle in 0.40f..0.72f) {
            val rt = ((cycle - 0.40f) / 0.32f).coerceIn(0f, 1f)
            val rippleRadius = nodeRadius + rt * 10.dp.toPx()
            val rippleAlpha = (1f - rt) * 0.65f
            drawCircle(
                color = beamColor.copy(alpha = rippleAlpha),
                radius = rippleRadius,
                center = Offset(cx, cy),
                style = Stroke(width = 1.25.dp.toPx()),
            )
        }

        // Center node soft halo glow (wire-node-glow).
        val glowAlpha = if (animationsEnabled && cycle in 0.42f..0.60f) 0.24f else 0.08f
        if (state != ConnectionVisualState.ERROR) {
            drawCircle(
                color = beamColor.copy(alpha = glowAlpha),
                radius = nodeRadius + 4.dp.toPx(),
                center = Offset(cx, cy),
            )
        }
        drawCircle(
            color = if (state == ConnectionVisualState.WAITING) p.accent else p.bg,
            radius = nodeRadius,
            center = Offset(cx, cy),
        )
        drawCircle(
            color = nodeBorderColor,
            radius = nodeRadius,
            center = Offset(cx, cy),
            style = Stroke(width = 1.75.dp.toPx()),
        )
    }
}

/**
 * Phone outline mirroring PC's `Computer` skeleton sheen, radar dot, and LED pulse,
 * kept deliberately subtle and honest (no fake ID/password displayed).
 */
@Composable
fun AnimatedPhoneHero(
    state: ConnectionVisualState,
    modifier: Modifier = Modifier,
) {
    val p = LocalPalette.current
    val animationsEnabled = rememberAnimationsEnabled()
    val cycleMs = when (state) {
        ConnectionVisualState.CONNECTING -> 1200
        ConnectionVisualState.READY -> 1600
        ConnectionVisualState.TYPING -> 2000
        else -> 2800
    }
    val fxColor = when (state) {
        ConnectionVisualState.READY -> p.online
        ConnectionVisualState.CONNECTING, ConnectionVisualState.WAITING -> p.accent
        ConnectionVisualState.ERROR -> p.danger
        else -> p.muted
    }

    val transition = rememberInfiniteTransition(label = "phone-hero")
    val progress by if (animationsEnabled) {
        transition.animateFloat(
            initialValue = 0f,
            targetValue = 1f,
            animationSpec = infiniteRepeatable(
                animation = tween(durationMillis = cycleMs, easing = LinearEasing),
                repeatMode = RepeatMode.Restart,
            ),
            label = "phone-sweep",
        )
    } else {
        remember { androidx.compose.runtime.mutableFloatStateOf(0.5f) }
    }

    Canvas(modifier.size(width = 48.dp, height = 74.dp)) {
        val stroke = 2.dp.toPx()
        val inset = stroke / 2f
        val frameColor = p.muted.copy(alpha = 0.72f)
        drawRoundRect(
            color = frameColor,
            topLeft = Offset(inset, inset),
            size = Size(size.width - stroke, size.height - stroke),
            cornerRadius = CornerRadius(10.dp.toPx(), 10.dp.toPx()),
            style = Stroke(width = stroke),
        )
        val pad = 5.dp.toPx()
        val screenW = size.width - pad * 2f
        val screenH = size.height - pad * 2f
        drawRoundRect(
            color = frameColor.copy(alpha = 0.28f),
            topLeft = Offset(pad, pad),
            size = Size(screenW, screenH),
            cornerRadius = CornerRadius(6.dp.toPx(), 6.dp.toPx()),
            style = Stroke(width = 1.dp.toPx()),
        )

        // Subtle radar ring & center dot + sweeping sheen inside screen area.
        clipRect(left = pad, top = pad, right = pad + screenW, bottom = pad + screenH) {
            if (animationsEnabled && state != ConnectionVisualState.ERROR) {
                val bandH = screenH * 0.38f
                val bandY = pad - bandH + progress * (screenH + bandH)
                drawRect(
                    brush = Brush.verticalGradient(
                        colors = listOf(Color.Transparent, fxColor.copy(alpha = 0.14f), Color.Transparent),
                        startY = bandY,
                        endY = bandY + bandH,
                    ),
                    topLeft = Offset(pad, bandY),
                    size = Size(screenW, bandH),
                )
            }
            val cx = size.width / 2f
            val cy = size.height / 2f + 2.dp.toPx()
            if (animationsEnabled && state != ConnectionVisualState.IDLE && state != ConnectionVisualState.ERROR) {
                val rt = ((progress - 0.15f).coerceAtLeast(0f) / 0.85f).coerceIn(0f, 1f)
                drawCircle(
                    color = fxColor.copy(alpha = (1f - rt) * 0.5f),
                    radius = 3.dp.toPx() + rt * 11.dp.toPx(),
                    center = Offset(cx, cy),
                    style = Stroke(width = 1.dp.toPx()),
                )
            }
            val dotAlpha = if (state == ConnectionVisualState.IDLE) 0.35f else 0.78f
            drawCircle(
                color = fxColor.copy(alpha = dotAlpha),
                radius = 2.dp.toPx(),
                center = Offset(cx, cy),
            )
        }

        // Top speaker bar
        val barW = 13.dp.toPx()
        drawLine(
            color = frameColor,
            start = Offset((size.width - barW) / 2f, 9.dp.toPx()),
            end = Offset((size.width + barW) / 2f, 9.dp.toPx()),
            strokeWidth = 1.5.dp.toPx(),
            cap = StrokeCap.Round,
        )
    }
}

/** Online presence dot with soft breathing ring (`wire-dot-pulse` from PC). */
@Composable
fun PulsingStatusDot(
    color: Color,
    modifier: Modifier = Modifier,
    size: Dp = 6.dp,
) {
    val animationsEnabled = rememberAnimationsEnabled()
    val transition = rememberInfiniteTransition(label = "status-dot")
    val pulse by if (animationsEnabled) {
        transition.animateFloat(
            initialValue = 0f,
            targetValue = 1f,
            animationSpec = infiniteRepeatable(
                animation = tween(durationMillis = 1900, easing = CubicBezierEasing(0.4f, 0f, 0.2f, 1f)),
                repeatMode = RepeatMode.Restart,
            ),
            label = "dot-pulse",
        )
    } else {
        remember { androidx.compose.runtime.mutableFloatStateOf(0f) }
    }

    Box(modifier.size(size + 6.dp), contentAlignment = Alignment.Center) {
        Canvas(Modifier.size(size + 6.dp)) {
            val baseR = (size / 2f).toPx()
            if (animationsEnabled) {
                drawCircle(
                    color = color.copy(alpha = (1f - pulse) * 0.42f),
                    radius = baseR + pulse * 3.dp.toPx(),
                )
            }
            drawCircle(color = color, radius = baseR)
        }
    }
}

/** Subtle rotating conic beam border mirroring PC's `button-border-spin`. */
@Composable
fun Modifier.animatedBeamBorder(
    active: Boolean,
    shape: Shape,
    color: Color,
    softColor: Color = color.copy(alpha = 0.35f),
    strokeWidth: Dp = 1.5.dp,
    durationMs: Int = 2400,
): Modifier {
    val animationsEnabled = rememberAnimationsEnabled()
    if (!active || !animationsEnabled) return this
    val transition = rememberInfiniteTransition(label = "beam-border")
    val angle by transition.animateFloat(
        initialValue = 0f,
        targetValue = 360f,
        animationSpec = infiniteRepeatable(
            animation = tween(durationMillis = durationMs, easing = LinearEasing),
            repeatMode = RepeatMode.Restart,
        ),
        label = "beam-angle",
    )
    return this.drawWithContent {
        drawContent()
        val strokePx = strokeWidth.toPx()
        val outline = shape.createOutline(size, layoutDirection, this)
        val brush = Brush.sweepGradient(
            0f to Color.Transparent,
            0.62f to Color.Transparent,
            0.80f to softColor,
            0.93f to color,
            1f to Color.Transparent,
            center = Offset(size.width / 2f, size.height / 2f),
        )
        rotate(degrees = angle, pivot = Offset(size.width / 2f, size.height / 2f)) {
            drawOutline(outline = outline, brush = brush, style = Stroke(width = strokePx))
        }
    }
}
