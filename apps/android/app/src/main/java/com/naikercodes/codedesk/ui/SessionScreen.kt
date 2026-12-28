// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only
package com.naikercodes.codedesk.ui

import android.content.res.Configuration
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
import androidx.compose.ui.input.pointer.pointerInteropFilter
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.TextFieldValue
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
    val isLandscape = LocalConfiguration.current.orientation == Configuration.ORIENTATION_LANDSCAPE
    val keyboardController = LocalSoftwareKeyboardController.current
    val focusRequester = remember { FocusRequester() }

    var menuOpen by remember { mutableStateOf(false) }
    var keyboardOpen by remember { mutableStateOf(false) }
    var pillVisible by remember { mutableStateOf(true) }
    var pillTrigger by remember { mutableIntStateOf(0) }
    var imeValue by remember {
        mutableStateOf(TextFieldValue(KeyboardBridge.IME_SENTINEL, TextRange(KeyboardBridge.IME_SENTINEL.length)))
    }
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

    var isDraggingLeft by remember { mutableStateOf(false) }
    var multiTouchActive by remember { mutableStateOf(false) }
    var twoFingerStart by remember { mutableLongStateOf(0L) }
    var twoFingerLastY by remember { mutableFloatStateOf(0f) }
    var wheelAccum by remember { mutableFloatStateOf(0f) }
    var twoFingerMoved by remember { mutableStateOf(false) }

    // Release any sticky modifiers or held left mouse button when leaving the session.
    DisposableEffect(Unit) {
        onDispose {
            if (isDraggingLeft) {
                vm.sendInput(MobileInput.PointerButton(MobilePointerButton.LEFT, false))
                isDraggingLeft = false
            }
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
                .onSizeChanged { newSize ->
                    viewSize = newSize
                    val (cx, cy) = clampPan(panX, panY, zoom)
                    panX = cx
                    panY = cy
                }
                .graphicsLayer {
                    scaleX = zoom
                    scaleY = zoom
                    translationX = panX
                    translationY = panY
                }
                .pointerInteropFilter { event ->
                    scaleDetector.onTouchEvent(event)
                    val action = event.actionMasked
                    if (action == MotionEvent.ACTION_DOWN) {
                        multiTouchActive = false
                    }
                    when (action) {
                        MotionEvent.ACTION_POINTER_DOWN -> {
                            multiTouchActive = true
                            if (isDraggingLeft) {
                                vm.sendInput(MobileInput.PointerButton(MobilePointerButton.LEFT, false))
                                isDraggingLeft = false
                            }
                            if (event.pointerCount == 2) {
                                twoFingerStart = System.currentTimeMillis()
                                twoFingerLastY = (event.getY(0) + event.getY(1)) / 2f
                                twoFingerMoved = false
                                wheelAccum = 0f
                            }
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
                    val allowSingleFinger = !multiTouchActive && event.pointerCount == 1 && !scaleDetector.isInProgress
                    if (allowSingleFinger) {
                        gestureDetector.onTouchEvent(event)
                    }
                    if (action == MotionEvent.ACTION_UP || action == MotionEvent.ACTION_CANCEL) {
                        multiTouchActive = false
                    }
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

        // Auto-hiding top session bar: compact pill in landscape, full bar with link diagram in portrait.
        AnimatedVisibility(
            visible = pillVisible || menuOpen,
            enter = fadeIn(),
            exit = fadeOut(),
            modifier = Modifier
                .align(Alignment.TopCenter)
                .windowInsetsPadding(WindowInsets.safeDrawing.only(WindowInsetsSides.Top + WindowInsetsSides.Horizontal))
                .padding(horizontal = 14.dp, vertical = 10.dp),
        ) {
            if (isLandscape) {
                Row(
                    Modifier
                        .background(DarkPalette.bg.copy(alpha = 0.86f), RoundedCornerShape(999.dp))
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
                    Text("·", color = DarkPalette.muted, fontSize = 13.sp)
                    Text(
                        metricText,
                        color = DarkPalette.muted,
                        fontFamily = if (ui.rttMs != null && ui.videoWidth > 0) GeistMonoFontFamily else null,
                        fontSize = 12.sp,
                        maxLines = 1,
                    )
                }
            } else {
                Row(
                    Modifier
                        .widthIn(max = 560.dp)
                        .fillMaxWidth()
                        .background(DarkPalette.bg.copy(alpha = 0.88f), RoundedCornerShape(14.dp))
                        .border(1.dp, DarkPalette.outline, RoundedCornerShape(14.dp))
                        .clickable { pillTrigger++ }
                        .padding(horizontal = 14.dp, vertical = 10.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.SpaceBetween,
                ) {
                    Row(
                        modifier = Modifier.weight(1f).padding(end = 12.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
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
                        )
                        Text("·", color = DarkPalette.muted, fontSize = 13.sp)
                        Text(
                            metricText,
                            color = DarkPalette.muted,
                            fontFamily = if (ui.rttMs != null && ui.videoWidth > 0) GeistMonoFontFamily else null,
                            fontSize = 12.sp,
                            maxLines = 1,
                        )
                    }
                    SessionLinkDiagram(color = DarkPalette.online, iconColor = DarkPalette.muted)
                }
            }
        }

        // Hidden IME bridge text field when the soft keyboard is opened.
        // Uses a zero-width sentinel so pressing Backspace on an empty buffer still emits a delete event.
        if (keyboardOpen) {
            BasicTextField(
                value = imeValue,
                onValueChange = { next ->
                    val (inputs, normalizedText) = KeyboardBridge.imeChangeToInputs(imeValue.text, next.text)
                    inputs.forEach(vm::sendInput)
                    imeValue = TextFieldValue(
                        text = normalizedText,
                        selection = TextRange(normalizedText.length),
                    )
                },
                cursorBrush = SolidColor(Color.Transparent),
                modifier = Modifier
                    .align(Alignment.TopStart)
                    .size(1.dp)
                    .alpha(0f)
                    .focusRequester(focusRequester),
            )
            LaunchedEffect(Unit) {
                imeValue = TextFieldValue(KeyboardBridge.IME_SENTINEL, TextRange(KeyboardBridge.IME_SENTINEL.length))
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

        // Edge-docked lime half-moon radial menu (3 options per arc + cycle + pinned Disconnect).
        val sessionPages = buildList {
            val primary = buildList {
                if (ui.inputGranted) {
                    add(
                        RadialMenuItem(
                            id = "keyboard",
                            label = if (keyboardOpen) "Ocultar teclado" else "Teclado",
                            icon = Icons.Outlined.Keyboard,
                            active = keyboardOpen,
                        ) {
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
                        },
                    )
                    add(
                        RadialMenuItem(
                            id = "right-click",
                            label = "Clic derecho",
                            icon = Icons.Outlined.Mouse,
                        ) {
                            vm.sendInput(
                                MobileInput.PointerMoveNorm(
                                    TouchMath.clampNorm(cursorNormX),
                                    TouchMath.clampNorm(cursorNormY),
                                ),
                            )
                            vm.sendInput(MobileInput.PointerButton(MobilePointerButton.RIGHT, true))
                            vm.sendInput(MobileInput.PointerButton(MobilePointerButton.RIGHT, false))
                        },
                    )
                }
                add(
                    RadialMenuItem(
                        id = "zoom",
                        label = if (zoom > 1.05f) "Zoom 100 %" else "Zoom 200 %",
                        icon = if (zoom > 1.05f) Icons.Outlined.ZoomOut else Icons.Outlined.ZoomIn,
                        active = zoom > 1.05f,
                    ) {
                        val next = TouchMath.toggleZoom(zoom)
                        zoom = next
                        if (next <= 1.05f) {
                            panX = 0f
                            panY = 0f
                        } else {
                            val (cx, cy) = clampPan(panX, panY, next)
                            panX = cx
                            panY = cy
                        }
                    },
                )
            }
            if (primary.isNotEmpty()) add(primary)

            val secondary = buildList {
                if (ui.inputGranted) {
                    add(
                        RadialMenuItem(
                            id = "touch-mode",
                            label = if (ui.touchpadMode) "Directo" else "Panel táctil",
                            icon = if (ui.touchpadMode) Icons.Outlined.AdsClick else Icons.Outlined.TouchApp,
                        ) {
                            vm.toggleTouchpadMode()
                        },
                    )
                }
                if (ui.monitors.size > 1) {
                    add(
                        RadialMenuItem(
                            id = "monitor",
                            label = "Monitor ${ui.activeMonitor + 1}/${ui.monitors.size}",
                            icon = Icons.Outlined.Monitor,
                        ) {
                            val curIdx = ui.monitors.indexOfFirst { it.index.toInt() == ui.activeMonitor }
                            val nextMonitor = ui.monitors[(curIdx + 1) % ui.monitors.size]
                            vm.switchMonitor(nextMonitor.index.toInt())
                        },
                    )
                }
            }
            if (secondary.isNotEmpty()) add(secondary)
        }

        HalfMoonRadialMenu(
            expanded = menuOpen,
            onExpandedChange = { menuOpen = it },
            pages = sessionPages,
            pinnedDangerItem = RadialMenuItem(
                id = "disconnect",
                label = "Desconectar",
                icon = Icons.Outlined.LinkOff,
                danger = true,
            ) {
                vm.disconnect()
            },
            useDarkOverlayColors = true,
            defaultAnchorFraction = if (isLandscape) 0.50f else 0.72f,
            openDescription = "Abrir menú de sesión",
            modifier = Modifier
                .windowInsetsPadding(WindowInsets.displayCutout.only(WindowInsetsSides.Horizontal))
                .padding(bottom = if (keyboardOpen && ui.inputGranted) 52.dp else 0.dp),
        )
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
private fun SessionLinkDiagram(color: Color, iconColor: Color) {
    Row(
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(5.dp),
    ) {
        Icon(Icons.Outlined.Smartphone, null, Modifier.size(16.dp), tint = iconColor)
        Row(verticalAlignment = Alignment.CenterVertically) {
            Box(Modifier.size(5.dp).background(color, CircleShape))
            Box(Modifier.width(20.dp).height(1.5.dp).background(color))
            Box(Modifier.size(5.dp).background(color, CircleShape))
        }
        Icon(Icons.Outlined.Monitor, null, Modifier.size(16.dp), tint = iconColor)
    }
}
