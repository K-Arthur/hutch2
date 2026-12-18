import CryptoKit
import Foundation
import Security

/// Native HMAC-keyed references backed by the iOS Keychain.
///
/// The 256-bit key is stored as a generic-password Keychain item with
/// `kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly` and synchronizable off,
/// matching the S3.3 secure-storage accessibility class. It is created on
/// first use, never leaves this module and is deleted on unpair.
final class SurfaceRefs {
    static let shared = SurfaceRefs()

    private let service = "com.hutch.pushproof.surface"
    private let account = "surface_hmac_key"
    private let keyBytes = 32

    private init() {}

    func reference(kind: String, rawId: String) throws -> String {
        let prefix: String
        switch kind {
        case "run": prefix = "hrun_"
        case "approval": prefix = "hapv_"
        default: throw SurfaceRefError.unknownKind
        }
        let key = try loadOrCreateKey()
        let message = Data("hutch-surface-v1:\(kind):\(rawId)".utf8)
        let code = HMAC<SHA256>.authenticationCode(for: message, using: SymmetricKey(data: key))
        return prefix + code.map { String(format: "%02x", $0) }.joined()
    }

    func matches(kind: String, reference: String, rawId: String) -> Bool {
        guard isReference(reference), let expected = try? self.reference(kind: kind, rawId: rawId) else {
            return false
        }
        return expected == reference
    }

    func clear() {
        let query: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecAttrAccount as String: account,
        ]
        SecItemDelete(query as CFDictionary)
    }

    private func isReference(_ value: String) -> Bool {
        value.range(of: "^(hrun|hapv)_[0-9a-f]{64}$", options: .regularExpression) != nil
    }

    private func loadOrCreateKey() throws -> Data {
        if let stored = try? readKey(), stored.count == keyBytes {
            return stored
        }
        var fresh = Data(count: keyBytes)
        let result = fresh.withUnsafeMutableBytes { buffer in
            SecRandomCopyBytes(kSecRandomDefault, keyBytes, buffer.baseAddress!)
        }
        guard result == errSecSuccess else { throw SurfaceRefError.keyUnavailable }
        try storeKey(fresh)
        return fresh
    }

    private func readKey() throws -> Data? {
        let query: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecAttrAccount as String: account,
            kSecAttrSynchronizable as String: false,
            kSecReturnData as String: true,
            kSecMatchLimit as String: kSecMatchLimitOne,
        ]
        var item: CFTypeRef?
        let status = SecItemCopyMatching(query as CFDictionary, &item)
        if status == errSecItemNotFound { return nil }
        guard status == errSecSuccess else { throw SurfaceRefError.keyUnavailable }
        return item as? Data
    }

    private func storeKey(_ data: Data) throws {
        let base: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecAttrAccount as String: account,
            kSecAttrSynchronizable as String: false,
        ]
        let attributes: [String: Any] = [
            kSecValueData as String: data,
            kSecAttrAccessible as String: kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly,
        ]
        let updateStatus = SecItemUpdate(base as CFDictionary, attributes as CFDictionary)
        if updateStatus == errSecSuccess { return }
        guard updateStatus == errSecItemNotFound else { throw SurfaceRefError.keyUnavailable }
        var add = base
        add.merge(attributes) { _, new in new }
        guard SecItemAdd(add as CFDictionary, nil) == errSecSuccess else {
            throw SurfaceRefError.keyUnavailable
        }
    }
}

enum SurfaceRefError: Error {
    case unknownKind
    case keyUnavailable
}
