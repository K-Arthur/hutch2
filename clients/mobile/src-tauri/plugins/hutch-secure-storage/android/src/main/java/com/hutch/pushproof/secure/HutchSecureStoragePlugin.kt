package com.hutch.pushproof.secure

import android.app.Activity
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin

@InvokeArg
class SignApprovalArgs {
    var approvalId: String? = null
    var decision: String? = null
    var deviceId: String? = null
    var timestamp: String? = null
    var nonce: String? = null
}

@InvokeArg
class CredentialPutArgs {
    var slot: String? = null
    var value: String? = null
}

@InvokeArg
class CredentialSlotArgs {
    var slot: String? = null
}

/**
 * The Rust-facing Android half of Hutch's secure storage plugin.
 *
 * Commands expose only the public device key, canonical approval signing and
 * opaque credential slots. There is no private-key export command and no raw
 * signing command; errors never echo credential values or key material.
 */
@TauriPlugin
class HutchSecureStoragePlugin(activity: Activity) : Plugin(activity) {
    @Command
    fun deviceKeyPublic(invoke: Invoke) {
        val host = presentingActivity(invoke)
        if (host == null) {
            invoke.reject("the plugin host is unavailable")
            return
        }
        try {
            val result = JSObject()
            result.put("publicKey", DeviceKeyStore.publicKeyHex(host))
            invoke.resolve(result)
        } catch (error: Exception) {
            invoke.reject("device key storage unavailable: ${error.message}")
        }
    }

    @Command
    fun signApproval(invoke: Invoke) {
        val host = presentingActivity(invoke)
        if (host == null) {
            invoke.reject("the plugin host is unavailable")
            return
        }
        val args = invoke.parseArgs(SignApprovalArgs::class.java)
        try {
            val signature = DeviceKeyStore.signApproval(
                host,
                args.approvalId.orEmpty(),
                args.decision.orEmpty(),
                args.deviceId.orEmpty(),
                args.timestamp.orEmpty(),
                args.nonce.orEmpty(),
            )
            val result = JSObject()
            result.put("signature", signature)
            invoke.resolve(result)
        } catch (error: IllegalArgumentException) {
            invoke.reject(error.message ?: "the approval request is malformed")
        } catch (error: Exception) {
            invoke.reject("device key signing unavailable: ${error.message}")
        }
    }

    @Command
    fun credentialPut(invoke: Invoke) {
        val host = presentingActivity(invoke)
        if (host == null) {
            invoke.reject("the plugin host is unavailable")
            return
        }
        val args = invoke.parseArgs(CredentialPutArgs::class.java)
        try {
            SecureCredentialStore.put(host, args.slot.orEmpty(), args.value.orEmpty())
            val result = JSObject()
            result.put("stored", true)
            invoke.resolve(result)
        } catch (error: IllegalArgumentException) {
            invoke.reject(error.message ?: "the credential request is malformed")
        } catch (error: Exception) {
            invoke.reject("credential storage unavailable: ${error.message}")
        }
    }

    @Command
    fun credentialGet(invoke: Invoke) {
        val host = presentingActivity(invoke)
        if (host == null) {
            invoke.reject("the plugin host is unavailable")
            return
        }
        val args = invoke.parseArgs(CredentialSlotArgs::class.java)
        try {
            val value = SecureCredentialStore.get(host, args.slot.orEmpty())
            val result = JSObject()
            if (value != null) result.put("value", value)
            invoke.resolve(result)
        } catch (error: IllegalArgumentException) {
            invoke.reject(error.message ?: "the credential request is malformed")
        } catch (error: Exception) {
            invoke.reject("credential storage unavailable: ${error.message}")
        }
    }

    @Command
    fun credentialDelete(invoke: Invoke) {
        val host = presentingActivity(invoke)
        if (host == null) {
            invoke.reject("the plugin host is unavailable")
            return
        }
        val args = invoke.parseArgs(CredentialSlotArgs::class.java)
        try {
            val deleted = SecureCredentialStore.delete(host, args.slot.orEmpty())
            val result = JSObject()
            result.put("deleted", deleted)
            invoke.resolve(result)
        } catch (error: IllegalArgumentException) {
            invoke.reject(error.message ?: "the credential request is malformed")
        } catch (error: Exception) {
            invoke.reject("credential storage unavailable: ${error.message}")
        }
    }
}
