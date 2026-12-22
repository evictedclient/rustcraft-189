//! AES-128/CFB8 stream encryption, RSA login exchange and Mojang's signed
//! SHA-1 server hash.

use crate::error::{ProtoError, Result};
use aes::Aes128;
use cfb8::cipher::consts::U1;
use cfb8::cipher::generic_array::GenericArray;
use cfb8::cipher::{BlockDecryptMut, BlockEncryptMut, KeyIvInit};
use num_bigint::BigInt;
use rand::rngs::OsRng;
use rand::RngCore;
use rsa::pkcs1::DecodeRsaPublicKey;
use rsa::pkcs8::{DecodePublicKey, EncodePublicKey};
use rsa::{Pkcs1v15Encrypt, RsaPrivateKey, RsaPublicKey};
use sha1::{Digest, Sha1};

fn cipher_init_error(err: impl std::fmt::Display) -> ProtoError {
    ProtoError::Encryption(format!("invalid AES-128 key/IV: {err}"))
}

/// AES-128/CFB8 encryptor. The shared secret is used as both key and IV.
pub struct Cfb8Encryptor {
    inner: cfb8::Encryptor<Aes128>,
}

impl Cfb8Encryptor {
    pub fn new(secret: &[u8]) -> Result<Self> {
        let inner = cfb8::Encryptor::<Aes128>::new_from_slices(secret, secret)
            .map_err(cipher_init_error)?;
        Ok(Self { inner })
    }

    /// Encrypt bytes in place, advancing the continuous stream state.
    ///
    /// `cfb8` 0.8 exposes CFB-8 as a block cipher with a one-byte block, so
    /// applying it byte by byte yields the same continuous stream as vanilla's
    /// `Cipher.update` on a CFB8 cipher.
    pub fn apply(&mut self, data: &mut [u8]) {
        for byte in data.iter_mut() {
            self.inner
                .encrypt_block_mut(GenericArray::<u8, U1>::from_mut_slice(
                    std::slice::from_mut(byte),
                ));
        }
    }
}

/// AES-128/CFB8 decryptor. Must be initialized with the same secret as the peer.
pub struct Cfb8Decryptor {
    inner: cfb8::Decryptor<Aes128>,
}

impl Cfb8Decryptor {
    pub fn new(secret: &[u8]) -> Result<Self> {
        let inner = cfb8::Decryptor::<Aes128>::new_from_slices(secret, secret)
            .map_err(cipher_init_error)?;
        Ok(Self { inner })
    }

    /// Decrypt bytes in place, advancing the continuous stream state.
    pub fn apply(&mut self, data: &mut [u8]) {
        for byte in data.iter_mut() {
            self.inner
                .decrypt_block_mut(GenericArray::<u8, U1>::from_mut_slice(
                    std::slice::from_mut(byte),
                ));
        }
    }
}

/// Server RSA keypair for the protocol 47 encryption handshake.
pub struct ServerKeypair {
    private_key: RsaPrivateKey,
    public_key_der: Vec<u8>,
}

impl std::fmt::Debug for ServerKeypair {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ServerKeypair")
            .field("public_key_der_len", &self.public_key_der.len())
            .finish_non_exhaustive()
    }
}

impl ServerKeypair {
    /// Generate a 1024-bit keypair, matching the vanilla 1.8.9 server.
    pub fn generate() -> Result<Self> {
        Self::generate_with_bits(1024)
    }

    pub fn generate_with_bits(bits: usize) -> Result<Self> {
        let mut rng = OsRng;
        let private_key = RsaPrivateKey::new(&mut rng, bits)
            .map_err(|e| ProtoError::Encryption(format!("RSA key generation failed: {e}")))?;
        let public_key = RsaPublicKey::from(&private_key);
        let public_key_der = public_key
            .to_public_key_der()
            .map_err(|e| ProtoError::Encryption(format!("public key encoding failed: {e}")))?
            .as_bytes()
            .to_vec();
        Ok(Self {
            private_key,
            public_key_der,
        })
    }

    /// DER SubjectPublicKeyInfo bytes sent in Encryption Request.
    pub fn public_key_der(&self) -> &[u8] {
        &self.public_key_der
    }

    /// Decrypt PKCS#1 v1.5 ciphertext with the server's private key.
    pub fn decrypt(&self, ciphertext: &[u8]) -> Result<Vec<u8>> {
        self.private_key
            .decrypt(Pkcs1v15Encrypt, ciphertext)
            .map_err(|e| ProtoError::Encryption(format!("RSA decryption failed: {e}")))
    }
}

/// Parse a DER SubjectPublicKeyInfo public key.
pub fn parse_public_key(public_key_der: &[u8]) -> Result<RsaPublicKey> {
    RsaPublicKey::from_public_key_der(public_key_der)
        .or_else(|_| RsaPublicKey::from_pkcs1_der(public_key_der))
        .map_err(|e| ProtoError::Encryption(format!("invalid RSA public key: {e}")))
}

/// Encrypt bytes (shared secret or verify token) with the server's RSA key.
pub fn encrypt_with_public_key(public_key_der: &[u8], data: &[u8]) -> Result<Vec<u8>> {
    let key = parse_public_key(public_key_der)?;
    let mut rng = OsRng;
    key.encrypt(&mut rng, Pkcs1v15Encrypt, data)
        .map_err(|e| ProtoError::Encryption(format!("RSA encryption failed: {e}")))
}

/// Generate a cryptographically random 16-byte AES shared secret.
pub fn generate_shared_secret() -> [u8; 16] {
    let mut secret = [0u8; 16];
    OsRng.fill_bytes(&mut secret);
    secret
}

/// Generate a random verify token of `len` bytes (vanilla uses four).
pub fn generate_verify_token(len: usize) -> Vec<u8> {
    let mut token = vec![0u8; len];
    OsRng.fill_bytes(&mut token);
    token
}

/// Client side of the RSA exchange: encrypt the shared secret and token.
pub fn encrypt_login_response(
    public_key_der: &[u8],
    shared_secret: &[u8; 16],
    verify_token: &[u8],
) -> Result<(Vec<u8>, Vec<u8>)> {
    let key = parse_public_key(public_key_der)?;
    let mut rng = OsRng;
    let encrypted_secret = key
        .encrypt(&mut rng, Pkcs1v15Encrypt, shared_secret)
        .map_err(|e| ProtoError::Encryption(format!("RSA encryption failed: {e}")))?;
    let encrypted_token = key
        .encrypt(&mut rng, Pkcs1v15Encrypt, verify_token)
        .map_err(|e| ProtoError::Encryption(format!("RSA encryption failed: {e}")))?;
    Ok((encrypted_secret, encrypted_token))
}

/// Server side of the RSA exchange: decrypt both values and validate the token.
pub fn decrypt_login_response(
    keypair: &ServerKeypair,
    encrypted_secret: &[u8],
    encrypted_token: &[u8],
    expected_token: &[u8],
) -> Result<[u8; 16]> {
    let secret = keypair.decrypt(encrypted_secret)?;
    let token = keypair.decrypt(encrypted_token)?;
    if !constant_time_eq(&token, expected_token) {
        return Err(ProtoError::Authentication(
            "encryption verify token does not match".into(),
        ));
    }
    if secret.len() != 16 {
        return Err(ProtoError::Encryption(format!(
            "shared secret is {} bytes, expected 16",
            secret.len()
        )));
    }
    let mut out = [0u8; 16];
    out.copy_from_slice(&secret);
    Ok(out)
}

/// Constant-time byte comparison for verify tokens and hashes.
pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

/// Minecraft's non-standard signed hexadecimal SHA-1 digest: hash the
/// concatenation of `chunks`, interpret the 20 bytes as a signed big-endian
/// integer, and print it in base 16 with a leading minus when negative.
pub fn minecraft_digest(chunks: &[&[u8]]) -> String {
    let mut hasher = Sha1::new();
    for chunk in chunks {
        hasher.update(chunk);
    }
    let digest = hasher.finalize();
    let number = BigInt::from_signed_bytes_be(&digest);
    if number.sign() == num_bigint::Sign::Minus {
        format!("-{:x}", -number)
    } else {
        format!("{number:x}")
    }
}

/// `sha1(server_id || shared_secret || public_key_der)` in Minecraft's format.
pub fn minecraft_server_hash(
    server_id: &str,
    shared_secret: &[u8],
    public_key_der: &[u8],
) -> String {
    minecraft_digest(&[server_id.as_bytes(), shared_secret, public_key_der])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn minecraft_hash_vectors_match_known_values() {
        // Known vectors from wiki.vg Protocol Encryption.
        assert_eq!(
            minecraft_digest(&[b"Notch"]),
            "4ed1f46bbe04bc756bcb17c0c7ce3e4632f06a48"
        );
        assert_eq!(
            minecraft_digest(&[b"jeb_"]),
            "-7c9d5b0044c130109a5d7b5fb5c317c02b4e28c1"
        );
        assert_eq!(
            minecraft_digest(&[b"simon"]),
            "88e16a1019277b15d58faf0541e11910eb756f6"
        );
    }

    #[test]
    fn server_hash_splits_input_equivalently() {
        let secret = [7u8; 16];
        let key = b"public-key-der";
        let joined = [b"".as_slice(), &secret, key].concat();
        assert_eq!(
            minecraft_server_hash("", &secret, key),
            minecraft_digest(&[&joined])
        );
    }

    #[test]
    fn cfb8_roundtrip_and_stream_continuity() {
        let secret = [0x42u8; 16];
        let expected = b"the quick brown fox jumps over the lazy dog".to_vec();

        // Encrypting in pieces must produce the same stream as one call.
        let mut enc_whole = Cfb8Encryptor::new(&secret).unwrap();
        let mut whole = expected.clone();
        enc_whole.apply(&mut whole);
        assert_ne!(whole, expected);

        let mut enc_pieces = Cfb8Encryptor::new(&secret).unwrap();
        let mut pieces = expected.clone();
        enc_pieces.apply(&mut pieces[..7]);
        enc_pieces.apply(&mut pieces[7..19]);
        enc_pieces.apply(&mut pieces[19..]);
        assert_eq!(pieces, whole);

        // Decrypt in irregular chunks to prove the stream state is continuous.
        let mut dec = Cfb8Decryptor::new(&secret).unwrap();
        let mut split = whole.clone();
        dec.apply(&mut split[..1]);
        dec.apply(&mut split[1..4]);
        dec.apply(&mut split[4..13]);
        dec.apply(&mut split[13..]);
        assert_eq!(split, expected);
    }

    #[test]
    fn cfb8_rejects_bad_key_length() {
        assert!(Cfb8Encryptor::new(&[0u8; 15]).is_err());
        assert!(Cfb8Decryptor::new(&[0u8; 17]).is_err());
    }

    #[test]
    fn encryption_request_roundtrip() {
        let keypair = ServerKeypair::generate().unwrap();
        let secret = generate_shared_secret();
        let token = generate_verify_token(4);
        let (enc_secret, enc_token) =
            encrypt_login_response(keypair.public_key_der(), &secret, &token).unwrap();
        let decoded = decrypt_login_response(&keypair, &enc_secret, &enc_token, &token).unwrap();
        assert_eq!(decoded, secret);

        let mut wrong_token = token.clone();
        wrong_token[0] ^= 0xff;
        let err = decrypt_login_response(&keypair, &enc_secret, &enc_token, &wrong_token);
        assert!(matches!(err, Err(ProtoError::Authentication(_))));
    }

    #[test]
    fn bytewise_cfb8_matches_crate_stream_api() {
        use cfb8::cipher::AsyncStreamCipher;

        let secret = [0x24u8; 16];
        let plaintext = b"hello world! this is my plaintext.";

        // Reference: the cfb8 crate's own one-shot stream API (with IV = key).
        let mut expected = plaintext.to_vec();
        cfb8::Encryptor::<Aes128>::new_from_slices(&secret, &secret)
            .unwrap()
            .encrypt(&mut expected);

        // Our byte-by-byte wrapper must produce the identical stream.
        let mut ours = plaintext.to_vec();
        Cfb8Encryptor::new(&secret).unwrap().apply(&mut ours);
        assert_eq!(ours, expected);
        assert_ne!(ours, plaintext);

        // And it must invert cleanly. The same key is used as key and IV per
        // the Minecraft protocol, so decrypt = encrypt in CFB8.
        Cfb8Decryptor::new(&secret).unwrap().apply(&mut ours);
        assert_eq!(ours, plaintext);
    }

    #[test]
    fn minecraft_server_hash_expects_variable_length_secret() {
        // Vanilla passes the 16-byte secret and DER public key exactly as sent.
        let hash = minecraft_server_hash("", &[0u8; 16], &[0u8; 162]);
        assert_eq!(hash.len(), 40);
        assert!(hash.chars().all(|c| c.is_ascii_hexdigit()));
        assert!(constant_time_eq(b"same", b"same"));
        assert!(!constant_time_eq(b"same", b"sane"));
        assert!(!constant_time_eq(b"short", b"longer"));
    }
}
