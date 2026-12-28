// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only
package com.naikercodes.codedesk.ui

import com.google.zxing.BarcodeFormat
import com.google.zxing.qrcode.QRCodeWriter
import com.naikercodes.codedesk.data.LanDiscovery
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Test

class QrScannerTest {
    @Test
    fun decodesCodeDeskPairingQrWithRowStridePadding() {
        val payload = "codedesk://server?url=http%3A%2F%2F192.168.1.212%3A21116&id=731204556"
        val scale = 4
        val quiet = 4
        val matrix = QRCodeWriter().encode(payload, BarcodeFormat.QR_CODE, 29, 29)
        val width = (matrix.width + quiet * 2) * scale
        val height = (matrix.height + quiet * 2) * scale
        val rowStride = width + 16
        val yPlane = ByteArray(rowStride * height) { 255.toByte() }
        for (my in 0 until matrix.height) {
            for (mx in 0 until matrix.width) {
                val value = if (matrix.get(mx, my)) 0.toByte() else 255.toByte()
                for (sy in 0 until scale) {
                    val y = (my + quiet) * scale + sy
                    for (sx in 0 until scale) {
                        val x = (mx + quiet) * scale + sx
                        yPlane[y * rowStride + x] = value
                    }
                }
            }
        }

        val decoded = decodeQrYuvPlane(yPlane, width, height, rowStride = rowStride, pixelStride = 1)
        assertEquals(payload, decoded)

        val pairing = LanDiscovery.parsePairingInput(requireNotNull(decoded))
        assertNotNull(pairing)
        assertEquals("http://192.168.1.212:21116", pairing?.url)
        assertEquals("731204556", pairing?.id)
    }

    @Test
    fun returnsNullForBlankOrInvalidFrames() {
        assertNull(decodeQrYuvPlane(ByteArray(0), 0, 0))
        assertNull(decodeQrYuvPlane(ByteArray(100) { 200.toByte() }, 10, 10))
    }
}
