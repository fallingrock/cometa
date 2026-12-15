//! One-class Ultralytics exports without in-graph NMS. Unlike end-to-end
//! YOLO, these store [cx, cy, width, height, probability] in separate planes.
//! Decode and suppress in letterbox coordinates, then reuse the common inverse
//! transform. IoU and max detections follow FireSmockDetect v6A's infer.py.

const INVALID: &str = "Salida ONNX incompatible";

pub(super) fn rows(
    outputs: &ort::session::SessionOutputs<'_>,
    threshold: f64,
) -> Result<Vec<f32>, String> {
    if outputs.len() != 1 {
        return Err(INVALID.into());
    }
    let arr = outputs[0]
        .try_extract_array::<f32>()
        .map_err(|e| e.to_string())?;
    decode(arr.shape(), arr.as_slice().ok_or(INVALID)?, threshold)
}

fn decode(shape: &[usize], data: &[f32], threshold: f64) -> Result<Vec<f32>, String> {
    let &[1, 5, n] = shape else {
        return Err(INVALID.into());
    };
    // Three strides at the maximum supported input size (2048 px).
    if !(1..=86_016).contains(&n) || data.len() != n * 5 {
        return Err(INVALID.into());
    }
    let mut candidates = Vec::new();
    for (i, &score) in data[4 * n..].iter().enumerate() {
        if !(0.0..=1.0).contains(&score) || f64::from(score) < threshold {
            continue;
        }
        let (cx, cy) = (data[i], data[n + i]);
        let (w, h) = (data[2 * n + i] * 0.5, data[3 * n + i] * 0.5);
        let row = [cx - w, cy - h, cx + w, cy + h, score, 0.];
        if w > 0. && h > 0. && row.iter().all(|v| v.is_finite()) {
            candidates.push(row);
        }
    }
    candidates.sort_by(|a, b| b[4].total_cmp(&a[4]));
    let mut kept = Vec::<[f32; 6]>::new();
    for row in candidates {
        if kept.iter().any(|other| overlaps(&row, other)) {
            continue;
        }
        kept.push(row);
        if kept.len() == 100 {
            break;
        }
    }
    Ok(kept.into_flattened())
}

fn overlaps(a: &[f32; 6], b: &[f32; 6]) -> bool {
    let w = (a[2].min(b[2]) - a[0].max(b[0])).max(0.);
    let h = (a[3].min(b[3]) - a[1].max(b[1])).max(0.);
    let area = |r: &[f32; 6]| (r[2] - r[0]) * (r[3] - r[1]);
    w * h >= 0.7 * (area(a) + area(b) - w * h)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_separate_plumes_and_only_the_best_overlapping_anchor() {
        #[rustfmt::skip]
        let input = [
            50., 51., 75., 32., 22., 1., 1., // cx
            20., 20., 20., 20., 20., 1., 1., // cy
            20., 20., 20., 20., -1., 1., 1.,
            10., 10., 10., 10., 10., 1., 1.,
            0.65, 0.88, 0.69, 0.2, 0.9, f32::NAN, 1.1,
        ];
        let rows = decode(&[1, 5, 7], &input, 0.25).unwrap();
        assert_eq!(
            rows,
            [41., 15., 61., 25., 0.88, 0., 65., 15., 85., 25., 0.69, 0.]
        );
        assert!(decode(&[1, 5, 7], &input, 0.95).unwrap().is_empty());
        assert!(decode(&[1, 7, 5], &input, 0.25).is_err());
        assert!(decode(&[1, 5, 7], &input[1..], 0.25).is_err());
        assert!(decode(&[1, 5, usize::MAX], &[], 0.25).is_err());
    }
}
