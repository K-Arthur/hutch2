import Foundation
import Tauri

class SignApprovalArgs: Decodable {
    let approvalId: String?
    let decision: String?
    let deviceId: String?
    let timestamp: String?
    let nonce: String?
}

class CredentialPutArgs: Decodable {
    let slot: String?
    let value: String?
}

class CredentialSlotArgs: Decodable {
    let slot: String?
}

/// The Swift half of Hutch's secure storage plugin.
///
/// Commands expose only the public device key, canonical approval signing and
/// opaque credential slots. There is no private-key export command and no raw
/// signing command. This file is code-complete in S3.3 and waits for a Mac to
/// build, register and verify on a real device.
class HutchSecureStoragePlugin: Plugin {
    @objc public func deviceKeyPublic(_ invoke: Invoke) {
        do {
            let publicKey = try DeviceKeyStore.shared.publicKeyHex()
            invoke.resolve(["publicKey": publicKey])
        } catch {
            invoke.reject(error.localizedDescription)
        }
    }

    @objc public func signApproval(_ invoke: Invoke) {
        do {
            let args = try invoke.parseArgs(SignApprovalArgs.self)
            let fields = ApprovalFields(
                approvalId: args.approvalId ?? "",
                decision: args.decision ?? "",
                deviceId: args.deviceId ?? "",
                timestamp: args.timestamp ?? "",
                nonce: args.nonce ?? ""
            )
            let signature = try DeviceKeyStore.shared.sign(fields: fields)
            invoke.resolve(["signature": signature])
        } catch {
            invoke.reject(error.localizedDescription)
        }
    }

    @objc public func credentialPut(_ invoke: Invoke) {
        do {
            let args = try invoke.parseArgs(CredentialPutArgs.self)
            try SecureCredentialStore.shared.put(
                slot: args.slot ?? "",
                value: args.value ?? ""
            )
            invoke.resolve(["stored": true])
        } catch {
            invoke.reject(error.localizedDescription)
        }
    }

    @objc public func credentialGet(_ invoke: Invoke) {
        do {
            let args = try invoke.parseArgs(CredentialSlotArgs.self)
            let value = try SecureCredentialStore.shared.get(slot: args.slot ?? "")
            var response: [String: Any] = [:]
            if let value = value { response["value"] = value }
            invoke.resolve(response)
        } catch {
            invoke.reject(error.localizedDescription)
        }
    }

    @objc public func credentialDelete(_ invoke: Invoke) {
        do {
            let args = try invoke.parseArgs(CredentialSlotArgs.self)
            let deleted = try SecureCredentialStore.shared.delete(slot: args.slot ?? "")
            invoke.resolve(["deleted": deleted])
        } catch {
            invoke.reject(error.localizedDescription)
        }
    }
}

@_cdecl("init_plugin_hutch_secure_storage")
public func initPlugin() -> Plugin {
    return HutchSecureStoragePlugin()
}
