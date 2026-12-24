//! V1 runtime state bundle (`rulesets.json` + `open-access.json`) with RSI #09 `.bak` persistence.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use flx_core::{
    Actor, OpenAccessConfig, PlaneContext, RuleSetsStore, load_open_access_with_recovery,
    load_rulesets_with_recovery, save_open_access_atomic, save_rulesets_atomic,
};
use tokio::sync::RwLock;

use crate::runtime::DaemonRuntime;
use crate::server::DaemonError;

/// Shared V1 configuration state attached to `DaemonRuntime` as a single `Arc<V1State>`.
#[derive(Debug, Default)]
pub struct V1State {
    pub rulesets: RwLock<RuleSetsStore>,
    pub rulesets_path: Mutex<Option<PathBuf>>,
    pub open_access: RwLock<OpenAccessConfig>,
    pub open_access_path: Mutex<Option<PathBuf>>,
}

impl V1State {
    pub fn persist_rulesets_if_configured(&self, store: &RuleSetsStore) -> Result<(), String> {
        let path_opt = self.rulesets_path.lock().ok().and_then(|g| g.clone());
        if let Some(ref path) = path_opt {
            save_rulesets_atomic(path, store).map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    pub fn persist_open_access_if_configured(&self, cfg: &OpenAccessConfig) -> Result<(), String> {
        let path_opt = self.open_access_path.lock().ok().and_then(|g| g.clone());
        if let Some(ref path) = path_opt {
            save_open_access_atomic(path, cfg).map_err(|e| e.to_string())?;
        }
        Ok(())
    }
}

/// Initialize persisted V1 stores (`rulesets.json`, `open-access.json`) with RSI #09 `.bak` recovery.
pub(crate) async fn init_v1_persistence(
    runtime: &DaemonRuntime,
    base_dir: Option<&Path>,
) -> Result<(), DaemonError> {
    let join_path = |name: &str| {
        base_dir
            .map(|p| p.join(name))
            .unwrap_or_else(|| PathBuf::from(name))
    };

    let rulesets_path = join_path("rulesets.json");
    let (store, rs_meta) = load_rulesets_with_recovery(&rulesets_path)?;
    if rs_meta.recovered_from_backup {
        let _ = runtime
            .cp
            .record_audited_mutation(
                &Actor::Human("system".to_string()),
                "rulesets_backup_recovered",
                "rulesets.json recovered from .bak",
                format!(
                    "file=rulesets.json,sanitized_fields={}",
                    rs_meta.sanitized_fields
                ),
                &PlaneContext::default(),
            )
            .await;
    }
    *runtime.v1.rulesets.write().await = store;
    if let Ok(mut g) = runtime.v1.rulesets_path.lock() {
        *g = Some(rulesets_path);
    }

    let oa_path = join_path("open-access.json");
    let (oa_cfg, oa_meta) = load_open_access_with_recovery(&oa_path)?;
    if oa_meta.recovered_from_backup {
        let _ = runtime
            .cp
            .record_audited_mutation(
                &Actor::Human("system".to_string()),
                "open_access_backup_recovered",
                "open-access.json recovered from .bak",
                format!(
                    "file=open-access.json,sanitized_fields={}",
                    oa_meta.sanitized_fields
                ),
                &PlaneContext::default(),
            )
            .await;
    }
    *runtime.v1.open_access.write().await = oa_cfg;
    if let Ok(mut g) = runtime.v1.open_access_path.lock() {
        *g = Some(oa_path);
    }

    Ok(())
}
