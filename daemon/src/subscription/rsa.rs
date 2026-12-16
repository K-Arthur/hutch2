//! RS256 (RSASSA-PKCS1-v1_5 with SHA-256) signature verification for the
//! provider's ID tokens. Only the public operation is needed, so a small
//! unsigned big integer with shift-subtract reduction is enough and keeps the
//! daemon free of a cryptography dependency.

use std::cmp::Ordering;

use crate::sha256::Sha256;

const SHA256_DIGEST_INFO: [u8; 19] = [
    0x30, 0x31, 0x30, 0x0d, 0x06, 0x09, 0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x02, 0x01, 0x05,
    0x00, 0x04, 0x20,
];
const MIN_MODULUS_BYTES: usize = 256;
const MAX_MODULUS_BYTES: usize = 1024;

/// Little-endian base-2^32 limbs, always trimmed of high zero limbs.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Big(Vec<u32>);

impl Big {
    fn from_be(bytes: &[u8]) -> Self {
        let mut limbs = Vec::with_capacity(bytes.len() / 4 + 1);
        for chunk in bytes.rchunks(4) {
            let mut limb = 0u32;
            for byte in chunk {
                limb = (limb << 8) | u32::from(*byte);
            }
            limbs.push(limb);
        }
        let mut value = Self(limbs);
        value.trim();
        value
    }

    fn to_be(&self, length: usize) -> Option<Vec<u8>> {
        let mut out = vec![0u8; length];
        for (index, limb) in self.0.iter().enumerate() {
            for shift in 0..4 {
                let byte = ((limb >> (8 * shift)) & 0xff) as u8;
                let position = index * 4 + shift;
                if position >= length {
                    if byte != 0 {
                        return None;
                    }
                    continue;
                }
                out[length - 1 - position] = byte;
            }
        }
        Some(out)
    }

    fn trim(&mut self) {
        while self.0.last() == Some(&0) {
            self.0.pop();
        }
    }

    fn bits(&self) -> usize {
        match self.0.last() {
            None => 0,
            Some(top) => (self.0.len() - 1) * 32 + (32 - top.leading_zeros() as usize),
        }
    }

    fn bit(&self, index: usize) -> bool {
        self.0
            .get(index / 32)
            .is_some_and(|limb| (limb >> (index % 32)) & 1 == 1)
    }

    fn compare(&self, other: &Self) -> Ordering {
        self.0
            .len()
            .cmp(&other.0.len())
            .then_with(|| self.0.iter().rev().cmp(other.0.iter().rev()))
    }

    fn subtract(&mut self, other: &Self) {
        let mut borrow = 0i64;
        for index in 0..self.0.len() {
            let right = i64::from(*other.0.get(index).unwrap_or(&0));
            let mut value = i64::from(self.0[index]) - right - borrow;
            borrow = i64::from(value < 0);
            if value < 0 {
                value += 1 << 32;
            }
            self.0[index] = value as u32;
        }
        self.trim();
    }

    fn double_plus(&mut self, bit: bool) {
        let mut carry = u32::from(bit);
        for limb in &mut self.0 {
            let next = *limb >> 31;
            *limb = (*limb << 1) | carry;
            carry = next;
        }
        if carry != 0 {
            self.0.push(carry);
        }
    }

    fn multiply(&self, other: &Self) -> Self {
        let mut out = vec![0u64; self.0.len() + other.0.len() + 1];
        for (i, left) in self.0.iter().enumerate() {
            let mut carry = 0u64;
            for (j, right) in other.0.iter().enumerate() {
                let total = out[i + j] + u64::from(*left) * u64::from(*right) + carry;
                out[i + j] = total & 0xffff_ffff;
                carry = total >> 32;
            }
            out[i + other.0.len()] += carry;
        }
        let mut value = Self(out.into_iter().map(|limb| limb as u32).collect());
        value.trim();
        value
    }

    fn reduce(&self, modulus: &Self) -> Self {
        let mut remainder = Self(Vec::new());
        for index in (0..self.bits()).rev() {
            remainder.double_plus(self.bit(index));
            if remainder.compare(modulus) != Ordering::Less {
                remainder.subtract(modulus);
            }
        }
        remainder
    }

    fn pow_mod(&self, exponent: &Self, modulus: &Self) -> Self {
        let mut result = Self(vec![1]).reduce(modulus);
        let base = self.reduce(modulus);
        for index in (0..exponent.bits()).rev() {
            result = result.multiply(&result).reduce(modulus);
            if exponent.bit(index) {
                result = result.multiply(&base).reduce(modulus);
            }
        }
        result
    }
}

/// Verify an RS256 signature over `message` with the public key (n, e) given
/// as big-endian bytes, as a JWK carries them after base64url decoding.
pub fn verify_rs256(
    modulus: &[u8],
    exponent: &[u8],
    message: &[u8],
    signature: &[u8],
) -> Result<(), String> {
    let modulus_big = Big::from_be(modulus);
    let length = modulus_big.bits().div_ceil(8);
    if !(MIN_MODULUS_BYTES..=MAX_MODULUS_BYTES).contains(&length) {
        return Err(format!(
            "RSA key of {length} bytes is outside 2048 to 8192 bits"
        ));
    }
    let exponent_big = Big::from_be(exponent);
    if exponent_big.bits() < 2 || exponent_big.bits() > 32 || !exponent_big.bit(0) {
        return Err("RSA public exponent is not a small odd value".to_string());
    }
    if signature.len() != length {
        return Err("signature length does not match the key".to_string());
    }
    let signature_big = Big::from_be(signature);
    if signature_big.compare(&modulus_big) != Ordering::Less {
        return Err("signature is not smaller than the modulus".to_string());
    }
    let encoded = signature_big
        .pow_mod(&exponent_big, &modulus_big)
        .to_be(length)
        .ok_or_else(|| "signature did not decode to the key length".to_string())?;
    if constant_time_equal(&encoded, &expected_encoding(message, length)) {
        Ok(())
    } else {
        Err("signature does not match".to_string())
    }
}

fn expected_encoding(message: &[u8], length: usize) -> Vec<u8> {
    let mut hasher = Sha256::new();
    hasher.update(message);
    let digest = hasher.finish();
    let tail = SHA256_DIGEST_INFO.len() + digest.len();
    let mut out = vec![0xffu8; length];
    out[0] = 0x00;
    out[1] = 0x01;
    out[length - tail - 1] = 0x00;
    out[length - tail..length - digest.len()].copy_from_slice(&SHA256_DIGEST_INFO);
    out[length - digest.len()..].copy_from_slice(&digest);
    out
}

fn constant_time_equal(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    left.iter()
        .zip(right)
        .fold(0u8, |difference, (a, b)| difference | (a ^ b))
        == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn big_integers_multiply_reduce_and_round_trip() {
        let a = Big::from_be(&[0x01, 0x00, 0x00, 0x00, 0x01]);
        assert_eq!(a.to_be(5).expect("fits"), vec![1, 0, 0, 0, 1]);
        assert!(a.to_be(4).is_none());
        let product = a.multiply(&a);
        assert_eq!(
            product.to_be(10).expect("fits"),
            vec![0, 0x01, 0, 0, 0, 0x02, 0, 0, 0, 0x01]
        );
        let modulus = Big::from_be(&[0x61]);
        assert_eq!(
            Big::from_be(&[0x03])
                .pow_mod(&Big::from_be(&[0x05]), &modulus)
                .0,
            vec![49]
        );
    }

    #[test]
    fn rejects_malformed_keys_and_signatures() {
        assert!(verify_rs256(&[0x7f; 64], &[1, 0, 1], b"m", &[0; 64]).is_err());
        let modulus = vec![0xffu8; 256];
        assert!(verify_rs256(&modulus, &[2], b"m", &[0; 256]).is_err());
        assert!(verify_rs256(&modulus, &[1, 0, 1], b"m", &[0; 255]).is_err());
        assert!(verify_rs256(&modulus, &[1, 0, 1], b"m", &[0xff; 256]).is_err());
    }
}
