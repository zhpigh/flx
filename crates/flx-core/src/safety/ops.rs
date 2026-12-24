use std::time::{Duration, Instant};

use flx_i18n::{LocaleCatalog, MessageKey, ResponseCode, params, redact_sensitive};

use crate::diagnose::{DiagnoseContext, DiagnoseReport, diagnose_url_with_registry};
use crate::isolated_proxy::IsolatedProxyInfo;
use crate::routing::{RouteRule, RuleExpr};
use crate::safety::engine::ControlPlane;
use crate::safety::state::{
    build_routing_engine, bump_version, preempt_ai_state, prune_expired_leases, record_audit,
    unix_now_ms,
};
use crate::safety::{Actor, AuditEntry, GuardrailError, TempRuleLease};

/// Maximum allowed TTL for ephemeral AI leases and isolated local proxies (24 hours).
pub const MAX_TTL_SECS: u64 = 86_400;

fn validate_ttl(ttl: Duration) -> Result<(), GuardrailError> {
    if ttl.is_zero() || ttl > Duration::from_secs(MAX_TTL_SECS) {
        return Err(GuardrailError::invalid_argument(
            "ttl_secs",
            "ttl must be > 0 and <= 86400 seconds",
        ));
    }
    Ok(())
}

impl ControlPlane {
    /// Add an ephemeral TTL-scoped rule to the overlay (never mutates permanent profile).
    /// Guardrail 1: rejects any AI rule matching Anti-Self-Lockout pins.
    pub async fn add_temp_rule(
        &self,
        actor: &Actor,
        expr: RuleExpr,
        outbound: String,
        ttl: Duration,
        reason: &str,
    ) -> Result<(u64, TempRuleLease), GuardrailError> {
        let started = Instant::now();
        validate_ttl(ttl)?;
        let mut st = self.inner.write().await;
        prune_expired_leases(&mut st);

        if actor.is_ai()
            && let Some(pinned) = st.pins.conflicts_with_expr(&expr)
        {
            record_audit(
                &mut st,
                "anti_self_lockout_reject",
                ResponseCode::PinnedByAntiSelfLockout,
                started.elapsed().as_millis() as u64,
                actor,
                reason,
                None,
                None,
                Some(format!("blocked_pinned={pinned}")),
                MessageKey::ErrPinnedByAntiSelfLockout,
                params(&[("target", &pinned)]),
            );
            return Err(GuardrailError::pinned(&pinned));
        }

        let lease_id = format!("lease_{}", st.next_seq);
        st.next_seq += 1;
        let now_ms = unix_now_ms();
        let ttl_ms = u64::try_from(ttl.as_millis()).unwrap_or(u64::MAX);
        let lease = TempRuleLease {
            lease_id: lease_id.clone(),
            rule: RouteRule {
                id: lease_id.clone(),
                expr,
                outbound,
            },
            actor_id: actor.actor_id(),
            reason: redact_sensitive(reason),
            created_at_ms: now_ms,
            expires_at_ms: now_ms.saturating_add(ttl_ms),
            client_plane: Default::default(),
            qos_class: None,
            trust: Default::default(),
        };
        st.overlay_leases.push(lease.clone());
        bump_version(&mut st);
        let ttl_s = ttl.as_secs().to_string();
        record_audit(
            &mut st,
            "temp_rule_add",
            ResponseCode::Ok,
            started.elapsed().as_millis() as u64,
            actor,
            reason,
            None,
            None,
            Some(format!("lease={lease_id},ttl_secs={ttl_s}")),
            MessageKey::AuditTempRuleAdded,
            params(&[("rule", &lease_id), ("ttl_secs", &ttl_s)]),
        );
        Ok((st.state_version, lease))
    }

    pub async fn list_leases(&self) -> Vec<TempRuleLease> {
        let mut st = self.inner.write().await;
        prune_expired_leases(&mut st);
        st.overlay_leases.clone()
    }

    pub async fn revoke_lease(
        &self,
        actor: &Actor,
        lease_id: &str,
        reason: &str,
    ) -> Result<u64, GuardrailError> {
        if !crate::is_valid_identifier_slug(lease_id) {
            return Err(GuardrailError::invalid_argument(
                "lease_id",
                "invalid lease_id slug",
            ));
        }
        let started = Instant::now();
        let mut st = self.inner.write().await;
        prune_expired_leases(&mut st);
        let before_len = st.overlay_leases.len();
        let caller_id = actor.actor_id();
        st.overlay_leases
            .retain(|l| !(l.lease_id == lease_id && (actor.is_human() || l.actor_id == caller_id)));
        if st.overlay_leases.len() == before_len {
            return Err(GuardrailError::not_found(lease_id));
        }
        bump_version(&mut st);
        record_audit(
            &mut st,
            "lease_revoke",
            ResponseCode::Ok,
            started.elapsed().as_millis() as u64,
            actor,
            reason,
            None,
            Some(lease_id.to_string()),
            None,
            MessageKey::AuditLeaseRevoked,
            params(&[("lease_id", lease_id)]),
        );
        Ok(st.state_version)
    }

    /// Explicit human preemption revoking all AI leases and pending AI transactions.
    pub async fn human_preempt(&self, human_id: &str, reason: &str) -> (u64, usize) {
        let mut st = self.inner.write().await;
        let actor = Actor::Human(human_id.to_string());
        let count = preempt_ai_state(&mut st, &actor, reason);
        bump_version(&mut st);
        (st.state_version, count)
    }

    /// Spin up an isolated local proxy port (`127.0.0.1:0`, HTTP CONNECT + SOCKS5) bound to `outbound_name`.
    pub async fn create_isolated_proxy(
        &self,
        actor: &Actor,
        outbound_name: &str,
        ttl: Duration,
        reason: &str,
    ) -> Result<(u64, IsolatedProxyInfo), GuardrailError> {
        let started = Instant::now();
        validate_ttl(ttl)?;
        let (proxy_id, node) = {
            let mut st = self.inner.write().await;
            let node = st
                .profile
                .nodes
                .iter()
                .find(|n| n.name == outbound_name)
                .cloned()
                .ok_or_else(|| GuardrailError::not_found(outbound_name))?;
            let id = format!("px_{}", st.next_seq);
            st.next_seq += 1;
            (id, node)
        };

        let outbound = self.build_outbound_for_node(&node);
        let info = self
            .proxies
            .create(
                proxy_id,
                outbound,
                actor.actor_id(),
                redact_sensitive(reason),
                ttl,
            )
            .await
            .map_err(|e| GuardrailError::invalid_argument("isolated_proxy", &e.to_string()))?;

        let mut st = self.inner.write().await;
        bump_version(&mut st);
        record_audit(
            &mut st,
            "isolated_proxy_create",
            ResponseCode::Ok,
            started.elapsed().as_millis() as u64,
            actor,
            reason,
            None,
            None,
            Some(format!(
                "proxy_id={},listen={}",
                info.proxy_id, info.listen_addr
            )),
            MessageKey::AuditIsolatedProxyCreated,
            params(&[
                ("proxy_id", &info.proxy_id),
                ("listen_addr", &info.listen_addr),
                ("outbound", &info.outbound),
            ]),
        );
        Ok((st.state_version, info))
    }

    pub async fn list_isolated_proxies(&self) -> Vec<IsolatedProxyInfo> {
        self.proxies.list().await
    }

    pub async fn revoke_isolated_proxy(
        &self,
        actor: &Actor,
        proxy_id: &str,
        reason: &str,
    ) -> Result<u64, GuardrailError> {
        if !crate::is_valid_identifier_slug(proxy_id) {
            return Err(GuardrailError::invalid_argument(
                "proxy_id",
                "invalid proxy_id slug",
            ));
        }
        let started = Instant::now();
        let owner_filter = if actor.is_human() {
            None
        } else {
            Some(actor.actor_id())
        };
        if !self
            .proxies
            .revoke_for_actor(proxy_id, owner_filter.as_deref())
            .await
        {
            return Err(GuardrailError::not_found(proxy_id));
        }
        let mut st = self.inner.write().await;
        bump_version(&mut st);
        record_audit(
            &mut st,
            "isolated_proxy_revoke",
            ResponseCode::Ok,
            started.elapsed().as_millis() as u64,
            actor,
            reason,
            None,
            Some(proxy_id.to_string()),
            None,
            MessageKey::AuditIsolatedProxyRevoked,
            params(&[("proxy_id", proxy_id)]),
        );
        Ok(st.state_version)
    }

    pub async fn shutdown_isolated_proxies(&self) -> usize {
        self.proxies.shutdown_all().await
    }

    pub async fn diagnose(
        &self,
        url: &str,
        locale_override: Option<&str>,
        probe_timeout: Duration,
    ) -> Result<DiagnoseReport, GuardrailError> {
        let (mode, primary, fake_ip, nodes, engine, locale_pref, catalog) = {
            let mut st = self.inner.write().await;
            prune_expired_leases(&mut st);
            let engine = build_routing_engine(&st);
            (
                st.profile.mode,
                st.profile.selected_outbound.clone(),
                st.profile.fake_ip,
                st.profile.nodes.clone(),
                engine,
                locale_override
                    .map(String::from)
                    .unwrap_or_else(|| st.profile.locale.clone()),
                st.catalog.clone(),
            )
        };
        let mut pool_copy = self.inner.read().await.fake_ip_pool.clone();
        let ctx = DiagnoseContext {
            mode,
            primary_outbound: &primary,
            fake_ip_enabled: fake_ip,
            nodes: &nodes,
            engine: &engine,
            catalog: &catalog,
            locale_pref: &locale_pref,
            probe_timeout,
        };
        let registry = self.dialer_registry();
        let report = diagnose_url_with_registry(url, &mut pool_copy, &ctx, Some(&registry))
            .await
            .map_err(|e| GuardrailError::invalid_argument("url", &e))?;
        self.inner.write().await.fake_ip_pool = pool_copy;
        Ok(report)
    }

    pub async fn audit_log(&self) -> Vec<AuditEntry> {
        self.inner.read().await.audit_log.clone()
    }

    pub async fn catalog(&self) -> LocaleCatalog {
        self.inner.read().await.catalog.clone()
    }

    /// Project a committed `sovereign.dual-iceberg.v1` snapshot onto the live in-memory profile
    /// and bump `state_version` when any core routing/safety/appearance field changed.
    #[inline(never)]
    pub async fn sync_from_iceberg_snapshot(&self, snap: &crate::iceberg::ConfigSnapshot) -> u64 {
        use crate::config::{RoutingMode, ThemeMode};
        use crate::iceberg::{
            KEY_EXIT_OUTBOUND, KEY_FAKE_IP, KEY_KILL_SWITCH, KEY_LANGUAGE, KEY_MODE, KEY_SNIFFING,
            KEY_THEME,
        };
        let mut st = self.inner.write().await;
        let mut changed = false;
        if let Some(m) = snap
            .get_str(KEY_MODE)
            .and_then(|s| RoutingMode::parse(s).ok())
            && st.profile.mode != m
        {
            st.profile.mode = m;
            changed = true;
        }
        if let Some(ob) = snap.get_str(KEY_EXIT_OUTBOUND)
            && st.profile.selected_outbound != ob
        {
            st.profile.selected_outbound = ob.to_string();
            changed = true;
        }
        if let Some(t) = snap
            .get_str(KEY_THEME)
            .and_then(|s| ThemeMode::parse(s).ok())
            && st.profile.theme != t
        {
            st.profile.theme = t;
            changed = true;
        }
        if let Some(l) = snap.get_str(KEY_LANGUAGE)
            && st.profile.locale != l
        {
            let _ = st.profile.set_locale(l);
            changed = true;
        }
        if let Some(v) = snap.get_bool(KEY_FAKE_IP)
            && st.profile.fake_ip != v
        {
            st.profile.fake_ip = v;
            changed = true;
        }
        if let Some(v) = snap.get_bool(KEY_SNIFFING)
            && st.profile.sniffing != v
        {
            st.profile.sniffing = v;
            changed = true;
        }
        if let Some(v) = snap.get_bool(KEY_KILL_SWITCH)
            && st.profile.kill_switch != v
        {
            st.profile.kill_switch = v;
            changed = true;
        }
        if changed {
            bump_version(&mut st)
        } else {
            st.state_version
        }
    }
}
