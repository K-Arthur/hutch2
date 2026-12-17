import CryptoKit
import Foundation

/// Keychain-backed Ed25519 device key for iOS.
///
/// The 32-byte Curve25519 signing seed lives in one Keychain generic-password
/// item protected by `kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly`.
/// Commands expose only the public key and signatures; no export path exists.
/// No legacy iOS key exists because the iOS push path waits for a Mac, but the
/// same item shape is the migration target for that future slice.
final class DeviceKeyStore {
    static let shared = DeviceKeyStore()

    private let service = "com.hutch.pushproof.secure.device"
    private let account = "device-key-v1"

    private init() {}

    func publicKeyHex() throws -> String {
        let key = try loadOrCreate()
        return hex(key.publicKey.rawRepresentation)
    }

    func signCanonical(_ message: String) throws -> String {
        let fields = try ApprovalMessage.parse(message)
        return try sign(fields: fields)
    }

    func sign(fields: ApprovalFields) throws -> String {
        let message = try ApprovalMessage.build(fields)
        let key = try loadOrCreate()
        let signature = key.signature(for: Data(message.utf8))
        return hex(signature)
    }

    private func loadOrCreate() throws -> Curve25519.Signing.PrivateKey {
        if let stored = try KeychainStore.shared.get(service: service, account: account) {
            return try Curve25519.Signing.PrivateKey(rawRepresentation: stored)
        }
        let key = Curve25519.Signing.PrivateKey()
        try KeychainStore.shared.set(key.rawRepresentation, service: service, account: account)
        return key
    }

    private func hex(_ data: Data) -> String {
        return data.map { String(format: "%02x", $0) }.joined()
    }
}

/// Keychain-backed opaque credential slots prepared for S4.1 relay credentials.
final class SecureCredentialStore {
    static let shared = SecureCredentialStore()

    private let service = "com.hutch.pushproof.secure.credential"

    private init() {}

    func put(slot: String, value: String) throws {
        guard ApprovalMessage.isValidSlot(slot) else {
            throw ApprovalMessageError.malformed("the credential slot is malformed")
        }
        guard ApprovalMessage.isValidCredentialValue(value) else {
            throw ApprovalMessageError.malformed("the credential value is malformed")
        }
        try KeychainStore.shared.set(Data(value.utf8), service: service, account: slot)
    }

    func get(slot: String) throws -> String? {
        guard ApprovalMessage.isValidSlot(slot) else {
            throw ApprovalMessageError.malformed("the credential slot is malformed")
        }
        guard let data = try KeychainStore.shared.get(service: service, account: slot) else {
            return nil
        }
        return String(data: data, encoding: .utf8)
    }

    func delete(slot: String) throws -> Bool {
        guard ApprovalMessage.isValidSlot(slot) else {
            throw ApprovalMessageError.malformed("the credential slot is malformed")
        }
        return try KeychainStore.shared.delete(service: service, account: slot)
    }
}
