//! Pure-Rust RFC 6238 TOTP 2FA authenticator (SHA-1 / SHA-256 / SHA-512, Base32, `otpauth://` parser).
//! Zero external crypto crates; secrets are encrypted at rest by Windows DPAPI in `soul-platform::vault`.
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TotpAlg {
    #[default]
    Sha1,
    Sha256,
    Sha512,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TotpAccount {
    pub id: String,
    pub issuer: String,
    pub label: String,
    /// Normalized uppercase Base32 secret (no whitespace or padding).
    pub secret: String,
    pub digits: u32,
    pub period: u64,
    pub alg: TotpAlg,
}

impl TotpAccount {
    /// Compute the live TOTP code and remaining seconds in the current window at `unix_secs`.
    pub fn code_at(&self, unix_secs: u64) -> Option<(String, u32)> {
        let key = base32_decode(&self.secret)?;
        if key.is_empty() {
            return None;
        }
        let period = self.period.max(1);
        let digits = self.digits.clamp(6, 8);
        let counter = unix_secs / period;
        let rem = (period - (unix_secs % period)) as u32;
        let msg = counter.to_be_bytes();
        let hash = match self.alg {
            TotpAlg::Sha1 => hmac(&key, &msg, 64, sha1),
            TotpAlg::Sha256 => hmac(&key, &msg, 64, sha256),
            TotpAlg::Sha512 => hmac(&key, &msg, 128, sha512),
        };
        let off = (*hash.last()? & 0x0F) as usize;
        if off + 4 > hash.len() {
            return None;
        }
        let bin = ((u32::from(hash[off]) & 0x7F) << 24) | (u32::from(hash[off + 1]) << 16) | (u32::from(hash[off + 2]) << 8) | u32::from(hash[off + 3]);
        let modulo = 10u32.pow(digits);
        let code = format!("{:0width$}", bin % modulo, width = digits as usize);
        Some((code, rem))
    }

    pub fn display_name(&self) -> String {
        if !self.issuer.is_empty() && !self.label.is_empty() && !self.label.eq_ignore_ascii_case(&self.issuer) {
            format!("{} ({})", self.issuer, self.label)
        } else if !self.issuer.is_empty() {
            self.issuer.clone()
        } else if !self.label.is_empty() {
            self.label.clone()
        } else {
            "2FA Account".into()
        }
    }
}

/// Parse an `otpauth://totp/...` URI OR convenient manual entry (`"GitHub | SECRET"` / `"GitHub: SECRET"` / raw Base32).
pub fn parse_input(raw: &str, now_id: u64) -> Result<TotpAccount, &'static str> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Enter an otpauth:// URI or Name: BASE32SECRET");
    }
    if trimmed.to_ascii_lowercase().starts_with("otpauth://") {
        return parse_otpauth(trimmed, now_id);
    }

    let (issuer, secret_part) = if let Some((l, r)) = trimmed.split_once('|').or_else(|| trimmed.split_once(':')) { (l.trim().to_string(), r.trim()) } else { ("Account".to_string(), trimmed) };
    let secret = clean_base32(secret_part);
    if base32_decode(&secret).filter(|k| !k.is_empty()).is_none() {
        return Err("Invalid Base32 secret key");
    }
    Ok(TotpAccount { id: format!("totp-{now_id}"), issuer, label: String::new(), secret, digits: 6, period: 30, alg: TotpAlg::Sha1 })
}

fn parse_otpauth(uri: &str, now_id: u64) -> Result<TotpAccount, &'static str> {
    let rest = uri.get(10..).ok_or("Invalid otpauth URI")?;
    let (kind, rest) = rest.split_once('/').ok_or("Invalid otpauth URI")?;
    if !kind.eq_ignore_ascii_case("totp") {
        return Err("Only TOTP (time-based) URIs are supported");
    }
    let (raw_label, query) = rest.split_once('?').ok_or("Missing secret parameter")?;
    let decoded_label = pct_decode(raw_label);
    let (mut issuer, mut label) = match decoded_label.split_once(':') {
        Some((i, a)) => (i.trim().to_string(), a.trim().to_string()),
        None => (String::new(), decoded_label.trim().to_string()),
    };
    let mut secret = String::new();
    let mut digits = 6u32;
    let mut period = 30u64;
    let mut alg = TotpAlg::Sha1;

    for pair in query.split('&') {
        let Some((k, v)) = pair.split_once('=') else { continue };
        let val = pct_decode(v);
        match k.to_ascii_lowercase().as_str() {
            "secret" => secret = clean_base32(&val),
            "issuer" if !val.trim().is_empty() => issuer = val.trim().to_string(),
            "digits" => {
                if let Ok(d) = val.parse::<u32>() {
                    digits = d.clamp(6, 8);
                }
            }
            "period" => {
                if let Ok(p) = val.parse::<u64>() {
                    period = p.clamp(10, 300);
                }
            }
            "algorithm" => {
                alg = match val.to_ascii_uppercase().as_str() {
                    "SHA256" => TotpAlg::Sha256,
                    "SHA512" => TotpAlg::Sha512,
                    _ => TotpAlg::Sha1,
                };
            }
            _ => {}
        }
    }
    if base32_decode(&secret).filter(|k| !k.is_empty()).is_none() {
        return Err("Invalid or missing Base32 secret");
    }
    if issuer.is_empty() && !label.is_empty() {
        issuer = std::mem::take(&mut label);
    }
    Ok(TotpAccount { id: format!("totp-{now_id}"), issuer, label, secret, digits, period, alg })
}

fn clean_base32(s: &str) -> String {
    s.chars().filter(|c| !c.is_whitespace() && *c != '-' && *c != '=').map(|c| c.to_ascii_uppercase()).collect()
}

pub fn base32_decode(input: &str) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mut buf = 0u32;
    let mut bits = 0u8;
    for ch in input.chars() {
        if ch.is_whitespace() || ch == '-' || ch == '=' {
            continue;
        }
        let val = match ch.to_ascii_uppercase() {
            'A'..='Z' => (ch.to_ascii_uppercase() as u32) - ('A' as u32),
            '2'..='7' => (ch as u32) - ('2' as u32) + 26,
            _ => return None,
        };
        buf = (buf << 5) | val;
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            out.push(((buf >> bits) & 0xFF) as u8);
        }
    }
    Some(out)
}

fn pct_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Ok(hex) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(hex);
                i += 3;
                continue;
            }
        } else if b[i] == b'+' {
            out.push(b' ');
            i += 1;
            continue;
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hmac(key: &[u8], msg: &[u8], block_size: usize, hash_fn: fn(&[u8]) -> Vec<u8>) -> Vec<u8> {
    let mut k = if key.len() > block_size { hash_fn(key) } else { key.to_vec() };
    k.resize(block_size, 0);
    let mut ipad = vec![0x36u8; block_size];
    let mut opad = vec![0x5Cu8; block_size];
    for i in 0..block_size {
        ipad[i] ^= k[i];
        opad[i] ^= k[i];
    }
    ipad.extend_from_slice(msg);
    let inner = hash_fn(&ipad);
    opad.extend_from_slice(&inner);
    hash_fn(&opad)
}

fn sha1(data: &[u8]) -> Vec<u8> {
    let mut h = [0x6745_2301u32, 0xEFCD_AB89, 0x98BA_DCFE, 0x1032_5476, 0xC3D2_E1F0];
    let bit_len = (data.len() as u64) * 8;
    let mut msg = data.to_vec();
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());
    for chunk in msg.as_chunks::<64>().0 {
        let mut w = [0u32; 80];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([chunk[4 * i], chunk[4 * i + 1], chunk[4 * i + 2], chunk[4 * i + 3]]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let (mut a, mut b, mut c, mut d, mut e) = (h[0], h[1], h[2], h[3], h[4]);
        for (i, &wi) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | ((!b) & d), 0x5A82_7999),
                20..=39 => (b ^ c ^ d, 0x6ED9_EBA1),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1B_BCDC),
                _ => (b ^ c ^ d, 0xCA62_C1D6),
            };
            let temp = a.rotate_left(5).wrapping_add(f).wrapping_add(e).wrapping_add(k).wrapping_add(wi);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
    }
    h.iter().flat_map(|x| x.to_be_bytes()).collect()
}

pub(crate) fn sha256(data: &[u8]) -> Vec<u8> {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
        0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
        0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
        0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3, 0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
    ];
    let mut h: [u32; 8] = [0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19];
    let bit_len = (data.len() as u64) * 8;
    let mut msg = data.to_vec();
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());
    for chunk in msg.as_chunks::<64>().0 {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([chunk[4 * i], chunk[4 * i + 1], chunk[4 * i + 2], chunk[4 * i + 3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh.wrapping_add(s1).wrapping_add(ch).wrapping_add(K[i]).wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        for (hv, v) in h.iter_mut().zip([a, b, c, d, e, f, g, hh]) {
            *hv = hv.wrapping_add(v);
        }
    }
    h.iter().flat_map(|x| x.to_be_bytes()).collect()
}

fn sha512(data: &[u8]) -> Vec<u8> {
    const K: [u64; 80] = [
        0x428a2f98d728ae22,
        0x7137449123ef65cd,
        0xb5c0fbcfec4d3b2f,
        0xe9b5dba58189dbbc,
        0x3956c25bf348b538,
        0x59f111f1b605d019,
        0x923f82a4af194f9b,
        0xab1c5ed5da6d8118,
        0xd807aa98a3030242,
        0x12835b0145706fbe,
        0x243185be4ee4b28c,
        0x550c7dc3d5ffb4e2,
        0x72be5d74f27b896f,
        0x80deb1fe3b1696b1,
        0x9bdc06a725c71235,
        0xc19bf174cf692694,
        0xe49b69c19ef14ad2,
        0xefbe4786384f25e3,
        0x0fc19dc68b8cd5b5,
        0x240ca1cc77ac9c65,
        0x2de92c6f592b0275,
        0x4a7484aa6ea6e483,
        0x5cb0a9dcbd41fbd4,
        0x76f988da831153b5,
        0x983e5152ee66dfab,
        0xa831c66d2db43210,
        0xb00327c898fb213f,
        0xbf597fc7beef0ee4,
        0xc6e00bf33da88fc2,
        0xd5a79147930aa725,
        0x06ca6351e003826f,
        0x142929670a0e6e70,
        0x27b70a8546d22ffc,
        0x2e1b21385c26c926,
        0x4d2c6dfc5ac42aed,
        0x53380d139d95b3df,
        0x650a73548baf63de,
        0x766a0abb3c77b2a8,
        0x81c2c92e47edaee6,
        0x92722c851482353b,
        0xa2bfe8a14cf10364,
        0xa81a664bbc423001,
        0xc24b8b70d0f89791,
        0xc76c51a30654be30,
        0xd192e819d6ef5218,
        0xd69906245565a910,
        0xf40e35855771202a,
        0x106aa07032bbd1b8,
        0x19a4c116b8d2d0c8,
        0x1e376c085141ab53,
        0x2748774cdf8eeb99,
        0x34b0bcb5e19b48a8,
        0x391c0cb3c5c95a63,
        0x4ed8aa4ae3418acb,
        0x5b9cca4f7763e373,
        0x682e6ff3d6b2b8a3,
        0x748f82ee5defb2fc,
        0x78a5636f43172f60,
        0x84c87814a1f0ab72,
        0x8cc702081a6439ec,
        0x90befffa23631e28,
        0xa4506cebde82bde9,
        0xbef9a3f7b2c67915,
        0xc67178f2e372532b,
        0xca273eceea26619c,
        0xd186b8c721c0c207,
        0xeada7dd6cde0eb1e,
        0xf57d4f7fee6ed178,
        0x06f067aa72176fba,
        0x0a637dc5a2c898a6,
        0x113f9804bef90dae,
        0x1b710b35131c471b,
        0x28db77f523047d84,
        0x32caab7b40c72493,
        0x3c9ebe0a15c9bebc,
        0x431d67c49c100d4c,
        0x4cc5d4becb3e42b6,
        0x597f299cfc657e2a,
        0x5fcb6fab3ad6faec,
        0x6c44198c4a475817,
    ];
    let mut h: [u64; 8] = [0x6a09e667f3bcc908, 0xbb67ae8584caa73b, 0x3c6ef372fe94f82b, 0xa54ff53a5f1d36f1, 0x510e527fade682d1, 0x9b05688c2b3e6c1f, 0x1f83d9abfb41bd6b, 0x5be0cd19137e2179];
    let bit_len = (data.len() as u128) * 8;
    let mut msg = data.to_vec();
    msg.push(0x80);
    while (msg.len() % 128) != 112 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());
    for chunk in msg.as_chunks::<128>().0 {
        let mut w = [0u64; 80];
        for i in 0..16 {
            w[i] = u64::from_be_bytes([chunk[8 * i], chunk[8 * i + 1], chunk[8 * i + 2], chunk[8 * i + 3], chunk[8 * i + 4], chunk[8 * i + 5], chunk[8 * i + 6], chunk[8 * i + 7]]);
        }
        for i in 16..80 {
            let s0 = w[i - 15].rotate_right(1) ^ w[i - 15].rotate_right(8) ^ (w[i - 15] >> 7);
            let s1 = w[i - 2].rotate_right(19) ^ w[i - 2].rotate_right(61) ^ (w[i - 2] >> 6);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..80 {
            let s1 = e.rotate_right(14) ^ e.rotate_right(18) ^ e.rotate_right(41);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh.wrapping_add(s1).wrapping_add(ch).wrapping_add(K[i]).wrapping_add(w[i]);
            let s0 = a.rotate_right(28) ^ a.rotate_right(34) ^ a.rotate_right(39);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        for (hv, v) in h.iter_mut().zip([a, b, c, d, e, f, g, hh]) {
            *hv = hv.wrapping_add(v);
        }
    }
    h.iter().flat_map(|x| x.to_be_bytes()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    // Official RFC 6238 Appendix B test vectors (time = 59s, 8 digits).
    #[test]
    fn rfc6238_test_vectors() {
        // ASCII "12345678901234567890" -> Base32 GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ
        let a1 = TotpAccount { id: "1".into(), issuer: "Test".into(), label: "".into(), secret: "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ".into(), digits: 8, period: 30, alg: TotpAlg::Sha1 };
        assert_eq!(a1.code_at(59), Some(("94287082".into(), 1)));

        // ASCII "12345678901234567890123456789012" (32 bytes)
        let a256 =
            TotpAccount { id: "2".into(), issuer: "Test".into(), label: "".into(), secret: "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQGEZA".into(), digits: 8, period: 30, alg: TotpAlg::Sha256 };
        assert_eq!(a256.code_at(59), Some(("46119246".into(), 1)));

        // ASCII "1234567890123456789012345678901234567890123456789012345678901234" (64 bytes)
        let a512 = TotpAccount {
            id: "3".into(),
            issuer: "Test".into(),
            label: "".into(),
            secret: "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQGEZDGNA".into(),
            digits: 8,
            period: 30,
            alg: TotpAlg::Sha512,
        };
        assert_eq!(a512.code_at(59), Some(("90693936".into(), 1)));
    }

    #[test]
    fn parses_otpauth_uri_and_manual_formats() {
        let a = parse_input("otpauth://totp/GitHub:gage%40example.com?secret=JBSWY3DPEHPK3PXP&issuer=GitHub&digits=6&period=30", 1).unwrap();
        assert_eq!((a.issuer.as_str(), a.label.as_str(), a.digits, a.period), ("GitHub", "gage@example.com", 6, 30));

        let b = parse_input("Discord | jbsw y3dp ehpk 3pxp", 2).unwrap();
        assert_eq!(b.issuer, "Discord");
        assert_eq!(b.secret, "JBSWY3DPEHPK3PXP");
        assert!(parse_input("Bad: 12345!!!", 3).is_err());
    }
}
