//! Wave 26 RSI #27 concurrent atomic persistence test for `ProxySnapshotFile`.

use std::fs;
use std::sync::Arc;
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};

use flx_capture::{ProxyEndpoint, ProxySnapshot, ProxySnapshotFile, SysProxySnapshotRecord};

#[test]
fn rsi27_sysproxy_snapshot_concurrent_atomic_writes_never_collide() {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("flx-w26-snap-{}-{nanos}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let snap_file = Arc::new(ProxySnapshotFile::new(dir.join("sysproxy-snapshot.json")));

    let mut handles = Vec::new();
    for tid in 0..8u64 {
        let sf = Arc::clone(&snap_file);
        handles.push(thread::spawn(move || {
            for iter in 0..25u64 {
                let rec = SysProxySnapshotRecord {
                    platform: "macos".into(),
                    service_name: Some("Wi-Fi".into()),
                    service_names: vec!["Wi-Fi".into()],
                    original_snapshot: ProxySnapshot::default(),
                    applied_endpoint: Some(ProxyEndpoint {
                        host: "127.0.0.1".into(),
                        port: 7890,
                        bypass: vec!["localhost".into()],
                    }),
                    active: true,
                    updated_at_ms: tid * 1000 + iter,
                };
                sf.save_atomic(&rec)
                    .expect("concurrent sysproxy snapshot save must not collide");
            }
        }));
    }
    for h in handles {
        h.join().unwrap();
    }
    assert!(snap_file.load().unwrap().is_some());
    for entry in fs::read_dir(&dir).unwrap() {
        let name = entry.unwrap().file_name().to_string_lossy().into_owned();
        assert!(!name.contains(".tmp."), "leftover tmp file: {name}");
    }
    let _ = fs::remove_dir_all(&dir);
}
