// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only
package com.naikercodes.codedesk.session

import android.media.MediaCodec
import android.media.MediaFormat
import android.view.Surface
import com.naikercodes.codedesk.core.MobileVideoFrame
import java.util.concurrent.atomic.AtomicBoolean

/**
 * Hardware-accelerated H.264 Annex-B decoder rendering directly into a SurfaceView Surface.
 * Never copies decoded pixels through Kotlin/CPU memory.
 */
class VideoDecoder(
    private val surface: Surface,
    private val onRequestKeyframe: () -> Unit,
    private val onDimensions: (Int, Int) -> Unit,
) {
    private var codec: MediaCodec? = null
    private var configuredWidth = 0
    private var configuredHeight = 0
    private var waitingForKeyframe = true
    private val released = AtomicBoolean(false)
    private val bufferInfo = MediaCodec.BufferInfo()

    fun decode(frame: MobileVideoFrame) {
        if (released.get() || !surface.isValid || frame.payload.isEmpty()) return
        val w = frame.width.toInt()
        val h = frame.height.toInt()
        if (w < 2 || h < 2) return

        if (codec == null || w != configuredWidth || h != configuredHeight) {
            if (!frame.keyframe) {
                if (waitingForKeyframe) return
                waitingForKeyframe = true
                onRequestKeyframe()
                return
            }
            if (!configure(w, h)) return
        }
        if (waitingForKeyframe) {
            if (!frame.keyframe) return
            waitingForKeyframe = false
        }

        val active = codec ?: return
        try {
            val inputIndex = active.dequeueInputBuffer(8_000L)
            if (inputIndex >= 0) {
                val buffer = active.getInputBuffer(inputIndex)
                if (buffer != null && buffer.capacity() >= frame.payload.size) {
                    buffer.clear()
                    buffer.put(frame.payload)
                    val flags = if (frame.keyframe) MediaCodec.BUFFER_FLAG_KEY_FRAME else 0
                    active.queueInputBuffer(
                        inputIndex,
                        0,
                        frame.payload.size,
                        frame.timestampMs.toLong() * 1000L,
                        flags,
                    )
                } else {
                    active.queueInputBuffer(inputIndex, 0, 0, 0L, 0)
                    onRequestKeyframe()
                }
            }
            drainOutput(active)
        } catch (_: IllegalStateException) {
            resetForKeyframe()
        } catch (_: MediaCodec.CodecException) {
            resetForKeyframe()
        }
    }

    private fun configure(width: Int, height: Int): Boolean {
        releaseCodecOnly()
        return try {
            val format = MediaFormat.createVideoFormat(MediaFormat.MIMETYPE_VIDEO_AVC, width, height).apply {
                if (android.os.Build.VERSION.SDK_INT >= android.os.Build.VERSION_CODES.R) {
                    setInteger(MediaFormat.KEY_LOW_LATENCY, 1)
                }
            }
            val instance = MediaCodec.createDecoderByType(MediaFormat.MIMETYPE_VIDEO_AVC)
            instance.configure(format, surface, null, 0)
            instance.start()
            codec = instance
            configuredWidth = width
            configuredHeight = height
            waitingForKeyframe = false
            onDimensions(width, height)
            true
        } catch (_: Throwable) {
            // Fallback if vendor decoder rejects KEY_LOW_LATENCY on older devices.
            try {
                val format = MediaFormat.createVideoFormat(MediaFormat.MIMETYPE_VIDEO_AVC, width, height)
                val instance = MediaCodec.createDecoderByType(MediaFormat.MIMETYPE_VIDEO_AVC)
                instance.configure(format, surface, null, 0)
                instance.start()
                codec = instance
                configuredWidth = width
                configuredHeight = height
                waitingForKeyframe = false
                onDimensions(width, height)
                true
            } catch (_: Throwable) {
                releaseCodecOnly()
                waitingForKeyframe = true
                false
            }
        }
    }

    private fun drainOutput(active: MediaCodec) {
        while (true) {
            val outIndex = active.dequeueOutputBuffer(bufferInfo, 0L)
            when {
                outIndex >= 0 -> active.releaseOutputBuffer(outIndex, true)
                outIndex == MediaCodec.INFO_OUTPUT_FORMAT_CHANGED -> {
                    val fmt = active.outputFormat
                    val w = if (fmt.containsKey(MediaFormat.KEY_WIDTH)) fmt.getInteger(MediaFormat.KEY_WIDTH) else configuredWidth
                    val h = if (fmt.containsKey(MediaFormat.KEY_HEIGHT)) fmt.getInteger(MediaFormat.KEY_HEIGHT) else configuredHeight
                    if (w > 0 && h > 0) onDimensions(w, h)
                }
                else -> return
            }
        }
    }

    private fun resetForKeyframe() {
        releaseCodecOnly()
        configuredWidth = 0
        configuredHeight = 0
        waitingForKeyframe = true
        onRequestKeyframe()
    }

    private fun releaseCodecOnly() {
        val existing = codec ?: return
        codec = null
        runCatching { existing.stop() }
        runCatching { existing.release() }
    }

    fun release() {
        if (released.compareAndSet(false, true)) {
            releaseCodecOnly()
        }
    }
}
