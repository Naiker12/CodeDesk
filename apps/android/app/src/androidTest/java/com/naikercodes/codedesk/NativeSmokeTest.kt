// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only
package com.naikercodes.codedesk

import androidx.test.core.app.ApplicationProvider
import androidx.test.ext.junit.runners.AndroidJUnit4
import com.naikercodes.codedesk.core.*
import com.naikercodes.codedesk.data.DeviceIdentity
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith

@RunWith(AndroidJUnit4::class)
class NativeSmokeTest {
    @Test fun loadsArm64FfiAndRestoresKeystoreIdentity() {
        val application = ApplicationProvider.getApplicationContext<CodeDeskApplication>()
        assertNull(application.nativeError)
        assertEquals("android", coreBuildInfo().operatingSystem)
        assertEquals("aarch64", coreBuildInfo().architecture)
        assertEquals("731204556", normalizeConnectionTarget("731 204 556", "http://192.168.1.10:21116").deviceId)
        val first = DeviceIdentity(application).loadOrCreate()
        val second = DeviceIdentity(application).loadOrCreate()
        try { assertEquals(32, first.size); assertArrayEquals(first, second) }
        finally { first.fill(0); second.fill(0) }
    }
}
