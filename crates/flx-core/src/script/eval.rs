use crate::script::parser::{Expr, Stmt};
use crate::script::{CompiledScript, ScriptBudget, ScriptContext, ScriptDecision, ScriptError};

struct Evaluator<'a> {
    ctx: &'a ScriptContext,
    budget: &'a ScriptBudget,
    fuel_used: u64,
}

impl<'a> Evaluator<'a> {
    fn tick(&mut self) -> Result<(), ScriptError> {
        self.fuel_used = self.fuel_used.saturating_add(1);
        if self.fuel_used > self.budget.max_fuel {
            return Err(ScriptError::FuelExhausted {
                limit: self.budget.max_fuel,
            });
        }
        Ok(())
    }

    fn eval_block(
        &mut self,
        stmts: &[Stmt],
        depth: usize,
    ) -> Result<Option<ScriptDecision>, ScriptError> {
        if depth > self.budget.max_depth {
            return Err(ScriptError::BudgetExceeded {
                kind: "depth",
                limit: self.budget.max_depth,
                actual: depth,
            });
        }
        for stmt in stmts {
            self.tick()?;
            match stmt {
                Stmt::If {
                    cond,
                    then_block,
                    else_block,
                } => {
                    let matched = self.eval_expr(cond, depth + 1)?;
                    let branch = if matched { then_block } else { else_block };
                    if let Some(dec) = self.eval_block(branch, depth + 1)? {
                        return Ok(Some(dec));
                    }
                }
                Stmt::While { cond, body } => {
                    while self.eval_expr(cond, depth + 1)? {
                        self.tick()?;
                        if let Some(dec) = self.eval_block(body, depth + 1)? {
                            return Ok(Some(dec));
                        }
                    }
                }
                Stmt::Return(target) => {
                    return Ok(Some(ScriptDecision::parse_return(target)?));
                }
            }
        }
        Ok(None)
    }

    fn eval_expr(&mut self, expr: &Expr, depth: usize) -> Result<bool, ScriptError> {
        if depth > self.budget.max_depth {
            return Err(ScriptError::BudgetExceeded {
                kind: "depth",
                limit: self.budget.max_depth,
                actual: depth,
            });
        }
        self.tick()?;
        match expr {
            Expr::Bool(b) => Ok(*b),
            Expr::Not(inner) => Ok(!self.eval_expr(inner, depth + 1)?),
            Expr::And(lhs, rhs) => {
                if !self.eval_expr(lhs, depth + 1)? {
                    Ok(false)
                } else {
                    self.eval_expr(rhs, depth + 1)
                }
            }
            Expr::Or(lhs, rhs) => {
                if self.eval_expr(lhs, depth + 1)? {
                    Ok(true)
                } else {
                    self.eval_expr(rhs, depth + 1)
                }
            }
            Expr::DomainSuffix(suffix) => {
                Ok(match_domain_suffix(self.ctx.domain.as_deref(), suffix))
            }
            Expr::DomainExact(expected) => Ok(self.ctx.domain.as_deref().is_some_and(|d| {
                d.trim()
                    .trim_matches('.')
                    .eq_ignore_ascii_case(expected.trim().trim_matches('.'))
            })),
            Expr::DomainKeyword(kw) => Ok(!kw.is_empty()
                && self
                    .ctx
                    .domain
                    .as_deref()
                    .is_some_and(|d| d.to_ascii_lowercase().contains(&kw.to_ascii_lowercase()))),
            Expr::Cidr(cidr) => Ok(self.ctx.ip.is_some_and(|ip| cidr.contains(ip))),
            Expr::Qos(expected) => Ok(self
                .ctx
                .qos
                .is_some_and(|q| q.as_str().eq_ignore_ascii_case(expected))),
            Expr::Scene(expected) => Ok(self
                .ctx
                .scene
                .as_deref()
                .is_some_and(|s| s.eq_ignore_ascii_case(expected))),
            Expr::Plane(expected) => Ok(self
                .ctx
                .client_plane
                .as_str()
                .eq_ignore_ascii_case(expected)),
            Expr::HourIn(start, end) => {
                let h = self.ctx.hour_utc % 24;
                if start <= end {
                    Ok(h >= *start && h <= *end)
                } else {
                    // Wrap-around window such as hour_in(22, 6)
                    Ok(h >= *start || h <= *end)
                }
            }
        }
    }
}

fn match_domain_suffix(domain: Option<&str>, suffix: &str) -> bool {
    let Some(dom) = domain else {
        return false;
    };
    let d = dom.trim().trim_matches('.').to_ascii_lowercase();
    let s = suffix.trim().trim_matches('.').to_ascii_lowercase();
    if d.is_empty() || s.is_empty() {
        return false;
    }
    d == s || d.ends_with(&format!(".{s}"))
}

pub(crate) fn eval_script(
    script: &CompiledScript,
    ctx: &ScriptContext,
    budget: &ScriptBudget,
) -> Result<Option<ScriptDecision>, ScriptError> {
    if script.estimated_alloc_bytes > budget.max_alloc_bytes {
        return Err(ScriptError::BudgetExceeded {
            kind: "alloc_bytes",
            limit: budget.max_alloc_bytes,
            actual: script.estimated_alloc_bytes,
        });
    }
    let mut evaluator = Evaluator {
        ctx,
        budget,
        fuel_used: 0,
    };
    evaluator.eval_block(&script.stmts, 0)
}
