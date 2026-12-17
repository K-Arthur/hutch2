import Foundation
import Security

enum KeychainError: Error, LocalizedError {
    case unexpectedStatus(OSStatus, String)

    var errorDescription: String? {
        switch self {
        case .unexpectedStatus(let status, let operation):
            return "keychain \(operation) failed (\(status))"
        }
    }
}

/// Keychain generic-password storage for the device key and credentials.
///
/// Items use `kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly` so the cold
/// notification-action path can read the device key while the phone is locked
/// after the first unlock, while the item never leaves the device through
/// backups or migration. `kSecAttrSynchronizable` is explicitly off so nothing
/// enters iCloud Keychain. Before the first unlock after a reboot the item is
/// unreadable and decisions fail closed, matching the recorded S3.1b edge.
final class KeychainStore {
    static let shared = KeychainStore()

    private init() {}

    func get(service: String, account: String) throws -> Data? {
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
        guard status == errSecSuccess else {
            throw KeychainError.unexpectedStatus(status, "read")
        }
        return item as? Data
    }

    func set(_ data: Data, service: String, account: String) throws {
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
        guard updateStatus == errSecItemNotFound else {
            throw KeychainError.unexpectedStatus(updateStatus, "update")
        }
        var add = base
        add.merge(attributes) { _, new in new }
        let addStatus = SecItemAdd(add as CFDictionary, nil)
        guard addStatus == errSecSuccess else {
            throw KeychainError.unexpectedStatus(addStatus, "write")
        }
    }

    func delete(service: String, account: String) throws -> Bool {
        let query: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecAttrAccount as String: account,
            kSecAttrSynchronizable as String: false,
        ]
        let status = SecItemDelete(query as CFDictionary)
        if status == errSecSuccess { return true }
        if status == errSecItemNotFound { return false }
        throw KeychainError.unexpectedStatus(status, "delete")
    }
}
