package com.hutch.pushproof.push

import android.content.Context
import android.util.Base64
import java.security.KeyFactory
import java.security.KeyPairGenerator
import java.security.PrivateKey
import java.security.Signature
import java.security.spec.PKCS8EncodedKeySpec

/**
 * The interim Ed25519 device key seam for the proof app (S3.2).
 *
 * The keypair is generated on the phone with the platform Ed25519 provider and
 * stored app-privately through BridgeConfig; the private key never leaves the
 * phone, the webview or a log. S3.3 replaces the load/store calls in this
 * object with Hutch's own Keychain and Keystore plugin, leaving the canonical
 * message and signing protocol unchanged.
 */
object DeviceKey {
    private const val ALGORITHM = "Ed25519"
    private val SPKI_PREFIX = byteArrayOf(
        0x30, 0x2a, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x03, 0x21, 0x00,
    )

    private data class Stored(val privateKey: PrivateKey, val publicHex: String)

    /** Return the public key as 64 lowercase hex characters, creating it once. */
    @Synchronized
    fun publicKeyHex(context: Context): String = loadOrCreate(context).publicHex

    /** Sign a canonical UTF-8 message and return 128 lowercase hex characters. */
    @Synchronized
    fun sign(context: Context, message: String): String {
        val stored = loadOrCreate(context)
        val signer = Signature.getInstance(ALGORITHM)
        signer.initSign(stored.privateKey)
        signer.update(message.toByteArray(Charsets.UTF_8))
        return hex(signer.sign())
    }

    private fun loadOrCreate(context: Context): Stored {
        val storedPrivate = BridgeConfig.devicePrivateKey(context)
        val storedPublic = BridgeConfig.devicePublicKey(context)
        if (storedPrivate != null && storedPublic != null) {
            val bytes = Base64.decode(storedPrivate, Base64.NO_WRAP)
            val key = KeyFactory.getInstance(ALGORITHM)
                .generatePrivate(PKCS8EncodedKeySpec(bytes))
            return Stored(key, storedPublic)
        }
        val generator = KeyPairGenerator.getInstance(ALGORITHM)
        val pair = generator.generateKeyPair()
        val rawPublic = extractRawPublic(pair.public.encoded)
        val publicHex = hex(rawPublic)
        val privateBase64 = Base64.encodeToString(pair.private.encoded, Base64.NO_WRAP)
        BridgeConfig.storeDeviceKey(context, privateBase64, publicHex)
        return Stored(pair.private, publicHex)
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
