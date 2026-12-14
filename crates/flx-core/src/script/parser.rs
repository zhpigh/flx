use crate::routing::trie::IpCidr;
use crate::script::lexer::{Token, TokenKind, tokenize};
use crate::script::{CompiledScript, ScriptBudget, ScriptError};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Stmt {
    If {
        cond: Expr,
        then_block: Vec<Stmt>,
        else_block: Vec<Stmt>,
    },
    While {
        cond: Expr,
        body: Vec<Stmt>,
    },
    Return(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Expr {
    Bool(bool),
    Not(Box<Expr>),
    And(Box<Expr>, Box<Expr>),
    Or(Box<Expr>, Box<Expr>),
    DomainSuffix(String),
    DomainExact(String),
    DomainKeyword(String),
    Cidr(IpCidr),
    Qos(String),
    Scene(String),
    Plane(String),
    HourIn(u8, u8),
}

pub(crate) fn compile_script(
    source: &str,
    budget: &ScriptBudget,
) -> Result<CompiledScript, ScriptError> {
    if source.len() > budget.max_script_bytes {
        return Err(ScriptError::BudgetExceeded {
            kind: "script_bytes",
            limit: budget.max_script_bytes,
            actual: source.len(),
        });
    }
    let tokens = tokenize(source, budget)?;
    let mut parser = Parser {
        tokens,
        pos: 0,
        budget,
        alloc_bytes: 0,
    };
    let stmts = parser.parse_block(false, 0)?;
    Ok(CompiledScript {
        stmts,
        estimated_alloc_bytes: parser.alloc_bytes,
    })
}

struct Parser<'a> {
    tokens: Vec<Token>,
    pos: usize,
    budget: &'a ScriptBudget,
    alloc_bytes: usize,
}

impl<'a> Parser<'a> {
    fn account(&mut self, bytes: usize) -> Result<(), ScriptError> {
        self.alloc_bytes = self.alloc_bytes.saturating_add(bytes);
        if self.alloc_bytes > self.budget.max_alloc_bytes {
            return Err(ScriptError::BudgetExceeded {
                kind: "alloc_bytes",
                limit: self.budget.max_alloc_bytes,
                actual: self.alloc_bytes,
            });
        }
        Ok(())
    }

    fn check_depth(&self, depth: usize) -> Result<(), ScriptError> {
        if depth > self.budget.max_depth {
            return Err(ScriptError::BudgetExceeded {
                kind: "depth",
                limit: self.budget.max_depth,
                actual: depth,
            });
        }
        Ok(())
    }

    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.pos)
    }

    fn current_line(&self) -> usize {
        self.peek()
            .or_else(|| self.tokens.last())
            .map(|t| t.line)
            .unwrap_or(1)
    }

    fn consume(&mut self) -> Option<Token> {
        if self.pos < self.tokens.len() {
            let tok = self.tokens[self.pos].clone();
            self.pos += 1;
            Some(tok)
        } else {
            None
        }
    }

    fn expect(&mut self, expected: &TokenKind, label: &str) -> Result<(), ScriptError> {
        let line = self.current_line();
        match self.consume() {
            Some(tok) if &tok.kind == expected => Ok(()),
            _ => Err(ScriptError::SyntaxError {
                line,
                message: format!("expected {label}"),
            }),
        }
    }

    fn parse_block(&mut self, expect_rbrace: bool, depth: usize) -> Result<Vec<Stmt>, ScriptError> {
        self.check_depth(depth)?;
        let mut stmts = Vec::new();
        while let Some(tok) = self.peek() {
            if expect_rbrace && tok.kind == TokenKind::RBrace {
                self.pos += 1;
                return Ok(stmts);
            }
            if tok.kind == TokenKind::Semi {
                self.pos += 1;
                continue;
            }
            stmts.push(self.parse_stmt(depth + 1)?);
        }
        if expect_rbrace {
            return Err(ScriptError::SyntaxError {
                line: self.current_line(),
                message: "unclosed '{' block".into(),
            });
        }
        Ok(stmts)
    }

    fn parse_stmt(&mut self, depth: usize) -> Result<Stmt, ScriptError> {
        self.check_depth(depth)?;
        let line = self.current_line();
        let Some(tok) = self.consume() else {
            return Err(ScriptError::SyntaxError {
                line,
                message: "unexpected end of script".into(),
            });
        };
        match tok.kind {
            TokenKind::Ident(ref kw) if kw == "if" => {
                let cond = self.parse_expr(depth + 1)?;
                self.expect(&TokenKind::LBrace, "'{' after if condition")?;
                let then_block = self.parse_block(true, depth + 1)?;
                let else_block = if matches!(
                    self.peek().map(|t| &t.kind),
                    Some(TokenKind::Ident(s)) if s == "else"
                ) {
                    self.pos += 1;
                    if matches!(
                        self.peek().map(|t| &t.kind),
                        Some(TokenKind::Ident(s)) if s == "if"
                    ) {
                        vec![self.parse_stmt(depth + 1)?]
                    } else {
                        self.expect(&TokenKind::LBrace, "'{' after else")?;
                        self.parse_block(true, depth + 1)?
                    }
                } else {
                    Vec::new()
                };
                self.account(std::mem::size_of::<Stmt>())?;
                Ok(Stmt::If {
                    cond,
                    then_block,
                    else_block,
                })
            }
            TokenKind::Ident(ref kw) if kw == "while" => {
                let cond = self.parse_expr(depth + 1)?;
                self.expect(&TokenKind::LBrace, "'{' after while condition")?;
                let body = self.parse_block(true, depth + 1)?;
                self.account(std::mem::size_of::<Stmt>())?;
                Ok(Stmt::While { cond, body })
            }
            TokenKind::Ident(ref kw) if kw == "return" => {
                let Some(val) = self.consume() else {
                    return Err(ScriptError::SyntaxError {
                        line,
                        message: "expected string literal after return".into(),
                    });
                };
                let TokenKind::Str(target) = val.kind else {
                    return Err(ScriptError::SyntaxError {
                        line: val.line,
                        message: "return target must be a string literal".into(),
                    });
                };
                if matches!(self.peek().map(|t| &t.kind), Some(TokenKind::Semi)) {
                    self.pos += 1;
                }
                self.account(std::mem::size_of::<Stmt>() + target.len())?;
                Ok(Stmt::Return(target))
            }
            _ => Err(ScriptError::SyntaxError {
                line: tok.line,
                message: "expected statement ('if', 'while', or 'return')".into(),
            }),
        }
    }

    fn parse_expr(&mut self, depth: usize) -> Result<Expr, ScriptError> {
        self.parse_or(depth)
    }

    fn parse_or(&mut self, depth: usize) -> Result<Expr, ScriptError> {
        self.check_depth(depth)?;
        let mut lhs = self.parse_and(depth + 1)?;
        while matches!(self.peek().map(|t| &t.kind), Some(TokenKind::OrOr)) {
            self.pos += 1;
            let rhs = self.parse_and(depth + 1)?;
            self.account(std::mem::size_of::<Expr>())?;
            lhs = Expr::Or(Box::new(lhs), Box::new(rhs));
        }
        Ok(lhs)
    }

    fn parse_and(&mut self, depth: usize) -> Result<Expr, ScriptError> {
        self.check_depth(depth)?;
        let mut lhs = self.parse_unary(depth + 1)?;
        while matches!(self.peek().map(|t| &t.kind), Some(TokenKind::AndAnd)) {
            self.pos += 1;
            let rhs = self.parse_unary(depth + 1)?;
            self.account(std::mem::size_of::<Expr>())?;
            lhs = Expr::And(Box::new(lhs), Box::new(rhs));
        }
        Ok(lhs)
    }

    fn parse_unary(&mut self, depth: usize) -> Result<Expr, ScriptError> {
        self.check_depth(depth)?;
        if matches!(self.peek().map(|t| &t.kind), Some(TokenKind::Bang)) {
            self.pos += 1;
            let inner = self.parse_unary(depth + 1)?;
            self.account(std::mem::size_of::<Expr>())?;
            return Ok(Expr::Not(Box::new(inner)));
        }
        self.parse_primary(depth + 1)
    }

    fn parse_primary(&mut self, depth: usize) -> Result<Expr, ScriptError> {
        self.check_depth(depth)?;
        let line = self.current_line();
        let Some(tok) = self.consume() else {
            return Err(ScriptError::SyntaxError {
                line,
                message: "unexpected end of expression".into(),
            });
        };
        match tok.kind {
            TokenKind::LParen => {
                let inner = self.parse_expr(depth + 1)?;
                self.expect(&TokenKind::RParen, "')'")?;
                Ok(inner)
            }
            TokenKind::Ident(ref name) if name == "true" => Ok(Expr::Bool(true)),
            TokenKind::Ident(ref name) if name == "false" => Ok(Expr::Bool(false)),
            TokenKind::Ident(name) => self.parse_builtin_call(&name, tok.line),
            _ => Err(ScriptError::SyntaxError {
                line: tok.line,
                message: "expected boolean expression or builtin call".into(),
            }),
        }
    }

    fn parse_builtin_call(&mut self, name: &str, line: usize) -> Result<Expr, ScriptError> {
        self.expect(&TokenKind::LParen, "'(' after builtin name")?;
        let expr = match name {
            "domain_suffix" => Expr::DomainSuffix(self.expect_str(line)?),
            "domain_exact" => Expr::DomainExact(self.expect_str(line)?),
            "domain_keyword" => Expr::DomainKeyword(self.expect_str(line)?),
            "cidr" => {
                let raw = self.expect_str(line)?;
                let parsed = IpCidr::parse(&raw).ok_or_else(|| ScriptError::SyntaxError {
                    line,
                    message: format!("invalid CIDR '{raw}'"),
                })?;
                Expr::Cidr(parsed)
            }
            "qos" => Expr::Qos(self.expect_str(line)?.to_ascii_lowercase()),
            "scene" => Expr::Scene(self.expect_str(line)?.to_ascii_lowercase()),
            "plane" => Expr::Plane(self.expect_str(line)?.to_ascii_lowercase()),
            "hour_in" => {
                let start = self.expect_hour(line)?;
                self.expect(&TokenKind::Comma, "',' between hour_in bounds")?;
                let end = self.expect_hour(line)?;
                Expr::HourIn(start, end)
            }
            other => {
                return Err(ScriptError::SyntaxError {
                    line,
                    message: format!("unknown or disallowed builtin '{other}'"),
                });
            }
        };
        self.expect(&TokenKind::RParen, "')' after builtin arguments")?;
        self.account(std::mem::size_of::<Expr>())?;
        Ok(expr)
    }

    fn expect_str(&mut self, line: usize) -> Result<String, ScriptError> {
        match self.consume() {
            Some(Token {
                kind: TokenKind::Str(s),
                ..
            }) => Ok(s),
            _ => Err(ScriptError::SyntaxError {
                line,
                message: "expected string argument".into(),
            }),
        }
    }

    fn expect_hour(&mut self, line: usize) -> Result<u8, ScriptError> {
        match self.consume() {
            Some(Token {
                kind: TokenKind::Int(n),
                ..
            }) if n <= 23 => Ok(n as u8),
            _ => Err(ScriptError::SyntaxError {
                line,
                message: "expected integer hour in 0..=23".into(),
            }),
        }
    }
}
