//! Native Rust SHA-256 and ZIP extraction for `fm-mcp setup` (#54).
//!
//! Replaces shell calls to `sha256sum`/`shasum` and `unzip` so BepInEx verification and extraction
//! work identically on Linux, macOS, and Windows with no external archive/hash utilities.

use std::fs::{self, File};
use std::io::Read;
use std::path::{Component, Path, PathBuf};

use flate2::read::DeflateDecoder;
use sha2::{Digest, Sha256};

const EOCD_SIG: [u8; 4] = [0x50, 0x4b, 0x05, 0x06];
const CENTRAL_DIR_SIG: [u8; 4] = [0x50, 0x4b, 0x01, 0x02];
const LOCAL_FILE_SIG: [u8; 4] = [0x50, 0x4b, 0x03, 0x04];

/// Compute the lowercase hex SHA-256 digest of a file on disk.
pub fn sha256_file(path: &Path) -> Result<String, String> {
    let mut file = File::open(path).map_err(|e| format!("open {}: {e}", path.display()))?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file
            .read(&mut buf)
            .map_err(|e| format!("read {}: {e}", path.display()))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(64);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut hex, "{byte:02x}");
    }
    Ok(hex)
}

fn u16_le(bytes: &[u8], at: usize) -> Result<u16, String> {
    let slice = bytes
        .get(at..at + 2)
        .ok_or_else(|| "truncated ZIP header".to_string())?;
    Ok(u16::from_le_bytes([slice[0], slice[1]]))
}

fn u32_le(bytes: &[u8], at: usize) -> Result<u32, String> {
    let slice = bytes
        .get(at..at + 4)
        .ok_or_else(|| "truncated ZIP header".to_string())?;
    Ok(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

/// Sanitize a ZIP entry path, refusing absolute paths, drive prefixes, and `..` traversal.
fn safe_relative_path(raw_name: &str) -> Result<Option<PathBuf>, String> {
    let normalized = raw_name.replace('\\', "/");
    if normalized.starts_with('/') || normalized.contains(':') {
        return Err(format!("ZIP entry escapes destination: {raw_name:?}"));
    }
    let mut out = PathBuf::new();
    for part in Path::new(&normalized).components() {
        match part {
            Component::Normal(seg) => out.push(seg),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(format!("ZIP entry escapes destination: {raw_name:?}"));
            }
        }
    }
    if out.as_os_str().is_empty() {
        Ok(None)
    } else {
        Ok(Some(out))
    }
}

/// Extract a standard ZIP archive (Stored or Deflate entries) into `dest`.
pub fn extract_zip(archive: &Path, dest: &Path) -> Result<(), String> {
    let data = fs::read(archive).map_err(|e| format!("read {}: {e}", archive.display()))?;
    extract_zip_bytes(&data, dest)
}

/// Extract ZIP bytes into `dest`.
pub fn extract_zip_bytes(data: &[u8], dest: &Path) -> Result<(), String> {
    if data.len() < 22 {
        return Err("ZIP archive is too small".into());
    }
    // Locate End of Central Directory (EOCD) scanning backwards up to max 64 KiB comment.
    let min_pos = data.len().saturating_sub(22 + 65_535);
    let mut eocd_at = None;
    for pos in (min_pos..=data.len() - 22).rev() {
        if data[pos..pos + 4] == EOCD_SIG {
            let comment_len = u16_le(data, pos + 20)? as usize;
            if pos + 22 + comment_len == data.len() {
                eocd_at = Some(pos);
                break;
            }
        }
    }
    let eocd = eocd_at.ok_or_else(|| "not a valid ZIP archive (no EOCD signature)".to_string())?;
    let entry_count = u16_le(data, eocd + 10)? as usize;
    let cd_size = u32_le(data, eocd + 12)? as usize;
    let cd_offset = u32_le(data, eocd + 16)? as usize;
    if cd_offset
        .checked_add(cd_size)
        .is_none_or(|end| end > data.len())
    {
        return Err("ZIP central directory extends past end of file".into());
    }

    let mut pos = cd_offset;
    for _ in 0..entry_count {
        if data.get(pos..pos + 4) != Some(&CENTRAL_DIR_SIG) {
            return Err("corrupt ZIP central directory entry".into());
        }
        let method = u16_le(data, pos + 10)?;
        let expected_crc = u32_le(data, pos + 16)?;
        let comp_size = u32_le(data, pos + 20)? as usize;
        let uncomp_size = u32_le(data, pos + 24)? as usize;
        let name_len = u16_le(data, pos + 28)? as usize;
        let extra_len = u16_le(data, pos + 30)? as usize;
        let comment_len = u16_le(data, pos + 32)? as usize;
        let local_offset = u32_le(data, pos + 42)? as usize;

        let name_start = pos + 46;
        let name_end = name_start + name_len;
        let name_bytes = data
            .get(name_start..name_end)
            .ok_or_else(|| "truncated ZIP entry name".to_string())?;
        let raw_name = String::from_utf8_lossy(name_bytes);
        let is_dir = raw_name.ends_with('/') || raw_name.ends_with('\\');

        pos = name_end + extra_len + comment_len;

        let Some(rel) = safe_relative_path(&raw_name)? else {
            continue;
        };
        let target = dest.join(&rel);
        if is_dir {
            fs::create_dir_all(&target).map_err(|e| format!("create {}: {e}", target.display()))?;
            continue;
        }

        // Read local file header to find payload start.
        if data.get(local_offset..local_offset + 4) != Some(&LOCAL_FILE_SIG) {
            return Err(format!("corrupt local header for ZIP entry {raw_name:?}"));
        }
        let local_name_len = u16_le(data, local_offset + 26)? as usize;
        let local_extra_len = u16_le(data, local_offset + 28)? as usize;
        let payload_start = local_offset + 30 + local_name_len + local_extra_len;
        let payload_end = payload_start
            .checked_add(comp_size)
            .ok_or_else(|| "ZIP payload overflow".to_string())?;
        let payload = data
            .get(payload_start..payload_end)
            .ok_or_else(|| format!("truncated payload for ZIP entry {raw_name:?}"))?;

        let decoded: Vec<u8> = match method {
            0 => payload.to_vec(),
            8 => {
                let mut decoder = DeflateDecoder::new(payload);
                let mut out = Vec::with_capacity(uncomp_size);
                decoder
                    .read_to_end(&mut out)
                    .map_err(|e| format!("inflate {raw_name:?}: {e}"))?;
                out
            }
            other => {
                return Err(format!(
                    "unsupported ZIP compression method {other} for {raw_name:?}"
                ));
            }
        };

        if decoded.len() != uncomp_size {
            return Err(format!(
                "ZIP size mismatch for {raw_name:?}: expected {uncomp_size}, got {}",
                decoded.len()
            ));
        }
        let actual_crc = crc32(&decoded);
        if actual_crc != expected_crc {
            return Err(format!(
                "ZIP CRC-32 mismatch for {raw_name:?}: expected {expected_crc:08x}, got {actual_crc:08x}"
            ));
        }

        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("create {}: {e}", parent.display()))?;
        }
        fs::write(&target, &decoded).map_err(|e| format!("write {}: {e}", target.display()))?;
    }
    Ok(())
}

/// Standard IEEE 802.3 CRC-32 used by ZIP archives.
fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xffff_ffffu32;
    for &byte in bytes {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xedb8_8320 & mask);
        }
    }
    !crc
}

/// Build a tiny valid ZIP in memory (for tests), supporting Stored (0) and Deflate (8).
#[cfg(test)]
pub(crate) fn make_test_zip(entries: &[(&str, &[u8], bool)]) -> Vec<u8> {
    use flate2::{Compression, write::DeflateEncoder};
    use std::io::Write as _;

    let mut out = Vec::new();
    let mut cd = Vec::new();
    for &(name, content, deflate) in entries {
        let local_offset = out.len() as u32;
        let crc = crc32(content);
        let (method, payload): (u16, Vec<u8>) = if deflate {
            let mut enc = DeflateEncoder::new(Vec::new(), Compression::default());
            enc.write_all(content).unwrap();
            (8, enc.finish().unwrap())
        } else {
            (0, content.to_vec())
        };
        let name_bytes = name.as_bytes();
        // Local file header
        out.extend_from_slice(&LOCAL_FILE_SIG);
        out.extend_from_slice(&20u16.to_le_bytes()); // version needed
        out.extend_from_slice(&0u16.to_le_bytes()); // flags
        out.extend_from_slice(&method.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes()); // mod time/date
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        out.extend_from_slice(&(content.len() as u32).to_le_bytes());
        out.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // extra len
        out.extend_from_slice(name_bytes);
        out.extend_from_slice(&payload);

        // Central directory header
        cd.extend_from_slice(&CENTRAL_DIR_SIG);
        cd.extend_from_slice(&20u16.to_le_bytes());
        cd.extend_from_slice(&20u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&method.to_le_bytes());
        cd.extend_from_slice(&0u32.to_le_bytes());
        cd.extend_from_slice(&crc.to_le_bytes());
        cd.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        cd.extend_from_slice(&(content.len() as u32).to_le_bytes());
        cd.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u32.to_le_bytes());
        cd.extend_from_slice(&local_offset.to_le_bytes());
        cd.extend_from_slice(name_bytes);
    }
    let cd_offset = out.len() as u32;
    let cd_size = cd.len() as u32;
    out.extend_from_slice(&cd);
    out.extend_from_slice(&EOCD_SIG);
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_matches_known_vector() {
        let dir = std::env::temp_dir().join(format!("fm-mcp-sha-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("abc.txt");
        fs::write(&path, b"abc").unwrap();
        assert_eq!(
            sha256_file(&path).unwrap(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn extract_zip_handles_stored_and_deflated_entries_and_blocks_traversal() {
        let zip = make_test_zip(&[
            ("winhttp.dll", b"MZ-stored", false),
            (
                "BepInEx/core/BepInEx.Unity.IL2CPP.dll",
                b"deflated-core-bytes-12345",
                true,
            ),
        ]);
        let dir = std::env::temp_dir().join(format!("fm-mcp-zip-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        extract_zip_bytes(&zip, &dir).unwrap();
        assert_eq!(fs::read(dir.join("winhttp.dll")).unwrap(), b"MZ-stored");
        assert_eq!(
            fs::read(dir.join("BepInEx/core/BepInEx.Unity.IL2CPP.dll")).unwrap(),
            b"deflated-core-bytes-12345"
        );
        let _ = fs::remove_dir_all(&dir);

        let evil = make_test_zip(&[("../escape.txt", b"nope", false)]);
        let err = extract_zip_bytes(&evil, Path::new("/tmp/fm-mcp-evil")).unwrap_err();
        assert!(err.contains("escapes"), "{err}");
    }
}
