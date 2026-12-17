package com.hutch.pushproof.secure

import android.content.Context
import android.content.SharedPreferences
import android.util.Base64
import java.security.KeyFactory
import java.security.KeyPairGenerator
import java.security.PrivateKey
import java.security.Signature
import java.security.spec.PKCS8EncodedKeySpec

/**
 * The Keystore-backed Ed25519 device key store for S3.3.
 *
 * Device key material is wrapped by the non-exportable Android Keystore key
 * before it is stored app-privately. On first use after the upgrade the
 * interim S3.2 SharedPreferences key is imported under the Keystore wrapping
 * key and the plaintext prefs entry is removed, preserving the live pairing
 * without a re-pair. Public helpers expose only the public key hex and
 * signatures; no export path exists.
 */
object DeviceKeyStore {
    private const val LEGACY_PREFS = "hutch_push_bridge"
    private const val LEGACY_PRIVATE_KEY = "device_private_key"
    private const val LEGACY_PUBLIC_KEY = "device_public_key"
    private const val SECURE_PREFS = "hutch_secure_storage"
    private const val WRAPPED_KEY = "device_private_wrapped"
    private const val PUBLIC_KEY = "device_public_hex"
    private const val DEVICE_AAD = "hutch-device-key-v1"
    private const val ALGORITHM = "Ed25519"
    private val SPKI_PREFIX = byteArrayOf(
        0x30, 0x2a, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x03, 0x21, 0x00,
    )

    private data class Stored(val privateKey: PrivateKey, val publicHex: String)

    /** Return the public key as 64 lowercase hex characters, creating it once. */
    @Synchronized
    fun publicKeyHex(context: Context): String = loadOrCreate(context).publicHex

    /** Sign one canonical approval message after parsing and validating it. */
    @Synchronized
    fun signCanonical(context: Context, message: String): String {
        val fields = ApprovalMessage.parse(message)
            ?: throw IllegalArgumentException("refusing to sign a non-canonical approval message")
        return signApproval(context, fields[0], fields[1], fields[2], fields[3], fields[4])
    }

    /** Build the canonical message from fields, sign it, and return hex. */
    @Synchronized
    fun signApproval(
        context: Context,
        approvalId: String,
        decision: String,
        deviceId: String,
        timestamp: String,
        nonce: String,
    ): String {
        val message = ApprovalMessage.build(approvalId, decision, deviceId, timestamp, nonce)
        val stored = loadOrCreate(context)
        val signer = Signature.getInstance(ALGORITHM)
        signer.initSign(stored.privateKey)
        signer.update(message.toByteArray(Charsets.UTF_8))
        return hex(signer.sign())
    }

    private fun securePrefs(context: Context): SharedPreferences =
        context.applicationContext.getSharedPreferences(SECURE_PREFS, Context.MODE_PRIVATE)

    private fun legacyPrefs(context: Context): SharedPreferences =
        context.applicationContext.getSharedPreferences(LEGACY_PREFS, Context.MODE_PRIVATE)

    private fun loadOrCreate(context: Context): Stored {
        val secure = securePrefs(context)
        migrateLegacy(context, secure)
        val wrapped = secure.getString(WRAPPED_KEY, null)
        val publicHex = secure.getString(PUBLIC_KEY, null)
        if (wrapped != null && publicHex != null) {
            return Stored(unwrap(wrapped), publicHex)
        }
        val pair = KeyPairGenerator.getInstance(ALGORITHM).generateKeyPair()
        val publicKey = hex(extractRawPublic(pair.public.encoded))
        storeEncodedKey(secure, pair.private.encoded, publicKey)
        return Stored(pair.private, publicKey)
    }

    private fun migrateLegacy(context: Context, secure: SharedPreferences) {
        val legacy = legacyPrefs(context)
        val oldPrivate = legacy.getString(LEGACY_PRIVATE_KEY, null)?.takeIf { it.isNotBlank() }
        val oldPublic = legacy.getString(LEGACY_PUBLIC_KEY, null)?.takeIf { it.isNotBlank() }
        if (oldPrivate == null && oldPublic == null) return
        if (oldPrivate != null && oldPublic != null && secure.getString(WRAPPED_KEY, null) == null) {
            val raw = Base64.decode(oldPrivate, Base64.NO_WRAP)
            storeEncodedKey(secure, raw, oldPublic)
            raw.fill(0)
        }
        legacy.edit().remove(LEGACY_PRIVATE_KEY).remove(LEGACY_PUBLIC_KEY).commit()
    }

    private fun storeEncodedKey(secure: SharedPreferences, privateBytes: ByteArray, publicHex: String) {
        val wrapped = KeystoreCipher.encrypt(DEVICE_AAD, privateBytes)
        secure.edit()
            .putString(WRAPPED_KEY, wrapped)
            .putString(PUBLIC_KEY, publicHex)
            .commit()
    }

    private fun unwrap(encoded: String): PrivateKey {
        val bytes = KeystoreCipher.decrypt(DEVICE_AAD, encoded)
        return try {
            val spec = PKCS8EncodedKeySpec(bytes.clone())
            KeyFactory.getInstance(ALGORITHM).generatePrivate(spec)
        } finally {
            bytes.fill(0)
        }
    }

    private fun extractRawPublic(encoded: ByteArray): ByteArray {
        if (encoded.size != SPKI_PREFIX.size + 32) {
            throw IllegalStateException("unexpected Ed25519 public key encoding")
        }
        for (index in SPKI_PREFIX.indices) {
            if (encoded[index] != SPKI_PREFIX[index]) {
                throw IllegalStateException("unexpected Ed25519 public key header")
            }
        }
        return encoded.copyOfRange(SPKI_PREFIX.size, encoded.size)
    }

    private fun hex(bytes: ByteArray): String {
        val digits = "0123456789abcdef"
        val out = StringBuilder(bytes.size * 2)
        for (byte in bytes) {
            val value = byte.toInt() and 0xff
            out.append(digits[value ushr 4])
            out.append(digits[value and 0x0f])
        }
        return out.toString()
    }
}
