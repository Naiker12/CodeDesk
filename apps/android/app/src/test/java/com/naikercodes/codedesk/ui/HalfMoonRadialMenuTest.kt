// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only
package com.naikercodes.codedesk.ui

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import kotlin.math.hypot

class HalfMoonRadialMenuTest {
    @Test
    fun radialArcOffsetsStayOnLeftAndNeverOverlap() {
        val radius = 114f
        val three = radialArcOffsets(3, radius)
        assertEquals(3, three.size)
        three.forEach { offset ->
            assertTrue("Expected left-side arc dx < 0, got ${offset.dx}", offset.dx < 0f)
        }
        assertTrue("First node should be above center", three[0].dy < -50f)
        assertEquals(0f, three[1].dy, 0.5f)
        assertTrue("Third node should be below center", three[2].dy > 50f)
        for (i in three.indices) {
            for (j in i + 1 until three.size) {
                val dist = hypot((three[i].dx - three[j].dx).toDouble(), (three[i].dy - three[j].dy).toDouble())
                assertTrue("Nodes $i and $j are too close: $dist", dist >= 80.0)
            }
        }

        val two = radialArcOffsets(2, radius)
        assertEquals(2, two.size)
        assertEquals(-two[0].dy, two[1].dy, 0.5f)

        val one = radialArcOffsets(1, radius)
        assertEquals(listOf(ArcOffset(-radius, 0f)), one)
        assertTrue(radialArcOffsets(0, radius).isEmpty())
    }

    @Test
    fun clampAnchorAndCyclePageStayInBounds() {
        assertEquals(140f, clampAnchorCenterY(10f, 800f, 140f), 0.1f)
        assertEquals(660f, clampAnchorCenterY(790f, 800f, 140f), 0.1f)
        assertEquals(400f, clampAnchorCenterY(400f, 800f, 140f), 0.1f)
        assertEquals(120f, clampAnchorCenterY(50f, 240f, 160f), 0.1f)

        assertEquals(1, nextCyclePage(0, 3))
        assertEquals(2, nextCyclePage(1, 3))
        assertEquals(0, nextCyclePage(2, 3))
        assertEquals(0, nextCyclePage(0, 1))
    }
}
