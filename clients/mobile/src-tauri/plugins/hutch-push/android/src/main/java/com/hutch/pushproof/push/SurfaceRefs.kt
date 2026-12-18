package com.hutch.pushproof.push

import android.content.Context
import android.util.Base64
import com.hutch.pushproof.secure.SecureCredentialStore
import java.security.SecureRandom
import javax.crypto.Mac
import javax.crypto.spec.SecretKeySpec

/**
 * HMAC-keyed ids for notifications, the widget and the Live Activity.
 *
 * The 256-bit key lives in S3.3 secure storage in its own encrypted credential
 * slot, never leaves native code and is deleted on unpair. Only the opaque
 * `hrun_`/`hapv_` references reach a surface snapshot or an OS intent extra.
 */
object SurfaceRefs {
    private const val KEY_SLOT = "surface_hmac_key"
    private const val DOMAIN = "hutch-surface-v1"
    private const val KEY_BYTES = 32
    private val REF = Regex("(hrun|hapv)_[0-9a-f]{64}")

    fun isReference(value: String): Boolean = REF.matches(value)

    fun kindForPrefix(value: String): String? = when {
        value.startsWith("hrun_") && REF.matches(value) -> "run"
        value.startsWith("hapv_") && REF.matches(value) -> "approval"
        else -> null
    }

    @Synchronized
    fun reference(context: Context, kind: String, rawId: String): String {
        val prefix = when (kind) {
            "run" -> "hrun_"
            "approval" -> "hapv_"
            else -> throw IllegalArgumentException("unknown surface reference kind")
        }
        val key = key(context)
        val mac = Mac.getInstance("HmacSHA256")
        mac.init(SecretKeySpec(key, "HmacSHA256"))
        val message = "$DOMAIN:$kind:$rawId".toByteArray(Charsets.UTF_8)
        return prefix + hex(mac.doFinal(message))
    }

    @Synchronized
    fun matches(context: Context, kind: String, reference: String, rawId: String): Boolean {
        if (!isReference(reference)) return false
        return reference == reference(context, kind, rawId)
    }

    @Synchronized
    fun clear(context: Context) {
        SecureCredentialStore.delete(context, KEY_SLOT)
    }

    private fun key(context: Context): ByteArray {
        val stored = SecureCredentialStore.get(context, KEY_SLOT)
        if (stored != null) {
            val decoded = Base64.decode(stored, Base64.NO_WRAP)
            if (decoded.size == KEY_BYTES) return decoded
        }
        val fresh = ByteArray(KEY_BYTES)
        SecureRandom().nextBytes(fresh)
        SecureCredentialStore.put(
            context,
            KEY_SLOT,
            Base64.encodeToString(fresh, Base64.NO_WRAP),
        )
        return fresh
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
