//! Opt-in evaluation on the bundled clip. No network, camera, radio or flight log.
use cometa_core::{
    detect::{manifest, DetectMode, Detector, SafeDetector},
    encounters::{EncounterTracker, FrameMetadata},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    io::Read,
    path::PathBuf,
    process::{Command, Stdio},
    sync::Arc,
};

const HZ: usize = 12;
const W: u32 = 960;
const H: u32 = 540;
// Coarse manual labels by time. They are never given to the detector.
const SCENES: [(usize, &[&str]); 4] = [
    (0, &[]),
    (10, &["animal"]),
    (20, &["humo"]),
    (24, &["humo", "fuego"]),
];

#[test]
#[ignore = "requires ffmpeg, ONNX Runtime and COMETA_QA_MODELS with four verified weights"]
fn field_clip_events() {
    let weights = PathBuf::from(std::env::var_os("COMETA_QA_MODELS").expect("COMETA_QA_MODELS"));
    let clip = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../cometa/assets/demo/field.mp4");
    for (id, mode) in [
        ("yolo26n-coco", DetectMode::Surveillance),
        ("forest-fire", DetectMode::Fire),
        ("forest-smoke-nano", DetectMode::Fire),
        ("forest-smoke", DetectMode::Fire),
    ] {
        let spec = manifest::builtin_manifest()
            .models
            .into_iter()
            .find(|m| m.id == id)
            .unwrap();
        let path = weights.join(&spec.file);
        assert!(spec.sha256.is_some());
        assert_eq!(manifest::sha256_file(&path), spec.sha256);
        let mut classes = vec![];
        let engine = SafeDetector::configured(&spec, path, mode, &mut classes);
        assert!(engine.load(), "{}", engine.reason());
        println!("{id} {} {classes:?}", engine.provider());
        let mut decoder = Command::new("ffmpeg")
            .args(["-nostdin", "-loglevel", "error", "-i"])
            .arg(&clip)
            .args([
                "-vf",
                &format!("fps={HZ}"),
                "-pix_fmt",
                "rgb24",
                "-f",
                "rawvideo",
                "pipe:1",
            ])
            .stdout(Stdio::piped())
            .spawn()
            .expect("ffmpeg");
        let mut stream = decoder.stdout.take().unwrap();
        let mut tracker = EncounterTracker::new();
        let mut frames = BTreeMap::new();
        let mut counts = BTreeMap::new();
        let mut unexpected = 0;
        let mut events = 0;
        for i in 0..30 * HZ {
            let mut rgb = vec![0; (W * H * 3) as usize];
            stream.read_exact(&mut rgb).unwrap();
            let boxes = engine.detect(&rgb, W, H, 0.25).unwrap();
            let t = i as f64 / HZ as f64;
            let votes: Vec<_> = boxes.iter().map(|b| engine.vote(b, &rgb, W, H)).collect();
            let metadata = FrameMetadata {
                pos: None,
                height_m: None,
                captured_at: std::time::Instant::now(),
                received_at: std::time::SystemTime::now(),
            };
            let (new, confirmed) = tracker.update_frame(
                i as u64 + 1,
                &boxes,
                &votes,
                metadata,
                Arc::new(rgb),
                W,
                H,
                t,
            );
            let &(start, expected) = SCENES.iter().rev().find(|(s, _)| i >= s * HZ).unwrap();
            let mut raw = BTreeSet::new();
            let mut visible = BTreeSet::new();
            for (idx, b) in boxes.iter().enumerate() {
                let label = classes[b[5] as usize].as_str();
                let entry = frames.entry((start, label)).or_insert((0usize, 0usize));
                if raw.insert(label) {
                    entry.0 += 1;
                }
                if confirmed.contains(&idx) && visible.insert(label) {
                    entry.1 += 1;
                }
            }
            for event in new.into_iter().filter(|e| e.kind == "new") {
                events += 1;
                let label = classes[event.boxes[0][5] as usize].as_str();
                let (count, first) = counts
                    .entry((start, label))
                    .or_insert((0, t - start as f64));
                *count += 1;
                if !expected.contains(&label) {
                    unexpected += 1;
                }
                println!(
                    "{id} t={t:.3}s {label} first={first:.3}s score={:.3} box={:.0?}",
                    event.best_conf,
                    &event.boxes[0][..4]
                );
            }
        }
        assert_eq!(stream.read(&mut [0]).unwrap(), 0);
        assert!(decoder.wait().unwrap().success());
        println!("{id} frames (raw, confirmed): {frames:?}");
        println!("{id} {events} new, {unexpected} unexpected, (scene, label) -> (count, first delay in clip seconds): {counts:?}");
        // Preserve the positives as well as rejecting false alerts. Scene
        // boundaries and labels are known only to this evaluator.
        if mode == DetectMode::Fire {
            assert_eq!(
                unexpected, 0,
                "{id} opened an alert outside the labeled scene"
            );
            assert_eq!(
                counts.get(&(20, "humo")).map(|entry| entry.0),
                Some(1),
                "{id} should open one sighting for the smoke plume"
            );
            for start in [0, 10] {
                assert_eq!(
                    frames.get(&(start, "humo")).map_or(0, |f| f.1),
                    0,
                    "{id} confirmed smoke in a negative scene"
                );
            }
            assert!(frames[&(24, "humo")].1 >= 60, "{id} lost persistent smoke");
        }
        if id == "yolo26n-coco" {
            assert_eq!(
                counts.get(&(10, "animal")).map(|entry| entry.0),
                Some(1),
                "the bison should produce a single sighting"
            );
        }
        if id == "forest-fire" {
            assert!(counts.contains_key(&(24, "fuego")));
        }
    }
}
