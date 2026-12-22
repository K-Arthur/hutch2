package com.hutch.pushproof.push

import android.content.Context
import android.util.Base64
import com.hutch.pushproof.secure.SecureCredentialStore
import org.json.JSONObject
import java.security.KeyFactory
import java.security.KeyPairGenerator
import java.security.PrivateKey
import java.security.SecureRandom
import java.security.interfaces.ECPublicKey
import java.security.spec.ECGenParameterSpec
import java.security.spec.PKCS8EncodedKeySpec
import java.security.spec.X509EncodedKeySpec
import javax.crypto.Cipher
import javax.crypto.KeyAgreement
import javax.crypto.Mac
import javax.crypto.spec.GCMParameterSpec
import javax.crypto.spec.SecretKeySpec

/**
 * Per-device P-256 key material and RFC 8291 aes128gcm decryption.
 *
 * The private key is wrapped by the S3.3 Keystore AES-GCM key in a credential
 * slot; it never leaves the device or crosses to the webview. The auth secret
 * is a second slot. Decryption failure returns null so the FCM service can
 * show only the generic fallback notification.
 */
object RelayCrypto {
    private const val PRIVATE_SLOT = "relay_p256_private"
    private const val PUBLIC_SLOT = "relay_p256_public"
    private const val SECRET_SLOT = "relay_auth_secret"
    private const val RECORD_SIZE = 4096
    private const val HEADER_LEN = 86
    private const val PUBLIC_LEN = 65
    private val FIXED_SIZES = setOf(512, 1024, 2048)
    private val SPKI_PREFIX = byteArrayOf(
        0x30, 0x59, 0x30, 0x13, 0x06, 0x07, 0x2a, 0x86.toByte(), 0x48, 0xce.toByte(),
        0x3d, 0x02, 0x01, 0x06, 0x08, 0x2a, 0x86.toByte(), 0x48, 0xce.toByte(),
        0x3d, 0x03, 0x01, 0x07, 0x03, 0x42, 0x00,
    )

    data class Payload(
        val state: String,
        val pending: Int,
        val issuedAt: String,
    )

    @Synchronized
    fun publicKeyHex(context: Context): String {
        val stored = SecureCredentialStore.get(context, PUBLIC_SLOT)
        if (stored != null && stored.length == PUBLIC_LEN * 2) return stored
        val pair = KeyPairGenerator.getInstance("EC").apply {
            initialize(ECGenParameterSpec("secp256r1"))
        }.generateKeyPair()
        val public = uncompressed(pair.public as ECPublicKey)
        val private = Base64.encodeToString(pair.private.encoded, Base64.NO_WRAP)
        SecureCredentialStore.put(context, PRIVATE_SLOT, private)
        val hex = hex(public)
        SecureCredentialStore.put(context, PUBLIC_SLOT, hex)
        return hex
    }

    @Synchronized
    fun authSecretHex(context: Context): String {
        val stored = SecureCredentialStore.get(context, SECRET_SLOT)
        if (stored != null && stored.length == 32) return stored
        val bytes = ByteArray(16)
        SecureRandom().nextBytes(bytes)
        val hex = hex(bytes)
        SecureCredentialStore.put(context, SECRET_SLOT, hex)
        return hex
    }

    fun clear(context: Context) {
        SecureCredentialStore.delete(context, PRIVATE_SLOT)
        SecureCredentialStore.delete(context, PUBLIC_SLOT)
        SecureCredentialStore.delete(context, SECRET_SLOT)
    }

    /** Decrypt one aes128gcm record and parse the content-free S3.6 shape. */
    fun decryptPayload(context: Context, encoded: String): Payload? {
        val plaintext = try {
            decrypt(context, encoded)
        } catch (error: Exception) {
            null
        } ?: return null
        return try {
            val json = JSONObject(String(plaintext, Charsets.UTF_8))
            if (json.optInt("v", 0) != 1) return null
            val state = json.optString("state", "")
            if (state != "needs_you" && state != "working" && state != "idle") return null
            val counts = json.getJSONObject("counts")
            val times = json.getJSONObject("times")
            val pending = counts.getInt("pending")
            if (pending < 0) return null
            Payload(state, pending, times.optString("issued_at", ""))
        } catch (error: Exception) {
            null
        }
    }

    private fun decrypt(context: Context, encoded: String): ByteArray {
        val record = Base64.decode(encoded, Base64.URL_SAFE or Base64.NO_WRAP or Base64.NO_PADDING)
        if (record.size <= HEADER_LEN + 16) throw IllegalArgumentException("short record")
        val salt = record.copyOfRange(0, 16)
        val rs = ((record[16].toInt() and 0xff) shl 24) or
            ((record[17].toInt() and 0xff) shl 16) or
            ((record[18].toInt() and 0xff) shl 8) or
            (record[19].toInt() and 0xff)
        if (rs != RECORD_SIZE) throw IllegalArgumentException("unsupported record size")
        if ((record[20].toInt() and 0xff) != PUBLIC_LEN) throw IllegalArgumentException("bad key id")
        val asPublic = record.copyOfRange(21, HEADER_LEN)
        val ciphertext = record.copyOfRange(HEADER_LEN, record.size)
        val privateKey = privateKey(context)
        val publicHex = publicKeyHex(context)
        val uaPublic = hexDecode(publicHex)
        val shared = ecdh(privateKey, asPublic)
        val secret = hexDecode(authSecretHex(context))
        val keyInfo = "WebPush: info\u0000".toByteArray(Charsets.UTF_8) + uaPublic + asPublic
        val ikm = hkdf(secret, shared, keyInfo, 32)
        val cek = hkdf(salt, ikm, "Content-Encoding: aes128gcm\u0000".toByteArray(Charsets.UTF_8), 16)
        val nonce = hkdf(salt, ikm, "Content-Encoding: nonce\u0000".toByteArray(Charsets.UTF_8), 12)
        val cipher = Cipher.getInstance("AES/GCM/NoPadding")
        cipher.init(Cipher.DECRYPT_MODE, SecretKeySpec(cek, "AES"), GCMParameterSpec(128, nonce))
        val padded = cipher.doFinal(ciphertext)
        return unpad(padded)
    }

    private fun privateKey(context: Context): PrivateKey {
        val encoded = SecureCredentialStore.get(context, PRIVATE_SLOT)
            ?: throw IllegalStateException("no relay key")
        val bytes = Base64.decode(encoded, Base64.NO_WRAP)
        return KeyFactory.getInstance("EC").generatePrivate(PKCS8EncodedKeySpec(bytes))
    }

    private fun ecdh(privateKey: PrivateKey, asPublic: ByteArray): ByteArray {
        val spki = SPKI_PREFIX + asPublic
        val publicKey = KeyFactory.getInstance("EC").generatePublic(X509EncodedKeySpec(spki))
        val agreement = KeyAgreement.getInstance("ECDH")
        agreement.init(privateKey)
        agreement.doPhase(publicKey, true)
        return agreement.generateSecret()
    }

    private fun hkdf(salt: ByteArray, ikm: ByteArray, info: ByteArray, length: Int): ByteArray {
        val mac = Mac.getInstance("HmacSHA256")
        mac.init(SecretKeySpec(salt, "HmacSHA256"))
        val prk = mac.doFinal(ikm)
        mac.init(SecretKeySpec(prk, "HmacSHA256"))
        val out = ByteArray(length)
        var previous = ByteArray(0)
        var offset = 0
        var counter = 1
        while (offset < length) {
            mac.reset()
            mac.update(previous)
            mac.update(info)
            mac.update(counter.toByte())
            previous = mac.doFinal()
            val take = minOf(previous.size, length - offset)
            System.arraycopy(previous, 0, out, offset, take)
            offset += take
            counter++
        }
        return out
    }

    private fun unpad(padded: ByteArray): ByteArray {
        if (padded.size !in FIXED_SIZES) throw IllegalArgumentException("bad body size")
        var index = padded.size - 1
        while (index >= 0 && padded[index].toInt() == 0) index--
        if (index < 0 || padded[index].toInt() != 0x02) throw IllegalArgumentException("bad padding")
        return padded.copyOfRange(0, index)
    }

    private fun uncompressed(key: ECPublicKey): ByteArray {
        val out = ByteArray(PUBLIC_LEN)
        out[0] = 0x04
        copyCoordinate(key.w.affineX.toByteArray(), out, 1)
        copyCoordinate(key.w.affineY.toByteArray(), out, 33)
        return out
    }

    private fun copyCoordinate(value: ByteArray, out: ByteArray, offset: Int) {
        val source = if (value.size > 32) value.copyOfRange(value.size - 32, value.size) else value
        System.arraycopy(source, 0, out, offset + (32 - source.size), source.size)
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

    private fun hexDecode(text: String): ByteArray {
        if (text.length % 2 != 0) throw IllegalArgumentException("bad hex")
        return ByteArray(text.length / 2) { index ->
            text.substring(index * 2, index * 2 + 2).toInt(16).toByte()
        }
    }
}
