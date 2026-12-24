//! Integration test for the desktop cloud client against a local `cf dev` worker.
//! Run with:
//!   COMETA_CLOUD_TEST_BASE=http://127.0.0.1:8787 \
//!     cargo test -p cometa-core --test integration cloud_worker:: -- --ignored --nocapture

use cometa_core::cloud::{self, DevicePoll, RemoteManifest, SyncFile, SyncSource};
use std::io::Write;
use std::path::PathBuf;

fn test_client() -> reqwest::Client {
    reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .expect("client")
}

fn block<F: std::future::Future>(future: F) -> F::Output {
    cometa_core::runtime::io()
        .expect("runtime")
        .block_on(future)
}

#[test]
#[ignore = "requires local cf dev worker with DEV_LOGIN_EMAIL"]
fn desktop_client_syncs_against_local_worker() {
    let base = std::env::var("COMETA_CLOUD_TEST_BASE").expect("COMETA_CLOUD_TEST_BASE");
    let base = cloud::normalize_base(&base).expect("valid base");
    let client = test_client();

    // Browser session cookie via the local dev login.
    let login =
        block(async { client.get(format!("{base}/auth/dev")).send().await }).expect("login");
    assert!(
        login.status().is_redirection(),
        "dev login status: {}",
        login.status()
    );
    let cookie = login
        .headers()
        .get("set-cookie")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.split(';').next())
        .expect("session cookie")
        .to_string();

    // Device flow: start, approve with the browser session, poll token.
    let start = cloud::start_device(&base, "Cometa test").expect("start device");
    assert_eq!(start.user_code.len(), 9);
    let approve = block(async {
        client
            .post(format!("{base}/api/device/approve"))
            .header("Cookie", &cookie)
            .json(&serde_json::json!({ "code": start.user_code, "action": "approve" }))
            .send()
            .await
    })
    .expect("approve request");
    assert!(
        approve.status().is_success(),
        "approve: {}",
        approve.status()
    );
    let account = match cloud::poll_device(&base, &start.device_code).expect("poll") {
        DevicePoll::Approved(account) => account,
        _ => panic!("device was not approved"),
    };
    assert_eq!(account.email, "dev@cometapp.local");
    assert!(!account.token.is_empty());

    // Sync payload: small JSON files plus one >20 MiB video to exercise multipart.
    let manifest = cloud::fetch_manifest(&account).expect("manifest");
    let mut manifest: RemoteManifest = manifest;
    let mission = serde_json::json!({
        "id": "rust-cloud-test",
        "title": "Vuelo Rust",
        "source": "Neo",
        "date": "18 dic 2026",
        "start": 1_797_574_000u64,
        "duration_s": 60.0,
        "distance_m": 100.0,
        "max_alt_m": 20.0,
        "max_speed_ms": 4.0,
        "min_battery": 70.0,
        "samples": 60,
        "incidents": 0,
        "has_gps": true,
        "peak_age_ms": 50.0,
        "peak_age_s": 2.0,
        "files": 1,
    });
    let index = serde_json::to_vec(&serde_json::json!({
        "generated_at": 1_797_574_000u64,
        "missions": [mission],
        "recent_incidents": [],
    }))
    .unwrap();
    let detail = serde_json::to_vec(&serde_json::json!({
        "id": "rust-cloud-test",
        "title": "Vuelo Rust",
        "samples_data": [],
        "route": [],
        "incidents_data": [],
        "files_data": [],
        "videos": [],
    }))
    .unwrap();
    let media = serde_json::to_vec(&serde_json::json!({
        "items": [],
        "counts": { "video": 0, "photo": 0, "sighting": 0 },
        "total": 0,
    }))
    .unwrap();

    let dir = std::env::temp_dir().join(format!("cometa-cloud-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let video_path: PathBuf = dir.join("video-clean.bin");
    let mut video = std::fs::File::create(&video_path).unwrap();
    let chunk = vec![0x5au8; 1024 * 1024];
    for _ in 0..21 {
        video.write_all(&chunk).unwrap();
    }
    drop(video);
    let (video_sha, video_size) = cloud::sha256_file(&video_path).unwrap();
    assert_eq!(video_size, 21 * 1024 * 1024);

    let make = |path: &str, bytes: Vec<u8>| {
        let sha = cometa_core::update::sha256_hex(&bytes);
        let size = bytes.len() as u64;
        SyncFile {
            path: path.to_string(),
            sha256: sha,
            size,
            source: SyncSource::Bytes(bytes),
        }
    };
    let files = vec![
        make("index.json", index),
        make("m/rust-cloud-test.json", detail),
        make("media.json", media),
        SyncFile {
            path: "api/file/rust-cloud-test/video-clean".into(),
            sha256: video_sha.clone(),
            size: video_size,
            source: SyncSource::File(video_path.clone()),
        },
    ];
    let progress = |msg: String| eprintln!("[{msg}]");
    let first = cloud::sync_files(&account, &mut manifest, files, &progress).expect("first sync");
    assert_eq!(first.uploaded, 4);
    assert!(first.bytes_uploaded > video_size);
    assert!(manifest
        .files
        .contains_key("api/file/rust-cloud-test/video-clean"));
    assert_eq!(
        manifest.files["api/file/rust-cloud-test/video-clean"].size,
        video_size
    );

    // Second run with the same files skips everything.
    let mut second_manifest = cloud::fetch_manifest(&account).expect("manifest 2");
    let second = cloud::sync_files(
        &account,
        &mut second_manifest,
        vec![
            same_file(&manifest, "index.json"),
            same_file(&manifest, "m/rust-cloud-test.json"),
            same_file(&manifest, "media.json"),
            SyncFile {
                path: "api/file/rust-cloud-test/video-clean".into(),
                sha256: video_sha.clone(),
                size: video_size,
                source: SyncSource::File(video_path.clone()),
            },
        ],
        &|_| {},
    )
    .expect("second sync");
    assert_eq!(second.uploaded, 0);
    assert_eq!(second.skipped, 4);
    assert!(second_manifest
        .files
        .contains_key("api/file/rust-cloud-test/video-clean"));

    // Live cabin push is visible through the browser endpoint.
    cloud::push_live(
        &account,
        &serde_json::json!({
            "updated": 1_797_574_001u64,
            "stage": "live",
            "method": "crsf",
            "demo": false,
            "battery": 66,
            "link": "good",
            "link_age_s": 0.2,
            "wind_ms": 2,
            "weather": "calm",
            "enaire": "off",
            "enaire_label": "",
        }),
    )
    .expect("push live");
    let live: serde_json::Value = block(async {
        client
            .get(format!("{base}/api/live"))
            .header("Cookie", &cookie)
            .send()
            .await
            .expect("live get")
            .json()
            .await
            .expect("live json")
    });
    assert_eq!(live["stage"], "live");
    assert_eq!(live["battery"], 66);

    // Browser sees the synced mission and media endpoints.
    let missions: serde_json::Value = block(async {
        client
            .get(format!("{base}/api/missions?days=0"))
            .header("Cookie", &cookie)
            .send()
            .await
            .expect("missions")
            .json()
            .await
            .expect("missions json")
    });
    assert!(missions["missions"]
        .as_array()
        .unwrap()
        .iter()
        .any(|m| m["id"] == "rust-cloud-test"));

    // Revoke device and wipe the test account data.
    cloud::revoke_account(&account);
    let cleanup = block(async {
        client
            .delete(format!("{base}/api/account"))
            .header("Cookie", &cookie)
            .send()
            .await
            .expect("account delete")
    });
    assert!(cleanup.status().is_success());
    let _ = std::fs::remove_file(&video_path);
    let _ = std::fs::remove_dir(&dir);
}

fn same_file(manifest: &RemoteManifest, path: &str) -> SyncFile {
    let entry = manifest.files.get(path).expect("manifest entry");
    SyncFile {
        path: path.to_string(),
        sha256: entry.sha256.clone(),
        size: entry.size,
        source: SyncSource::Bytes(Vec::new()),
    }
}
