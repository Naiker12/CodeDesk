// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only
package com.naikercodes.codedesk.data

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import java.security.KeyStore
import java.security.SecureRandom
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/** Ed25519 seed encrypted by a non-exportable AES key in Android Keystore.
 * No plaintext seed, OTP or password is persisted. Backup is disabled in manifest. */
class DeviceIdentity(context: Context) {
    private val preferences = context.getSharedPreferences("identity", Context.MODE_PRIVATE)

    @Synchronized fun loadOrCreate(): ByteArray {
        val store = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        val saved = preferences.getString("encrypted", null)
        val key = if (store.containsAlias(ALIAS)) store.getKey(ALIAS, null) as SecretKey else {
            check(saved == null) { "La identidad guardada no puede descifrarse" }
            KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore").apply {
                init(KeyGenParameterSpec.Builder(ALIAS, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
                    .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                    .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE).build())
            }.generateKey()
        }
        if (saved != null) {
            val iv = Base64.decode(requireNotNull(preferences.getString("iv", null)), Base64.NO_WRAP)
            return Cipher.getInstance("AES/GCM/NoPadding").run {
                init(Cipher.DECRYPT_MODE, key, GCMParameterSpec(128, iv))
                doFinal(Base64.decode(saved, Base64.NO_WRAP)).also { check(it.size == 32) }
            }
        }
        val seed = ByteArray(32).also { SecureRandom().nextBytes(it) }
        try {
            val cipher = Cipher.getInstance("AES/GCM/NoPadding").apply { init(Cipher.ENCRYPT_MODE, key) }
            val encrypted = cipher.doFinal(seed)
            check(preferences.edit().putString("iv", Base64.encodeToString(cipher.iv, Base64.NO_WRAP))
                .putString("encrypted", Base64.encodeToString(encrypted, Base64.NO_WRAP)).commit())
            return seed
        } catch (error: Exception) { seed.fill(0); throw error }
    }
    private companion object { const val ALIAS = "codedesk.device-identity.v1" }
}
