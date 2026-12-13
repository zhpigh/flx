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
            other => {
                return Err(ScriptError::SyntaxError {
                    line,
                    message: format!("unexpected character '{}'", other as char),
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
    let bytes = source.as_bytes();
    *i += 1;
    let mut s = String::new();
    while *i < bytes.len() {
        let ch = bytes[*i];
        if ch == quote {
            *i += 1;
            return Ok(s);
        }
        if ch == b'\\' && *i + 1 < bytes.len() {
            *i += 1;
            s.push(bytes[*i] as char);
            *i += 1;
            continue;
        }
        if ch == b'\n' {
            return Err(ScriptError::SyntaxError {
                line,
                message: "unterminated string literal".into(),
            });
        }
        let rest = &source[*i..];
        let Some(c) = rest.chars().next() else {
            break;
        };
        s.push(c);
        *i += c.len_utf8();
    }
    Err(ScriptError::SyntaxError {
        line,
        message: "unterminated string literal".into(),
    })
}
