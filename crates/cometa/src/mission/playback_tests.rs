use super::{history, local_time, Mission};
use crate::player::Review;
use cometa_core::{mp4::Writer, mp4_reader::VideoReader};
use std::{fs, path::Path};

fn legacy_clip(root: &Path, stamp: &str) {
    let dir = root.join(format!("video-{stamp}.partial"));
    fs::create_dir(&dir).unwrap();
    let mut writer = Writer::new(&dir.join("clean.mp4"), 96, 64).unwrap();
    let pixels = vec![120; 96 * 64 * 3];
    for frame in 0..12 {
        writer.append(&pixels, frame * 33).unwrap();
    }
    writer.finish().unwrap();
}

#[test]
fn short_legacy_clip_before_csv_plays_from_the_first_frame() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let start = local_time("20261012-090115-000", "%Y%m%d-%H%M%S-%3f").unwrap();
    let csv = root.join("flight.csv");
    fs::write(
        &csv,
        format!("ts,alt_m\n{start}.800,1\n{}.800,2\n", start + 1.),
    )
    .unwrap();
    legacy_clip(root, "20261012-090115-000");
    let mut sessions = history(root);
    assert_eq!(sessions.len(), 1);
    let mut m = sessions.pop().unwrap();
    assert_eq!(m.csv_path.as_ref(), Some(&csv));
    let original = serde_json::to_value(&m).unwrap();
    m.attach(root);
    assert_eq!(m.first(), start);
    let (clip, track) = m.playback_clip_at(0., true).unwrap();
    assert!(clip.partial && clip.estimated && clip.frame_samples().is_empty());
    assert_eq!(clip.offset, 0.);
    assert!(clip.end() < 0.8);
    let mut reader = VideoReader::open(&track.path).unwrap();
    assert_eq!(reader.frame_at(0.).unwrap().time_s, 0.);
    drop(reader);
    assert!(m.reading_at(0.79).is_none());
    assert_eq!(m.reading_at(0.8).unwrap().altitude, Some(1.));
    assert!(m.clip_at(0.8, false).is_none());
    let review = Review::new(&m);
    assert_eq!(review.readable_clips, 1);
    assert!((review.duration_s - 1.8).abs() < 0.000001);
    assert_eq!(serde_json::to_value(&m).unwrap(), original);

    // This older clip falls within one second of playback, but not of the CSV.
    legacy_clip(root, "20261012-090114-500");
    m.attach(root);
    assert_eq!(m.first(), start);
    assert_eq!(m.videos.len(), 1);
    fs::remove_dir_all(root.join("video-20261012-090115-000.partial")).unwrap();
    m.attach(root);
    assert!(m.videos.is_empty());
    assert_eq!(m.first(), m.samples[0].time);
    assert_eq!(m.reading_at(0.).unwrap().altitude, Some(1.));
}

#[test]
fn only_playable_media_advances_the_origin_and_preserves_overlaps() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let start = local_time("20261012-090115-000", "%Y%m%d-%H%M%S-%3f").unwrap();
    let csv = root.join("flight.csv");
    fs::write(&csv, format!("ts,alt_m\n{start}.750,1\n")).unwrap();
    let broken = root.join("video-20261012-090115-000.partial");
    fs::create_dir(&broken).unwrap();
    fs::write(broken.join("clean.mp4"), b"broken").unwrap();
    let mut m = Mission::csv(&csv).unwrap();
    m.attach(root);
    assert_eq!(m.first(), start + 0.75);
    legacy_clip(root, "20261012-090115-250");
    legacy_clip(root, "20261012-090115-500");
    m.attach(root);
    assert_eq!(m.first(), start + 0.25);
    assert_eq!(m.videos.len(), 3);
    assert_eq!(m.videos[1].offset, 0.);
    assert_eq!(m.videos[2].offset, 0.25);
    assert_eq!(m.first() + m.videos[2].offset, start + 0.5);
    assert_eq!(m.clip_at(0.20, false).unwrap().0.offset, 0.);
    assert_eq!(m.clip_at(0.30, false).unwrap().0.offset, 0.25);
    assert_eq!(m.reading_at(0.5).unwrap().altitude, Some(1.));
    let review = Review::new(&m);
    assert_eq!((review.readable_clips, review.unreadable_clips), (2, 1));
}

#[test]
fn legacy_clip_during_a_long_clock_gap_is_separate_and_playable() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let start = local_time("20261012-090115-000", "%Y%m%d-%H%M%S-%3f").unwrap();
    fs::write(
        root.join("flight.csv"),
        format!("ts,alt_m\n{},8\n{},9\n", start - 60., start + 60.),
    )
    .unwrap();
    legacy_clip(root, "20261012-090115-000");
    let mut list = history(root);
    assert_eq!(list.len(), 2);
    for m in &mut list {
        m.attach(root);
        assert_eq!(m.clip_at(0., false).is_some(), m.standalone.is_some());
        assert_eq!(m.videos.is_empty(), m.csv_path.is_some());
    }
}
