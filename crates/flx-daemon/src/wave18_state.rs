//! Wave 18A runtime state bundle & RSI #09 persistence bootstrap for `DaemonRuntime`.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::AtomicU32;
use std::time::{SystemTime, UNIX_EPOCH};

use flx_core::{
    Actor, GeoPackStore, PlaneContext, SubShareStore, load_sub_share_store_with_recovery,
    save_sub_share_store_atomic,
};
use flx_heal::FirewallStatus;
use flx_mesh::{MeshEngine, MeshNetworkConfig, RelayPool, SovereignPairManager};
use tokio::sync::RwLock;

use crate::runtime::DaemonRuntime;
use crate::server::DaemonError;

/// Shared Wave 18A state attached to `DaemonRuntime` as a single `Arc<Wave18State>`.
#[derive(Debug, Default)]
pub struct Wave18State {
    pub sub_share: RwLock<SubShareStore>,
    pub sub_share_path: Mutex<Option<PathBuf>>,
    pub geo_pack: GeoPackStore,
    pub firewall_recheck_count: AtomicU32,
    pub last_firewall_status: Mutex<Option<FirewallStatus>>,
}

impl Wave18State {
    pub fn persist_sub_share_if_configured(&self, store: &SubShareStore) -> Result<(), String> {
        let path_opt = self.sub_share_path.lock().ok().and_then(|g| g.clone());
        if let Some(ref path) = path_opt {
            save_sub_share_store_atomic(path, store).map_err(|e| e.to_string())?;
        }
        Ok(())
    }
}

fn unix_now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Initialize persisted Wave 18A stores (`mesh-sovereign.json`, `mesh-sub-shares.json`, `geo-pack.json`)
/// with RSI #09 `.bak` recovery and audit logging when a daemon runs with a state directory.
pub(crate) async fn init_wave18_persistence(
    runtime: &DaemonRuntime,
    base_dir: Option<&Path>,
) -> Result<(), DaemonError> {
    let join_path = |name: &str| {
        base_dir
            .map(|p| p.join(name))
            .unwrap_or_else(|| PathBuf::from(name))
    };

    // 1. Sovereign permanent device identity, pairing credential, pending & trusted peers
    let mesh_path = join_path("mesh-sovereign.json");
    let default_relay = RelayPool::with_defaults()
        .select_pairing_relay_url()
        .unwrap_or_else(|| "https://relay-us.flx.network:443".to_string());
    let (sovereign, identity, mesh_meta) =
        SovereignPairManager::load_or_init(&mesh_path, default_relay, unix_now_secs())?;
    if mesh_meta.recovered_from_backup {
        let detail = format!(
            "file=mesh-sovereign.json,sanitized_fields={}",
            mesh_meta.sanitized_fields
        );
        let _ = runtime
            .cp
            .record_audited_mutation(
                &Actor::Human("system".to_string()),
                "mesh_sovereign_backup_recovered",
                "mesh-sovereign.json recovered from .bak",
                detail,
                &PlaneContext::default(),
            )
            .await;
    }
    let engine = MeshEngine::from_sovereign(
        identity,
        sovereign,
        MeshNetworkConfig::zero_account("flx-default", "flx-zero-account-default"),
    );
    let snap = engine.status_snapshot();
    *runtime.mesh.write().await = engine;
    runtime.dns.sync_mesh_peers(&[
        ("local".to_string(), snap.local_virtual_ip),
        (snap.local_node_id, snap.local_virtual_ip),
    ]);

    // 2. Sovereign subscription sharing grants & requests
    let share_path = join_path("mesh-sub-shares.json");
    let (share_store, share_meta) = load_sub_share_store_with_recovery(&share_path)?;
    if share_meta.recovered_from_backup {
        let detail = format!(
            "file=mesh-sub-shares.json,sanitized_fields={}",
            share_meta.sanitized_fields
        );
        let _ = runtime
            .cp
            .record_audited_mutation(
                &Actor::Human("system".to_string()),
                "sub_share_backup_recovered",
                "mesh-sub-shares.json recovered from .bak",
                detail,
                &PlaneContext::default(),
            )
            .await;
    }
    *runtime.wave18.sub_share.write().await = share_store;
    if let Ok(mut g) = runtime.wave18.sub_share_path.lock() {
        *g = Some(share_path);
    }

    // 3. GeoIP/GeoSite safe verified rule pack (pre-read meta.len() + SHA-256 + .bak recovery)
    let geo_path = join_path("geo-pack.json");
    let geo_view = runtime
        .wave18
        .geo_pack
        .load_from_path_with_recovery(&geo_path, None)?;
    runtime
        .cp
        .set_geo_pack(runtime.wave18.geo_pack.snapshot())
        .await;
    if geo_view.recovered_from_backup {
        let detail = format!("file=geo-pack.json,pack_version={}", geo_view.pack_version);
        let _ = runtime
            .cp
            .record_audited_mutation(
                &Actor::Human("system".to_string()),
                "geopack_backup_recovered",
                "geo-pack.json recovered from .bak",
                detail,
                &PlaneContext::default(),
            )
            .await;
    }

    Ok(())
}
