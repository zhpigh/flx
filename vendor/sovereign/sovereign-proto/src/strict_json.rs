use crate::error::ProtoError;
use std::collections::HashSet;

/// Maximum JSON nesting depth enforced by the strict duplicate-key validator (anti-DoS).
pub const MAX_JSON_DEPTH: usize = 128;

/// Zero-dependency RFC 8259 strict JSON validator that recursively walks every object and array
/// and hard-rejects duplicate object keys (including Unicode escape equivalents such as
/// `"ok"` and `"\u006fk"`) before `serde_json::Value` silently deduplicates them.
pub fn validate_no_duplicate_keys(raw: &str) -> Result<(), ProtoError> {
    let mut parser = StrictJsonValidator::new(raw);
    parser.skip_ws();
    parser.parse_value("$", 0)?;
    parser.skip_ws();
    if parser.pos != parser.bytes.len() {
        return Err(ProtoError::InvalidJson(format!(
            "trailing non-whitespace data at byte offset {}",
            parser.pos
        )));
    }
    Ok(())
}

struct StrictJsonValidator<'a> {
    raw: &'a str,
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> StrictJsonValidator<'a> {
    const fn new(raw: &'a str) -> Self {
        Self {
            raw,
            bytes: raw.as_bytes(),
            pos: 0,
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn bump(&mut self) -> Option<u8> {
        let b = self.peek()?;
        self.pos += 1;
        Some(b)
    }

    fn skip_ws(&mut self) {
        while let Some(b) = self.peek() {
            if matches!(b, b' ' | b'\t' | b'\r' | b'\n') {
                self.pos += 1;
            } else {
                break;
            }
        }
    }

    fn parse_value(&mut self, path: &str, depth: usize) -> Result<(), ProtoError> {
        if depth > MAX_JSON_DEPTH {
            return Err(ProtoError::InvalidJson(format!(
                "JSON nesting depth exceeds {MAX_JSON_DEPTH} at {path}"
            )));
        }
        self.skip_ws();
        match self.peek() {
            Some(b'{') => self.parse_object(path, depth + 1),
            Some(b'[') => self.parse_array(path, depth + 1),
            Some(b'"') => self.skip_string(),
            Some(b't') => self.expect_literal(b"true"),
            Some(b'f') => self.expect_literal(b"false"),
            Some(b'n') => self.expect_literal(b"null"),
            Some(b'-' | b'0'..=b'9') => self.parse_number(),
            Some(other) => Err(ProtoError::InvalidJson(format!(
                "unexpected byte 0x{other:02x} at offset {}",
                self.pos
            ))),
            None => Err(ProtoError::InvalidJson(
                "unexpected end of JSON input".to_string(),
            )),
        }
    }

    fn parse_object(&mut self, path: &str, depth: usize) -> Result<(), ProtoError> {
        self.bump(); // '{'
        self.skip_ws();
        if self.peek() == Some(b'}') {
            self.bump();
            return Ok(());
        }

        let mut seen: HashSet<String> = HashSet::new();
        loop {
            self.skip_ws();
            if self.peek() != Some(b'"') {
                return Err(ProtoError::InvalidJson(format!(
                    "expected object key string at offset {}",
                    self.pos
                )));
            }
            let key = self.parse_string()?;
            let child_path = format!("{path}.{key}");
            if !seen.insert(key.clone()) {
                return Err(ProtoError::DuplicateJsonKey {
                    key,
                    path: child_path,
                });
            }

            self.skip_ws();
            if self.bump() != Some(b':') {
                return Err(ProtoError::InvalidJson(format!(
                    "expected ':' after object key at offset {}",
                    self.pos
                )));
            }

            self.parse_value(&child_path, depth)?;
            self.skip_ws();
            match self.bump() {
                Some(b',') => continue,
                Some(b'}') => return Ok(()),
                _ => {
                    return Err(ProtoError::InvalidJson(format!(
                        "expected ',' or '}}' in object at offset {}",
                        self.pos
                    )));
                }
            }
        }
    }

    fn parse_array(&mut self, path: &str, depth: usize) -> Result<(), ProtoError> {
        self.bump(); // '['
        self.skip_ws();
        if self.peek() == Some(b']') {
            self.bump();
            return Ok(());
        }

        let mut idx = 0usize;
        loop {
            let child_path = format!("{path}[{idx}]");
            self.parse_value(&child_path, depth)?;
            idx += 1;
            self.skip_ws();
            match self.bump() {
                Some(b',') => continue,
                Some(b']') => return Ok(()),
                _ => {
                    return Err(ProtoError::InvalidJson(format!(
                        "expected ',' or ']' in array at offset {}",
                        self.pos
                    )));
                }
            }
        }
    }

    /// Validates a JSON string value in strictly `O(N)` time with zero heap allocation.
    fn skip_string(&mut self) -> Result<(), ProtoError> {
        if self.bump() != Some(b'"') {
            return Err(ProtoError::InvalidJson(format!(
                "expected opening quote at offset {}",
                self.pos
            )));
        }
        while self.pos < self.bytes.len() {
            // Fast O(N) bulk scan over all unescaped bytes (ASCII >= 0x20 and UTF-8 >= 0x80).
            while self.pos < self.bytes.len() {
                let b = self.bytes[self.pos];
                if b >= 0x20 && b != b'"' && b != b'\\' {
                    self.pos += 1;
                } else {
                    break;
                }
            }
            match self.peek() {
                Some(b'"') => {
                    self.bump();
                    return Ok(());
                }
                Some(b'\\') => {
                    self.bump();
                    let _ = self.parse_escape_char()?;
                }
                Some(ctrl) => {
                    return Err(ProtoError::InvalidJson(format!(
                        "unescaped control character 0x{ctrl:02x} in string at offset {}",
                        self.pos
                    )));
                }
                None => break,
            }
        }
        Err(ProtoError::InvalidJson(
            "unterminated JSON string".to_string(),
        ))
    }

    /// Parses and unescapes a JSON string (object key) in strictly `O(N)` time using bulk
    /// slices from the already-validated UTF-8 `&str` input.
    fn parse_string(&mut self) -> Result<String, ProtoError> {
        if self.bump() != Some(b'"') {
            return Err(ProtoError::InvalidJson(format!(
                "expected opening quote at offset {}",
                self.pos
            )));
        }
        let mut out = String::new();
        while self.pos < self.bytes.len() {
            let chunk_start = self.pos;
            // All UTF-8 multibyte lead/continuation bytes are >= 0x80, so stopping only at
            // ASCII bytes (`"`, `\`, or control < 0x20) always lands on a valid UTF-8 boundary.
            while self.pos < self.bytes.len() {
                let b = self.bytes[self.pos];
                if b >= 0x20 && b != b'"' && b != b'\\' {
                    self.pos += 1;
                } else {
                    break;
                }
            }
            if self.pos > chunk_start {
                out.push_str(&self.raw[chunk_start..self.pos]);
            }
            match self.peek() {
                Some(b'"') => {
                    self.bump();
                    return Ok(out);
                }
                Some(b'\\') => {
                    self.bump();
                    out.push(self.parse_escape_char()?);
                }
                Some(ctrl) => {
                    return Err(ProtoError::InvalidJson(format!(
                        "unescaped control character 0x{ctrl:02x} in string at offset {}",
                        self.pos
                    )));
                }
                None => break,
            }
        }
        Err(ProtoError::InvalidJson(
            "unterminated JSON string".to_string(),
        ))
    }

    fn parse_escape_char(&mut self) -> Result<char, ProtoError> {
        let Some(esc) = self.bump() else {
            return Err(ProtoError::InvalidJson(
                "unterminated string escape".to_string(),
            ));
        };
        match esc {
            b'"' => Ok('"'),
            b'\\' => Ok('\\'),
            b'/' => Ok('/'),
            b'b' => Ok('\u{0008}'),
            b'f' => Ok('\u{000C}'),
            b'n' => Ok('\n'),
            b'r' => Ok('\r'),
            b't' => Ok('\t'),
            b'u' => {
                let code = self.parse_hex4()?;
                if (0xD800..=0xDBFF).contains(&code) {
                    // High surrogate MUST be followed by \uXXXX low surrogate.
                    if self.bump() != Some(b'\\') || self.bump() != Some(b'u') {
                        return Err(ProtoError::InvalidJson(
                            "unpaired high UTF-16 surrogate in JSON string".to_string(),
                        ));
                    }
                    let low = self.parse_hex4()?;
                    if !(0xDC00..=0xDFFF).contains(&low) {
                        return Err(ProtoError::InvalidJson(
                            "invalid low UTF-16 surrogate in JSON string".to_string(),
                        ));
                    }
                    let combined =
                        0x10000 + (((u32::from(code) - 0xD800) << 10) | (u32::from(low) - 0xDC00));
                    char::from_u32(combined).ok_or_else(|| {
                        ProtoError::InvalidJson(
                            "invalid Unicode scalar from surrogate pair".to_string(),
                        )
                    })
                } else if (0xDC00..=0xDFFF).contains(&code) {
                    Err(ProtoError::InvalidJson(
                        "unexpected low UTF-16 surrogate in JSON string".to_string(),
                    ))
                } else {
                    char::from_u32(u32::from(code)).ok_or_else(|| {
                        ProtoError::InvalidJson("invalid unicode escape".to_string())
                    })
                }
            }
            other => Err(ProtoError::InvalidJson(format!(
                "invalid escape sequence \\{}",
                other as char
            ))),
        }
    }

    fn parse_hex4(&mut self) -> Result<u16, ProtoError> {
        if self.pos + 4 > self.bytes.len() {
            return Err(ProtoError::InvalidJson(
                "truncated \\uXXXX escape".to_string(),
            ));
        }
        let mut val: u16 = 0;
        for _ in 0..4 {
            let b = self.bump().unwrap();
            let digit = match b {
                b'0'..=b'9' => u16::from(b - b'0'),
                b'a'..=b'f' => u16::from(b - b'a' + 10),
                b'A'..=b'F' => u16::from(b - b'A' + 10),
                _ => {
                    return Err(ProtoError::InvalidJson(format!(
                        "invalid hex digit in \\uXXXX escape at offset {}",
                        self.pos
                    )));
                }
            };
            val = (val << 4) | digit;
        }
        Ok(val)
    }

    fn expect_literal(&mut self, lit: &[u8]) -> Result<(), ProtoError> {
        if self.bytes[self.pos..].starts_with(lit) {
            self.pos += lit.len();
            Ok(())
        } else {
            Err(ProtoError::InvalidJson(format!(
                "invalid literal at offset {}",
                self.pos
            )))
        }
    }

    fn parse_number(&mut self) -> Result<(), ProtoError> {
        if self.peek() == Some(b'-') {
            self.bump();
        }
        match self.peek() {
            Some(b'0') => {
                self.bump();
            }
            Some(b'1'..=b'9') => {
                self.bump();
                while matches!(self.peek(), Some(b'0'..=b'9')) {
                    self.bump();
                }
            }
            _ => {
                return Err(ProtoError::InvalidJson(format!(
                    "invalid number at offset {}",
                    self.pos
                )));
            }
        }
        if self.peek() == Some(b'.') {
            self.bump();
            if !matches!(self.peek(), Some(b'0'..=b'9')) {
                return Err(ProtoError::InvalidJson(format!(
                    "expected digit after decimal point at offset {}",
                    self.pos
                )));
            }
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.bump();
            }
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            self.bump();
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.bump();
            }
            if !matches!(self.peek(), Some(b'0'..=b'9')) {
                return Err(ProtoError::InvalidJson(format!(
                    "expected exponent digit at offset {}",
                    self.pos
                )));
            }
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.bump();
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_duplicate_keys_flat_nested_and_unicode_escaped() {
        let cases = [
            r#"{"ok":false,"ok":true}"#,
            r#"{"confirm":false,"confirm":true}"#,
            r#"{"outer":{"a":1,"b":{"k":1,"k":2}}}"#,
            r#"{"items":[{"x":1},{"y":2,"y":3}]}"#,
            r#"{"ok":false,"\u006fk":true}"#,
            r#"{"confirm":false,"c\u006fnfirm":true}"#,
        ];

        for raw in cases {
            let err = validate_no_duplicate_keys(raw)
                .expect_err(&format!("expected duplicate-key rejection for {raw}"));
            assert_eq!(err.code(), "DUPLICATE_JSON_KEY", "payload={raw}");
        }
    }

    #[test]
    fn accepts_valid_json_with_same_keys_in_distinct_scopes() {
        let valid = [
            r#"{"ok":true,"id":42,"nested":{"ok":false,"items":[{"ok":true},{"ok":false}]}}"#,
            r#"{"emoji":"\uD83D\uDE80","cjk":"中文键名","num":-12.34e+5,"flag":null}"#,
            r#"[]"#,
            r#"{}"#,
        ];
        for raw in valid {
            validate_no_duplicate_keys(raw).unwrap_or_else(|e| panic!("rejected valid {raw}: {e}"));
        }
    }

    #[test]
    fn rejects_trailing_garbage_and_excessive_nesting() {
        assert_eq!(
            validate_no_duplicate_keys(r#"{"ok":true}{"ok":false}"#)
                .unwrap_err()
                .code(),
            "INVALID_JSON"
        );
        let deep = format!(
            "{}{}",
            "[".repeat(MAX_JSON_DEPTH + 5),
            "]".repeat(MAX_JSON_DEPTH + 5)
        );
        assert_eq!(
            validate_no_duplicate_keys(&deep).unwrap_err().code(),
            "INVALID_JSON"
        );
    }

    #[test]
    fn parses_250kib_string_with_unicode_escapes_in_linear_time() {
        use std::time::Instant;

        // Construct a ~250 KiB JSON payload mixing ASCII, multi-byte UTF-8, and \uXXXX escapes
        // (under MAX_UDS_LINE_BYTES = 256 KiB) to prove strictly O(N) parsing with zero O(N^2) DoS.
        let chunk = "sovereign-中文-\\u006fk-\\uD83D\\uDE80-";
        let repeats = (250 * 1024) / chunk.len();
        let big_str = chunk.repeat(repeats);
        let payload = format!(
            r#"{{"id":1,"blob":"{big_str}","nested":{{"\u006b1":"v1","k2":"{}"}}}}"#,
            "x".repeat(4096)
        );
        assert!(payload.len() >= 250 * 1024);

        let start = Instant::now();
        validate_no_duplicate_keys(&payload).expect("valid 250 KiB payload");
        let elapsed_ms = start.elapsed().as_secs_f64() * 1000.0;
        assert!(
            elapsed_ms < 50.0,
            "250 KiB strict JSON validation took {elapsed_ms:.2}ms (expected < 50ms O(N))"
        );

        // Duplicate key at the very tail of a 250 KiB object MUST still be rejected in O(N).
        let dup_payload = format!(r#"{{"blob":"{big_str}","ok":false,"\u006fk":true}}"#);
        let dup_start = Instant::now();
        let err = validate_no_duplicate_keys(&dup_payload).unwrap_err();
        let dup_ms = dup_start.elapsed().as_secs_f64() * 1000.0;
        assert_eq!(err.code(), "DUPLICATE_JSON_KEY");
        assert!(
            dup_ms < 50.0,
            "250 KiB duplicate-key check took {dup_ms:.2}ms (expected < 50ms O(N))"
        );
    }
}
