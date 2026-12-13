use crate::script::{ScriptBudget, ScriptError};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum TokenKind {
    Ident(String),
    Str(String),
    Int(u64),
    LParen,
    RParen,
    LBrace,
    RBrace,
    Comma,
    Semi,
    Bang,
    AndAnd,
    OrOr,
}

#[derive(Debug, Clone)]
pub(crate) struct Token {
    pub kind: TokenKind,
    pub line: usize,
}

pub(crate) fn tokenize(source: &str, budget: &ScriptBudget) -> Result<Vec<Token>, ScriptError> {
    let bytes = source.as_bytes();
    let mut i = 0usize;
    let mut line = 1usize;
    let mut out = Vec::new();
    let mut alloc = 0usize;

    while i < bytes.len() {
        let b = bytes[i];
        if b == b'\n' {
            line += 1;
            i += 1;
            continue;
        }
        if b.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        if b == b'#' || (b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/') {
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        let kind = match b {
            b'(' => {
                i += 1;
                TokenKind::LParen
            }
            b')' => {
                i += 1;
                TokenKind::RParen
            }
            b'{' => {
                i += 1;
                TokenKind::LBrace
            }
            b'}' => {
                i += 1;
                TokenKind::RBrace
            }
            b',' => {
                i += 1;
                TokenKind::Comma
            }
            b';' => {
                i += 1;
                TokenKind::Semi
            }
            b'!' => {
                i += 1;
                TokenKind::Bang
            }
            b'&' if i + 1 < bytes.len() && bytes[i + 1] == b'&' => {
                i += 2;
                TokenKind::AndAnd
            }
            b'|' if i + 1 < bytes.len() && bytes[i + 1] == b'|' => {
                i += 2;
                TokenKind::OrOr
            }
            b'"' | b'\'' => {
                let s = lex_string(source, &mut i, b, line)?;
                alloc += s.len();
                TokenKind::Str(s)
            }
            c if c.is_ascii_digit() => {
                let start = i;
                while i < bytes.len() && bytes[i].is_ascii_digit() {
                    i += 1;
                }
                let n = source[start..i]
                    .parse::<u64>()
                    .map_err(|_| ScriptError::SyntaxError {
                        line,
                        message: "integer literal overflow".into(),
                    })?;
                TokenKind::Int(n)
            }
            c if c.is_ascii_alphabetic() || c == b'_' => {
                let start = i;
                while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                    i += 1;
                }
                let ident = source[start..i].to_string();
                alloc += ident.len();
                TokenKind::Ident(ident)
            }
            _ => {
                let bad_ch = source[i..].chars().next().unwrap_or('?');
                return Err(ScriptError::SyntaxError {
                    line,
                    message: format!("unexpected character '{bad_ch}'"),
                });
            }
        };
        alloc += std::mem::size_of::<Token>();
        if alloc > budget.max_alloc_bytes {
            return Err(ScriptError::BudgetExceeded {
                kind: "alloc_bytes",
                limit: budget.max_alloc_bytes,
                actual: alloc,
            });
        }
        out.push(Token { kind, line });
    }
    Ok(out)
}

fn lex_string(source: &str, i: &mut usize, quote: u8, line: usize) -> Result<String, ScriptError> {
    let quote_ch = quote as char;
    let start = *i + 1;
    let mut chars = source[start..].char_indices();
    let mut s = String::new();
    while let Some((rel, ch)) = chars.next() {
        if ch == quote_ch {
            *i = start + rel + ch.len_utf8();
            return Ok(s);
        }
        if ch == '\\' {
            let Some((_, escaped)) = chars.next() else {
                return Err(ScriptError::SyntaxError {
                    line,
                    message: "unterminated escape sequence in string literal".into(),
                });
            };
            if escaped == '\n' {
                return Err(ScriptError::SyntaxError {
                    line,
                    message: "unterminated string literal".into(),
                });
            }
            match escaped {
                'n' => s.push('\n'),
                'r' => s.push('\r'),
                't' => s.push('\t'),
                '\\' => s.push('\\'),
                '"' => s.push('"'),
                '\'' => s.push('\''),
                other => s.push(other),
            }
            continue;
        }
        if ch == '\n' {
            return Err(ScriptError::SyntaxError {
                line,
                message: "unterminated string literal".into(),
            });
        }
        s.push(ch);
    }
    Err(ScriptError::SyntaxError {
        line,
        message: "unterminated string literal".into(),
    })
}
