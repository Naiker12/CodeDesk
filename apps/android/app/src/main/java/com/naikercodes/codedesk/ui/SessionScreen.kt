// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only
package com.naikercodes.codedesk.ui

import android.view.GestureDetector
import android.view.MotionEvent
import android.view.ScaleGestureDetector
import android.view.SurfaceHolder
import android.view.SurfaceView
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.pointer.pointerInteropFilter
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.viewinterop.AndroidView
import com.naikercodes.codedesk.ConnectionUi
import com.naikercodes.codedesk.ConnectionViewModel
import com.naikercodes.codedesk.core.MobileInput
import com.naikercodes.codedesk.core.MobilePointerButton
import com.naikercodes.codedesk.session.KeySpec
import com.naikercodes.codedesk.session.KeyboardBridge
import com.naikercodes.codedesk.session.TouchMath
import com.naikercodes.codedesk.session.VideoDecoder
import com.naikercodes.codedesk.ui.theme.DarkPalette
import com.naikercodes.codedesk.ui.theme.GeistMonoFontFamily
import com.naikercodes.codedesk.ui.theme.LocalPalette
import kotlinx.coroutines.delay
import kotlin.math.roundToInt

@Composable
internal fun SessionScreen(ui: ConnectionUi, vm: ConnectionViewModel) {
    val p = LocalPalette.current
    val context = LocalContext.current
    val keyboardController = LocalSoftwareKeyboardController.current
    val focusRequester = remember { FocusRequester() }

    var menuOpen by remember { mutableStateOf(false) }
    var keyboardOpen by remember { mutableStateOf(false) }
    var pillVisible by remember { mutableStateOf(true) }
    var pillTrigger by remember { mutableIntStateOf(0) }
    var imeText by remember { mutableStateOf("") }
    var activeModifiers by remember { mutableStateOf(setOf<String>()) }

    var zoom by remember { mutableFloatStateOf(1f) }
    var panX by remember { mutableFloatStateOf(0f) }
    var panY by remember { mutableFloatStateOf(0f) }
    var viewSize by remember { mutableStateOf(IntSize.Zero) }
    var cursorNormX by remember { mutableFloatStateOf(TouchMath.MAX_NORM / 2f) }
    var cursorNormY by remember { mutableFloatStateOf(TouchMath.MAX_NORM / 2f) }

    val latestUi by rememberUpdatedState(ui)

    // Auto-hide the latency pill 3 seconds after opening or refreshing it.
    LaunchedEffect(pillTrigger) {
        pillVisible = true
        delay(3000)
        pillVisible = false
    }

    // Release any sticky modifiers when leaving the session or hiding keyboard.
    DisposableEffect(Unit) {
        onDispose {
            activeModifiers.forEach { modId ->
                KeyboardBridge.toolbarKeys.firstOrNull { it.id == modId }?.let {
                    vm.sendInput(KeyboardBridge.keyEvent(it, false))
                }
            }
        }
    }

    // Keep zoom pan clamped inside current view bounds.
    fun clampPan(nx: Float, ny: Float, scale: Float): Pair<Float, Float> {
        val maxX = ((viewSize.width * (scale - 1f)) / 2f).coerceAtLeast(0f)
        val maxY = ((viewSize.height * (scale - 1f)) / 2f).coerceAtLeast(0f)
        return nx.coerceIn(-maxX, maxX) to ny.coerceIn(-maxY, maxY)
    }

    // Gesture detectors (touchpad + direct mode + pinch zoom + two-finger scroll/right-click).
    var isDraggingLeft by remember { mutableStateOf(false) }
    var twoFingerStart by remember { mutableLongStateOf(0L) }
    var twoFingerLastY by remember { mutableFloatStateOf(0f) }
    var wheelAccum by remember { mutableFloatStateOf(0f) }
    var twoFingerMoved by remember { mutableStateOf(false) }

    val scaleDetector = remember(context) {
        ScaleGestureDetector(
            context,
            object : ScaleGestureDetector.SimpleOnScaleGestureListener() {
                override fun onScale(detector: ScaleGestureDetector): Boolean {
                    val next = (zoom * detector.scaleFactor).coerceIn(1f, 4f)
                    zoom = next
                    val (cx, cy) = clampPan(panX, panY, next)
                    panX = cx
                    panY = cy
                    return true
                }
            },
        )
    }

    val gestureDetector = remember(context) {
        GestureDetector(
            context,
            object : GestureDetector.SimpleOnGestureListener() {
                override fun onDown(e: MotionEvent): Boolean = true

                override fun onSingleTapConfirmed(e: MotionEvent): Boolean {
                    val cur = latestUi
                    if (!cur.inputGranted) {
                        pillTrigger++
                        return true
                    }
                    if (!cur.touchpadMode) {
                        val (nx, ny) = TouchMath.directToNorm(
                            e.x, e.y, viewSize.width.toFloat(), viewSize.height.toFloat(),
                            cur.videoWidth, cur.videoHeight,
                        )
                        cursorNormX = nx.toFloat()
                        cursorNormY = ny.toFloat()
                        vm.sendInput(MobileInput.PointerMoveNorm(nx, ny))
                    }
                    vm.sendInput(MobileInput.PointerButton(MobilePointerButton.LEFT, true))
                    vm.sendInput(MobileInput.PointerButton(MobilePointerButton.LEFT, false))
                    return true
                }

                override fun onLongPress(e: MotionEvent) {
                    val cur = latestUi
                    if (!cur.inputGranted) return
                    if (!cur.touchpadMode) {
                        val (nx, ny) = TouchMath.directToNorm(
                            e.x, e.y, viewSize.width.toFloat(), viewSize.height.toFloat(),
                            cur.videoWidth, cur.videoHeight,
                        )
                        cursorNormX = nx.toFloat()
                        cursorNormY = ny.toFloat()
                        vm.sendInput(MobileInput.PointerMoveNorm(nx, ny))
                    }
                    vm.sendInput(MobileInput.PointerButton(MobilePointerButton.RIGHT, true))
                    vm.sendInput(MobileInput.PointerButton(MobilePointerButton.RIGHT, false))
                }

                override fun onDoubleTapEvent(e: MotionEvent): Boolean {
                    val cur = latestUi
                    if (!cur.inputGranted) return false
                    when (e.actionMasked) {
                        MotionEvent.ACTION_DOWN -> {
                            if (!cur.touchpadMode) {
                                val (nx, ny) = TouchMath.directToNorm(
                                    e.x, e.y, viewSize.width.toFloat(), viewSize.height.toFloat(),
                                    cur.videoWidth, cur.videoHeight,
                                )
                                cursorNormX = nx.toFloat()
                                cursorNormY = ny.toFloat()
                                vm.sendInput(MobileInput.PointerMoveNorm(nx, ny))
                            }
                            isDraggingLeft = true
                            vm.sendInput(MobileInput.PointerButton(MobilePointerButton.LEFT, true))
                        }
                        MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL -> {
                            if (isDraggingLeft) {
                                vm.sendInput(MobileInput.PointerButton(MobilePointerButton.LEFT, false))
                                isDraggingLeft = false
                            }
                        }
                    }
                    return true
                }

                override fun onScroll(
                    e1: MotionEvent?,
                    e2: MotionEvent,
                    distanceX: Float,
                    distanceY: Float,
                ): Boolean {
                    if (e2.pointerCount > 1) return false
                    val cur = latestUi
                    if (!cur.inputGranted) {
                        if (zoom > 1.01f) {
                            val (cx, cy) = clampPan(panX - distanceX, panY - distanceY, zoom)
                            panX = cx
                            panY = cy
                        }
                        return true
                    }
                    if (cur.touchpadMode) {
                        val (nx, ny) = TouchMath.relativeMove(
                            cursorNormX, cursorNormY,
                            -distanceX, -distanceY,
                            viewSize.width.toFloat(), viewSize.height.toFloat(),
                        )
                        cursorNormX = nx
                        cursorNormY = ny
                        vm.sendInput(
                            MobileInput.PointerMoveNorm(
                                TouchMath.clampNorm(nx),
                                TouchMath.clampNorm(ny),
                            ),
                        )
                    } else if (zoom > 1.01f && !isDraggingLeft) {
                        val (cx, cy) = clampPan(panX - distanceX, panY - distanceY, zoom)
                        panX = cx
                        panY = cy
                    } else {
                        val (nx, ny) = TouchMath.directToNorm(
                            e2.x, e2.y, viewSize.width.toFloat(), viewSize.height.toFloat(),
                            cur.videoWidth, cur.videoHeight,
                        )
                        cursorNormX = nx.toFloat()
                        cursorNormY = ny.toFloat()
                        vm.sendInput(MobileInput.PointerMoveNorm(nx, ny))
                    }
                    return true
                }
            },
        )
    }

    val metricText = remember(ui.rttMs, ui.videoWidth, ui.pathKind) {
        when {
            ui.videoWidth == 0 -> "esperando video…"
            ui.rttMs != null -> "${ui.rttMs} ms"
            ui.pathKind == "relay" -> "relay"
            else -> "conectado"
        }
    }

    Box(
        Modifier
            .fillMaxSize()
            .background(Color.Black)
            .imePadding(),
    ) {
        // Live hardware-decoded H.264 video surface + gesture overlay.
        Box(
            Modifier
                .fillMaxSize()
                .clipToBounds()
                .onSizeChanged { viewSize = it }
                .graphicsLayer {
                    scaleX = zoom
                    scaleY = zoom
                    translationX = panX
                    translationY = panY
                }
                .pointerInteropFilter { event ->
                    scaleDetector.onTouchEvent(event)
                    when (event.actionMasked) {
                        MotionEvent.ACTION_POINTER_DOWN -> if (event.pointerCount == 2) {
                            twoFingerStart = System.currentTimeMillis()
                            twoFingerLastY = (event.getY(0) + event.getY(1)) / 2f
                            twoFingerMoved = false
                            wheelAccum = 0f
                        }
                        MotionEvent.ACTION_MOVE -> if (event.pointerCount == 2 && !scaleDetector.isInProgress) {
                            val avgY = (event.getY(0) + event.getY(1)) / 2f
                            val dy = avgY - twoFingerLastY
                            if (kotlin.math.abs(dy) > 4f) twoFingerMoved = true
                            twoFingerLastY = avgY
                            if (latestUi.inputGranted) {
                                wheelAccum += dy
                                val notches = TouchMath.dragToWheelNotches(wheelAccum)
                                if (notches != 0) {
                                    wheelAccum -= notches * 36f
                                    vm.sendInput(MobileInput.PointerWheel(0, notches.toShort()))
                                }
                            }
                        }
                        MotionEvent.ACTION_POINTER_UP -> if (event.pointerCount == 2) {
                            val elapsed = System.currentTimeMillis() - twoFingerStart
                            if (!twoFingerMoved && elapsed in 1..300 && latestUi.inputGranted) {
                                vm.sendInput(MobileInput.PointerButton(MobilePointerButton.RIGHT, true))
                                vm.sendInput(MobileInput.PointerButton(MobilePointerButton.RIGHT, false))
                            }
                        }
                        MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL -> {
                            if (isDraggingLeft) {
                                vm.sendInput(MobileInput.PointerButton(MobilePointerButton.LEFT, false))
                                isDraggingLeft = false
                            }
                        }
                    }
                    gestureDetector.onTouchEvent(event)
                    true
                },
        ) {
            val videoModifier =
                if (ui.videoWidth > 0 && ui.videoHeight > 0 && viewSize.height > 0) {
                    val ratio = ui.videoWidth.toFloat() / ui.videoHeight
                    val viewRatio = viewSize.width.toFloat() / viewSize.height
                    Modifier
                        .align(Alignment.Center)
                        .aspectRatio(ratio, matchHeightConstraintsFirst = viewRatio > ratio)
                } else {
                    Modifier.fillMaxSize()
                }
            AndroidView(
                modifier = videoModifier,
                factory = { ctx ->
                    SurfaceView(ctx).apply {
                        keepScreenOn = true
                        holder.addCallback(object : SurfaceHolder.Callback {
                            @Volatile
                            private var decoderThread: Thread? = null
                            @Volatile
                            private var running = false

                            override fun surfaceCreated(holder: SurfaceHolder) {
                                running = true
                                val conn = vm.currentConnection() ?: return
                                val decoder = VideoDecoder(
                                    surface = holder.surface,
                                    onRequestKeyframe = { conn.requestKeyframe() },
                                    onDimensions = { w, h -> vm.updateVideoDimensions(w, h) },
                                )
                                conn.requestKeyframe()
                                val thread = Thread({
                                    try {
                                        while (running && !Thread.currentThread().isInterrupted) {
                                            val frame = conn.pollVideoFrame(50u) ?: continue
                                            decoder.decode(frame)
                                        }
                                    } finally {
                                        decoder.release()
                                    }
                                }, "codedesk-video-decode")
                                decoderThread = thread
                                thread.start()
                            }

                            override fun surfaceChanged(holder: SurfaceHolder, format: Int, width: Int, height: Int) {
                                vm.requestKeyframe()
                            }

                            override fun surfaceDestroyed(holder: SurfaceHolder) {
                                running = false
                                decoderThread?.interrupt()
                                decoderThread?.join(500)
                                decoderThread = null
                            }
                        })
                    }
                },
            )

            // Subtle local cursor dot in Touchpad mode when control is granted.
            if (ui.inputGranted && ui.touchpadMode && viewSize.width > 0 && viewSize.height > 0) {
                val (cx, cy) = TouchMath.normToView(
                    cursorNormX,
                    cursorNormY,
                    viewSize.width.toFloat(),
                    viewSize.height.toFloat(),
                    ui.videoWidth,
                    ui.videoHeight,
                )
                val halfDotPx = with(LocalDensity.current) { 8.dp.roundToPx() }
                Box(
                    Modifier
                        .offset { IntOffset(cx.roundToInt() - halfDotPx, cy.roundToInt() - halfDotPx) }
                        .size(16.dp)
                        .background(p.accent.copy(alpha = 0.85f), CircleShape)
                        .border(2.dp, Color.Black.copy(alpha = 0.7f), CircleShape),
                )
            }
        }

        // Honest waiting overlay before first decoded H.264 frame arrives.
        if (ui.videoWidth == 0) {
            Column(
                Modifier.align(Alignment.Center).padding(24.dp),
                horizontalAlignment = Alignment.CenterHorizontally,
            ) {
                CircularProgressIndicator(Modifier.size(30.dp), color = p.accent, strokeWidth = 2.5.dp)
                Spacer(Modifier.height(14.dp))
                Text(
                    "Esperando imagen del PC…",
                    color = Color.White,
                    fontSize = 16.sp,
                    fontWeight = FontWeight.Medium,
                )
                Text(
                    if (ui.inputGranted) "Control habilitado" else "Modo Solo ver",
                    color = DarkPalette.muted,
                    fontSize = 13.sp,
                    modifier = Modifier.padding(top = 4.dp),
                )
            }
        }

        // Invisible tap target along the top edge to recall the latency pill.
        Box(
            Modifier
                .align(Alignment.TopCenter)
                .fillMaxWidth(0.5f)
                .height(38.dp)
                .clickable { pillTrigger++ },
        )

        // Auto-hiding top session pill: link dot, monitor icon, name, and latency.
        AnimatedVisibility(
            visible = pillVisible,
            enter = fadeIn(),
            exit = fadeOut(),
            modifier = Modifier.align(Alignment.TopCenter).padding(top = 12.dp),
        ) {
            Row(
                Modifier
                    .background(DarkPalette.bg.copy(alpha = 0.85f), RoundedCornerShape(999.dp))
                    .border(1.dp, DarkPalette.outline, RoundedCornerShape(999.dp))
                    .clickable { pillTrigger++ }
                    .padding(horizontal = 14.dp, vertical = 7.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Box(Modifier.size(8.dp).background(DarkPalette.online, CircleShape))
                Icon(
                    Icons.Outlined.Monitor,
                    contentDescription = null,
                    modifier = Modifier.size(16.dp),
                    tint = DarkPalette.muted,
                )
                Text(
                    ui.peerLabel,
                    color = DarkPalette.text,
                    fontSize = 13.sp,
                    fontWeight = FontWeight.Medium,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.widthIn(max = 220.dp),
                )
                Text(
                    metricText,
                    color = DarkPalette.muted,
                    fontFamily = if (ui.rttMs != null && ui.videoWidth > 0) GeistMonoFontFamily else null,
                    fontSize = 12.sp,
                    maxLines = 1,
                )
            }
        }

        // Hidden IME bridge text field when the soft keyboard is opened.
        if (keyboardOpen) {
            BasicTextField(
                value = imeText,
                onValueChange = { next ->
                    KeyboardBridge.diffToInputs(imeText, next).forEach(vm::sendInput)
                    imeText = if (next.length > 64) next.takeLast(16) else next
                },
                cursorBrush = SolidColor(Color.Transparent),
                modifier = Modifier
                    .align(Alignment.TopStart)
                    .size(1.dp)
                    .alpha(0f)
                    .focusRequester(focusRequester),
            )
            LaunchedEffect(Unit) {
                focusRequester.requestFocus()
                keyboardController?.show()
            }
        }

        // Extra key row above Android keyboard when open (Esc, Tab, Ctrl, Alt, Win, arrows, Enter).
        if (keyboardOpen && ui.inputGranted) {
            Row(
                Modifier
                    .align(Alignment.BottomStart)
                    .fillMaxWidth()
                    .background(DarkPalette.surface.copy(alpha = 0.94f))
                    .border(BorderStroke(0.5.dp, DarkPalette.outline))
                    .horizontalScroll(rememberScrollState())
                    .padding(horizontal = 8.dp, vertical = 6.dp),
                horizontalArrangement = Arrangement.spacedBy(6.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                KeyboardBridge.toolbarKeys.forEach { spec ->
                    val held = spec.id in activeModifiers
                    ExtraKeyChip(spec, held, p.accent, p.accentInk, DarkPalette.outline) {
                        if (spec.modifier) {
                            val nextPressed = !held
                            vm.sendInput(KeyboardBridge.keyEvent(spec, nextPressed))
                            activeModifiers = if (nextPressed) activeModifiers + spec.id else activeModifiers - spec.id
                        } else {
                            vm.sendInput(KeyboardBridge.keyEvent(spec, true))
                            vm.sendInput(KeyboardBridge.keyEvent(spec, false))
                            if (activeModifiers.isNotEmpty()) {
                                activeModifiers.forEach { modId ->
                                    KeyboardBridge.toolbarKeys.firstOrNull { it.id == modId }?.let {
                                        vm.sendInput(KeyboardBridge.keyEvent(it, false))
                                    }
                                }
                                activeModifiers = emptySet()
                            }
                        }
                    }
                }
            }
        }

        // Expanded floating menu (closed by default so desktop stays clear).
        if (menuOpen) {
            Column(
                Modifier
                    .align(Alignment.BottomEnd)
                    .padding(end = 18.dp, bottom = if (keyboardOpen) 118.dp else 84.dp)
                    .widthIn(min = 210.dp)
                    .background(DarkPalette.surface.copy(alpha = 0.94f), RoundedCornerShape(16.dp))
                    .border(1.dp, DarkPalette.outline, RoundedCornerShape(16.dp))
                    .padding(vertical = 6.dp),
            ) {
                if (ui.inputGranted) {
                    SessionMenuItem(
                        icon = Icons.Outlined.Keyboard,
                        label = if (keyboardOpen) "Ocultar teclado" else "Teclado",
                        onClick = {
                            val next = !keyboardOpen
                            keyboardOpen = next
                            if (!next) {
                                keyboardController?.hide()
                                activeModifiers.forEach { modId ->
                                    KeyboardBridge.toolbarKeys.firstOrNull { it.id == modId }?.let {
                                        vm.sendInput(KeyboardBridge.keyEvent(it, false))
                                    }
                                }
                                activeModifiers = emptySet()
                            }
                            menuOpen = false
                        },
                    )
                    SessionMenuItem(
                        icon = if (ui.touchpadMode) Icons.Outlined.AdsClick else Icons.Outlined.TouchApp,
                        label = if (ui.touchpadMode) "Cambiar a Directo" else "Cambiar a Panel táctil",
                        onClick = {
                            vm.toggleTouchpadMode()
                            menuOpen = false
                        },
                    )
                }
                if (ui.monitors.size > 1) {
                    SessionMenuItem(
                        icon = Icons.Outlined.Monitor,
                        label = "Siguiente monitor (${ui.activeMonitor + 1}/${ui.monitors.size})",
                        onClick = {
                            val curIdx = ui.monitors.indexOfFirst { it.index.toInt() == ui.activeMonitor }
                            val nextMonitor = ui.monitors[(curIdx + 1) % ui.monitors.size]
                            vm.switchMonitor(nextMonitor.index.toInt())
                            menuOpen = false
                        },
                    )
                }
                SessionMenuItem(
                    icon = Icons.Outlined.Info,
                    label = "Mostrar latencia",
                    onClick = {
                        pillTrigger++
                        menuOpen = false
                    },
                )
                if (zoom > 1.05f) {
                    SessionMenuItem(
                        icon = Icons.Outlined.ZoomOutMap,
                        label = "Zoom 100 %",
                        onClick = {
                            zoom = 1f
                            panX = 0f
                            panY = 0f
                            menuOpen = false
                        },
                    )
                }
                HorizontalDivider(color = DarkPalette.outline, modifier = Modifier.padding(vertical = 4.dp))
                SessionMenuItem(
                    icon = Icons.Outlined.CallEnd,
                    label = "Desconectar",
                    tint = p.danger,
                    onClick = {
                        menuOpen = false
                        vm.disconnect()
                    },
                )
            }
        }

        // Single collapsed round lime FAB at bottom-right.
        FloatingActionButton(
            onClick = { menuOpen = !menuOpen },
            shape = CircleShape,
            containerColor = p.accent,
            contentColor = p.accentInk,
            modifier = Modifier
                .align(Alignment.BottomEnd)
                .padding(end = 18.dp, bottom = if (keyboardOpen) 56.dp else 18.dp)
                .size(54.dp),
        ) {
            Icon(
                if (menuOpen) Icons.Outlined.Close else Icons.Outlined.Tune,
                if (menuOpen) "Cerrar menú" else "Abrir menú de sesión",
            )
        }
    }
}

@Composable
private fun ExtraKeyChip(
    spec: KeySpec,
    held: Boolean,
    accent: Color,
    accentInk: Color,
    outline: Color,
    onClick: () -> Unit,
) {
    Surface(
        onClick = onClick,
        shape = RoundedCornerShape(8.dp),
        color = if (held) accent else DarkPalette.surfaceRaised,
        border = BorderStroke(1.dp, if (held) accent else outline),
    ) {
        Text(
            spec.label,
            color = if (held) accentInk else DarkPalette.text,
            fontSize = 13.sp,
            fontWeight = FontWeight.Medium,
            modifier = Modifier.padding(horizontal = 12.dp, vertical = 7.dp),
        )
    }
}

@Composable
private fun SessionMenuItem(
    icon: ImageVector,
    label: String,
    tint: Color = DarkPalette.text,
    onClick: () -> Unit,
) {
    Row(
        Modifier
            .fillMaxWidth()
            .clickable(onClick = onClick)
            .padding(horizontal = 16.dp, vertical = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Icon(icon, null, Modifier.size(20.dp), tint = tint)
        Text(label, color = tint, fontSize = 15.sp, fontWeight = FontWeight.Medium)
    }
}
