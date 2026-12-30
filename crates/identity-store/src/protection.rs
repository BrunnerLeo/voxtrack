//! Encrypt structured payloads before SQLite ever receives them.
use anyhow::{Result, ensure};
use serde::{Serialize, de::DeserializeOwned};
use zeroize::Zeroizing;

pub fn seal(value: &impl Serialize, context: &str) -> Result<Vec<u8>> {
    let bytes = Zeroizing::new(serde_json::to_vec(value)?);
    crypt(&bytes, context.as_bytes(), true)
}
pub fn unseal<T: DeserializeOwned>(data: &[u8], context: &str) -> Result<T> {
    let bytes = Zeroizing::new(crypt(data, context.as_bytes(), false)?);
    Ok(serde_json::from_slice(&bytes)?)
}

#[cfg(windows)]
fn crypt(data: &[u8], scope: &[u8], protect: bool) -> Result<Vec<u8>> {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::{
        Foundation::LocalFree,
        Security::Cryptography::{
            CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
        },
    };
    use zeroize::Zeroize;
    ensure!(
        !data.is_empty() && data.len() < 64 * 1024 * 1024,
        "Invalid protected payload size"
    );
    let blob = |s: &[u8]| CRYPT_INTEGER_BLOB {
        cbData: s.len() as u32,
        pbData: s.as_ptr().cast_mut(),
    };
    let input = blob(data);
    let entropy = blob(scope);
    let mut output = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: null_mut(),
    };
    // SAFETY: DPAPI reads input and entropy for this call and allocates its
    // output with LocalAlloc. Free it after copying, including plaintext buffers.
    unsafe {
        let ok = if protect {
            CryptProtectData(
                &input,
                null(),
                &entropy,
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        } else {
            CryptUnprotectData(
                &input,
                null_mut(),
                &entropy,
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        };
        if ok == 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        ensure!(!output.pbData.is_null(), "DPAPI returned no data");
        let bytes = std::slice::from_raw_parts_mut(output.pbData, output.cbData as usize);
        let copy = bytes.to_vec();
        bytes.zeroize();
        LocalFree(output.pbData.cast());
        Ok(copy)
    }
}

#[cfg(not(windows))]
fn crypt(data: &[u8], scope: &[u8], protect: bool) -> Result<Vec<u8>> {
    use chacha20poly1305::{
        AeadCore, KeyInit, XChaCha20Poly1305, XNonce,
        aead::{Aead, OsRng, Payload},
    };
    let secret = Zeroizing::new(std::env::var("VOXTRACK_KEY").map_err(|_| {
        anyhow::anyhow!("Set VOXTRACK_KEY from the local keyring, see docs/privacy.md")
    })?);
    ensure!(
        secret.len() == 64 && secret.bytes().all(|c| c.is_ascii_hexdigit()),
        "VOXTRACK_KEY must be 32 random bytes in hexadecimal"
    );
    let mut key = Zeroizing::new([0u8; 32]);
    for (i, k) in key.iter_mut().enumerate() {
        *k = u8::from_str_radix(&secret[i * 2..i * 2 + 2], 16)?;
    }
    let cipher = XChaCha20Poly1305::new((&*key).into());
    if protect {
        let nonce = XChaCha20Poly1305::generate_nonce(&mut OsRng);
        let mut out = nonce.to_vec();
        out.extend(
            cipher
                .encrypt(
                    &nonce,
                    Payload {
                        msg: data,
                        aad: scope,
                    },
                )
                .map_err(|_| anyhow::anyhow!("Encryption failed"))?,
        );
        Ok(out)
    } else {
        ensure!(data.len() > 24, "Truncated ciphertext");
        cipher
            .decrypt(
                XNonce::from_slice(&data[..24]),
                Payload {
                    msg: &data[24..],
                    aad: scope,
                },
            )
            .map_err(|_| anyhow::anyhow!("Could not authenticate encrypted data"))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn corruption_and_wrong_row_are_rejected() {
        let mut buf = seal(&"sample", "profile:41").unwrap();
        assert_eq!(unseal::<String>(&buf, "profile:41").unwrap(), "sample");
        assert!(unseal::<String>(&buf, "profile:42").is_err());
        let index = buf.len() / 2;
        buf[index] ^= 1;
        assert!(unseal::<String>(&buf, "profile:41").is_err());
    }
}
