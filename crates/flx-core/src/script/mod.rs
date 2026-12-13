//! Bounded-fuel, zero-escape deterministic sandbox script engine for rules/DNS/scenes.
//!
//! Pure Rust, zero external dependencies, zero filesystem/network/env capabilities.
//! Enforces strict hard budgets on script size, AST allocation, nesting depth, and fuel steps.

pub mod eval;
pub mod lexer;
pub mod parser;

use std::net::IpAddr;

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::plane::{ClientPlane, QosClass};

/// Hard resource safety budget enforced during compilation and execution.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScriptBudget {
    /// Maximum VM/interpreter instruction steps (prevents infinite loops).
    pub max_fuel: u64,
    /// Maximum syntactic / call nesting depth (prevents stack overflow).
    pub max_depth: usize,
    /// Maximum script source length in bytes (default: 16 KiB).
    pub max_script_bytes: usize,
    /// Maximum estimated AST / runtime allocation bytes (default: 64 KiB).
    pub max_alloc_bytes: usize,
}

impl Default for ScriptBudget {
    fn default() -> Self {
        Self {
            max_fuel: 10_000,
            max_depth: 32,
            max_script_bytes: 16 * 1024,
            max_alloc_bytes: 64 * 1024,
        }
    }
}

/// Read-only evaluation context passed into a sandboxed script.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ScriptContext {
    pub domain: Option<String>,
    pub ip: Option<IpAddr>,
    pub qos: Option<QosClass>,
    pub scene: Option<String>,
    pub client_plane: ClientPlane,
    /// Hour of day in `0..=23`.
    pub hour_utc: u8,
}

/// Deterministic routing action returned by a sandbox script.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "action", content = "target", rename_all = "snake_case")]
pub enum ScriptDecision {
    Proxy,
    Direct,
    Reject,
    Node(String),
}

impl ScriptDecision {
    pub fn parse_return(raw: &str) -> Result<Self, ScriptError> {
        let trimmed = raw.trim();
        match trimmed {
            "proxy" => Ok(Self::Proxy),
            "direct" => Ok(Self::Direct),
            "reject" => Ok(Self::Reject),
            _ => {
                if let Some(node) = trimmed.strip_prefix("node:") {
                    let name = node.trim();
                    if !name.is_empty() {
                        return Ok(Self::Node(name.to_string()));
                    }
                }
                Err(ScriptError::RuntimeError(format!(
                    "invalid return decision '{raw}' (expected proxy|direct|reject|node:<name>)"
                )))
            }
        }
    }
}

/// Sandbox compilation or execution error (isolated: never panics or interrupts forwarding).
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ScriptError {
    #[error("script fuel exhausted (limit={limit})")]
    FuelExhausted { limit: u64 },
    #[error("script budget exceeded ({kind}: {actual} > {limit})")]
    BudgetExceeded {
        kind: &'static str,
        limit: usize,
        actual: usize,
    },
    #[error("script syntax error at line {line}: {message}")]
    SyntaxError { line: usize, message: String },
    #[error("script runtime error: {0}")]
    RuntimeError(String),
}

/// Compiled AST representation validated against `ScriptBudget`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompiledScript {
    pub(crate) stmts: Vec<parser::Stmt>,
    pub(crate) estimated_alloc_bytes: usize,
}

/// Deterministic bounded-fuel script engine.
#[derive(Debug, Clone, Copy, Default)]
pub struct SandboxEngine {
    pub budget: ScriptBudget,
}

impl SandboxEngine {
    pub const fn new(budget: ScriptBudget) -> Self {
        Self { budget }
    }

    /// Compile and statically budget-check a sandbox script.
    pub fn compile(&self, source: &str) -> Result<CompiledScript, ScriptError> {
        parser::compile_script(source, &self.budget)
    }

    /// Evaluate a compiled script against `ctx`, returning `Ok(None)` if no `return` executed.
    pub fn eval(
        &self,
        script: &CompiledScript,
        ctx: &ScriptContext,
    ) -> Result<Option<ScriptDecision>, ScriptError> {
        eval::eval_script(script, ctx, &self.budget)
    }

    /// Evaluate a compiled script with strict error isolation:
    /// on any error (including fuel exhaustion) or fallthrough, safely returns `fallback`.
    pub fn eval_or_fallback(
        &self,
        script: &CompiledScript,
        ctx: &ScriptContext,
        fallback: ScriptDecision,
    ) -> (ScriptDecision, Option<ScriptError>) {
        match self.eval(script, ctx) {
            Ok(Some(decision)) => (decision, None),
            Ok(None) => (fallback, None),
            Err(err) => (fallback, Some(err)),
        }
    }
}
