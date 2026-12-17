package com.hutch.pushproof.push

import android.app.Activity
import android.app.KeyguardManager
import android.content.Context
import android.hardware.biometrics.BiometricManager
import android.hardware.biometrics.BiometricPrompt
import android.os.Build
import android.os.CancellationSignal
import android.util.Log
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject

/**
 * The in-app confirmation gate that sits before any decision leaves the phone.
 *
 * It uses the platform BiometricPrompt (Android 9 and newer) and allows the
 * device credential (PIN, pattern or password) alongside biometrics, so a
 * phone without enrolled biometrics can still confirm with its screen lock.
 * A cancel, failure or unavailable prompt resolves `confirmed = false` and the
 * caller sends nothing. The cold lock-screen receiver does not call this gate;
 * the S3.3 device key stays usable there with no per-use authentication.
 */
object BiometricGate {
    private var active = false

    fun confirm(activity: Activity, title: String?, description: String?, invoke: Invoke) {
        activity.runOnUiThread {
            if (active) {
                resolve(invoke, false, "busy", "another confirmation is already open")
                return@runOnUiThread
            }
            val keyguard = activity.getSystemService(Context.KEYGUARD_SERVICE) as? KeyguardManager
            if (keyguard == null || !keyguard.isDeviceSecure) {
                resolve(
                    invoke,
                    false,
                    "no_screen_lock",
                    "Set a screen lock on this phone before approving from the app.",
                )
                return@runOnUiThread
            }
            if (Build.VERSION.SDK_INT < Build.VERSION_CODES.P) {
                resolve(
                    invoke,
                    false,
                    "unavailable",
                    "Confirming approvals in the app needs Android 9 or newer. Approve from your computer.",
                )
                return@runOnUiThread
            }
            startPrompt(
                activity,
                clean(title, 80, "Confirm it's you"),
                clean(description, 180, ""),
                invoke,
            )
        }
    }

    private fun startPrompt(activity: Activity, title: String, description: String, invoke: Invoke) {
        active = true
        val builder = BiometricPrompt.Builder(activity)
            .setTitle(title)
            .setDescription(description)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            builder.setAllowedAuthenticators(
                BiometricManager.Authenticators.BIOMETRIC_STRONG or
                    BiometricManager.Authenticators.DEVICE_CREDENTIAL,
            )
        } else {
            @Suppress("DEPRECATION")
            builder.setDeviceCredentialAllowed(true)
        }
        val prompt = try {
            builder.build()
        } catch (error: Exception) {
            Log.w("HutchPush", "biometric prompt build failed: ${error.javaClass.simpleName}: ${error.message}")
            active = false
            resolve(
                invoke,
                false,
                "unavailable",
                "The confirmation prompt is unavailable on this phone.",
            )
            return
        }
        val callback = object : BiometricPrompt.AuthenticationCallback() {
            override fun onAuthenticationSucceeded(result: BiometricPrompt.AuthenticationResult) {
                val resultJson = JSObject()
                val method = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R &&
                    result.authenticationType == BiometricPrompt.AUTHENTICATION_RESULT_TYPE_DEVICE_CREDENTIAL
                ) "device_credential" else "biometric"
                active = false
                resultJson.put("confirmed", true)
                resultJson.put("method", method)
                invoke.resolve(resultJson)
            }

            override fun onAuthenticationError(errorCode: Int, errString: CharSequence) {
                val code = when (errorCode) {
                    BiometricPrompt.BIOMETRIC_ERROR_USER_CANCELED,
                    BiometricPrompt.BIOMETRIC_ERROR_CANCELED -> "cancelled"
                    BiometricPrompt.BIOMETRIC_ERROR_NO_BIOMETRICS,
                    BiometricPrompt.BIOMETRIC_ERROR_HW_NOT_PRESENT,
                    BiometricPrompt.BIOMETRIC_ERROR_HW_UNAVAILABLE,
                    BiometricPrompt.BIOMETRIC_ERROR_NO_DEVICE_CREDENTIAL,
                    BiometricPrompt.BIOMETRIC_ERROR_NOT_ENABLED_FOR_APPS -> "unavailable"
                    else -> "failed"
                }
                active = false
                resolve(invoke, false, code, errString.toString().trim().take(160))
            }

            override fun onAuthenticationFailed() {
                // A mismatch keeps the system prompt open for another try.
            }
        }
        try {
            prompt.authenticate(CancellationSignal(), activity.mainExecutor, callback)
        } catch (error: Exception) {
            Log.w("HutchPush", "biometric prompt start failed: ${error.javaClass.simpleName}: ${error.message}")
            active = false
            resolve(
                invoke,
                false,
                "unavailable",
                "The confirmation prompt is unavailable on this phone.",
            )
        }
    }

    private fun resolve(invoke: Invoke, confirmed: Boolean, code: String, message: String) {
        val result = JSObject()
        result.put("confirmed", confirmed)
        result.put("code", code)
        result.put("message", message)
        invoke.resolve(result)
    }

    private fun clean(value: String?, max: Int, fallback: String): String {
        val collapsed = value.orEmpty()
            .filter { !it.isISOControl() }
            .replace(Regex("\\s+"), " ")
            .trim()
        if (collapsed.isEmpty()) return fallback
        return if (collapsed.length <= max) collapsed else collapsed.take(max - 1).trimEnd() + "…"
    }
}
