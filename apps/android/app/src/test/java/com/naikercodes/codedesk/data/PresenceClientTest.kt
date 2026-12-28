// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only
package com.naikercodes.codedesk.data

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.BufferedReader
import java.io.InputStreamReader
import java.net.InetAddress
import java.net.ServerSocket
import kotlin.concurrent.thread

class PresenceClientTest {
    @Test
    fun validatesBaseUrlAccordingToCleartextPolicy() {
        assertEquals("https://rv.example.com", PresenceClient.validateBaseUrl(" https://rv.example.com/ ", false))
        assertEquals("http://192.168.1.10:21116", PresenceClient.validateBaseUrl("http://192.168.1.10:21116/", false))
        assertNull(PresenceClient.validateBaseUrl("http://8.8.8.8:21116", false))
        assertNull(PresenceClient.validateBaseUrl("http://rv.example.com:21116", false))
        assertEquals("http://192.168.1.10:21116", PresenceClient.validateBaseUrl("http://192.168.1.10:21116/", true))
        assertNull(PresenceClient.validateBaseUrl("https://user:pass@rv.example.com", true))
        assertNull(PresenceClient.validateBaseUrl("https://rv.example.com/path", true))
        assertNull(PresenceClient.validateBaseUrl("https://rv.example.com?x=1", true))
        assertNull(PresenceClient.validateBaseUrl("ftp://rv.example.com", true))
    }

    @Test
    fun parsesPresenceResponseStrictly() {
        val parsed = PresenceClient.parsePresenceResponse(
            """ { "online" : [ "731204556" ], "extra": 12 } """,
            listOf("731204556", "123456789"),
        )
        assertEquals(mapOf("731204556" to true, "123456789" to false), parsed)
        assertEquals(
            mapOf("731204556" to false),
            PresenceClient.parsePresenceResponse("""{"online":[]}""", listOf("731204556")),
        )
        assertNull(PresenceClient.parsePresenceResponse("{}", listOf("731204556")))
        assertNull(PresenceClient.parsePresenceResponse("""{"online":[123]}""", listOf("731204556")))
        assertNull(PresenceClient.parsePresenceResponse("""{"online":["731204556"]""", listOf("731204556")))
        assertNull(PresenceClient.parsePresenceResponse("""{"online":null}""", listOf("731204556")))
    }

    @Test
    fun postsWithContentLengthAndHandlesServerErrors() {
        ServerSocket(0, 4, InetAddress.getByName("127.0.0.1")).use { server ->
            val url = "http://127.0.0.1:${server.localPort}"
            val captured = mutableListOf<Pair<String, String>>()
            val worker = thread {
                val responses = listOf(
                    200 to """{"online":["731204556"]}""",
                    429 to """{"error":"rate limit"}""",
                )
                for ((status, respBody) in responses) {
                    server.accept().use { socket ->
                        val reader = BufferedReader(InputStreamReader(socket.getInputStream(), Charsets.UTF_8))
                        val requestLine = reader.readLine().orEmpty()
                        var contentLength = 0
                        while (true) {
                            val line = reader.readLine() ?: break
                            if (line.isEmpty()) break
                            if (line.lowercase().startsWith("content-length:")) {
                                contentLength = line.substringAfter(':').trim().toInt()
                            }
                        }
                        val buf = CharArray(contentLength)
                        var read = 0
                        while (read < contentLength) {
                            val n = reader.read(buf, read, contentLength - read)
                            if (n <= 0) break
                            read += n
                        }
                        captured.add(requestLine to String(buf, 0, read))
                        val out = socket.getOutputStream()
                        val bytes = respBody.toByteArray(Charsets.UTF_8)
                        out.write(
                            "HTTP/1.1 $status Test\r\nContent-Type: application/json\r\nContent-Length: ${bytes.size}\r\nConnection: close\r\n\r\n"
                                .toByteArray(Charsets.UTF_8),
                        )
                        out.write(bytes)
                        out.flush()
                    }
                }
            }

            val ok = PresenceClient.checkPresence(url, listOf("731204556", "123456789", "000000000"), allowCleartext = true)
            assertNotNull(ok)
            assertEquals(mapOf("731204556" to true, "123456789" to false), ok)

            val rateLimited = PresenceClient.checkPresence(url, listOf("731204556"), allowCleartext = true)
            assertNull(rateLimited)

            worker.join(3000)
            assertEquals(2, captured.size)
            assertTrue(captured[0].first.startsWith("POST /v1/presence "))
            assertEquals("""{"ids":["731204556","123456789"]}""", captured[0].second)
        }
    }
}
