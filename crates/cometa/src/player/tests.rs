use super::*;
use crate::mission::history;
use cometa_core::mp4::Writer;
use std::{fs, io::Write};

const EPOCH: i64 = 1_791_794_520;

fn fixture(tag: &str) -> (PathBuf, Mission) {
    let dir = std::env::temp_dir().join(format!("cometa {tag} sesión {}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let csv = dir.join("vuelo 01.csv");
    let mut records = String::from("ts,alt_m,batt_soc\n");
    for i in 0..=25 {
        records.push_str(&format!("{},{},{}\n", EPOCH + i, i, 99 - i));
    }
    fs::write(&csv, records).unwrap();
    // Deliberately wrong, reverse directory timestamps. Recorded UTC wins.
    for (start, name) in [(0, "20261012-090115-000"), (15, "20261012-090100-000")] {
        let folder = dir.join(format!("video-{name}"));
        fs::create_dir_all(&folder).unwrap();
        let mut meta =
            std::io::BufWriter::new(fs::File::create(folder.join("timeline.jsonl")).unwrap());
        for track in ["clean", "hud"] {
            let mut writer = Writer::new(&folder.join(format!("{track}.mp4")), 96, 64).unwrap();
            for frame in 0..300 {
                let ms = (frame * 1000 + 15) / 30;
                let rgb = [
                    if start == 0 { 210 } else { 30 },
                    if track == "hud" { 190 } else { 20 },
                    (frame % 220) as u8,
                ]
                .repeat(96 * 64);
                writer.append(&rgb, ms).unwrap();
                if track == "clean" {
                    writeln!(
                        meta,
                        "{}",
                        serde_json::json!({"pts_ms":ms,"received_unix_ms":(EPOCH+start)*1000+ms,
                        "battery":87,"altitude_m":start as f64 + (ms as f64)/1000.,"sats":0})
                    )
                    .unwrap();
                }
            }
            writer.finish().unwrap();
        }
    }
    let mut mission = Mission::csv(&csv).unwrap();
    mission.attach(&dir);
    (dir, mission)
}

fn wait_for(p: &mut MissionPlayer, m: &Mission, at: f64, ctx: &egui::Context) {
    let since = Instant::now();
    loop {
        p.poll(m, at, ctx);
        if p.texture.is_some() || p.error.is_some() {
            break;
        }
        assert!(since.elapsed() < Duration::from_secs(8), "timeout at {at}");
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn check_recordings(m: &Mission) {
    assert_eq!(m.videos.len(), 2);
    assert_eq!(m.playback_duration(), 25.);
    assert_eq!(m.videos[0].offset, 0.);
    assert_eq!(m.videos[1].offset, 15.);
    for t in [10., 12., 14.999, 25.] {
        assert!(m.clip_at(t, false).is_none(), "unexpected image at {t}");
    }
    for (at, local) in [(5., 5.), (18., 3.)] {
        for hud in [false, true] {
            let (clip, track) = m.clip_at(at, hud).unwrap();
            assert!(!clip.estimated && !clip.partial);
            assert!(track
                .path
                .ends_with(if hud { "hud.mp4" } else { "clean.mp4" }));
            let mut reader = VideoReader::open(&track.path).unwrap();
            for pos in [local, local + 0.02, local + 0.04, 9.999, 0., 0.035, local] {
                let image = reader.frame_at(pos).unwrap();
                assert!(
                    (image.time_s - pos).abs() <= 0.034,
                    "{} vs {pos}",
                    image.time_s
                );
                let row = clip.frame_data(image.time_s).unwrap();
                assert!((row.altitude.unwrap() - clip.offset - image.time_s).abs() <= 0.001);
                assert_eq!(row.sats, Some(0));
                if image.width == 96 {
                    assert_eq!(image.rgb[0] > 100, at < 10.);
                    assert_eq!(image.rgb[1] > 100, hud);
                }
            }
            assert!(reader.frame_at(10.).is_err());
            assert!(reader.frame_at(-1.).is_err());
        }
    }
}

#[test]
fn paired_clips_use_presentation_time_and_clear_late_frames() {
    let (dir, m) = fixture("paired");
    check_recordings(&m);
    let ctx = egui::Context::default();
    let mut p = MissionPlayer::default();
    p.select(&m, 1);
    wait_for(&mut p, &m, 5., &ctx);
    assert_eq!(p.shown_pts, Some(5.), "{:?}", p.error);
    assert_eq!(p.reading(&m, 5.).0.unwrap().battery, Some(87.));
    p.poll(&m, 12., &ctx);
    assert!(p.texture.is_none() && p.worker.is_none());
    assert_eq!(p.reading(&m, 12.).0.unwrap().battery, Some(87.));
    assert!(!p.reading(&m, 12.).1);
    wait_for(&mut p, &m, 18., &ctx);
    assert_eq!(p.shown_pts, Some(3.));
    p.hud = true;
    p.poll(&m, 18., &ctx);
    assert!(p.texture.is_none());
    wait_for(&mut p, &m, 18., &ctx);
    assert!(p.worker.as_ref().unwrap().path.ends_with("hud.mp4"));
    let mut cursor = 18.;
    p.playing = true;
    p.seek(&mut cursor, 2.1);
    assert!(p.texture.is_none() && !p.playing);
    p.poll(&m, cursor, &ctx);
    assert!(p.worker.as_ref().unwrap().pending.is_some());
    let other = Mission::default();
    p.select(&other, 2);
    p.poll(&other, 0., &ctx);
    assert!(p.texture.is_none() && p.worker.is_none());
    p.select(&m, 3);
    wait_for(&mut p, &m, 5., &ctx);
    assert_eq!(p.shown_pts, Some(5.));
    assert!(p.load(&dir.join("missing.mp4"), 1., &ctx).is_ok());
    assert!(p.texture.is_none());
    p.suspend();
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn partial_and_legacy_tracks_work_without_a_csv_or_complete_metadata() {
    let (dir, mut m) = fixture("legacy");
    let folder = m.videos[0]
        .primary()
        .unwrap()
        .path
        .parent()
        .unwrap()
        .to_owned();
    fs::remove_file(m.csv_path.take().unwrap()).unwrap();
    fs::remove_file(folder.join("hud.mp4")).unwrap();
    fs::write(
        folder.join("timeline.jsonl"),
        "{\"pts_ms\":0,\"battery\":37}\n{\"pt",
    )
    .unwrap();
    let prior = folder.with_extension("partial");
    fs::rename(&folder, &prior).unwrap();
    let mut archive = history(&dir);
    assert_eq!(archive.len(), 2);
    for a in &mut archive {
        a.attach(&dir);
    }
    let legacy = archive.iter().find(|m| m.videos[0].estimated).unwrap();
    let clip = &legacy.videos[0];
    assert!(clip.partial && clip.estimated);
    assert_eq!(clip.frame_data(0.).unwrap().battery, Some(37.));
    assert!(clip.frame_data(1.).is_none());
    assert!(clip.at(0., true).unwrap().path.ends_with("clean.mp4"));
    assert!(legacy.playback_duration() > 9.9);
    fs::write(prior.join("clean.mp4"), b"broken").unwrap();
    let mut damaged = legacy.clone();
    damaged.attach(&dir);
    assert!(damaged.clip_at(0., false).is_none());
    assert!(damaged.videos[0].partial);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
#[ignore = "Use scripts/replay-fixture.py and COMETA_REPLAY to test H.264 with B frames"]
fn external_b_frame_fixture() {
    let path = PathBuf::from(std::env::var_os("COMETA_REPLAY").unwrap());
    let mut m = Mission::csv(&path).unwrap();
    m.attach(path.parent().unwrap());
    check_recordings(&m);
}
