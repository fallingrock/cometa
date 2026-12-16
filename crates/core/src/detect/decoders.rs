//! Decodificadores puros de segmentación, pose y OCR.
//!
//! No abren una sesión ONNX. Una tarea o un formato fuera del esquema cerrado
//! no llega aquí: `OnnxDetector` se niega a interpretarlos como cajas.
//! El texto OCR solo vive en el valor devuelto. El diagnóstico y `Debug` lo
//! omiten, y este módulo no escribe logs.

/// Tensor contiguo en orden de fila. `shape` vacío o un producto que no cabe
/// en `usize` es una forma inválida, no un pánico.
#[derive(Clone, Copy, Debug)]
pub struct TensorF32<'a> {
    pub shape: &'a [usize],
    pub data: &'a [f32],
}

/// Igual que [`TensorF32`] para índices de carácter (OCR).
#[derive(Clone, Copy, Debug)]
pub struct TensorI32<'a> {
    pub shape: &'a [usize],
    pub data: &'a [i32],
}

/// Geometría que devuelve `preprocess_sized`: `ratio` es `r`, `pad_x`/`pad_y`
/// son `dw`/`dh`. Las coordenadas de red están en el lienzo cuadrado `input`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Letterbox {
    pub ratio: f64,
    pub pad_x: f64,
    pub pad_y: f64,
    pub input: u32,
    pub frame_w: u32,
    pub frame_h: u32,
}

impl Letterbox {
    pub fn from_preprocess(
        r: f64,
        dw: i32,
        dh: i32,
        input: u32,
        frame_w: u32,
        frame_h: u32,
    ) -> Self {
        Self {
            ratio: r,
            pad_x: f64::from(dw),
            pad_y: f64::from(dh),
            input,
            frame_w,
            frame_h,
        }
    }
}

/// Instancia de segmentación ya recortada al fotograma.
#[derive(Clone, Debug, PartialEq)]
pub struct SegmentInstance {
    /// `x1, y1, x2, y2` en píxeles del fotograma, dentro de la imagen.
    pub bbox: [f64; 4],
    pub class_id: u32,
    pub confidence: f64,
    /// Máscara por filas, longitud `frame_w * frame_h`. El relleno del
    /// letterbox no se escribe: los píxeles fuera del contenido quedan a 0.
    pub mask: Vec<f32>,
}

/// Punto de un esqueleto COCO, normalizado al fotograma (`0..=1`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Keypoint {
    pub x: f64,
    pub y: f64,
    pub confidence: f64,
}

/// Detección de pose al estilo RTMO de extremo a extremo.
#[derive(Clone, Debug, PartialEq)]
pub struct PoseDetection {
    /// `x1, y1, x2, y2` normalizados al fotograma.
    pub bbox: [f64; 4],
    pub confidence: f64,
    /// 17 puntos en el orden COCO. Un punto inválido queda en confianza 0.
    pub keypoints: Vec<Keypoint>,
}

/// Aristas del esqueleto COCO-17 (el mismo grafo que RTMO-s). Los índices
/// caben siempre en `keypoints`.
pub const COCO_SKELETON: [(u8, u8); 19] = [
    (15, 13),
    (13, 11),
    (16, 14),
    (14, 12),
    (11, 12),
    (5, 11),
    (6, 12),
    (5, 6),
    (5, 7),
    (6, 8),
    (7, 9),
    (8, 10),
    (1, 2),
    (0, 1),
    (0, 2),
    (1, 3),
    (2, 4),
    (3, 5),
    (4, 6),
];

/// Lectura OCR. El campo `text` es para la interfaz; no lo pongas en un log.
/// Usa [`ocr_diagnostic`] y el `Debug` de este tipo, que no incluyen el texto.
#[derive(Clone, PartialEq)]
pub struct TextReading {
    /// `x1, y1, x2, y2` en píxeles del fotograma.
    pub bbox: [f64; 4],
    pub text: String,
    pub confidence: f64,
}

impl std::fmt::Debug for TextReading {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TextReading")
            .field("bbox", &self.bbox)
            .field("confidence", &self.confidence)
            .field("units", &self.text.chars().count())
            .finish()
    }
}

/// Resumen seguro para un log o un diagnóstico: cuenta y confianza, sin texto.
pub fn ocr_diagnostic(readings: &[TextReading]) -> String {
    let max = readings.iter().map(|r| r.confidence).fold(0.0f64, f64::max);
    format!("ocr_spans count={} max_conf={max:.3}", readings.len())
}

const MAX_DET: usize = 300;
const MAX_INSTANCES: usize = 16;
const MAX_PROTO: usize = 256;
const MAX_COEFF: usize = 64;
const MAX_FRAME_SIDE: u32 = 4096;
const MAX_PIXELS: usize = 2_073_600;
const POSE_JOINTS: usize = 17;
const MAX_OCR_STEPS: usize = 128;

fn numel(shape: &[usize]) -> Option<usize> {
    shape
        .iter()
        .try_fold(1usize, |acc, &dim| acc.checked_mul(dim))
}

fn expect_len(shape: &[usize], len: usize, name: &str) -> Result<(), String> {
    match numel(shape) {
        Some(n) if n == len && shape.len() <= 4 => Ok(()),
        _ => Err(format!("invalid_shape:{name}")),
    }
}

fn require_f32<'a>(tensor: Option<TensorF32<'a>>, name: &str) -> Result<TensorF32<'a>, String> {
    tensor.ok_or_else(|| format!("missing_tensor:{name}"))
}

fn require_i32<'a>(tensor: Option<TensorI32<'a>>, name: &str) -> Result<TensorI32<'a>, String> {
    tensor.ok_or_else(|| format!("missing_tensor:{name}"))
}

fn check_call(threshold: f64, letterbox: Letterbox) -> Result<usize, String> {
    if !threshold.is_finite()
        || !letterbox.ratio.is_finite()
        || letterbox.ratio <= 0.0
        || !letterbox.pad_x.is_finite()
        || !letterbox.pad_y.is_finite()
        || letterbox.input == 0
        || letterbox.input > MAX_FRAME_SIDE
        || letterbox.frame_w == 0
        || letterbox.frame_h == 0
        || letterbox.frame_w > MAX_FRAME_SIDE
        || letterbox.frame_h > MAX_FRAME_SIDE
    {
        return Err("invalid_geometry".into());
    }
    let pixels = (letterbox.frame_w as usize)
        .checked_mul(letterbox.frame_h as usize)
        .filter(|n| *n <= MAX_PIXELS)
        .ok_or_else(|| "invalid_geometry".to_string())?;
    Ok(pixels)
}

/// Un lote explícito es un `1` delante del rango real. Un primer eje de 1
/// que ya forma parte del rango (una sola detección, un solo prototipo) se
/// conserva.
fn axes(shape: &[usize], rank: usize) -> Option<&[usize]> {
    if shape.len() == rank {
        Some(shape)
    } else if shape.len() == rank + 1 && shape.first() == Some(&1) {
        Some(&shape[1..])
    } else {
        None
    }
}

fn rows<'a>(
    tensor: &TensorF32<'a>,
    name: &str,
    width: usize,
) -> Result<(usize, &'a [f32]), String> {
    expect_len(tensor.shape, tensor.data.len(), name)?;
    let Some(shape) = axes(tensor.shape, 2) else {
        return Err(format!("invalid_shape:{name}"));
    };
    let (n, w) = (shape[0], shape[1]);
    if w != width || n > MAX_DET {
        return Err(format!("invalid_shape:{name}"));
    }
    Ok((n, tensor.data))
}

fn class_id(value: f32) -> Option<u32> {
    if !value.is_finite() || !(0.0..=10_000.0).contains(&value) {
        return None;
    }
    let rounded = value.round();
    if (value - rounded).abs() > 1e-3 {
        return None;
    }
    u32::try_from(rounded as i64).ok()
}

fn frame_box(x1: f32, y1: f32, x2: f32, y2: f32, lb: Letterbox) -> Option<[f64; 4]> {
    let coords = [f64::from(x1), f64::from(y1), f64::from(x2), f64::from(y2)];
    if coords.iter().any(|v| !v.is_finite()) || coords[2] <= coords[0] || coords[3] <= coords[1] {
        return None;
    }
    let x1 = ((coords[0] - lb.pad_x) / lb.ratio).clamp(0.0, f64::from(lb.frame_w));
    let y1 = ((coords[1] - lb.pad_y) / lb.ratio).clamp(0.0, f64::from(lb.frame_h));
    let x2 = ((coords[2] - lb.pad_x) / lb.ratio).clamp(0.0, f64::from(lb.frame_w));
    let y2 = ((coords[3] - lb.pad_y) / lb.ratio).clamp(0.0, f64::from(lb.frame_h));
    (x2 > x1 && y2 > y1).then_some([x1, y1, x2, y2])
}

fn sigmoid(value: f32) -> f32 {
    let value = value.clamp(-40.0, 40.0);
    1.0 / (1.0 + (-value).exp())
}

/// Segmentación por prototipos alineados al letterbox.
///
/// `boxes` es `[N, 6]` o `[1, N, 6]`: `x1, y1, x2, y2, confianza, clase` en
/// píxeles del lienzo. `coeffs` es `[N, K]` y `protos` es `[K, H, W]` (también
/// se acepta un lote de 1). Un tensor ausente o una forma rara devuelven
/// error. Las cajas por debajo de `threshold` se descartan y la máscara se
/// recorta al fotograma, sin copiar el relleno.
pub fn decode_segment(
    boxes: Option<TensorF32<'_>>,
    coeffs: Option<TensorF32<'_>>,
    protos: Option<TensorF32<'_>>,
    threshold: f64,
    letterbox: Letterbox,
) -> Result<Vec<SegmentInstance>, String> {
    let pixels = check_call(threshold, letterbox)?;
    let boxes = require_f32(boxes, "boxes")?;
    let coeffs = require_f32(coeffs, "coeffs")?;
    let protos = require_f32(protos, "protos")?;
    let (n, box_data) = rows(&boxes, "boxes", 6)?;
    expect_len(protos.shape, protos.data.len(), "protos")?;
    let Some(proto_shape) = axes(protos.shape, 3) else {
        return Err("invalid_shape:protos".into());
    };
    let (k, proto_h, proto_w) = (proto_shape[0], proto_shape[1], proto_shape[2]);
    if k == 0
        || k > MAX_COEFF
        || proto_h == 0
        || proto_h > MAX_PROTO
        || proto_w == 0
        || proto_w > MAX_PROTO
    {
        return Err("invalid_shape:protos".into());
    }
    expect_len(coeffs.shape, coeffs.data.len(), "coeffs")?;
    let Some(coeff_shape) = axes(coeffs.shape, 2) else {
        return Err("invalid_shape:coeffs".into());
    };
    let (coeff_n, coeff_k) = (coeff_shape[0], coeff_shape[1]);
    if coeff_n != n || coeff_k != k {
        return Err("invalid_shape:coeffs".into());
    }
    let mut picked = Vec::new();
    for i in 0..n {
        let row = &box_data[i * 6..i * 6 + 6];
        let score = f64::from(row[4]);
        if !score.is_finite() || score < threshold {
            continue;
        }
        let Some(bbox) = frame_box(row[0], row[1], row[2], row[3], letterbox) else {
            continue;
        };
        let Some(class_id) = class_id(row[5]) else {
            continue;
        };
        picked.push((i, bbox, class_id, score));
    }
    picked.sort_by(|a, b| b.3.total_cmp(&a.3).then(a.0.cmp(&b.0)));
    picked.truncate(MAX_INSTANCES);
    let mut out = Vec::with_capacity(picked.len());
    for (index, bbox, class_id, confidence) in picked {
        let mut mask = vec![0.0f32; pixels];
        let coeff = &coeffs.data[index * k..(index + 1) * k];
        for y in 0..proto_h {
            for x in 0..proto_w {
                let mut logit = 0.0f32;
                let mut finite = true;
                for (c, &weight) in coeff.iter().enumerate() {
                    let value = protos.data[c * proto_h * proto_w + y * proto_w + x];
                    if !weight.is_finite() || !value.is_finite() {
                        finite = false;
                        break;
                    }
                    logit += weight * value;
                }
                if !finite {
                    continue;
                }
                let probability = sigmoid(logit);
                if !probability.is_finite() || probability < 0.5 {
                    continue;
                }
                let ix = (x as f64 + 0.5) * f64::from(letterbox.input) / proto_w as f64;
                let iy = (y as f64 + 0.5) * f64::from(letterbox.input) / proto_h as f64;
                let fx = (ix - letterbox.pad_x) / letterbox.ratio;
                let fy = (iy - letterbox.pad_y) / letterbox.ratio;
                if !(0.0..f64::from(letterbox.frame_w)).contains(&fx)
                    || !(0.0..f64::from(letterbox.frame_h)).contains(&fy)
                {
                    continue;
                }
                let cx = fx.floor() + 0.5;
                let cy = fy.floor() + 0.5;
                if cx < bbox[0] || cx >= bbox[2] || cy < bbox[1] || cy >= bbox[3] {
                    continue;
                }
                let px = fx.floor() as usize;
                let py = fy.floor() as usize;
                let slot = py * letterbox.frame_w as usize + px;
                if let Some(cell) = mask.get_mut(slot) {
                    *cell = cell.max(probability);
                }
            }
        }
        out.push(SegmentInstance {
            bbox,
            class_id,
            confidence,
            mask,
        });
    }
    Ok(out)
}

/// Pose RTMO-s de extremo a extremo: `dets` es `[N, 5]` (`x1,y1,x2,y2,score`)
/// y `keypoints` es `[N, 17, 3]` (`x, y, confianza`), ambos en píxeles del
/// lienzo. También se acepta un lote de tamaño 1. La salida normaliza al
/// fotograma y conserva el orden de las 17 articulaciones.
pub fn decode_pose(
    dets: Option<TensorF32<'_>>,
    keypoints: Option<TensorF32<'_>>,
    threshold: f64,
    letterbox: Letterbox,
) -> Result<Vec<PoseDetection>, String> {
    check_call(threshold, letterbox)?;
    let dets = require_f32(dets, "dets")?;
    let keypoints = require_f32(keypoints, "keypoints")?;
    let (n, det_data) = rows(&dets, "dets", 5)?;
    expect_len(keypoints.shape, keypoints.data.len(), "keypoints")?;
    let Some(shape) = axes(keypoints.shape, 3) else {
        return Err("invalid_shape:keypoints".into());
    };
    let (kn, joints, dims) = (shape[0], shape[1], shape[2]);
    if kn != n || joints != POSE_JOINTS || dims != 3 {
        return Err("invalid_shape:keypoints".into());
    }
    let stride = POSE_JOINTS * 3;
    let mut out = Vec::new();
    for i in 0..n {
        let row = &det_data[i * 5..i * 5 + 5];
        let score = f64::from(row[4]);
        if !score.is_finite() || score < threshold {
            continue;
        }
        let Some(bbox) = frame_box(row[0], row[1], row[2], row[3], letterbox) else {
            continue;
        };
        let width = f64::from(letterbox.frame_w);
        let height = f64::from(letterbox.frame_h);
        let points = &keypoints.data[i * stride..(i + 1) * stride];
        let mut decoded = Vec::with_capacity(POSE_JOINTS);
        for joint in points.as_chunks::<3>().0 {
            let (x, y, confidence) = (joint[0], joint[1], joint[2]);
            let mapped = if x.is_finite() && y.is_finite() && confidence.is_finite() {
                let fx = ((f64::from(x) - letterbox.pad_x) / letterbox.ratio).clamp(0.0, width);
                let fy = ((f64::from(y) - letterbox.pad_y) / letterbox.ratio).clamp(0.0, height);
                Keypoint {
                    x: fx / width,
                    y: fy / height,
                    confidence: f64::from(confidence).clamp(0.0, 1.0),
                }
            } else {
                Keypoint {
                    x: 0.0,
                    y: 0.0,
                    confidence: 0.0,
                }
            };
            decoded.push(mapped);
        }
        out.push(PoseDetection {
            bbox: [
                bbox[0] / width,
                bbox[1] / height,
                bbox[2] / width,
                bbox[3] / height,
            ],
            confidence: score,
            keypoints: decoded,
        });
        if out.len() == MAX_INSTANCES {
            break;
        }
    }
    Ok(out)
}

fn quad_bounds(row: &[f32]) -> Option<(f32, f32, f32, f32, f32)> {
    if row.len() == 5 {
        return Some((row[0], row[1], row[2], row[3], row[4]));
    }
    if row.len() != 9 || !row.iter().all(|v| v.is_finite()) {
        return None;
    }
    let xs = [row[0], row[2], row[4], row[6]];
    let ys = [row[1], row[3], row[5], row[7]];
    Some((
        xs.into_iter().fold(f32::INFINITY, f32::min),
        ys.into_iter().fold(f32::INFINITY, f32::min),
        xs.into_iter().fold(f32::NEG_INFINITY, f32::max),
        ys.into_iter().fold(f32::NEG_INFINITY, f32::max),
        row[8],
    ))
}

fn ctc(tokens: &[i32], scores: &[f32], charset: &[&str], threshold: f64) -> Option<(String, f64)> {
    let mut text = String::new();
    let mut previous = 0i32;
    let mut sum = 0.0f64;
    let mut count = 0usize;
    for (&token, &score) in tokens.iter().zip(scores) {
        if token <= 0 {
            previous = 0;
            continue;
        }
        if token == previous || !score.is_finite() {
            continue;
        }
        previous = token;
        let Some(index) = usize::try_from(token)
            .ok()
            .and_then(|value| value.checked_sub(1))
        else {
            continue;
        };
        let Some(ch) = charset.get(index).copied().filter(|ch| !ch.is_empty()) else {
            continue;
        };
        text.push_str(ch);
        sum += f64::from(score);
        count += 1;
    }
    if text.is_empty() || count == 0 {
        return None;
    }
    let confidence = sum / count as f64;
    (confidence >= threshold).then_some((text, confidence))
}

/// OCR de detección más reconocimiento.
///
/// `boxes` es `[N, 5]` (rectángulo y confianza) o `[N, 9]` (cuadrilátero y
/// confianza), en píxeles del lienzo. `tokens` y `scores` son `[N, T]`: el
/// índice 0 es el blanco CTC y el índice `i` es `charset[i - 1]`. Se aplica
/// `threshold` a la caja y a la confianza media de los caracteres. El texto
/// reconocido no se registra en ningún log.
pub fn decode_ocr(
    boxes: Option<TensorF32<'_>>,
    tokens: Option<TensorI32<'_>>,
    scores: Option<TensorF32<'_>>,
    charset: &[&str],
    threshold: f64,
    letterbox: Letterbox,
) -> Result<Vec<TextReading>, String> {
    check_call(threshold, letterbox)?;
    let boxes = require_f32(boxes, "boxes")?;
    let tokens = require_i32(tokens, "tokens")?;
    let scores = require_f32(scores, "scores")?;
    expect_len(boxes.shape, boxes.data.len(), "boxes")?;
    let Some(box_shape) = axes(boxes.shape, 2) else {
        return Err("invalid_shape:boxes".into());
    };
    let (n, width) = (box_shape[0], box_shape[1]);
    if (width != 5 && width != 9) || n > MAX_DET {
        return Err("invalid_shape:boxes".into());
    }
    expect_len(tokens.shape, tokens.data.len(), "tokens")?;
    expect_len(scores.shape, scores.data.len(), "scores")?;
    if scores.shape != tokens.shape {
        return Err("invalid_shape:scores".into());
    }
    let Some(token_shape) = axes(tokens.shape, 2) else {
        return Err("invalid_shape:tokens".into());
    };
    let (token_n, steps) = (token_shape[0], token_shape[1]);
    if token_n != n || steps > MAX_OCR_STEPS {
        return Err("invalid_shape:tokens".into());
    }
    let mut out = Vec::new();
    for i in 0..n {
        let row = &boxes.data[i * width..(i + 1) * width];
        let Some((x1, y1, x2, y2, score)) = quad_bounds(row) else {
            continue;
        };
        let score = f64::from(score);
        if !score.is_finite() || score < threshold {
            continue;
        }
        let Some(bbox) = frame_box(x1, y1, x2, y2, letterbox) else {
            continue;
        };
        let start = i * steps;
        let end = start + steps;
        let Some((text, confidence)) = ctc(
            &tokens.data[start..end],
            &scores.data[start..end],
            charset,
            threshold,
        ) else {
            continue;
        };
        out.push(TextReading {
            bbox,
            text,
            confidence,
        });
        if out.len() == MAX_INSTANCES {
            break;
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn canvas() -> Letterbox {
        Letterbox {
            ratio: 1.0,
            pad_x: 1.0,
            pad_y: 1.0,
            input: 4,
            frame_w: 2,
            frame_h: 2,
        }
    }

    #[test]
    fn segment_masks_follow_the_letterbox_and_drop_padding() {
        let boxes = [
            1.0, 1.0, 3.0, 3.0, 0.91, 3.0, // contenido
            1.0, 1.0, 3.0, 3.0, 0.10, 0.0, // bajo el umbral
        ];
        let mut protos = vec![40.0f32; 16];
        // Celdas (y, x) = (1, 1), (1, 2), (2, 1) y (2, 2) de un prototipo 4×4.
        protos[5] = 8.0;
        protos[6] = -8.0;
        protos[9] = 8.0;
        protos[10] = -8.0;
        let decoded = decode_segment(
            Some(TensorF32 {
                shape: &[2, 6],
                data: &boxes,
            }),
            Some(TensorF32 {
                shape: &[2, 1],
                data: &[1.0, 1.0],
            }),
            Some(TensorF32 {
                shape: &[1, 4, 4],
                data: &protos,
            }),
            0.25,
            canvas(),
        )
        .unwrap();
        assert_eq!(decoded.len(), 1);
        assert_eq!(decoded[0].class_id, 3);
        assert!((decoded[0].confidence - 0.91).abs() < 1e-6);
        assert_eq!(decoded[0].bbox, [0.0, 0.0, 2.0, 2.0]);
        assert!(decoded[0].mask[0] > 0.99);
        assert_eq!(decoded[0].mask[1], 0.0);
        assert!(decoded[0].mask[2] > 0.99);
        assert_eq!(decoded[0].mask[3], 0.0);
        assert!(decode_segment(
            Some(TensorF32 {
                shape: &[2, 6],
                data: &boxes,
            }),
            Some(TensorF32 {
                shape: &[2, 1],
                data: &[1.0, 1.0],
            }),
            None,
            0.25,
            canvas(),
        )
        .unwrap_err()
        .contains("missing_tensor:protos"));
        assert!(decode_segment(
            Some(TensorF32 {
                shape: &[usize::MAX, 6],
                data: &[],
            }),
            Some(TensorF32 {
                shape: &[1, 1],
                data: &[0.0],
            }),
            Some(TensorF32 {
                shape: &[1, 1, 1],
                data: &[0.0],
            }),
            0.25,
            canvas(),
        )
        .unwrap_err()
        .contains("invalid_shape:boxes"));
        assert!(decode_segment(
            Some(TensorF32 {
                shape: &[1, 5],
                data: &[0.0; 5],
            }),
            Some(TensorF32 {
                shape: &[1, 1],
                data: &[0.0],
            }),
            Some(TensorF32 {
                shape: &[1, 1, 1],
                data: &[0.0],
            }),
            0.25,
            canvas(),
        )
        .is_err());
        assert!(decode_segment(
            Some(TensorF32 {
                shape: &[0, 6],
                data: &[],
            }),
            Some(TensorF32 {
                shape: &[0, 1],
                data: &[],
            }),
            Some(TensorF32 {
                shape: &[1, 1, 1],
                data: &[0.0],
            }),
            0.25,
            canvas(),
        )
        .unwrap()
        .is_empty());
    }

    #[test]
    fn pose_normalizes_rtmo_end2end_and_rejects_bad_shapes() {
        assert!(COCO_SKELETON
            .iter()
            .all(|(a, b)| *a < 17 && *b < 17 && a != b));
        assert!(COCO_SKELETON.contains(&(5, 6)));
        let mut dets = [0.0f32; 10];
        dets[..5].copy_from_slice(&[10.0, 10.0, 40.0, 30.0, 0.8]);
        dets[5..].copy_from_slice(&[0.0, 0.0, 10.0, 10.0, 0.1]);
        let mut points = vec![0.0f32; 2 * 17 * 3];
        points[0..3].copy_from_slice(&[25.0, 10.0, 0.9]);
        points[5 * 3..5 * 3 + 3].copy_from_slice(&[50.0, 25.0, 0.4]);
        points[3 * 3] = f32::NAN;
        let letterbox = Letterbox {
            ratio: 1.0,
            pad_x: 0.0,
            pad_y: 0.0,
            input: 100,
            frame_w: 100,
            frame_h: 50,
        };
        let decoded = decode_pose(
            Some(TensorF32 {
                shape: &[1, 2, 5],
                data: &dets,
            }),
            Some(TensorF32 {
                shape: &[1, 2, 17, 3],
                data: &points,
            }),
            0.25,
            letterbox,
        )
        .unwrap();
        assert_eq!(decoded.len(), 1);
        assert!((decoded[0].bbox[0] - 0.1).abs() < 1e-6);
        assert!((decoded[0].bbox[1] - 0.2).abs() < 1e-6);
        assert!((decoded[0].bbox[2] - 0.4).abs() < 1e-6);
        assert!((decoded[0].bbox[3] - 0.6).abs() < 1e-6);
        assert_eq!(decoded[0].keypoints.len(), 17);
        assert!((decoded[0].keypoints[0].x - 0.25).abs() < 1e-6);
        assert!((decoded[0].keypoints[0].y - 0.2).abs() < 1e-6);
        assert!((decoded[0].keypoints[0].confidence - 0.9).abs() < 1e-6);
        assert_eq!(decoded[0].keypoints[3].confidence, 0.0);
        assert!(decode_pose(
            None,
            Some(TensorF32 {
                shape: &[1, 17, 3],
                data: &points[..51],
            }),
            0.25,
            letterbox,
        )
        .unwrap_err()
        .contains("missing_tensor:dets"));
        assert!(decode_pose(
            Some(TensorF32 {
                shape: &[1, 5],
                data: &dets[..5],
            }),
            Some(TensorF32 {
                shape: &[1, 17, 2],
                data: &[0.0; 34],
            }),
            0.25,
            letterbox,
        )
        .unwrap_err()
        .contains("invalid_shape:keypoints"));
        let mut broken = letterbox;
        broken.frame_w = 0;
        assert!(decode_pose(
            Some(TensorF32 {
                shape: &[1, 5],
                data: &dets[..5],
            }),
            Some(TensorF32 {
                shape: &[1, 17, 3],
                data: &points[..51],
            }),
            0.25,
            broken,
        )
        .is_err());
    }

    #[test]
    fn ocr_reads_text_above_threshold_without_putting_it_in_diagnostics() {
        let charset = ["h", "o", "l", "a"];
        let tokens = [1, 2, 2, 3, 0, 4, 4, 1, 1, 1, 1, 1, 1, 1];
        let scores = [
            0.9, 0.8, 0.8, 0.7, 0.2, 0.6, 0.6, 0.9, 0.9, 0.9, 0.9, 0.9, 0.9, 0.9,
        ];
        let letterbox = Letterbox {
            ratio: 1.0,
            pad_x: 10.0,
            pad_y: 0.0,
            input: 40,
            frame_w: 40,
            frame_h: 20,
        };
        // La segunda caja cae entera en el relleno (x 0..5, pad 10) y además
        // trae texto que no puede aparecer en el diagnóstico.
        let boxes = [10.0, 0.0, 30.0, 10.0, 0.88, 0.0, 0.0, 5.0, 5.0, 0.99];
        let decoded = decode_ocr(
            Some(TensorF32 {
                shape: &[2, 5],
                data: &boxes,
            }),
            Some(TensorI32 {
                shape: &[2, 7],
                data: &tokens,
            }),
            Some(TensorF32 {
                shape: &[2, 7],
                data: &scores,
            }),
            &charset,
            0.5,
            letterbox,
        )
        .unwrap();
        assert_eq!(decoded.len(), 1);
        assert_eq!(decoded[0].text, "hola");
        assert!((decoded[0].confidence - 0.75).abs() < 1e-6);
        assert_eq!(decoded[0].bbox, [0.0, 0.0, 20.0, 10.0]);
        let diagnostic = ocr_diagnostic(&decoded);
        assert_eq!(diagnostic, "ocr_spans count=1 max_conf=0.750");
        assert!(!diagnostic.contains("hola"));
        let rendered = format!("{decoded:?}");
        assert!(!rendered.contains("hola"));
        assert!(rendered.contains("units: 4"));
        assert!(decode_ocr(
            Some(TensorF32 {
                shape: &[1, 5],
                data: &boxes[..5],
            }),
            None,
            Some(TensorF32 {
                shape: &[1, 7],
                data: &scores[..7],
            }),
            &charset,
            0.5,
            letterbox,
        )
        .unwrap_err()
        .contains("missing_tensor:tokens"));
        assert!(decode_ocr(
            Some(TensorF32 {
                shape: &[1, 4],
                data: &[0.0; 4],
            }),
            Some(TensorI32 {
                shape: &[1, 1],
                data: &[1],
            }),
            Some(TensorF32 {
                shape: &[1, 1],
                data: &[1.0],
            }),
            &charset,
            0.5,
            letterbox,
        )
        .is_err());
        let quad = [0.0f32, 0.0, 10.0, 0.0, 10.0, 4.0, 0.0, 4.0, 0.95];
        let quad_letterbox = Letterbox {
            ratio: 1.0,
            pad_x: 0.0,
            pad_y: 0.0,
            input: 20,
            frame_w: 20,
            frame_h: 10,
        };
        let quad_read = decode_ocr(
            Some(TensorF32 {
                shape: &[1, 9],
                data: &quad,
            }),
            Some(TensorI32 {
                shape: &[1, 2],
                data: &[1, 4],
            }),
            Some(TensorF32 {
                shape: &[1, 2],
                data: &[0.8, 0.8],
            }),
            &charset,
            0.5,
            quad_letterbox,
        )
        .unwrap();
        assert_eq!(quad_read.len(), 1);
        assert_eq!(quad_read[0].text, "ha");
        assert_eq!(quad_read[0].bbox, [0.0, 0.0, 10.0, 4.0]);
        assert!(!format!("{quad_read:?}").contains("ha"));
        assert!(!ocr_diagnostic(&quad_read).contains("ha"));
    }
}
