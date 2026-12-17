package com.hutch.pushproof.push

import android.content.Context
import com.hutch.pushproof.secure.DeviceKeyStore

/**
 * The S3.2 device-key module seam, now backed by S3.3's secure storage plugin.
 *
 * The key remains the phone's Ed25519 device key in the canonical
 * `hutch-approval-v1` protocol; only its storage and signing implementation
 * moved behind this object. Callers (`DecisionClient` and `HutchPushPlugin`)
 * keep the same public-key and sign signatures. The Keystore wrapper migrates
 * an interim S3.2 key on first use, and `sign` refuses non-canonical messages.
 */
object DeviceKey {
    /** Return the public key as 64 lowercase hex characters, creating it once. */
    @Synchronized
    fun publicKeyHex(context: Context): String = DeviceKeyStore.publicKeyHex(context)

    /** Sign a canonical UTF-8 message and return 128 lowercase hex characters. */
    @Synchronized
    fun sign(context: Context, message: String): String =
        DeviceKeyStore.signCanonical(context, message)
}
