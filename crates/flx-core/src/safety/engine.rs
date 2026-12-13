use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use flx_i18n::{LocaleCatalog, MessageKey, ResponseCode, params};
use tokio::sync::RwLock;

use crate::config::{EffectiveTheme, OutboundNode, Profile, ThemeMode};
use crate::dns::FakeIpPool;
use crate::isolated_proxy::IsolatedProxyManager;
use crate::safety::state::{
    ControlPlaneState, persist_if_configured, prune_expired_leases, record_audit, unix_now_ms,
};
use crate::safety::{
    Actor, AntiSelfLockoutPins, GuardrailError, PendingTransaction, Snapshot, StatusView,
};

/// Result of proposing a high-impact change (committed immediately for Human, 2PC pending for AI).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChangeOutcome {
    Committed {
        state_version: u64,
        snapshot_id: String,
        preempted_leases: usize,
    },
    PendingConfirm {
        state_version: u64,
        tx: PendingTransaction,
    },
}

/// Thread-safe kernel control plane enforcing all 4 AI safety guardrails,
/// isolated local proxies, diagnostics, and tri-state theme/locale preferences.
#[derive(Debug, Clone)]
pub struct ControlPlane {
    pub(crate) inner: Arc<RwLock<ControlPlaneState>>,
    pub(crate) proxies: IsolatedProxyManager,
}

impl Default for ControlPlane {
    fn default() -> Self {
        Self::new(Profile::default(), Duration::from_secs(10))
    }
}

impl ControlPlane {
    pub fn new(profile: Profile, confirm_window: Duration) -> Self {
        let initial_snap = Snapshot {
            snapshot_id: "snap_0".to_string(),
            state_version: 1,
            created_at_ms: unix_now_ms(),
            mode: profile.mode,
            selected_outbound: profile.selected_outbound.clone(),
            profile: profile.clone(),
        };
        let state = ControlPlaneState {
            state_version: 1,
            next_seq: 1,
            profile,
            profile_path: None,
            system_appearance: EffectiveTheme::Light,
            base_rules: Vec::new(),
            overlay_leases: Vec::new(),
            snapshots: vec![initial_snap],
            audit_log: Vec::new(),
            pending_tx: None,
            pending_cancel: None,
            pins: AntiSelfLockoutPins::default(),
            fake_ip_pool: FakeIpPool::default(),
            catalog: LocaleCatalog::new(),
            confirm_window,
        };
        Self {
            inner: Arc::new(RwLock::new(state)),
            proxies: IsolatedProxyManager::new(),
        }
    }

    pub async fn set_profile_path(&self, path: PathBuf) {
        self.inner.write().await.profile_path = Some(path);
    }

    pub async fn set_system_appearance(&self, appearance: EffectiveTheme) {
        self.inner.write().await.system_appearance = appearance;
    }

    pub async fn status(&self) -> StatusView {
        let mut st = self.inner.write().await;
        prune_expired_leases(&mut st);
        let active_locale = st.catalog.resolve_locale(&st.profile.locale);
        let effective_theme = st.profile.theme.resolve_effective(st.system_appearance);
        let active_isolated_proxies = self.proxies.list().await.len();
        StatusView {
            state_version: st.state_version,
            mode: st.profile.mode,
            selected_outbound: st.profile.selected_outbound.clone(),
            theme: st.profile.theme,
            effective_theme,
            locale: st.profile.locale.clone(),
            active_locale,
            fake_ip: st.profile.fake_ip,
            sniffing: st.profile.sniffing,
            kill_switch: st.profile.kill_switch,
            node_count: st.profile.nodes.len(),
            active_leases: st.overlay_leases.len(),
            active_isolated_proxies,
            pending_tx: st.pending_tx.clone(),
        }
    }

    pub async fn list_nodes(&self) -> Vec<OutboundNode> {
        self.inner.read().await.profile.nodes.clone()
    }

    pub async fn import_nodes(
        &self,
        actor: &Actor,
        nodes: Vec<OutboundNode>,
        reason: &str,
    ) -> (u64, usize) {
        let started = Instant::now();
        let mut st = self.inner.write().await;
        let mut added = 0usize;
        for node in nodes {
            if let Some(existing) = st.profile.nodes.iter_mut().find(|n| n.name == node.name) {
                *existing = node;
            } else {
                st.profile.nodes.push(node);
            }
            added += 1;
        }
        st.state_version += 1;
        persist_if_configured(&st);
        let count_s = added.to_string();
        record_audit(
            &mut st,
            "import_nodes",
            ResponseCode::Ok,
            started.elapsed().as_millis() as u64,
            actor,
            reason,
            None,
            None,
            Some(format!("imported={added}")),
            MessageKey::AuditNodeImported,
            params(&[("count", &count_s)]),
        );
        (st.state_version, added)
    }

    pub async fn set_preferences(
        &self,
        actor: &Actor,
        theme: Option<&str>,
        locale: Option<&str>,
        reason: &str,
    ) -> Result<StatusView, GuardrailError> {
        let started = Instant::now();
        let mut st = self.inner.write().await;
        let before = format!(
            "theme={},locale={}",
            st.profile.theme.as_str(),
            st.profile.locale
        );

        if let Some(t_raw) = theme {
            let parsed =
                ThemeMode::parse(t_raw).map_err(|_| GuardrailError::invalid_theme(t_raw))?;
            st.profile.set_theme(parsed);
        }
        if let Some(l_raw) = locale {
            st.profile
                .set_locale(l_raw)
                .map_err(|_| GuardrailError::invalid_locale(l_raw))?;
        }

        st.state_version += 1;
        persist_if_configured(&st);
        let after = format!(
            "theme={},locale={}",
            st.profile.theme.as_str(),
            st.profile.locale
        );
        let t_str = st.profile.theme.as_str().to_string();
        let l_str = st.profile.locale.clone();
        record_audit(
            &mut st,
            "preferences_update",
            ResponseCode::Ok,
            started.elapsed().as_millis() as u64,
            actor,
            reason,
            None,
            Some(before),
            Some(after),
            MessageKey::AuditPreferencesUpdated,
            params(&[("theme", &t_str), ("locale", &l_str)]),
        );
        drop(st);
        Ok(self.status().await)
    }
}
