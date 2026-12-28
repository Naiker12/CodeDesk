// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only
package com.naikercodes.codedesk.ui

import android.Manifest
import android.content.pm.PackageManager
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.camera.core.CameraSelector
import androidx.camera.core.ImageAnalysis
import androidx.camera.core.ImageProxy
import androidx.camera.core.Preview
import androidx.camera.lifecycle.ProcessCameraProvider
import androidx.camera.view.PreviewView
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.QrCodeScanner
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.core.content.ContextCompat
import androidx.lifecycle.compose.LocalLifecycleOwner
import com.google.zxing.BarcodeFormat
import com.google.zxing.BinaryBitmap
import com.google.zxing.DecodeHintType
import com.google.zxing.MultiFormatReader
import com.google.zxing.NotFoundException
import com.google.zxing.PlanarYUVLuminanceSource
import com.google.zxing.common.HybridBinarizer
import com.naikercodes.codedesk.ConnectionViewModel
import com.naikercodes.codedesk.data.AppPage
import com.naikercodes.codedesk.data.LanDiscovery
import com.naikercodes.codedesk.ui.theme.DarkPalette
import com.naikercodes.codedesk.ui.theme.LocalPalette
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicBoolean

private val qrReaderHints = mapOf(
    DecodeHintType.POSSIBLE_FORMATS to listOf(BarcodeFormat.QR_CODE),
    DecodeHintType.TRY_HARDER to false,
)

/**
 * Decodes a single QR code from an 8-bit grayscale / YUV luma plane using ZXing.
 * Decoupled from CameraX so host JVM unit tests verify the exact production decoder.
 */
internal fun decodeQrYuvPlane(
    yPlane: ByteArray,
    width: Int,
    height: Int,
    rowStride: Int = width,
    pixelStride: Int = 1,
    reader: MultiFormatReader = MultiFormatReader().apply { setHints(qrReaderHints) },
): String? {
    if (width <= 0 || height <= 0 || yPlane.isEmpty()) return null
    val luma = if (rowStride == width && pixelStride == 1) {
        yPlane
    } else {
        val compact = ByteArray(width * height)
        for (row in 0 until height) {
            val rowStart = row * rowStride
            val dstStart = row * width
            for (col in 0 until width) {
                val src = rowStart + col * pixelStride
                if (src >= yPlane.size) return null
                compact[dstStart + col] = yPlane[src]
            }
        }
        compact
    }
    return try {
        val source = PlanarYUVLuminanceSource(luma, width, height, 0, 0, width, height, false)
        val bitmap = BinaryBitmap(HybridBinarizer(source))
        reader.decodeWithState(bitmap).text
    } catch (_: NotFoundException) {
        null
    } catch (_: Throwable) {
        null
    } finally {
        reader.reset()
    }
}

private fun decodeImageProxy(image: ImageProxy, reader: MultiFormatReader): String? {
    val plane = image.planes.firstOrNull() ?: return null
    val buffer = plane.buffer
    val bytes = ByteArray(buffer.remaining())
    buffer.get(bytes)
    return decodeQrYuvPlane(
        yPlane = bytes,
        width = image.width,
        height = image.height,
        rowStride = plane.rowStride,
        pixelStride = plane.pixelStride,
        reader = reader,
    )
}

@Composable
internal fun QrScannerScreen(vm: ConnectionViewModel) {
    val p = LocalPalette.current
    val context = LocalContext.current
    val lifecycleOwner = LocalLifecycleOwner.current

    var hasPermission by remember {
        mutableStateOf(
            ContextCompat.checkSelfPermission(context, Manifest.permission.CAMERA) ==
                PackageManager.PERMISSION_GRANTED,
        )
    }
    var cameraError by remember { mutableStateOf<String?>(null) }
    var invalidQrMessage by remember { mutableStateOf<String?>(null) }
    var lastRejectedMs by remember { mutableLongStateOf(0L) }
    val accepted = remember { AtomicBoolean(false) }

    val permissionLauncher = rememberLauncherForActivityResult(
        contract = ActivityResultContracts.RequestPermission(),
    ) { granted ->
        hasPermission = granted
    }

    LaunchedEffect(Unit) {
        if (!hasPermission) {
            permissionLauncher.launch(Manifest.permission.CAMERA)
        }
    }

    if (!hasPermission) {
        Column(
            Modifier
                .widthIn(max = 560.dp)
                .fillMaxSize()
                .padding(horizontal = 24.dp, vertical = 28.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.Center,
        ) {
            Icon(Icons.Outlined.QrCodeScanner, null, Modifier.size(48.dp), tint = p.accent)
            Spacer(Modifier.height(18.dp))
            Text(
                "Permiso de cámara requerido",
                fontSize = 21.sp,
                fontWeight = FontWeight.SemiBold,
                color = p.text,
                textAlign = TextAlign.Center,
            )
            Text(
                "Solo usamos la cámara mientras escaneas el código QR que muestra CodeDesk en tu PC. No se guarda ni se envía ninguna imagen.",
                fontSize = 14.sp,
                lineHeight = 21.sp,
                color = p.muted,
                textAlign = TextAlign.Center,
                modifier = Modifier.padding(top = 10.dp),
            )
            Spacer(Modifier.height(26.dp))
            Button(
                onClick = { permissionLauncher.launch(Manifest.permission.CAMERA) },
                modifier = Modifier.fillMaxWidth().heightIn(min = 50.dp),
                shape = RoundedCornerShape(12.dp),
                colors = ButtonDefaults.buttonColors(containerColor = p.accent, contentColor = p.accentInk),
            ) {
                Text("Permitir cámara", fontSize = 16.sp, fontWeight = FontWeight.SemiBold)
            }
            Spacer(Modifier.height(10.dp))
            OutlinedButton(
                onClick = { vm.navigate(AppPage.SETTINGS) },
                modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp),
                shape = RoundedCornerShape(12.dp),
                border = BorderStroke(1.dp, p.outline),
            ) {
                Text("Configurar manualmente", color = p.text, fontSize = 15.sp)
            }
        }
        return
    }

    val executor = remember { Executors.newSingleThreadExecutor() }
    val reader = remember { MultiFormatReader().apply { setHints(qrReaderHints) } }
    val mainExecutor = remember(context) { ContextCompat.getMainExecutor(context) }

    DisposableEffect(Unit) {
        onDispose {
            executor.shutdownNow()
            runCatching { ProcessCameraProvider.getInstance(context).get().unbindAll() }
        }
    }

    Box(Modifier.fillMaxSize().background(Color.Black)) {
        AndroidView(
            modifier = Modifier.fillMaxSize(),
            factory = { ctx ->
                val previewView = PreviewView(ctx).apply {
                    implementationMode = PreviewView.ImplementationMode.COMPATIBLE
                    scaleType = PreviewView.ScaleType.FILL_CENTER
                }
                val providerFuture = ProcessCameraProvider.getInstance(ctx)
                providerFuture.addListener({
                    try {
                        val cameraProvider = providerFuture.get()
                        val preview = Preview.Builder().build().also {
                            it.surfaceProvider = previewView.surfaceProvider
                        }
                        val analysis = ImageAnalysis.Builder()
                            .setBackpressureStrategy(ImageAnalysis.STRATEGY_KEEP_ONLY_LATEST)
                            .build()
                            .also { imageAnalysis ->
                                imageAnalysis.setAnalyzer(executor) { imageProxy ->
                                    try {
                                        if (accepted.get()) return@setAnalyzer
                                        val decoded = decodeImageProxy(imageProxy, reader) ?: return@setAnalyzer
                                        val parsed = LanDiscovery.parsePairingInput(decoded)
                                        if (parsed != null) {
                                            if (accepted.compareAndSet(false, true)) {
                                                mainExecutor.execute {
                                                    vm.handleQrPairing(decoded)
                                                }
                                            }
                                        } else {
                                            val now = System.currentTimeMillis()
                                            if (now - lastRejectedMs > 1800L) {
                                                lastRejectedMs = now
                                                mainExecutor.execute {
                                                    invalidQrMessage = "Ese QR no es un enlace de CodeDesk."
                                                }
                                            }
                                        }
                                    } finally {
                                        imageProxy.close()
                                    }
                                }
                            }
                        cameraProvider.unbindAll()
                        cameraProvider.bindToLifecycle(
                            lifecycleOwner,
                            CameraSelector.DEFAULT_BACK_CAMERA,
                            preview,
                            analysis,
                        )
                    } catch (_: Exception) {
                        cameraError = "No se pudo abrir la cámara en este dispositivo."
                    }
                }, mainExecutor)
                previewView
            },
        )

        // Centered viewfinder overlay with animated lime scan line.
        Column(
            Modifier.align(Alignment.Center).padding(horizontal = 32.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            QrViewfinderFrame(accent = DarkPalette.accent)
            Spacer(Modifier.height(22.dp))
            Surface(
                shape = RoundedCornerShape(999.dp),
                color = DarkPalette.bg.copy(alpha = 0.85f),
                border = BorderStroke(1.dp, if (invalidQrMessage != null) DarkPalette.danger.copy(alpha = 0.6f) else DarkPalette.outline),
            ) {
                Text(
                    text = cameraError ?: invalidQrMessage ?: "Apunta al código QR de CodeDesk en tu PC",
                    color = if (cameraError != null || invalidQrMessage != null) DarkPalette.danger else DarkPalette.text,
                    fontSize = 13.sp,
                    textAlign = TextAlign.Center,
                    modifier = Modifier.padding(horizontal = 16.dp, vertical = 9.dp),
                )
            }
        }

        // Bottom cancel button.
        OutlinedButton(
            onClick = { vm.navigate(AppPage.HOME) },
            modifier = Modifier
                .align(Alignment.BottomCenter)
                .padding(horizontal = 24.dp, vertical = 28.dp)
                .widthIn(max = 420.dp)
                .fillMaxWidth()
                .heightIn(min = 50.dp)
                .clip(RoundedCornerShape(12.dp))
                .background(DarkPalette.bg.copy(alpha = 0.72f))
                .border(1.dp, DarkPalette.outline, RoundedCornerShape(12.dp)),
            shape = RoundedCornerShape(12.dp),
            border = null,
        ) {
            Text("Cancelar", color = DarkPalette.text, fontSize = 16.sp, fontWeight = FontWeight.Medium)
        }
    }
}

@Composable
private fun QrViewfinderFrame(accent: Color) {
    val animationsEnabled = rememberAnimationsEnabled()
    val transition = rememberInfiniteTransition(label = "qr-scan")
    val lineY by if (animationsEnabled) {
        transition.animateFloat(
            initialValue = 0.08f,
            targetValue = 0.92f,
            animationSpec = infiniteRepeatable(
                animation = tween(durationMillis = 2000, easing = LinearEasing),
                repeatMode = RepeatMode.Reverse,
            ),
            label = "qr-line",
        )
    } else {
        remember { mutableFloatStateOf(0.5f) }
    }

    Canvas(Modifier.size(236.dp)) {
        val stroke = 3.dp.toPx()
        val corner = 28.dp.toPx()
        val w = size.width
        val h = size.height
        // Top-left
        drawLine(accent, Offset(0f, 0f), Offset(corner, 0f), stroke, cap = StrokeCap.Round)
        drawLine(accent, Offset(0f, 0f), Offset(0f, corner), stroke, cap = StrokeCap.Round)
        // Top-right
        drawLine(accent, Offset(w - corner, 0f), Offset(w, 0f), stroke, cap = StrokeCap.Round)
        drawLine(accent, Offset(w, 0f), Offset(w, corner), stroke, cap = StrokeCap.Round)
        // Bottom-left
        drawLine(accent, Offset(0f, h - corner), Offset(0f, h), stroke, cap = StrokeCap.Round)
        drawLine(accent, Offset(0f, h), Offset(corner, h), stroke, cap = StrokeCap.Round)
        // Bottom-right
        drawLine(accent, Offset(w, h - corner), Offset(w, h), stroke, cap = StrokeCap.Round)
        drawLine(accent, Offset(w - corner, h), Offset(w, h), stroke, cap = StrokeCap.Round)

        // Subtle scan line
        val y = h * lineY
        drawLine(
            color = accent.copy(alpha = 0.8f),
            start = Offset(12.dp.toPx(), y),
            end = Offset(w - 12.dp.toPx(), y),
            strokeWidth = 2.dp.toPx(),
            cap = StrokeCap.Round,
        )
    }
}
