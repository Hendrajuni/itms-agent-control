use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::Read;
use std::path::Path;

pub fn bytes_to_hex(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        s.push_str(&format!("{:02x}", b));
    }
    s
}

pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

#[cfg(test)]
pub fn compute_bytes_sha256(data: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(data);
    bytes_to_hex(&hasher.finalize())
}

pub fn compute_file_sha256(path: &Path) -> Result<String, String> {
    let mut file =
        File::open(path).map_err(|e| format!("Failed to open file for SHA-256: {}", e))?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 65_536];
    loop {
        let n = file
            .read(&mut buf)
            .map_err(|e| format!("Failed to read file for SHA-256: {}", e))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(bytes_to_hex(&hasher.finalize()))
}

/// Verifies a file's SHA-256 digest against an expected hex string (case-insensitive).
pub fn verify_file_sha256(path: &Path, expected_hex: &str) -> Result<String, String> {
    let expected = expected_hex.trim().to_lowercase();
    if expected.len() != 64 || !expected.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(format!(
            "Invalid SHA-256 hash format from server: '{}'",
            expected_hex.trim()
        ));
    }
    let actual = compute_file_sha256(path)?;
    if !constant_time_eq(actual.as_bytes(), expected.as_bytes()) {
        return Err(format!(
            "SHA-256 verification FAILED! Expected {}, actual {}",
            expected, actual
        ));
    }
    Ok(actual)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn test_compute_bytes_sha256_known_vector() {
        // SHA-256("abc")
        let hash = compute_bytes_sha256(b"abc");
        assert_eq!(
            hash,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn test_verify_file_sha256_match_and_mismatch() {
        let tmp = std::env::temp_dir().join(format!(
            "itms_sha256_test_{}.bin",
            std::process::id()
        ));
        {
            let mut f = File::create(&tmp).expect("create temp file");
            f.write_all(b"itms-agent-control-integrity-check")
                .expect("write temp file");
        }

        let expected = compute_bytes_sha256(b"itms-agent-control-integrity-check");
        // Uppercase should also verify cleanly
        assert!(verify_file_sha256(&tmp, &expected.to_uppercase()).is_ok());

        // Mismatch must fail
        let wrong = "0".repeat(64);
        assert!(verify_file_sha256(&tmp, &wrong).is_err());

        // Malformed hash must fail
        assert!(verify_file_sha256(&tmp, "not-a-hash").is_err());

        let _ = std::fs::remove_file(&tmp);
    }
}
