// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only
package com.naikercodes.codedesk.ui

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectVerticalDragGestures
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.systemGestureExclusion
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Autorenew
import androidx.compose.material.icons.outlined.Close
import androidx.compose.material.icons.outlined.Tune
import androidx.compose.material3.Icon
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.draw.scale
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.naikercodes.codedesk.ui.theme.DarkPalette
import com.naikercodes.codedesk.ui.theme.LocalPalette
import kotlin.math.PI
import kotlin.math.cos
import kotlin.math.roundToInt
import kotlin.math.sin

data class RadialMenuItem(
    val id: String,
    val label: String,
    val icon: ImageVector,
    val active: Boolean = false,
    val danger: Boolean = false,
    val onClick: () -> Unit,
)

data class ArcOffset(val dx: Float, val dy: Float)

/**
 * Pure geometry helper computing left-facing semicircular arc offsets (dx < 0) around a
 * right-edge anchor. Decoupled from Compose for host JVM unit tests.
 */
internal fun radialArcOffsets(
    count: Int,
    radius: Float,
    startDeg: Float = 230f,
    endDeg: Float = 130f,
): List<ArcOffset> {
    if (count <= 0 || radius <= 0f) return emptyList()
    if (count == 1) return listOf(ArcOffset(dx = -radius, dy = 0f))
    val effectiveStart: Float
    val effectiveEnd: Float
    if (count == 2) {
        effectiveStart = 208f
        effectiveEnd = 152f
    } else {
        effectiveStart = startDeg
        effectiveEnd = endDeg
    }
    val step = (effectiveEnd - effectiveStart) / (count - 1)
    return (0 until count).map { i ->
        val rad = ((effectiveStart + step * i) * PI / 180.0)
        ArcOffset(
            dx = (radius * cos(rad)).toFloat(),
            dy = (radius * sin(rad)).toFloat(),
        )
    }
}

/** Clamps the radial anchor center vertically so all arc nodes and cycle/danger pills stay on screen. */
internal fun clampAnchorCenterY(
    desiredY: Float,
    containerHeight: Float,
    verticalMargin: Float,
): Float {
    if (containerHeight <= verticalMargin * 2f) return containerHeight / 2f
    return desiredY.coerceIn(verticalMargin, containerHeight - verticalMargin)
}

/** Advances the active radial menu page index in a continuous loop. */
internal fun nextCyclePage(current: Int, totalPages: Int): Int =
    if (totalPages <= 1) 0 else (current + 1) % totalPages

/**
 * Edge-docked lime half-moon handle that expands into a left-facing radial arc showing up to
 * 3 options at a time, with a cycle button (`1/N`) to rotate through additional pages and an
 * optional always-visible pinned danger action (e.g., Disconnect during a remote session).
 */
@Composable
fun HalfMoonRadialMenu(
    expanded: Boolean,
    onExpandedChange: (Boolean) -> Unit,
    pages: List<List<RadialMenuItem>>,
    modifier: Modifier = Modifier,
    pinnedDangerItem: RadialMenuItem? = null,
    useDarkOverlayColors: Boolean = false,
    defaultAnchorFraction: Float = 0.72f,
    openDescription: String = "Abrir menú CodeDesk",
) {
    val themePalette = LocalPalette.current
    val surfaceColor = if (useDarkOverlayColors) DarkPalette.surface.copy(alpha = 0.95f) else themePalette.surface.copy(alpha = 0.96f)
    val selectedBg = if (useDarkOverlayColors) DarkPalette.selectedSegment else themePalette.selectedSegment
    val outlineColor = if (useDarkOverlayColors) DarkPalette.outline else themePalette.outline
    val textColor = if (useDarkOverlayColors) DarkPalette.text else themePalette.text
    val mutedColor = if (useDarkOverlayColors) DarkPalette.muted else themePalette.muted
    val accentColor = if (useDarkOverlayColors) DarkPalette.accent else themePalette.accent
    val accentInkColor = if (useDarkOverlayColors) DarkPalette.accentInk else themePalette.accentInk
    val dangerColor = if (useDarkOverlayColors) DarkPalette.danger else themePalette.danger
    val backdropColor = if (useDarkOverlayColors) Color.Black.copy(alpha = 0.45f) else themePalette.bg.copy(alpha = 0.56f)

    val safePages = remember(pages) { pages.filter { it.isNotEmpty() } }
    var pageIndex by remember { mutableIntStateOf(0) }
    val clampedPage = if (safePages.isEmpty()) 0 else pageIndex.coerceIn(0, safePages.lastIndex)
    var spinTarget by remember { mutableFloatStateOf(0f) }
    var anchorFraction by remember { mutableFloatStateOf(defaultAnchorFraction) }
    val animationsEnabled = rememberAnimationsEnabled()

    // Reset back to page 1 whenever the menu collapses.
    LaunchedEffect(expanded) {
        if (!expanded) pageIndex = 0
    }

    val density = LocalDensity.current
    val expandProgress by animateFloatAsState(
        targetValue = if (expanded) 1f else 0f,
        animationSpec = if (animationsEnabled) {
            spring(dampingRatio = 0.76f, stiffness = Spring.StiffnessMediumLow)
        } else {
            tween(durationMillis = 1)
        },
        label = "radial-expand",
    )
    val spinDegrees by animateFloatAsState(
        targetValue = spinTarget,
        animationSpec = if (animationsEnabled) tween(durationMillis = 280) else tween(durationMillis = 1),
        label = "radial-cycle-spin",
    )

    BoxWithConstraints(modifier.fillMaxSize()) {
        val widthPx = with(density) { maxWidth.toPx() }
        val heightPx = with(density) { maxHeight.toPx() }
        val radiusDp = minOf(maxHeight.value / 2.6f, maxWidth.value * 0.42f, 118f).coerceAtLeast(80f)
        val radiusPx = with(density) { radiusDp.dp.toPx() }
        val nodeSizeDp = 48.dp
        val nodeHalfPx = with(density) { (nodeSizeDp / 2f).toPx() }
        val edgeAnchorOffsetX = with(density) { 26.dp.toPx() }
        val auxOffsetYPx = with(density) { (radiusDp * 0.65f).coerceIn(58f, 76f).dp.toPx() }
        val marginYPx = with(density) { (if (expanded) (radiusDp * 0.95f + 24f) else 44f).dp.toPx() }
        val anchorCenterX = widthPx - edgeAnchorOffsetX
        val anchorCenterY = clampAnchorCenterY(heightPx * anchorFraction, heightPx, marginYPx)

        // Backdrop scrim to collapse cleanly when tapping anywhere outside the arc.
        AnimatedVisibility(
            visible = expanded,
            enter = fadeIn(tween(150)),
            exit = fadeOut(tween(130)),
        ) {
            val dismissInteraction = remember { MutableInteractionSource() }
            Box(
                Modifier
                    .fillMaxSize()
                    .background(backdropColor)
                    .clickable(interactionSource = dismissInteraction, indication = null) {
                        onExpandedChange(false)
                    },
            )
        }

        // Expanded radial arc nodes (up to 3 items per page).
        if (expanded || expandProgress > 0.01f) {
            val currentItems = safePages.getOrNull(clampedPage).orEmpty()
            val offsets = radialArcOffsets(currentItems.size, radiusPx)
            val rightNodeOffsetBase = with(density) { 26.dp.toPx() }
            currentItems.forEachIndexed { index, item ->
                val target = offsets[index]
                val animatedDx by animateFloatAsState(
                    targetValue = if (expanded) target.dx else 0f,
                    animationSpec = if (animationsEnabled) {
                        spring(dampingRatio = 0.72f, stiffness = Spring.StiffnessMediumLow)
                    } else {
                        tween(durationMillis = 1)
                    },
                    label = "arc-dx-$index",
                )
                val animatedDy by animateFloatAsState(
                    targetValue = if (expanded) target.dy else 0f,
                    animationSpec = if (animationsEnabled) {
                        spring(dampingRatio = 0.72f, stiffness = Spring.StiffnessMediumLow)
                    } else {
                        tween(durationMillis = 1)
                    },
                    label = "arc-dy-$index",
                )
                val cy = anchorCenterY + animatedDy
                val endPaddingPx = (rightNodeOffsetBase - animatedDx - nodeHalfPx).coerceAtLeast(0f)
                val itemColor = when {
                    item.danger -> dangerColor
                    item.active -> accentColor
                    else -> textColor
                }
                val itemBg = when {
                    item.active -> selectedBg
                    else -> surfaceColor
                }
                val itemBorder = when {
                    item.danger -> dangerColor.copy(alpha = 0.55f)
                    item.active -> accentColor
                    else -> outlineColor
                }

                // Only occupy the node+label footprint (right-aligned) so backdrop clicks pass through.
                Row(
                    modifier = Modifier
                        .align(Alignment.TopEnd)
                        .offset {
                            IntOffset(
                                x = -endPaddingPx.roundToInt(),
                                y = (cy - nodeHalfPx).roundToInt(),
                            )
                        }
                        .height(nodeSizeDp)
                        .alpha(expandProgress.coerceIn(0f, 1f))
                        .scale(0.7f + 0.3f * expandProgress.coerceIn(0f, 1f))
                        .clip(RoundedCornerShape(999.dp))
                        .clickable {
                            onExpandedChange(false)
                            item.onClick()
                        }
                        .semantics { contentDescription = item.label },
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    Surface(
                        shape = RoundedCornerShape(999.dp),
                        color = surfaceColor,
                        border = BorderStroke(1.dp, itemBorder),
                    ) {
                        Text(
                            item.label,
                            color = itemColor,
                            fontSize = 12.sp,
                            fontWeight = if (item.active) FontWeight.SemiBold else FontWeight.Medium,
                            maxLines = 1,
                            modifier = Modifier.padding(horizontal = 10.dp, vertical = 5.dp),
                        )
                    }
                    Surface(
                        modifier = Modifier.size(nodeSizeDp),
                        shape = CircleShape,
                        color = itemBg,
                        border = BorderStroke(if (item.active) 1.5.dp else 1.dp, itemBorder),
                    ) {
                        Box(contentAlignment = Alignment.Center) {
                            Icon(
                                item.icon,
                                contentDescription = null,
                                modifier = Modifier.size(22.dp),
                                tint = if (item.active) accentColor else if (item.danger) dangerColor else mutedColor,
                            )
                        }
                    }
                }
            }

            // Optional pinned danger action (e.g., Disconnect) placed clearly clear of arc labels.
            if (pinnedDangerItem != null) {
                val useCompactDanger = maxHeight.value < 440f
                val dangerOffsetY = if (useCompactDanger) {
                    -auxOffsetYPx * expandProgress
                } else {
                    -with(density) { (radiusDp * 0.78f + 56f).dp.toPx() } * expandProgress
                }
                val py = (anchorCenterY + dangerOffsetY).coerceAtLeast(with(density) { 28.dp.toPx() })
                if (useCompactDanger) {
                    Surface(
                        onClick = {
                            onExpandedChange(false)
                            pinnedDangerItem.onClick()
                        },
                        shape = CircleShape,
                        color = surfaceColor,
                        border = BorderStroke(1.5.dp, dangerColor.copy(alpha = 0.7f)),
                        modifier = Modifier
                            .align(Alignment.TopEnd)
                            .offset {
                                IntOffset(
                                    x = -with(density) { 6.dp.toPx() }.roundToInt(),
                                    y = (py - with(density) { 22.dp.toPx() }).roundToInt(),
                                )
                            }
                            .size(44.dp)
                            .alpha(expandProgress.coerceIn(0f, 1f))
                            .semantics { contentDescription = pinnedDangerItem.label },
                    ) {
                        Box(contentAlignment = Alignment.Center) {
                            Icon(pinnedDangerItem.icon, null, Modifier.size(20.dp), tint = dangerColor)
                        }
                    }
                } else {
                    Surface(
                        onClick = {
                            onExpandedChange(false)
                            pinnedDangerItem.onClick()
                        },
                        shape = RoundedCornerShape(999.dp),
                        color = surfaceColor,
                        border = BorderStroke(1.dp, dangerColor.copy(alpha = 0.65f)),
                        modifier = Modifier
                            .align(Alignment.TopEnd)
                            .offset {
                                IntOffset(
                                    x = -with(density) { 10.dp.toPx() }.roundToInt(),
                                    y = (py - with(density) { 20.dp.toPx() }).roundToInt(),
                                )
                            }
                            .alpha(expandProgress.coerceIn(0f, 1f)),
                    ) {
                        Row(
                            modifier = Modifier.padding(horizontal = 12.dp, vertical = 8.dp),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(6.dp),
                        ) {
                            Text(
                                pinnedDangerItem.label,
                                color = dangerColor,
                                fontSize = 12.sp,
                                fontWeight = FontWeight.SemiBold,
                                maxLines = 1,
                            )
                            Icon(pinnedDangerItem.icon, null, Modifier.size(16.dp), tint = dangerColor)
                        }
                    }
                }
            }

            // Cycle button (`1/N`, `2/N`, ...) positioned cleanly below the close anchor.
            if (safePages.size > 1) {
                val useCompactCycle = maxHeight.value < 440f
                val cycleOffsetY = if (useCompactCycle) {
                    auxOffsetYPx * expandProgress
                } else {
                    with(density) { (radiusDp * 0.78f + 56f).dp.toPx() } * expandProgress
                }
                val cy = (anchorCenterY + cycleOffsetY).coerceAtMost(heightPx - with(density) { 46.dp.toPx() })
                Surface(
                    onClick = {
                        pageIndex = nextCyclePage(clampedPage, safePages.size)
                        spinTarget += 360f
                    },
                    shape = RoundedCornerShape(999.dp),
                    color = surfaceColor,
                    border = BorderStroke(1.dp, accentColor.copy(alpha = 0.75f)),
                    modifier = Modifier
                        .align(Alignment.TopEnd)
                        .offset {
                            IntOffset(
                                x = -with(density) { 8.dp.toPx() }.roundToInt(),
                                y = (cy - with(density) { 20.dp.toPx() }).roundToInt(),
                            )
                        }
                        .alpha(expandProgress.coerceIn(0f, 1f)),
                ) {
                    Row(
                        modifier = Modifier
                            .padding(horizontal = 11.dp, vertical = 7.dp)
                            .semantics {
                                contentDescription = "Más opciones (${clampedPage + 1} de ${safePages.size})"
                            },
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(5.dp),
                    ) {
                        Text(
                            "${clampedPage + 1}/${safePages.size}",
                            color = textColor,
                            fontSize = 12.sp,
                            fontWeight = FontWeight.SemiBold,
                            maxLines = 1,
                        )
                        Icon(
                            Icons.Outlined.Autorenew,
                            contentDescription = null,
                            modifier = Modifier.size(16.dp).rotate(spinDegrees),
                            tint = accentColor,
                        )
                    }
                }
            }
        }

        // Right-edge docked half-moon handle (collapsed) or close circle (expanded).
        val handleShape = if (expanded) {
            CircleShape
        } else {
            RoundedCornerShape(topStart = 32.dp, bottomStart = 32.dp, topEnd = 0.dp, bottomEnd = 0.dp)
        }
        val handleW = if (expanded) 48.dp else 36.dp
        val handleH = if (expanded) 48.dp else 68.dp
        val handleX = if (expanded) {
            (anchorCenterX - with(density) { 24.dp.toPx() }).roundToInt()
        } else {
            (widthPx - with(density) { 36.dp.toPx() }).roundToInt()
        }
        val handleY = (anchorCenterY - with(density) { (handleH / 2f).toPx() }).roundToInt()

        Surface(
            onClick = { onExpandedChange(!expanded) },
            shape = handleShape,
            color = accentColor,
            contentColor = accentInkColor,
            shadowElevation = 6.dp,
            modifier = Modifier
                .offset { IntOffset(handleX, handleY) }
                .size(width = handleW, height = handleH)
                .systemGestureExclusion()
                .pointerInput(heightPx, expanded) {
                    if (expanded || heightPx <= 1f) return@pointerInput
                    detectVerticalDragGestures { change, dragAmount ->
                        change.consume()
                        anchorFraction = ((anchorFraction * heightPx + dragAmount) / heightPx)
                            .coerceIn(0.18f, 0.86f)
                    }
                }
                .semantics {
                    contentDescription = if (expanded) "Cerrar menú radial" else openDescription
                },
        ) {
            Box(contentAlignment = Alignment.Center) {
                Icon(
                    imageVector = if (expanded) Icons.Outlined.Close else Icons.Outlined.Tune,
                    contentDescription = null,
                    modifier = Modifier
                        .padding(start = if (expanded) 0.dp else 4.dp)
                        .size(22.dp),
                    tint = accentInkColor,
                )
            }
        }
    }
}
