//! Case-insensitive macOS/Linux/Windows user path & home redaction helpers for `FeedbackSanitizer`.

use crate::feedback::schema::RedactionReport;

pub(crate) fn redact_paths_and_user(
    input: &str,
    os_home: Option<&str>,
    os_user: Option<&str>,
    report: &mut RedactionReport,
) -> String {
    let mut text = input.to_string();
    if let Some(home) = os_home {
        let (next, hits) = replace_ascii_case_insensitive(&text, home, "[REDACTED_HOME]");
        report.paths_and_users_stripped += hits;
        text = next;
        if home.contains('\\') {
            let escaped = home.replace('\\', "\\\\");
            let (next2, hits2) = replace_ascii_case_insensitive(&text, &escaped, "[REDACTED_HOME]");
            report.paths_and_users_stripped += hits2;
            text = next2;
        }
    }
    text = redact_all_user_dir_prefixes(&text, report);
    if let Some(user) = os_user
        && user.len() >= 3
    {
        let (next, hits) = redact_standalone_user(&text, user);
        report.paths_and_users_stripped += hits;
        text = next;
    }
    text
}

fn match_user_dir_prefix_len(slice: &str) -> Option<usize> {
    let bytes = slice.as_bytes();
    if bytes.len() >= 7 && bytes[..7].eq_ignore_ascii_case(b"/users/") {
        return Some(7);
    }
    if bytes.len() >= 6 && bytes[..6].eq_ignore_ascii_case(b"/home/") {
        return Some(6);
    }
    if bytes.len() >= 11
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && bytes[2..11].eq_ignore_ascii_case(b"\\\\users\\\\")
    {
        return Some(11);
    }
    if bytes.len() >= 9
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && (bytes[2..9].eq_ignore_ascii_case(b"\\users\\")
            || bytes[2..9].eq_ignore_ascii_case(b"/users/"))
    {
        return Some(9);
    }
    None
}

fn redact_all_user_dir_prefixes(input: &str, report: &mut RedactionReport) -> String {
    let mut out = String::with_capacity(input.len());
    let mut i = 0usize;
    while i < input.len() {
        let slice = &input[i..];
        if let Some(plen) = match_user_dir_prefix_len(slice) {
            let prefix = &slice[..plen];
            let after = &slice[plen..];
            if after.starts_with("[REDACTED_USER]") {
                out.push_str(prefix);
                out.push_str("[REDACTED_USER]");
                i += plen + "[REDACTED_USER]".len();
                continue;
            }
            let user_end = after
                .find(|c: char| {
                    c.is_whitespace()
                        || matches!(c, '/' | '\\' | '"' | '\'' | ',' | ';' | ')' | ']' | '}')
                })
                .unwrap_or(after.len());
            out.push_str(prefix);
            if user_end > 0 {
                out.push_str("[REDACTED_USER]");
                report.paths_and_users_stripped += 1;
                i += plen + user_end;
            } else {
                i += plen;
            }
            continue;
        }
        let ch = slice.chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

pub(crate) fn has_unredacted_user_path(s: &str) -> bool {
    let mut i = 0usize;
    while i < s.len() {
        let slice = &s[i..];
        if let Some(plen) = match_user_dir_prefix_len(slice) {
            let after = &slice[plen..];
            if let Some(rest) = after.strip_prefix("[REDACTED_USER]") {
                i = s.len() - rest.len();
                continue;
            }
            return true;
        }
        let ch = slice.chars().next().unwrap();
        i += ch.len_utf8();
    }
    false
}

fn redact_standalone_user(input: &str, user: &str) -> (String, usize) {
    let mut out = String::with_capacity(input.len());
    let mut hits = 0usize;
    let mut i = 0usize;
    let ulen = user.len();
    while i < input.len() {
        if input.len() - i >= ulen
            && input.is_char_boundary(i + ulen)
            && input[i..i + ulen].eq_ignore_ascii_case(user)
        {
            let left_ok = i == 0
                || !input[..i]
                    .chars()
                    .next_back()
                    .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_');
            let right_idx = i + ulen;
            let right_ok = right_idx == input.len()
                || !input[right_idx..]
                    .chars()
                    .next()
                    .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_');
            if left_ok && right_ok {
                out.push_str("[REDACTED_USER]");
                hits += 1;
                i = right_idx;
                continue;
            }
        }
        let ch = input[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    (out, hits)
}

pub(crate) fn replace_exact(input: &str, needle: &str, replacement: &str) -> (String, usize) {
    let hits = input.matches(needle).count();
    if hits == 0 {
        return (input.to_string(), 0);
    }
    (input.replace(needle, replacement), hits)
}

pub(crate) fn replace_ascii_case_insensitive(
    input: &str,
    needle: &str,
    replacement: &str,
) -> (String, usize) {
    if needle.is_empty() {
        return (input.to_string(), 0);
    }
    let lower_in = input.to_ascii_lowercase();
    let lower_needle = needle.to_ascii_lowercase();
    if lower_in.len() != input.len() {
        return replace_exact(input, needle, replacement);
    }
    let mut out = String::with_capacity(input.len());
    let mut hits = 0usize;
    let mut pos = 0usize;
    while let Some(rel) = lower_in[pos..].find(&lower_needle) {
        out.push_str(&input[pos..pos + rel]);
        out.push_str(replacement);
        hits += 1;
        pos += rel + lower_needle.len();
    }
    out.push_str(&input[pos..]);
    (out, hits)
}
