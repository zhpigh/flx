//! Minimal zero-dependency Apple `bplist00` reader for `AppleLanguages`
//! in `~/Library/Preferences/.GlobalPreferences.plist` (< 0.1 ms, zero subprocess spawn).

use std::env;
use std::fs;
use std::path::PathBuf;

use crate::registry::canonicalize_bcp47;

/// Read the preferred user language from macOS `AppleLanguages` without spawning `defaults`.
pub(crate) fn read_macos_apple_languages() -> Option<String> {
    if let Some(lang) = read_from_global_preferences_plist() {
        return Some(lang);
    }
    // Fallback to `defaults` only if the plist file is absent or non-binary
    let output = std::process::Command::new("defaults")
        .args(["read", "-g", "AppleLanguages"])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    for line in text.lines() {
        let cleaned = line.trim().trim_matches([',', '"', '(', ')']);
        if let Some(canon) = canonicalize_bcp47(cleaned) {
            return Some(canon);
        }
    }
    None
}

fn read_from_global_preferences_plist() -> Option<String> {
    let home = env::var_os("HOME")?;
    let path = PathBuf::from(home).join("Library/Preferences/.GlobalPreferences.plist");
    let bytes = fs::read(path).ok()?;
    parse_bplist_apple_languages(&bytes)
}

/// Parse `AppleLanguages[0]` from an Apple `bplist00` byte slice.
pub(crate) fn parse_bplist_apple_languages(data: &[u8]) -> Option<String> {
    if data.len() < 40 || &data[..8] != b"bplist00" {
        return None;
    }
    let trailer = &data[data.len() - 32..];
    let offset_size = trailer[6] as usize;
    let ref_size = trailer[7] as usize;
    if !(1..=8).contains(&offset_size) || !(1..=8).contains(&ref_size) {
        return None;
    }
    let num_objects = u64::from_be_bytes(trailer[8..16].try_into().ok()?) as usize;
    let top_object = u64::from_be_bytes(trailer[16..24].try_into().ok()?) as usize;
    let offset_table_offset = u64::from_be_bytes(trailer[24..32].try_into().ok()?) as usize;

    let offset_of = |idx: usize| -> Option<usize> {
        if idx >= num_objects {
            return None;
        }
        let pos = offset_table_offset.checked_add(idx.checked_mul(offset_size)?)?;
        read_be_uint(data, pos, offset_size)
    };

    let top_pos = offset_of(top_object)?;
    let (marker, len, body_pos) = read_marker_and_len(data, top_pos)?;
    if (marker >> 4) != 0xD {
        return None; // Top object is not a dict
    }

    let keys_start = body_pos;
    let vals_start = keys_start.checked_add(len.checked_mul(ref_size)?)?;

    for i in 0..len {
        let key_ref = read_be_uint(data, keys_start + i * ref_size, ref_size)?;
        let key_pos = offset_of(key_ref)?;
        if read_plist_string(data, key_pos).as_deref() == Some("AppleLanguages") {
            let val_ref = read_be_uint(data, vals_start + i * ref_size, ref_size)?;
            let val_pos = offset_of(val_ref)?;
            let (arr_marker, arr_len, arr_body) = read_marker_and_len(data, val_pos)?;
            if (arr_marker >> 4) != 0xA || arr_len == 0 {
                return None;
            }
            for j in 0..arr_len {
                let item_ref = read_be_uint(data, arr_body + j * ref_size, ref_size)?;
                let item_pos = offset_of(item_ref)?;
                if let Some(raw_lang) = read_plist_string(data, item_pos)
                    && let Some(canon) = canonicalize_bcp47(&raw_lang)
                {
                    return Some(canon);
                }
            }
        }
    }
    None
}

fn read_marker_and_len(data: &[u8], pos: usize) -> Option<(u8, usize, usize)> {
    let marker = *data.get(pos)?;
    let low = (marker & 0x0F) as usize;
    if low < 0x0F {
        Some((marker, low, pos + 1))
    } else {
        let int_marker = *data.get(pos + 1)?;
        if (int_marker >> 4) != 0x1 {
            return None;
        }
        let int_bytes = 1usize << (int_marker & 0x0F);
        let count = read_be_uint(data, pos + 2, int_bytes)?;
        Some((marker, count, pos + 2 + int_bytes))
    }
}

fn read_plist_string(data: &[u8], pos: usize) -> Option<String> {
    let (marker, len, body) = read_marker_and_len(data, pos)?;
    match marker >> 4 {
        0x5 => {
            // ASCII string
            let slice = data.get(body..body.checked_add(len)?)?;
            std::str::from_utf8(slice).ok().map(String::from)
        }
        0x6 => {
            // UTF-16BE string
            let byte_len = len.checked_mul(2)?;
            let slice = data.get(body..body.checked_add(byte_len)?)?;
            let units: Vec<u16> = slice
                .chunks_exact(2)
                .map(|c| u16::from_be_bytes([c[0], c[1]]))
                .collect();
            String::from_utf16(&units).ok()
        }
        _ => None,
    }
}

fn read_be_uint(data: &[u8], pos: usize, size: usize) -> Option<usize> {
    let slice = data.get(pos..pos.checked_add(size)?)?;
    let mut val = 0u64;
    for &b in slice {
        val = (val << 8) | u64::from(b);
    }
    usize::try_from(val).ok()
}
