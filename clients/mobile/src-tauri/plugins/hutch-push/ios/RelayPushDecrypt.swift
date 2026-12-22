// S4.1 relay push decryption (code-complete, unverified until a Mac builds it).
//
// The P-256 private key and auth secret live in the Keychain access group
// shared with the notification extension, generated once on the device and
// never exported. The notification extension calls `decrypt` with the
// `hutch.body` base64url field from the APNs payload; a throw means the
// extension shows only the fixed generic alert from the APNs envelope.

import CryptoKit
import Foundation

enum RelayPushDecrypt {
    enum Failure: Error {
        case malformedRecord
        case malformedKey
        case decryptionFailed
        case malformedPadding
    }

    static func decrypt(
        record: Data,
        privateKey: P256.KeyAgreement.PrivateKey,
        publicKey: P256.KeyAgreement.PublicKey,
        authSecret: Data
    ) throws -> Data {
        let bytes = [UInt8](record)
        guard bytes.count > 86 + 16 else { throw Failure.malformedRecord }
        let salt = Data(bytes[0..<16])
        let recordSize = (UInt32(bytes[16]) << 24) | (UInt32(bytes[17]) << 16) |
            (UInt32(bytes[18]) << 8) | UInt32(bytes[19])
        guard recordSize == 4096, bytes[20] == 65 else { throw Failure.malformedRecord }
        let asPublicBytes = Data(bytes[21..<86])
        guard let asPublic = try? P256.KeyAgreement.PublicKey(x963Representation: asPublicBytes) else {
            throw Failure.malformedKey
        }
        let shared = privateKey.sharedSecretFromKeyAgreement(with: asPublic)
        let sharedData = shared.withUnsafeBytes { Data($0) }
        let uaPublic = publicKey.x963Representation
        let keyInfo = Data("WebPush: info".utf8) + Data([0]) + uaPublic + asPublicBytes
        let ikm = HKDF<SHA256>.deriveKey(
            inputKeyMaterial: SymmetricKey(data: sharedData),
            salt: authSecret,
            info: keyInfo,
            outputByteCount: 32
        )
        let prk = HKDF<SHA256>.extract(inputKeyMaterial: ikm, salt: salt)
        let cek = HKDF<SHA256>.expand(
            pseudoRandomKey: prk,
            info: Data("Content-Encoding: aes128gcm".utf8) + Data([0]),
            outputByteCount: 16
        )
        let nonceData = HKDF<SHA256>.expand(
            pseudoRandomKey: prk,
            info: Data("Content-Encoding: nonce".utf8) + Data([0]),
            outputByteCount: 12
        )
        let ciphertext = Data(bytes[86..<(bytes.count - 16)])
        let tag = Data(bytes[(bytes.count - 16)...])
        let sealed = try AES.GCM.SealedBox(
            nonce: AES.GCM.Nonce(data: nonceData),
            ciphertext: ciphertext,
            tag: tag
        )
        let padded = try AES.GCM.open(sealed, using: SymmetricKey(data: cek))
        return try unpad(padded)
    }

    private static func unpad(_ padded: Data) throws -> Data {
        guard [512, 1024, 2048].contains(padded.count) else { throw Failure.malformedPadding }
        var index = padded.count - 1
        while index >= 0 && padded[index] == 0 { index -= 1 }
        guard index >= 0, padded[index] == 0x02 else { throw Failure.malformedPadding }
        return padded.prefix(index)
    }
}
