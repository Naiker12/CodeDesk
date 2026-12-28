// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only
package com.naikercodes.codedesk.ui

import androidx.compose.ui.text.AnnotatedString
import org.junit.Assert.*
import org.junit.Test

class DeviceIdTransformationTest {
    @Test fun cursorMappingsStayValidForEveryPartialId() {
        for (length in 0..9) {
            val raw = "731204556".take(length)
            val result = DeviceIdTransformation.filter(AnnotatedString(raw))
            assertEquals(raw, result.text.text.replace(" ", ""))
            for (offset in 0..length) {
                val visual = result.offsetMapping.originalToTransformed(offset)
                assertTrue(visual in 0..result.text.length)
                assertEquals(offset, result.offsetMapping.transformedToOriginal(visual))
            }
            for (offset in 0..result.text.length) {
                assertTrue(result.offsetMapping.transformedToOriginal(offset) in 0..length)
            }
        }
        assertEquals("731 204 556", formatId("731204556"))
    }
}
