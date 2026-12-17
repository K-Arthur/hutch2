package com.hutch.pushproof.secure

import android.content.Context
import android.content.SharedPreferences

/**
 * Opaque credential slots backed by Android Keystore encryption.
 *
 * Values are encrypted with the non-exportable Keystore AES-GCM key before
 * they reach SharedPreferences and are never logged. Slots are bounded names
 * so a caller cannot address arbitrary storage; the surface is prepared for
 * the S4.1 relay credentials and is used now for the S3.1b channel token.
 */
object SecureCredentialStore {
    private const val PREFS = "hutch_secure_storage"
    private const val PREFIX = "credential:"
    private const val MAX_BYTES = 4096
    private val SLOT = Regex("[a-z0-9_-]{1,64}")

    fun isValidSlot(value: String): Boolean = SLOT.matches(value)

    private fun prefs(context: Context): SharedPreferences =
        context.applicationContext.getSharedPreferences(PREFS, Context.MODE_PRIVATE)

    private fun key(slot: String): String = PREFIX + slot

    private fun aad(slot: String): String = "credential:$slot"

    fun put(context: Context, slot: String, value: String) {
        require(isValidSlot(slot)) { "the credential slot is malformed" }
        val bytes = value.toByteArray(Charsets.UTF_8)
        require(bytes.isNotEmpty() && bytes.size <= MAX_BYTES) {
            "the credential value is malformed"
        }
        require(!value.contains('\u0000')) { "the credential value is malformed" }
        val wrapped = KeystoreCipher.encrypt(aad(slot), bytes)
        prefs(context).edit().putString(key(slot), wrapped).apply()
    }

    fun get(context: Context, slot: String): String? {
        require(isValidSlot(slot)) { "the credential slot is malformed" }
        val wrapped = prefs(context).getString(key(slot), null) ?: return null
        return String(KeystoreCipher.decrypt(aad(slot), wrapped), Charsets.UTF_8)
    }

    fun delete(context: Context, slot: String): Boolean {
        require(isValidSlot(slot)) { "the credential slot is malformed" }
        val prefs = prefs(context)
        val existed = prefs.contains(key(slot))
        prefs.edit().remove(key(slot)).apply()
        return existed
    }
}
