// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only
package com.naikercodes.codedesk.data

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class LanDiscoveryTest {
    @Test
    fun classifiesPrivateAndLoopbackHosts() {
        assertTrue(LanDiscovery.isPrivateIpv4Host("http://192.168.1.212:21116"))
        assertTrue(LanDiscovery.isPrivateIpv4Host("http://10.0.0.5:21116"))
        assertTrue(LanDiscovery.isPrivateIpv4Host("http://172.16.4.8:21116"))
        assertFalse(LanDiscovery.isPrivateIpv4Host("http://172.32.0.1:21116"))
        assertFalse(LanDiscovery.isPrivateIpv4Host("http://8.8.8.8:21116"))
        assertTrue(LanDiscovery.isLoopbackHost("http://127.0.0.1:21116"))
        assertTrue(LanDiscovery.isLoopbackHost("http://localhost:21116"))
        assertFalse(LanDiscovery.isLoopbackHost("http://192.168.1.212:21116"))
    }

    @Test
    fun enforcesHttpsForPublicAndAllowsHttpForPrivateLan() {
        assertTrue(LanDiscovery.isAllowedServerUrl("https://codedesk.example.com", debugBuild = false))
        assertTrue(LanDiscovery.isAllowedServerUrl("http://192.168.1.212:21116", debugBuild = false))
        assertFalse(LanDiscovery.isAllowedServerUrl("http://8.8.8.8:21116", debugBuild = false))
        assertFalse(LanDiscovery.isAllowedServerUrl("http://codedesk.example.com", debugBuild = false))
        assertTrue(LanDiscovery.isAllowedServerUrl("http://127.0.0.1:21116", debugBuild = true))
    }

    @Test
    fun parsesPairingLinksAndRejectsUnsafeInputs() {
        val parsed = LanDiscovery.parsePairingInput(
            "codedesk://server?url=http%3A%2F%2F192.168.1.212%3A21116&id=731204556",
        )
        assertEquals(PairingLink("http://192.168.1.212:21116", "731204556"), parsed)
        assertEquals(
            PairingLink("https://codedesk.example.com", null),
            LanDiscovery.parsePairingInput("https://codedesk.example.com/"),
        )
        assertNull(LanDiscovery.parsePairingInput("codedesk://server?url=file:///etc/passwd"))
        assertNull(LanDiscovery.parsePairingInput("http://user:pass@192.168.1.212:21116"))
        assertNull(LanDiscovery.parsePairingInput("http://192.168.1.212:21116/subpath"))
    }

    @Test
    fun parsesDiscoveryReplyAndRejectsPublicOrBadPackets() {
        val ok = LanDiscovery.parseDiscoveryPacket(
            """{"v":1,"name":"Mi PC","id":"731204556","url":"http://192.168.1.212:21116","relay":true}""",
        )
        assertNotNull(ok)
        assertEquals("Mi PC", ok!!.name)
        assertEquals("731204556", ok.id)
        assertEquals("http://192.168.1.212:21116", ok.url)
        assertTrue(ok.relay)

        assertNull(
            LanDiscovery.parseDiscoveryPacket(
                """{"v":1,"name":"Bad","id":"731204556","url":"http://8.8.8.8:21116","relay":false}""",
            ),
        )
        assertNull(
            LanDiscovery.parseDiscoveryPacket(
                """{"v":2,"name":"Old","id":"731204556","url":"http://192.168.1.212:21116","relay":false}""",
            ),
        )
    }
}
