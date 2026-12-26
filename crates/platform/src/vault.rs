//! Local TOTP 2FA Vault encrypted at rest with native Windows DPAPI (`CryptProtectData`).
//! Keys are cryptographically bound to the current Windows user logon; secrets are never logged.
use soul_core::totp::TotpAccount;
use std::path::Path;
use windows::Win32::Foundation::{LocalFree, HLOCAL};
use windows::Win32::Security::Cryptography::{CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB};

const ENTROPY: &[u8] = b"WindowsSoul.TotpVault.v1";

pub fn protect_bytes(plain: &[u8]) -> Option<Vec<u8>> {
    unsafe {
        let mut inp = CRYPT_INTEGER_BLOB { cbData: u32::try_from(plain.len()).ok()?, pbData: plain.as_ptr() as *mut u8 };
        let mut ent = CRYPT_INTEGER_BLOB { cbData: ENTROPY.len() as u32, pbData: ENTROPY.as_ptr() as *mut u8 };
        let mut out = CRYPT_INTEGER_BLOB::default();
        CryptProtectData(&inp, None, Some(&ent), None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out).ok()?;
        let _ = (&mut inp, &mut ent);
        let bytes = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        let _ = LocalFree(Some(HLOCAL(out.pbData as _)));
        Some(bytes)
    }
}

pub fn unprotect_bytes(cipher: &[u8]) -> Option<Vec<u8>> {
    unsafe {
        let mut inp = CRYPT_INTEGER_BLOB { cbData: u32::try_from(cipher.len()).ok()?, pbData: cipher.as_ptr() as *mut u8 };
        let mut ent = CRYPT_INTEGER_BLOB { cbData: ENTROPY.len() as u32, pbData: ENTROPY.as_ptr() as *mut u8 };
        let mut out = CRYPT_INTEGER_BLOB::default();
        CryptUnprotectData(&inp, None, Some(&ent), None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out).ok()?;
        let _ = (&mut inp, &mut ent);
        let bytes = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        let _ = LocalFree(Some(HLOCAL(out.pbData as _)));
        Some(bytes)
    }
}

pub fn load(path: &Path) -> Vec<TotpAccount> {
    let Ok(raw) = std::fs::read(path) else { return vec![] };
    let Some(plain) = unprotect_bytes(&raw) else { return vec![] };
    serde_json::from_slice(&plain).unwrap_or_default()
}

pub fn save(path: &Path, accounts: &[TotpAccount]) -> std::io::Result<()> {
    let json = serde_json::to_vec(accounts).map_err(std::io::Error::other)?;
    let cipher = protect_bytes(&json).ok_or_else(|| std::io::Error::other("DPAPI encryption failed"))?;
    soul_core::store::write_atomic(path, &cipher)
}

#[cfg(test)]
mod tests {
    use super::*;
    use soul_core::totp::TotpAlg;

    #[test]
    fn dpapi_vault_round_trips_encrypted_on_disk() {
        let p = std::env::temp_dir().join(format!("soul-vault-test-{}.bin", std::process::id()));
        let acc = vec![TotpAccount { id: "1".into(), issuer: "GitHub".into(), label: "gage".into(), secret: "JBSWY3DPEHPK3PXP".into(), digits: 6, period: 30, alg: TotpAlg::Sha1 }];
        save(&p, &acc).unwrap();
        let raw = std::fs::read(&p).unwrap();
        // Verify plaintext secret does NOT appear in ciphertext on disk!
        assert!(!raw.windows(16).any(|w| w == b"JBSWY3DPEHPK3PXP"));
        assert_eq!(load(&p), acc);
        let _ = std::fs::remove_file(&p);
    }
}
