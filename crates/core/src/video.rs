//! Reensamblado del vídeo HEVC del DJI Neo 1, filtro de SEI y worker de decodificación.
//!
//! Port de `ally_neo/video.py` (Cometa 1.7.2). Layout real verificado en vivo:
//!   datagrama type-0x02 = 8 B SWUDP + 12 B sub-cabecera de vídeo + slice HEVC Annex-B.
//!   Con `body = datagram[8:]`:
//!     - body[8]     : número de frame (uint8 cíclico)
//!     - body[10:12] : índice de parte (uint16 LE)
//!     - body[12:]   : bytes del stream elemental (máx 1452 B por paquete)
//!   Frame completo: partes contiguas pmin..pmax, cada parte no terminal con >= 2 paquetes,
//!   la terminal con un paquete corto (< 1452 B de payload). Se empieza a decodificar en
//!   el primer VPS HEVC (00 00 00 01 40 o 00 00 01 40).

use std::collections::{HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering};
use std::sync::{mpsc, Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

pub const VIDEO_SUB: usize = 12;
pub const VIDEO_PAYLOAD_MAX: usize = 1452;
/// ~medio segundo de tráfico de vídeo. Solo IDs de paquete, nunca payloads.
const RECENT_VIDEO_PACKETS: usize = 256;
const VPS3: [u8; 4] = [0x00, 0x00, 0x01, 0x40];
/// Access unit delimiter HEVC, pic_type 2 (I/P/B).
pub const HEVC_AUD: [u8; 6] = [0x00, 0x00, 0x01, 0x46, 0x01, 0x50];
/// Tope de lo pendiente de escribir en REC: con el disco atascado más de ~10 s
/// se tiran chunks (rec_drops) antes que llenar la RAM.
const REC_MAX_PENDING_BYTES: u64 = 64 * 1024 * 1024;
pub const REC_CLOSE_WAIT_S: f64 = 15.0;

fn part(body: &[u8]) -> u16 {
    body[10] as u16 | ((body[11] as u16) << 8)
}

/// Orden de seq de 16 bits seguro ante wrap relativo al primer paquete del frame.
fn seq_order(pkts: &[(u16, Vec<u8>)]) -> Vec<&(u16, Vec<u8>)> {
    let first = pkts[0].0;
    let mut refs: Vec<&(u16, Vec<u8>)> = pkts.iter().collect();
    refs.sort_by_key(|(s, _)| {
        let d = s.wrapping_sub(first);
        if d >= 0x8000 {
            d as i32 - 0x10000
        } else {
            d as i32
        }
    });
    refs
}

/// Bytes HEVC Annex-B reensamblados si el frame está completo; None si no.
pub fn frame_payload(pkts: &[(u16, Vec<u8>)]) -> Option<Vec<u8>> {
    if pkts.is_empty() {
        return None;
    }
    let mut count: std::collections::HashMap<u16, usize> = std::collections::HashMap::new();
    for (_, b) in pkts {
        if b.len() <= VIDEO_SUB {
            return None;
        }
        *count.entry(part(b)).or_insert(0) += 1;
    }
    let pmin = *count.keys().min().unwrap();
    let pmax = *count.keys().max().unwrap();
    if usize::from(pmax - pmin) + 1 != count.len() {
        return None;
    }
    if (pmin..pmax).any(|p| count.get(&p).copied().unwrap_or(0) < 2) {
        return None;
    }
    if !pkts
        .iter()
        .any(|(_, b)| part(b) == pmax && b.len() - VIDEO_SUB < VIDEO_PAYLOAD_MAX)
    {
        return None;
    }
    let mut out = Vec::new();
    for (_, b) in seq_order(pkts) {
        out.extend_from_slice(&b[VIDEO_SUB..]);
    }
    Some(out)
}

/// Reensamblador incremental type-0x02 que emite frames HEVC Annex-B completos.
pub struct VideoStream {
    pub synced: bool,
    pub kept: u64,
    pub dropped: u64,
    pub skipped: u64,
    pub packets: u64,
    pub last_frame_at: Option<Instant>,
    fn_: Option<u8>,
    done: bool,
    pkts: Vec<(u16, Vec<u8>)>,
    recent: HashSet<u32>,
    recent_order: VecDeque<u32>,
}

impl VideoStream {
    pub fn new(wait_keyframe: bool) -> Self {
        Self {
            synced: !wait_keyframe,
            kept: 0,
            dropped: 0,
            skipped: 0,
            packets: 0,
            last_frame_at: None,
            fn_: None,
            done: false,
            pkts: Vec::new(),
            recent: HashSet::new(),
            recent_order: VecDeque::new(),
        }
    }

    pub fn push(&mut self, body: &[u8], seq: Option<u16>) -> Option<Vec<u8>> {
        if body.len() <= VIDEO_SUB {
            return None;
        }
        self.packets += 1;
        let fn_ = body[8];
        if let Some(seq) = seq {
            let packet_id = ((fn_ as u32) << 16) | seq as u32;
            // Comprobar antes de cambiar de frame: un duplicado viejo puede llegar a mitad.
            if self.recent.contains(&packet_id) {
                return None;
            }
            self.recent.insert(packet_id);
            self.recent_order.push_back(packet_id);
            if self.recent_order.len() > RECENT_VIDEO_PACKETS {
                if let Some(old) = self.recent_order.pop_front() {
                    self.recent.remove(&old);
                }
            }
        }
        let mut out: Option<Vec<u8>> = None;
        if Some(fn_) != self.fn_ {
            let (_, closed) = self.close(true);
            out = closed;
            self.fn_ = Some(fn_);
            self.done = false;
        }
        if self.done {
            return out;
        }
        self.pkts.push((seq.unwrap_or(0), body.to_vec()));
        if body.len() - VIDEO_SUB < VIDEO_PAYLOAD_MAX {
            let (complete, early) = self.close(false);
            if complete {
                self.done = true;
            }
            if let Some(early) = early {
                out = Some(match out {
                    None => early,
                    Some(mut prev) => {
                        prev.extend_from_slice(&early);
                        prev
                    }
                });
            }
        }
        out
    }

    pub fn flush(&mut self) -> Option<Vec<u8>> {
        let (_, out) = self.close(true);
        self.fn_ = None;
        self.done = false;
        self.recent.clear();
        self.recent_order.clear();
        out
    }

    fn close(&mut self, final_: bool) -> (bool, Option<Vec<u8>>) {
        if self.pkts.is_empty() {
            return (false, None);
        }
        let es = frame_payload(&self.pkts);
        match es {
            None => {
                if final_ {
                    self.dropped += 1;
                    self.pkts.clear();
                }
                (false, None)
            }
            Some(es) => {
                self.pkts.clear();
                (true, self.gate(es))
            }
        }
    }

    fn gate(&mut self, mut es: Vec<u8>) -> Option<Vec<u8>> {
        if !self.synced {
            let k = es.windows(4).position(|w| w == VPS3);
            match k {
                None => {
                    self.skipped += 1;
                    return None;
                }
                Some(mut k) => {
                    if k > 0 && es[k - 1] == 0 {
                        k -= 1;
                    }
                    es = es.split_off(k);
                }
            }
            self.synced = true;
        }
        self.kept += 1;
        self.last_frame_at = Some(Instant::now());
        Some(es)
    }
}

/// Elimina los NAL SEI prefijo/sufijo HEVC (tipos 39 y 40) de un buffer Annex-B.
/// Ciertos SEI propietarios de DJI provocan errores del parser de FFmpeg que rompen
/// los P-frames siguientes. VPS/SPS/PPS/VCL se conservan tal cual.
pub fn strip_hevc_sei(es: &[u8]) -> Vec<u8> {
    if es.is_empty() {
        return Vec::new();
    }
    let mut starts: Vec<(usize, usize)> = Vec::new(); // (inicio, cabecera)
    let mut pos = 0usize;
    let n = es.len();
    while pos < n {
        let idx = match es[pos..].windows(3).position(|w| w == [0, 0, 1]) {
            Some(i) => pos + i,
            None => break,
        };
        let start = if idx > 0 && es[idx - 1] == 0 {
            idx - 1
        } else {
            idx
        };
        let hdr = idx + 3;
        starts.push((start, hdr));
        pos = hdr;
    }
    if starts.is_empty() {
        return es.to_vec();
    }
    let mut out = Vec::with_capacity(es.len());
    if starts[0].0 > 0 {
        out.extend_from_slice(&es[..starts[0].0]);
    }
    for (i, &(start, hdr)) in starts.iter().enumerate() {
        let end = if i + 1 < starts.len() {
            starts[i + 1].0
        } else {
            n
        };
        if hdr < end {
            let nal_type = (es[hdr] >> 1) & 0x3F;
            if nal_type == 39 || nal_type == 40 {
                continue;
            }
        }
        out.extend_from_slice(&es[start..end]);
    }
    out
}

fn unwrap_seq(pkts: &[(u16, Vec<u8>)]) -> Vec<(i64, Vec<u8>)> {
    let mut out = Vec::with_capacity(pkts.len());
    let mut ext: i64 = 0;
    let mut last: Option<u16> = None;
    for (seq, body) in pkts {
        match last {
            None => ext = *seq as i64,
            Some(l) => {
                let d = seq.wrapping_sub(l);
                ext += if d >= 0x8000 {
                    d as i64 - 0x10000
                } else {
                    d as i64
                };
            }
        }
        last = Some(*seq);
        out.push((ext, body.clone()));
    }
    out
}

/// Reensamblado por lotes de [(seq, body)] -> (es_bytes, kept, dropped).
pub fn reassemble(pkts: &[(u16, Vec<u8>)], wait_keyframe: bool) -> (Vec<u8>, u64, u64) {
    let mut vs = VideoStream::new(wait_keyframe);
    let mut out = Vec::new();
    let mut unwrapped = unwrap_seq(pkts);
    unwrapped.sort_by_key(|(s, _)| *s);
    for (ext, body) in unwrapped {
        if let Some(chunk) = vs.push(&body, Some((ext & 0xFFFF) as u16)) {
            out.extend_from_slice(&chunk);
        }
    }
    if let Some(tail) = vs.flush() {
        out.extend_from_slice(&tail);
    }
    (out, vs.kept, vs.dropped)
}

// ---------------------------------------------------------------------------
// Worker de decodificación (hilo dedicado, cola acotada, REC en hilo aparte)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct RgbFrame {
    pub rgb: Pixels,
    pub width: u32,
    pub height: u32,
}

/// Contiguous RGB24. A picture straight from the decoder keeps its planes, which the page
/// paints as they are, and becomes RGB the first time a photo, a recording or a model reads it.
#[derive(Debug, Clone, Default)]
pub struct Pixels {
    planes: Option<Planes>,
    rgb: std::sync::OnceLock<Vec<u8>>,
}

/// NV12: the luma of every pixel, and then a pair of chroma for every four.
#[derive(Debug, Clone)]
pub struct Planes {
    pub bytes: Vec<u8>,
    pub width: u32,
    pub height: u32,
    /// Matrix code of the H.273 standard, as in FFmpeg. Never zero, which is RGB.
    pub matrix: u8,
    pub full_range: bool,
}

impl Pixels {
    pub fn planes(&self) -> Option<&Planes> {
        self.planes.as_ref()
    }

    /// The RGB, without copying it.
    pub fn into_vec(self) -> Vec<u8> {
        let _ = self.len(); // from here on it is converted
        self.rgb.into_inner().unwrap_or_default()
    }

    /// Bytes in memory, without converting anything to find out.
    pub fn held(&self) -> usize {
        self.planes.as_ref().map_or(0, |p| p.bytes.capacity())
            + self.rgb.get().map_or(0, Vec::capacity)
    }
}

impl std::ops::Deref for Pixels {
    type Target = Vec<u8>;
    fn deref(&self) -> &Vec<u8> {
        self.rgb
            .get_or_init(|| self.planes.as_ref().map(Planes::to_rgb).unwrap_or_default())
    }
}

impl From<Vec<u8>> for Pixels {
    fn from(rgb: Vec<u8>) -> Self {
        Self {
            planes: None,
            rgb: rgb.into(),
        }
    }
}

impl From<Planes> for Pixels {
    fn from(planes: Planes) -> Self {
        Self {
            planes: Some(planes),
            rgb: Default::default(),
        }
    }
}

impl AsRef<[u8]> for Pixels {
    fn as_ref(&self) -> &[u8] {
        self
    }
}

impl<T: AsRef<[u8]>> PartialEq<T> for Pixels {
    fn eq(&self, other: &T) -> bool {
        self[..] == *other.as_ref()
    }
}

/// The viewer always paints only `latest`. REC can also consume unread network
/// frames in arrival order, without copying pixels or waiting on the encoder.
pub struct FrameBatch {
    pub latest: (RgbFrame, Instant),
    pub earlier: Vec<(RgbFrame, Instant)>,
    pub dropped: u64,
}

pub const PAIR_FRAME_LIMIT: usize = 8;
const PAIR_BYTES: usize = 24 * 1024 * 1024;

fn discard_expired(frames: &mut Vec<(RgbFrame, Instant)>, now: Instant, max_age: Duration) -> u64 {
    let before = frames.len();
    frames.retain(|(_, at)| now.duration_since(*at) < max_age);
    (before - frames.len()) as u64
}

#[derive(Default)]
struct FrameState {
    received_at: Option<Instant>,
    capture_cutoff: Option<Instant>,
    pair_since: Option<Instant>,
    earlier: Vec<(RgbFrame, Instant)>,
    dropped: u64,
}

impl FrameState {
    fn in_pair(&self, stamp: Instant) -> bool {
        self.pair_since.is_some_and(|start| stamp >= start)
    }

    fn discard(&mut self, latest: bool) {
        self.dropped = self
            .dropped
            .saturating_add(self.earlier.len() as u64 + u64::from(latest));
        self.earlier.clear();
    }

    fn invalidate(&mut self, slot: &mut Option<RgbFrame>) {
        let latest = slot.take().zip(self.received_at.take());
        self.discard(latest.is_some_and(|(_, t)| self.in_pair(t)));
    }

    fn publish(
        &mut self,
        slot: &mut Option<RgbFrame>,
        frame: RgbFrame,
        received_at: Instant,
        stats: &VideoStats,
    ) {
        let stamp = self.received_at.replace(received_at);
        let size = (frame.width, frame.height);
        let mut used = frame.rgb.held();
        let Some(previous) = slot.replace(frame) else {
            return;
        };
        stats.frames_replaced.fetch_add(1, Ordering::Relaxed);
        let Some(at) = stamp.filter(|&t| self.in_pair(t)) else {
            return;
        };
        if (previous.width, previous.height) != size || at > received_at {
            self.discard(true);
            return;
        }
        // Budget the bytes in memory, including the new viewer frame.
        // An oversized latest frame remains viewable on its own.
        self.earlier.push((previous, at));
        for (older, _) in &self.earlier {
            used += older.rgb.held();
        }
        while !self.earlier.is_empty()
            && (self.earlier.len() >= PAIR_FRAME_LIMIT || used > PAIR_BYTES)
        {
            used -= self.earlier.remove(0).0.rgb.held();
            self.dropped = self.dropped.saturating_add(1);
        }
    }
}

/// FFmpeg alinea las filas. El visor y el detector esperan RGB24 contiguo.
#[cfg(feature = "ffmpeg")]
pub(crate) fn packed_rgb(frame: &ffmpeg_next::frame::Video) -> Option<Vec<u8>> {
    let pitch = frame.stride(0);
    let bytes = frame.width() as usize * 3;
    let height = frame.height() as usize;
    if pitch < bytes || bytes == 0 || height == 0 {
        return None;
    }
    let raw = frame.data(0).get(..pitch.checked_mul(height)?)?;
    if pitch == bytes {
        return Some(raw.to_vec());
    }
    let mut packed = Vec::with_capacity(bytes * height);
    for row in raw.chunks_exact(pitch) {
        packed.extend_from_slice(&row[..bytes]);
    }
    Some(packed)
}

/// Estadísticas compartidas del decoder (las escribe el hilo de decode, las lee la UI).
pub struct VideoStats {
    pub frames_decoded: AtomicU64,
    /// Pictures decoded by the graphics card and delivered.
    pub frames_gpu: AtomicU64,
    /// A frame was ready but a newer one arrived before the UI read it.
    pub frames_replaced: AtomicU64,
    /// Picture AUs ignored while waiting for a random access point after a gap.
    pub skipped_until_irap: AtomicU64,
    pub decode_errors: AtomicU64,
    pub corrupt_frames: AtomicU64,
    pub recovering: AtomicBool,
    pub last_error: Mutex<String>,
    /// Ruta hw del decoder en vivo: 0 = software, 1 = GPU (heartbeat hw=).
    pub hw_mode: AtomicU8,
}

impl Default for VideoStats {
    fn default() -> Self {
        Self {
            frames_decoded: AtomicU64::new(0),
            frames_gpu: AtomicU64::new(0),
            frames_replaced: AtomicU64::new(0),
            skipped_until_irap: AtomicU64::new(0),
            decode_errors: AtomicU64::new(0),
            corrupt_frames: AtomicU64::new(0),
            recovering: AtomicBool::new(false),
            last_error: Mutex::new(String::new()),
            hw_mode: AtomicU8::new(0),
        }
    }
}

/// Decoder HEVC (implementación ffmpeg en `decode.rs`; nula sin la feature `ffmpeg`).
pub trait Decoder: Send {
    /// Se perdió parte de la cadena, antes de entregar el siguiente AU.
    fn discontinuity(&mut self) {}
    /// Decodifica Annex-B (todo, la cadena de referencias lo exige) y entrega solo el
    /// frame más reciente, escalado a `size_for` si se pide (w, h, rápido).
    fn decode_latest(&mut self, es: &[u8], size_for: Option<(u32, u32, bool)>) -> Option<RgbFrame>;
    /// Último frame a resolución nativa (foto PNG); se convierte solo al pedirlo.
    fn last_full_frame(&mut self) -> Option<RgbFrame>;
}

/// Decoder nulo: cuenta los chunks pero no decodifica ( builds sin ffmpeg / demo).
pub struct NullDecoder {
    pub stats: Arc<VideoStats>,
}

impl Decoder for NullDecoder {
    fn decode_latest(
        &mut self,
        _es: &[u8],
        _size_for: Option<(u32, u32, bool)>,
    ) -> Option<RgbFrame> {
        None
    }
    fn last_full_frame(&mut self) -> Option<RgbFrame> {
        None
    }
}

enum RecItem {
    Data(Vec<u8>),
    Swap(Option<std::fs::File>, u64),
    Quit,
}

// A new REC may already be accepting packets while the writer drains an
// older clip. Only the writer acknowledges that the file handle is closed.
#[derive(Default)]
struct RecProgress {
    current: u64,
    stopping: u64,
    closed: u64,
}

type PhotoReply = mpsc::Sender<Option<RgbFrame>>;

struct DecodeItem {
    es: Vec<u8>,
    gap: bool,
    received_at: Instant,
    generation: u64,
    viewer_generation: u64,
}

/// Hilo dedicado de decode HEVC desacoplado del bucle RX de UDP.
/// Cola acotada que tira el chunk sin procesar más viejo si el decode se atrasa:
/// latencia glass-to-glass baja sin frenar nunca los ACK de SWUDP.
pub struct VideoWorker {
    queue: Arc<Mutex<VecDeque<DecodeItem>>>,
    cond: Arc<Condvar>,
    stop: Arc<AtomicBool>,
    pub stats: Arc<VideoStats>,
    pub queue_drops: Arc<AtomicU64>,
    /// La cola descartó un GOP: el engine debe pedir keyframe al dron.
    pub needs_keyframe: Arc<AtomicBool>,
    pub rec_drops: Arc<AtomicU64>,
    /// True from the accepted start command until stop or a write failure.
    pub recording: Arc<AtomicBool>,
    pub rec_closed: Arc<AtomicBool>,
    rec_pending: Arc<AtomicU64>,
    rec_tx: Mutex<Option<mpsc::Sender<RecItem>>>,
    rec_progress: Arc<Mutex<RecProgress>>,
    /// Tamaño de salida que quiere la ventana (escalado en el decoder, no en la UI).
    pub size_provider: Arc<Mutex<Option<(u32, u32, bool)>>>,
    /// Último frame listo para pintar (la UI lo toma; si no hay, None).
    pub frame_slot: Arc<Mutex<Option<RgbFrame>>>,
    // Always hold frame_slot while accessing its state, in that order.
    // Only demo workers write directly to the slot without a stamp.
    frame_state: Arc<Mutex<FrameState>>,
    // A gap can arrive while a previous block is still inside FFmpeg.
    generation: Arc<AtomicU64>,
    // A source switch invalidates presentation and photos, not HEVC references.
    viewer_generation: Arc<AtomicU64>,
    photo_req: Arc<Mutex<Option<PhotoReply>>>,
    pub rec_error: Arc<Mutex<String>>,
    threads: Mutex<WorkerThreads>,
    max_queue: usize,
    factory: Mutex<DecoderFactory>,
}

type DecoderFactory = Box<dyn Fn(Arc<VideoStats>) -> Box<dyn Decoder> + Send>;

#[derive(Default)]
struct WorkerThreads {
    decode: Option<std::thread::JoinHandle<()>>,
    rec: Option<std::thread::JoinHandle<()>>,
}

impl VideoWorker {
    pub fn new(
        decoder_factory: impl Fn(Arc<VideoStats>) -> Box<dyn Decoder> + Send + 'static,
        max_queue: usize,
    ) -> Self {
        let stats = Arc::new(VideoStats::default());
        Self {
            queue: Arc::new(Mutex::new(VecDeque::new())),
            cond: Arc::new(Condvar::new()),
            stop: Arc::new(AtomicBool::new(false)),
            stats: stats.clone(),
            queue_drops: Arc::new(AtomicU64::new(0)),
            needs_keyframe: Arc::new(AtomicBool::new(false)),
            rec_drops: Arc::new(AtomicU64::new(0)),
            recording: Arc::new(AtomicBool::new(false)),
            rec_closed: Arc::new(AtomicBool::new(true)),
            rec_pending: Arc::new(AtomicU64::new(0)),
            rec_tx: Mutex::new(None),
            rec_progress: Arc::new(Mutex::new(RecProgress::default())),
            size_provider: Arc::new(Mutex::new(None)),
            frame_slot: Arc::new(Mutex::new(None)),
            frame_state: Arc::new(Mutex::new(FrameState::default())),
            generation: Arc::new(AtomicU64::new(0)),
            viewer_generation: Arc::new(AtomicU64::new(0)),
            photo_req: Arc::new(Mutex::new(None)),
            rec_error: Arc::new(Mutex::new(String::new())),
            threads: Mutex::new(WorkerThreads::default()),
            max_queue,
            factory: Mutex::new(Box::new(decoder_factory)),
        }
    }

    pub fn start(&self) {
        crate::logbuf::info("video", "worker_start");
        let mut threads = crate::sync::lock(&self.threads);
        if threads
            .decode
            .as_ref()
            .map(|t| t.is_finished())
            .unwrap_or(true)
        {
            self.stop.store(false, Ordering::SeqCst);
            // The factory is reusable: stop() + start() (Neo reconnect) must
            // open a fresh real decoder, not fall back to NullDecoder.
            let decoder = {
                let factory = crate::sync::lock(&self.factory);
                factory(self.stats.clone())
            };
            let queue = self.queue.clone();
            let cond = self.cond.clone();
            let stop = self.stop.clone();
            let slot = self.frame_slot.clone();
            let frame_state = self.frame_state.clone();
            let generation = self.generation.clone();
            let viewer_generation = self.viewer_generation.clone();
            let stats = self.stats.clone();
            let size = self.size_provider.clone();
            let photo = self.photo_req.clone();
            threads.decode = std::thread::Builder::new()
                .name("cometa-hevc".into())
                .spawn(move || {
                    let mut decoder = decoder;
                    let mut native_generation = None;
                    loop {
                        if stop.load(Ordering::SeqCst) {
                            break;
                        }
                        // Foto nativa pedida por la UI: se convierte entre frames.
                        let reply = crate::sync::lock(&photo).take();
                        if let Some(reply) = reply {
                            let current = (
                                generation.load(Ordering::Acquire),
                                viewer_generation.load(Ordering::Acquire),
                            );
                            let frame = if native_generation == Some(current)
                                && !stats.recovering.load(Ordering::Acquire)
                            {
                                decoder.last_full_frame()
                            } else {
                                None
                            };
                            let _ = reply.send(frame);
                        }
                        let item = {
                            let mut q = crate::sync::lock(&queue);
                            if q.is_empty() {
                                let (guard, _) = cond
                                    .wait_timeout(q, Duration::from_millis(100))
                                    .unwrap_or_else(|e| e.into_inner());
                                q = guard;
                            }
                            q.pop_front()
                        };
                        let Some(DecodeItem {
                            es,
                            gap,
                            received_at,
                            generation: block_generation,
                            viewer_generation: block_viewer,
                        }) = item
                        else {
                            continue;
                        };
                        if gap {
                            decoder.discontinuity();
                        }
                        // El reensamblador emite frames completos: marcar el límite para el
                        // parser de FFmpeg y que suelte la última imagen de la ráfaga ya.
                        let mut data = es;
                        data.extend_from_slice(&HEVC_AUD);
                        let target = *crate::sync::lock(&size);
                        let frame = decoder.decode_latest(&data, target);
                        let mut pending = crate::sync::lock(&slot);
                        if block_generation != generation.load(Ordering::Acquire) {
                            // A block already in flight cannot undo the gap.
                            stats.recovering.store(true, Ordering::Release);
                        }
                        if stats.recovering.load(Ordering::Acquire) {
                            crate::sync::lock(&frame_state).invalidate(&mut pending);
                            native_generation = None;
                        } else if block_viewer != viewer_generation.load(Ordering::Acquire) {
                            // Keep decoding pre-switch blocks for their references only.
                            native_generation = None;
                        } else if let Some(frame) = frame {
                            native_generation = Some((block_generation, block_viewer));
                            crate::sync::lock(&frame_state).publish(
                                &mut pending,
                                frame,
                                received_at,
                                &stats,
                            );
                        }
                    }
                })
                .ok();
            self.start_rec_writer(&mut threads);
        }
    }

    fn start_rec_writer(&self, threads: &mut WorkerThreads) {
        if threads
            .rec
            .as_ref()
            .map(|t| !t.is_finished())
            .unwrap_or(false)
        {
            return;
        }
        let (tx, rx) = mpsc::channel::<RecItem>();
        let pending = self.rec_pending.clone();
        let recording = self.recording.clone();
        let rec_closed = self.rec_closed.clone();
        let rec_error = self.rec_error.clone();
        let progress = self.rec_progress.clone();
        let writer = std::thread::Builder::new()
            .name("cometa-rec".into())
            .spawn(move || {
                use std::io::Write;
                let close = |mut file: std::fs::File, id: u64, result: std::io::Result<()>| {
                    let result = result.and_then(|_| file.flush());
                    drop(file);
                    let mut state = crate::sync::lock(&progress);
                    state.closed = id;
                    if state.current == id {
                        recording.store(false, Ordering::SeqCst);
                        rec_closed.store(true, Ordering::SeqCst);
                        if let Err(e) = result {
                            *crate::sync::lock(&rec_error) = e.to_string();
                        }
                    }
                };
                let mut file: Option<std::fs::File> = None;
                let mut id = 0;
                for item in rx {
                    match item {
                        RecItem::Data(es) => {
                            if let Some(mut f) = file.take() {
                                match f.write_all(&es) {
                                    Ok(()) => file = Some(f),
                                    Err(e) => close(f, id, Err(e)),
                                }
                            }
                            pending.fetch_sub(es.len() as u64, Ordering::SeqCst);
                        }
                        RecItem::Swap(new, next) => {
                            if let Some(old) = file.take() {
                                close(old, id, Ok(()));
                            }
                            file = new;
                            id = next;
                        }
                        RecItem::Quit => break,
                    }
                }
                if let Some(old) = file {
                    close(old, id, Ok(()));
                }
            });
        match writer {
            Ok(handle) => {
                threads.rec = Some(handle);
                *crate::sync::lock(&self.rec_tx) = Some(tx);
            }
            Err(e) => *crate::sync::lock(&self.rec_error) = e.to_string(),
        }
    }

    // Called with rec_tx locked after a failed send. The receiver has gone
    // away and can no longer consume any buffered bytes or close requests.
    fn rec_disconnected(&self) {
        let mut state = crate::sync::lock(&self.rec_progress);
        state.closed = state.current;
        self.rec_pending.store(0, Ordering::SeqCst);
        self.recording.store(false, Ordering::SeqCst);
        self.rec_closed.store(true, Ordering::SeqCst);
        *crate::sync::lock(&self.rec_error) = "the recorder thread has ended".into();
    }

    fn rec_not_opened(&self, path: &std::path::Path, e: &std::io::Error) -> bool {
        crate::logbuf::error(
            "video",
            &format!("record_open_failed path=\"{}\" err=\"{e}\"", path.display()),
        );
        *crate::sync::lock(&self.rec_error) = e.to_string();
        false
    }

    /// Cambia el destino de grabación en caliente (botón REC). None = parar.
    /// False si no se pudo abrir (rec_error dice por qué). Parar no espera al disco.
    pub fn set_record_path(&self, path: Option<PathBuf>) -> bool {
        let log_path = path.clone();
        let new = match path {
            None => None,
            Some(p) => {
                if let Some(parent) = p.parent() {
                    if let Err(e) = std::fs::create_dir_all(parent) {
                        return self.rec_not_opened(&p, &e);
                    }
                }
                // Reconectar no trunca: HEVC crudo se concatena.
                match std::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(&p)
                {
                    Ok(f) => Some(f),
                    Err(e) => return self.rec_not_opened(&p, &e),
                }
            }
        };
        // Open outside the lock. The command and the RX admission decision
        // must be ordered together, without waiting for any disk writes.
        let sender = crate::sync::lock(&self.rec_tx);
        let Some(tx) = sender.as_ref() else {
            if new.is_some() {
                *crate::sync::lock(&self.rec_error) = "the recorder is not running".into();
            }
            return false;
        };
        let mut state = crate::sync::lock(&self.rec_progress);
        let on = new.is_some();
        let id = state.current + u64::from(on);
        if tx.send(RecItem::Swap(new, id)).is_err() {
            drop(state);
            self.rec_disconnected();
            return false;
        }
        if on {
            state.current = id;
            self.rec_closed.store(false, Ordering::SeqCst);
            crate::sync::lock(&self.rec_error).clear();
        } else {
            state.stopping = id;
        }
        self.recording.store(on, Ordering::SeqCst);
        crate::logbuf::info(
            "video",
            &format!(
                "record_state on={} path={}",
                on,
                log_path
                    .as_ref()
                    .map(|p| format!("\"{}\"", p.display()))
                    .unwrap_or_else(|| "none".into())
            ),
        );
        true
    }

    /// Return from another video source. Serialize the cutoff with RGB publication
    /// so neither an unread image nor a queued or in-flight block can resurface.
    pub fn resume_viewer(&self) {
        let mut slot = crate::sync::lock(&self.frame_slot);
        self.viewer_generation.fetch_add(1, Ordering::AcqRel);
        crate::sync::lock(&self.frame_state).invalidate(&mut slot);
    }

    /// HDMI has its own worker. Keep the input timestamp and pixels together,
    /// without feeding the network recorder's backlog or replacement counters.
    /// A secondary PiP size (at most 426×240) is applied here so the UI thread
    /// never scales the inset. Larger targets stay native.
    pub fn publish_capture_frame(&self, frame: RgbFrame, received_at: Instant) {
        let frame = self.fit_secondary(frame);
        let mut slot = crate::sync::lock(&self.frame_slot);
        let mut state = crate::sync::lock(&self.frame_state);
        if self.stop.load(Ordering::Acquire)
            || state.pair_since.is_some()
            || state.capture_cutoff.is_some_and(|cut| received_at <= cut)
        {
            return;
        }
        state.received_at = Some(received_at);
        *slot = Some(frame);
    }

    fn fit_secondary(&self, frame: RgbFrame) -> RgbFrame {
        let Some((w, h, _)) = *crate::sync::lock(&self.size_provider) else {
            return frame;
        };
        if w > PIP_MAX_W || h > PIP_MAX_H {
            return frame;
        }
        fit_rgb(frame, w.min(PIP_MAX_W), h.min(PIP_MAX_H))
    }

    pub fn queued(&self) -> usize {
        crate::sync::lock(&self.queue).len()
    }

    /// Forget the last picture on disconnect, including an RGB conversion
    /// which started before the user stopped the source but finishes later.
    pub(crate) fn disconnect_capture(&self) {
        let mut slot = crate::sync::lock(&self.frame_slot);
        let mut state = crate::sync::lock(&self.frame_state);
        state.capture_cutoff = Some(Instant::now());
        state.invalidate(&mut slot);
    }

    /// A frame already handed to the UI also expires on a capture error.
    /// The cutoff survives reconnection, until a newer picture is consumed.
    pub fn capture_frame_current(&self, received_at: Instant) -> bool {
        let _slot = crate::sync::lock(&self.frame_slot);
        !self.stop.load(Ordering::Acquire)
            && crate::sync::lock(&self.frame_state)
                .capture_cutoff
                .is_none_or(|cut| received_at > cut)
    }

    /// Consume the newest frame. Age includes decoding and waiting for the UI.
    pub fn take_recent_frame(&self, max_age: Duration) -> Option<(RgbFrame, Instant)> {
        let mut slot = crate::sync::lock(&self.frame_slot);
        let frame = slot.take()?;
        let mut state = crate::sync::lock(&self.frame_state);
        let stamp = state.received_at.take();
        if state.pair_since.is_some() {
            let missed = stamp.is_some_and(|t| state.in_pair(t));
            state.discard(missed);
        }
        let received_at = stamp.unwrap_or_else(Instant::now);
        if self.stats.recovering.load(Ordering::Acquire) || received_at.elapsed() >= max_age {
            return None;
        }
        Some((frame, received_at))
    }

    /// Begin/end a paired recording. Frames already queued or inside the
    /// decoder at activation still belong to the viewer, not to this recording.
    pub fn set_pair_buffering(&self, enabled: bool) {
        let _slot = crate::sync::lock(&self.frame_slot);
        let mut state = crate::sync::lock(&self.frame_state);
        if enabled && !self.stop.load(Ordering::Acquire) {
            if state.pair_since.is_none() {
                state.dropped = 0;
                state.pair_since = Some(Instant::now());
            }
        } else {
            state.pair_since = None;
            state.earlier = Vec::new();
            state.dropped = 0;
        }
    }

    /// Consume one network batch, only while paired recording is enabled.
    /// Invalidated frames are counted once, with the next deliverable batch.
    pub fn take_recent_for_pair(&self, max_age: Duration) -> Option<FrameBatch> {
        let mut slot = crate::sync::lock(&self.frame_slot);
        let mut state = crate::sync::lock(&self.frame_state);
        let stamp = state.received_at.filter(|&at| state.in_pair(at))?;
        let now = Instant::now();
        if self.stop.load(Ordering::Acquire)
            || self.stats.recovering.load(Ordering::Acquire)
            || now.duration_since(stamp) >= max_age
        {
            state.invalidate(&mut slot);
            return None;
        }
        state.received_at = None;
        let latest = (slot.take()?, stamp);
        let mut earlier = std::mem::take(&mut state.earlier);
        let dropped = std::mem::take(&mut state.dropped);
        drop(state);
        drop(slot);
        Some(FrameBatch {
            latest,
            dropped: dropped.saturating_add(discard_expired(&mut earlier, now, max_age)),
            earlier,
        })
    }

    /// Atomically end REC and drain only network frames from this recording.
    /// Losses remain reportable even if no valid picture followed a gap.
    pub fn finish_pair_buffering(&self, max_age: Duration) -> (Vec<(RgbFrame, Instant)>, u64) {
        let mut slot = crate::sync::lock(&self.frame_slot);
        let mut state = crate::sync::lock(&self.frame_state);
        let dropped = std::mem::take(&mut state.dropped);
        let Some(start) = state.pair_since.take() else {
            return (Vec::new(), dropped);
        };
        let now = Instant::now();
        let latest = if state.received_at.is_some_and(|at| at >= start) {
            slot.take().zip(state.received_at.take())
        } else {
            None
        };
        let mut frames = std::mem::take(&mut state.earlier);
        let age_limit =
            if self.stop.load(Ordering::Acquire) || self.stats.recovering.load(Ordering::Acquire) {
                Duration::ZERO
            } else {
                max_age
            };
        drop(state);
        drop(slot);
        frames.extend(latest);
        let expired = discard_expired(&mut frames, now, age_limit);
        (frames, dropped.saturating_add(expired))
    }

    /// Foto a resolución nativa: la convierte el hilo de decode (≤ un frame de espera).
    pub fn request_photo(&self, timeout: Duration) -> Option<RgbFrame> {
        let generation = self.generation.load(Ordering::Acquire);
        let viewer_generation = self.viewer_generation.load(Ordering::Acquire);
        if self.stats.recovering.load(Ordering::Acquire) {
            return None;
        }
        let (tx, rx) = mpsc::channel();
        *crate::sync::lock(&self.photo_req) = Some(tx);
        self.cond.notify_one();
        let frame = rx.recv_timeout(timeout).ok().flatten()?;
        (generation == self.generation.load(Ordering::Acquire)
            && viewer_generation == self.viewer_generation.load(Ordering::Acquire)
            && !self.stats.recovering.load(Ordering::Acquire))
        .then_some(frame)
    }

    pub fn submit(&self, es: Vec<u8>) {
        self.submit_with_gap(es, false);
    }

    pub(crate) fn submit_with_gap(&self, es: Vec<u8>, mut gap: bool) {
        if es.is_empty() || self.stop.load(Ordering::SeqCst) {
            return;
        }
        let viewer_generation = self.viewer_generation.load(Ordering::Acquire);
        let received_at = Instant::now();
        // REC: submit corre en el hilo RX del enlace; el disco (o el antivirus) no puede
        // frenar el ACK a 30 Hz: escribe un hilo aparte, en orden.
        let sender = crate::sync::lock(&self.rec_tx);
        if let Some(tx) = sender
            .as_ref()
            .filter(|_| self.recording.load(Ordering::SeqCst))
        {
            let len = es.len() as u64;
            if self.rec_pending.fetch_add(len, Ordering::SeqCst) + len > REC_MAX_PENDING_BYTES {
                self.rec_pending.fetch_sub(len, Ordering::SeqCst);
                self.rec_drops.fetch_add(1, Ordering::SeqCst);
            } else if tx.send(RecItem::Data(es.clone())).is_err() {
                self.rec_disconnected();
            }
        }
        drop(sender);
        let mut q = crate::sync::lock(&self.queue);
        if q.len() >= self.max_queue {
            // Descartar UN chunk intermedio rompe la cadena de referencias HEVC:
            // el decoder sigue produciendo frames marcados como corruptos (4.056
            // en un vuelo de un minuto) y el vídeo se ve con artefactos. Si la
            // cola no da abasto se tira el GOP entero y se pide keyframe: un
            // corte limpio de un instante en vez de basura durante minutos.
            let dropped = q.len();
            q.clear();
            self.queue_drops.fetch_add(dropped as u64, Ordering::SeqCst);
            gap = true;
            self.needs_keyframe.store(true, Ordering::SeqCst);
        }
        if gap {
            let mut slot = crate::sync::lock(&self.frame_slot);
            self.generation.fetch_add(1, Ordering::AcqRel);
            self.stats.recovering.store(true, Ordering::Release);
            crate::sync::lock(&self.frame_state).invalidate(&mut slot);
        }
        q.push_back(DecodeItem {
            es,
            gap,
            received_at,
            generation: self.generation.load(Ordering::Acquire),
            viewer_generation,
        });
        self.cond.notify_one();
    }

    /// El consumidor llama esto tras pedir keyframe: el flag se limpia cuando el
    /// engine ya lo ha visto, para no pedir uno por cada chunk descartado.
    pub fn take_keyframe_request(&self) -> bool {
        self.needs_keyframe.swap(false, Ordering::SeqCst)
    }

    pub fn stop(&self) {
        let decoded = self.stats.frames_decoded.load(Ordering::Relaxed);
        let errors = self.stats.decode_errors.load(Ordering::Relaxed);
        crate::logbuf::info(
            "video",
            &format!("worker_stop decoded={decoded} errors={errors}"),
        );
        self.stop.store(true, Ordering::SeqCst);
        self.cond.notify_all();
        let mut threads = crate::sync::lock(&self.threads);
        if let Some(t) = threads.decode.take() {
            let _ = t.join();
        }
        {
            let mut slot = crate::sync::lock(&self.frame_slot);
            let mut state = crate::sync::lock(&self.frame_state);
            // The link can close first. Keep only the undelivered count
            // until the recorder finishes, or a new recording starts.
            state.invalidate(&mut slot);
            state.pair_since = None;
        }
        if let Some(tx) = crate::sync::lock(&self.rec_tx).take() {
            if tx.send(RecItem::Quit).is_err() {
                self.rec_disconnected();
            }
        }
        if let Some(t) = threads.rec.take() {
            let _ = t.join();
        }
    }

    /// Wait for the most recent stop request, even if another REC has begun.
    pub fn wait_rec_closed(&self, timeout: Duration) -> bool {
        let target = {
            let state = crate::sync::lock(&self.rec_progress);
            if state.stopping == 0 {
                state.current
            } else {
                state.stopping
            }
        };
        let t0 = Instant::now();
        while crate::sync::lock(&self.rec_progress).closed < target {
            if t0.elapsed() >= timeout {
                return false;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        true
    }
}

/// Largest secondary picture. The open file keeps its native size.
pub const PIP_MAX_W: u32 = 426;
pub const PIP_MAX_H: u32 = 240;

/// Fit `frame` inside `max_w`×`max_h` without enlarging it.
/// A short or empty buffer is returned unchanged.
pub fn fit_rgb(frame: RgbFrame, max_w: u32, max_h: u32) -> RgbFrame {
    fit_rgb_ref(&frame, max_w, max_h).unwrap_or(frame)
}

/// Same as [`fit_rgb`] without taking or copying the source: `None` means the
/// frame already fits (or cannot be scaled) and the caller keeps using it as is.
pub fn fit_rgb_ref(frame: &RgbFrame, max_w: u32, max_h: u32) -> Option<RgbFrame> {
    if max_w == 0 || max_h == 0 || frame.width == 0 || frame.height == 0 {
        return None;
    }
    let need = (frame.width as usize)
        .saturating_mul(frame.height as usize)
        .saturating_mul(3);
    // The size first: reading the pixels of a picture that fits would convert it for nothing.
    if (frame.width <= max_w && frame.height <= max_h) || frame.rgb.len() < need {
        return None;
    }
    let scale = (max_w as f32 / frame.width as f32).min(max_h as f32 / frame.height as f32);
    if !(scale.is_finite() && scale > 0.0 && scale < 1.0) {
        return None;
    }
    let w = ((frame.width as f32) * scale).floor() as u32;
    let h = ((frame.height as f32) * scale).floor() as u32;
    let w = w.clamp(1, max_w);
    let h = h.clamp(1, max_h);
    let rgb = &frame.rgb[..];
    let mut out = vec![0u8; (w as usize) * (h as usize) * 3];
    for y in 0..h {
        let sy = (y as u64 * u64::from(frame.height) / u64::from(h)) as u32;
        for x in 0..w {
            let sx = (x as u64 * u64::from(frame.width) / u64::from(w)) as u32;
            let si = (sy as usize * frame.width as usize + sx as usize) * 3;
            let di = (y as usize * w as usize + x as usize) * 3;
            out[di..di + 3].copy_from_slice(&rgb[si..si + 3]);
        }
    }
    Some(RgbFrame {
        rgb: out.into(),
        width: w,
        height: h,
    })
}

fn percentile(samples: &[f64], p: f64) -> f64 {
    let mut sorted: Vec<f64> = samples
        .iter()
        .copied()
        .filter(|v| v.is_finite() && *v >= 0.0)
        .collect();
    if sorted.is_empty() {
        return 0.0;
    }
    sorted.sort_by(f64::total_cmp);
    let idx = ((sorted.len() - 1) as f64 * p).round() as usize;
    (sorted[idx] * 100.0).round() / 100.0
}

/// Flight-pipeline timings. This is not the 3D `--demo-bench` report.
/// `approved_on_legion` stays false until a person reviews a real Legion run.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct PipelineReport {
    pub kind: &'static str,
    pub separated_from: &'static str,
    pub sample_kind: &'static str,
    pub approved_on_legion: bool,
    pub legion_p95_ms: Option<f64>,
    pub dry: bool,
    pub host_os: &'static str,
    pub host_arch: &'static str,
    pub duration_requested_s: f64,
    pub duration_measured_s: f64,
    pub ui_p50_ms: f64,
    pub ui_p95_ms: f64,
    pub ui_p99_ms: f64,
    pub ui_samples: usize,
    pub cpu_percent: Option<f64>,
    pub gpu_percent: Option<f64>,
    pub decode_queue: u64,
    pub decode_drops: u64,
    pub record_queue: u64,
    pub pip_max: [u32; 2],
    pub stages: PipelineStages,
    pub pending: Vec<&'static str>,
    pub commands: Vec<&'static str>,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct PipelineStages {
    pub ui: &'static str,
    pub decode: &'static str,
    pub onnx: &'static str,
    pub record: &'static str,
    pub pip: &'static str,
    pub emit: &'static str,
}

const PIPELINE_COMMANDS: &[&str] = &[
    "cargo test --locked -p cometa-core --no-default-features pipeline_bench -- --nocapture",
    "COMETA_BENCH_FLIGHTS=600 cargo run --release -p cometa -- --no-wifi",
    "COMETA_BENCH_FLIGHTS=600 cargo run --release -p cometa -- --demo",
];

const PIPELINE_PENDING: &[&str] = &[
    "Legion p95 is not measured here. On the Legion Go run COMETA_BENCH_FLIGHTS for at least 600s on AC and on battery with HEVC, ONNX, PiP and recording. This file is not an approval.",
    "GPU utilization is not available from this process.",
    "ONNX was not executed: the dry harness has no model session.",
    "Emission was not executed: that stage lives in a separate phase.",
];

struct Assemble<'a> {
    requested_s: f64,
    measured_s: f64,
    dry: bool,
    intervals_ms: &'a [f64],
    decode_queue: u64,
    decode_drops: u64,
    record_queue: u64,
    pip_scaled: bool,
    demo_window: bool,
}

impl PipelineReport {
    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_else(|_| "{}".into())
    }

    /// In-process pipeline (decode queue, PiP scale, record queue, UI intervals).
    /// `dry` caps the work so a test finishes without a drone or a capture card.
    /// The numbers are from this machine. They are not a Legion result.
    pub fn measure(duration_s: f64, dry: bool) -> Self {
        let requested = if duration_s.is_finite() {
            duration_s.clamp(0.01, 1800.0)
        } else {
            0.05
        };
        let started = Instant::now();
        let worker = VideoWorker::new(|stats| Box::new(NullDecoder { stats }), 4);
        worker.start();
        let mut intervals = Vec::new();
        let mut previous = Instant::now();
        let mut steps = 0usize;
        let step_cap = if dry { 24 } else { 100_000 };
        let mut record_queue = 0u64;
        let mut pip_us = 0u64;
        while steps < step_cap && started.elapsed().as_secs_f64() < requested {
            let now = Instant::now();
            intervals.push(now.saturating_duration_since(previous).as_secs_f64() * 1000.0);
            previous = now;
            worker.submit(vec![0, 0, 0, 1, 0x40, steps as u8]);
            let scaled = fit_rgb(solid_frame(96, 54, steps as u8), PIP_MAX_W, PIP_MAX_H);
            pip_us = pip_us.saturating_add(scaled.width as u64);
            if record_queue < 8 {
                record_queue += 1;
            }
            steps += 1;
            if !dry {
                std::thread::sleep(Duration::from_millis(1));
            }
        }
        let queued = worker.queued() as u64;
        let drops = worker.queue_drops.load(Ordering::Relaxed);
        worker.stop();
        Self::assemble(Assemble {
            requested_s: requested,
            measured_s: started.elapsed().as_secs_f64(),
            dry,
            intervals_ms: &intervals,
            decode_queue: queued,
            decode_drops: drops,
            record_queue,
            pip_scaled: pip_us > 0,
            demo_window: false,
        })
    }

    /// UI intervals collected by the window. Still not a Legion approval.
    pub fn from_ui(
        requested_s: f64,
        measured_s: f64,
        intervals_ms: &[f64],
        decode_queue: u64,
        decode_drops: u64,
        demo_window: bool,
    ) -> Self {
        Self::assemble(Assemble {
            requested_s,
            measured_s,
            dry: false,
            intervals_ms,
            decode_queue,
            decode_drops,
            record_queue: 0,
            pip_scaled: false,
            demo_window,
        })
    }

    fn assemble(sample: Assemble<'_>) -> Self {
        let Assemble {
            requested_s,
            measured_s,
            dry,
            intervals_ms,
            decode_queue,
            decode_drops,
            record_queue,
            pip_scaled,
            demo_window,
        } = sample;
        let mut pending: Vec<&'static str> = PIPELINE_PENDING.to_vec();
        if demo_window {
            pending.push(
                "This window is the practice demo, not a Neo+HDMI flight. Do not compare it with demo-bench.json.",
            );
        }
        Self {
            kind: "flight_pipeline",
            separated_from: "demo_bench_3d",
            sample_kind: "ui_frame_interval",
            approved_on_legion: false,
            legion_p95_ms: None,
            dry,
            host_os: std::env::consts::OS,
            host_arch: std::env::consts::ARCH,
            duration_requested_s: (requested_s * 1000.0).round() / 1000.0,
            duration_measured_s: (measured_s * 1000.0).round() / 1000.0,
            ui_p50_ms: percentile(intervals_ms, 0.50),
            ui_p95_ms: percentile(intervals_ms, 0.95),
            ui_p99_ms: percentile(intervals_ms, 0.99),
            ui_samples: intervals_ms.len(),
            cpu_percent: None,
            gpu_percent: None,
            decode_queue,
            decode_drops,
            record_queue,
            pip_max: [PIP_MAX_W, PIP_MAX_H],
            stages: PipelineStages {
                ui: if intervals_ms.is_empty() {
                    "not_measured"
                } else {
                    "measured"
                },
                decode: "measured_queue",
                onnx: "not_measured",
                record: if record_queue > 0 {
                    "measured_queue"
                } else {
                    "not_measured"
                },
                pip: if pip_scaled {
                    "measured_scale"
                } else {
                    "not_measured"
                },
                emit: "not_measured",
            },
            pending,
            commands: PIPELINE_COMMANDS.to_vec(),
        }
    }
}

fn solid_frame(width: u32, height: u32, fill: u8) -> RgbFrame {
    let n = (width as usize)
        .saturating_mul(height as usize)
        .saturating_mul(3);
    RgbFrame {
        rgb: vec![fill; n].into(),
        width,
        height,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn video_body(fn_: u8, part: u16, payload_len: usize, fill: u8) -> Vec<u8> {
        let mut b = vec![0u8; VIDEO_SUB];
        b[8] = fn_;
        b[10] = (part & 0xFF) as u8;
        b[11] = (part >> 8) as u8;
        b.extend_from_slice(&vec![fill; payload_len]);
        b
    }

    #[test]
    fn complete_frame_needs_two_packets_per_nonterminal_part() {
        // Frame 1: parte 0 con 2 paquetes llenos, parte 1 terminal corta.
        let pkts = vec![
            (100u16, video_body(1, 0, VIDEO_PAYLOAD_MAX, 0xAA)),
            (108, video_body(1, 0, VIDEO_PAYLOAD_MAX, 0xBB)),
            (116, video_body(1, 1, 500, 0xCC)),
        ];
        let es = frame_payload(&pkts).unwrap();
        assert_eq!(es.len(), VIDEO_PAYLOAD_MAX * 2 + 500);
        // Sin el segundo paquete de la parte 0: incompleto.
        assert!(frame_payload(&pkts[1..]).is_none());
        // Terminal sin paquete corto: incompleto.
        let bad = vec![
            (100u16, video_body(1, 0, VIDEO_PAYLOAD_MAX, 0xAA)),
            (108, video_body(1, 0, VIDEO_PAYLOAD_MAX, 0xBB)),
            (116, video_body(1, 1, VIDEO_PAYLOAD_MAX, 0xCC)),
        ];
        assert!(frame_payload(&bad).is_none());
    }

    #[test]
    fn stream_syncs_on_first_vps() {
        let mut vs = VideoStream::new(true);
        // Frame sin VPS: se descarta (skipped).
        let mut payload = vec![0x00, 0x00, 0x01, 0x41]; // NAL tipo 32? (0x41>>1)=32 SPS... usar slice no VPS
        payload.extend_from_slice(&[0xAB; 100]);
        let b1 = video_body(1, 0, VIDEO_PAYLOAD_MAX, 0x11);
        let mut b1tail = video_body(1, 0, payload.len(), 0);
        b1tail[VIDEO_SUB..].copy_from_slice(&payload);
        assert!(vs.push(&b1, Some(8)).is_none());
        assert!(vs.push(&b1tail, Some(16)).is_none());
        assert_eq!(vs.skipped, 1);
        assert!(!vs.synced);
        // Frame con VPS: sincroniza y recorta el prefijo anterior al VPS.
        let mut vps_payload = vec![0xFF, 0xFF];
        vps_payload.extend_from_slice(&[0x00, 0x00, 0x00, 0x01, 0x40, 0x01, 0x0C]);
        vps_payload.extend_from_slice(&[0x22; 80]);
        let b2a = video_body(2, 0, VIDEO_PAYLOAD_MAX, 0x33);
        let mut b2b = video_body(2, 0, vps_payload.len(), 0);
        b2b[VIDEO_SUB..].copy_from_slice(&vps_payload);
        assert!(vs.push(&b2a, Some(24)).is_none());
        let out = vs.push(&b2b, Some(32)).unwrap();
        assert!(vs.synced);
        assert_eq!(&out[..5], &[0x00, 0x00, 0x00, 0x01, 0x40]);
        assert_eq!(vs.kept, 1);
    }

    #[test]
    fn duplicate_packets_ignored() {
        let mut vs = VideoStream::new(false);
        let b = video_body(7, 0, 100, 0x44);
        assert!(vs.push(&b, Some(100)).is_some()); // terminal corta -> frame completo
        assert!(vs.push(&b, Some(100)).is_none()); // duplicado exacto
        assert_eq!(vs.packets, 2);
        assert_eq!(vs.kept, 1);
    }

    #[test]
    fn sei_strip_removes_39_40_keeps_rest() {
        // NALs: VPS(40>>1=32? no: type=(byte>>1)&0x3F) -> construir con tipos explícitos.
        fn nal(t: u8, body: &[u8]) -> Vec<u8> {
            let mut v = vec![0x00, 0x00, 0x00, 0x01, t << 1];
            v.extend_from_slice(body);
            v
        }
        let mut es = nal(32, &[1, 2]); // VPS
        es.extend_from_slice(&nal(39, &[9, 9, 9])); // SEI prefijo: fuera
        es.extend_from_slice(&nal(1, &[7])); // VCL: queda
        es.extend_from_slice(&nal(40, &[8, 8])); // SEI sufijo: fuera
        let out = strip_hevc_sei(&es);
        let mut expect = nal(32, &[1, 2]);
        expect.extend_from_slice(&nal(1, &[7]));
        assert_eq!(out, expect);
        // Sin start codes: se devuelve tal cual.
        assert_eq!(strip_hevc_sei(&[1, 2, 3]), vec![1, 2, 3]);
    }

    #[test]
    fn batch_reassemble_wrap_safe() {
        // Seq cruza el wrap de 16 bits: 0xFFF8, 0x0000, 0x0008.
        let pkts = vec![
            (0xFFF8u16, video_body(9, 0, VIDEO_PAYLOAD_MAX, 0x51)),
            (0x0000, video_body(9, 0, VIDEO_PAYLOAD_MAX, 0x52)),
            (0x0008, video_body(9, 1, 300, 0x53)),
        ];
        let (es, kept, dropped) = reassemble(&pkts, false);
        assert_eq!(kept, 1);
        assert_eq!(dropped, 0);
        assert_eq!(es.len(), VIDEO_PAYLOAD_MAX * 2 + 300);
        assert_eq!(es[0], 0x51);
        assert_eq!(es[VIDEO_PAYLOAD_MAX], 0x52);
    }

    #[test]
    fn worker_null_decoder_counts_and_stops() {
        let w = VideoWorker::new(|stats| Box::new(NullDecoder { stats }), 8);
        w.start();
        w.submit(vec![0x00, 0x00, 0x01, 0x40, 1, 2, 3]);
        std::thread::sleep(Duration::from_millis(150));
        w.stop();
        assert!(w.frame_slot.lock().unwrap().is_none());
    }

    fn burst_worker() -> (VideoWorker, mpsc::Receiver<()>) {
        struct TestDecoder(mpsc::Sender<()>);
        impl Decoder for TestDecoder {
            fn decode_latest(
                &mut self,
                es: &[u8],
                _: Option<(u32, u32, bool)>,
            ) -> Option<RgbFrame> {
                if es[0] == 0 {
                    // Marca de fin de lote. El worker ya publicó todos los RGB anteriores.
                    self.0.send(()).unwrap();
                    return None;
                }
                Some(RgbFrame {
                    rgb: vec![es[0]; 3].into(),
                    width: 1,
                    height: 1,
                })
            }

            fn last_full_frame(&mut self) -> Option<RgbFrame> {
                None
            }
        }

        let (tx, rx) = mpsc::channel();
        (
            VideoWorker::new(move |_| Box::new(TestDecoder(tx.clone())), 16),
            rx,
        )
    }

    fn burst(w: &VideoWorker, rx: &mpsc::Receiver<()>, ids: &[u8]) {
        for &id in ids {
            w.submit(vec![id]);
        }
        w.submit(vec![0]);
        rx.recv_timeout(Duration::from_secs(5)).unwrap();
    }

    #[test]
    fn worker_counts_only_unread_rgb_frames_as_replaced() {
        let (w, rx) = burst_worker();
        let take = || {
            w.frame_slot
                .lock()
                .unwrap()
                .take()
                .map(|frame| frame.rgb[0])
        };
        w.start();
        burst(&w, &rx, &[1, 2, 3]);
        assert_eq!(w.stats.frames_replaced.load(Ordering::Relaxed), 2);
        assert!(w.take_recent_for_pair(Duration::MAX).is_none());
        assert!(crate::sync::lock(&w.frame_state).earlier.is_empty());
        assert_eq!(take(), Some(3));
        assert_eq!(take(), None);
        burst(&w, &rx, &[4]);
        assert_eq!(take(), Some(4));
        w.stop();
        assert_eq!(w.stats.frames_replaced.load(Ordering::Relaxed), 2);
        assert_eq!(w.queue_drops.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn pair_burst_delivers_latest_once_and_keeps_only_seven_previous_frames() {
        let (w, rx) = burst_worker();
        w.set_pair_buffering(true);
        w.start();
        burst(&w, &rx, &[1, 2, 3, 4, 5, 6, 7, 8, 9, 10]);
        let batch = w.take_recent_for_pair(Duration::MAX).unwrap();
        assert_eq!(batch.latest.0.rgb[0], 10);
        assert_eq!(batch.dropped, 2);
        let ids: Vec<_> = batch.earlier.iter().map(|(f, _)| f.rgb[0]).collect();
        assert_eq!(ids, [3, 4, 5, 6, 7, 8, 9]);
        assert!(batch.earlier.windows(2).all(|p| p[0].1 <= p[1].1));
        assert!(batch.earlier[6].1 <= batch.latest.1);
        assert_eq!(w.stats.frames_replaced.load(Ordering::Relaxed), 9);
        assert!(w.take_recent_for_pair(Duration::MAX).is_none());
        assert!(w.take_recent_frame(Duration::MAX).is_none());
        burst(&w, &rx, &[7]);
        let batch = w.take_recent_for_pair(Duration::MAX).unwrap();
        assert!(batch.earlier.is_empty());
        assert_eq!(batch.dropped, 0);
        burst(&w, &rx, &[8, 9, 10, 11, 12]);
        w.set_pair_buffering(false);
        assert!(crate::sync::lock(&w.frame_state).earlier.is_empty());
        assert_eq!(w.take_recent_frame(Duration::MAX).unwrap().0.rgb[0], 12);
        w.set_pair_buffering(true);
        burst(&w, &rx, &[13]);
        let fresh = w.take_recent_for_pair(Duration::MAX).unwrap();
        assert_eq!(fresh.dropped, 0);
        assert!(fresh.earlier.is_empty());
        burst(&w, &rx, &[14, 15]);
        w.stop();
        assert!(w.take_recent_for_pair(Duration::MAX).is_none());
        assert!(crate::sync::lock(&w.frame_state).earlier.is_empty());
        let (frames, lost) = w.finish_pair_buffering(Duration::MAX);
        assert!(frames.is_empty() && lost == 2);
        assert_eq!(w.finish_pair_buffering(Duration::MAX).1, 0);
    }

    #[test]
    fn finish_pair_drains_ordered_network_frames_once_and_leaves_the_viewer_alone() {
        let (w, rx) = burst_worker();
        let age = Duration::from_secs(5);
        w.submit(vec![1]);
        crate::sync::lock(&w.queue)[0].received_at = Instant::now() - age;
        w.set_pair_buffering(true);
        w.start();
        burst(&w, &rx, &[]);
        let (frames, lost) = w.finish_pair_buffering(Duration::MAX);
        assert!(frames.is_empty() && lost == 0);
        assert_eq!(w.take_recent_frame(Duration::MAX).unwrap().0.rgb[0], 1);

        w.set_pair_buffering(true);
        burst(&w, &rx, &[2, 3, 4, 5, 6, 7]);
        {
            let _slot = crate::sync::lock(&w.frame_slot);
            crate::sync::lock(&w.frame_state).earlier[0].1 = Instant::now() - age;
        }
        let (frames, lost) = w.finish_pair_buffering(age);
        let ids: Vec<_> = frames.iter().map(|(f, _)| f.rgb[0]).collect();
        assert_eq!(ids, [3, 4, 5, 6, 7]);
        assert_eq!(lost, 1);
        assert!(w.take_recent_frame(Duration::MAX).is_none());
        burst(&w, &rx, &[8, 9]);
        let (frames, lost) = w.finish_pair_buffering(Duration::MAX);
        assert!(frames.is_empty() && lost == 0);
        assert_eq!(w.take_recent_frame(Duration::MAX).unwrap().0.rgb[0], 9);
        w.stop();
    }

    #[test]
    fn finish_pair_reports_expired_and_invalidated_frames_without_a_last_batch() {
        let (w, rx) = burst_worker();
        w.start();
        w.set_pair_buffering(true);
        burst(&w, &rx, &[1, 2]);
        let (frames, lost) = w.finish_pair_buffering(Duration::ZERO);
        assert!(frames.is_empty() && lost == 2);

        w.set_pair_buffering(true);
        burst(&w, &rx, &[3, 4]);
        assert!(w.take_recent_for_pair(Duration::ZERO).is_none());
        burst(&w, &rx, &[5, 6]);
        w.submit_with_gap(vec![7], true);
        burst(&w, &rx, &[]);
        let (frames, lost) = w.finish_pair_buffering(Duration::MAX);
        assert!(frames.is_empty() && lost == 4);
        assert_eq!(w.finish_pair_buffering(Duration::MAX).1, 0);
        w.stop();
    }

    #[test]
    fn pair_discards_pre_recording_frames_expired_batches_and_old_generations() {
        let (w, rx) = burst_worker();
        let age = Duration::from_secs(5);
        w.submit(vec![1]);
        crate::sync::lock(&w.queue)[0].received_at = Instant::now() - age;
        w.set_pair_buffering(true);
        w.start();
        burst(&w, &rx, &[]);
        assert!(w.take_recent_for_pair(Duration::MAX).is_none());
        burst(&w, &rx, &[2, 3]);
        assert!(w.take_recent_for_pair(Duration::ZERO).is_none());
        burst(&w, &rx, &[4, 5]);
        w.submit_with_gap(vec![6], true);
        burst(&w, &rx, &[]);
        assert!(w.take_recent_for_pair(Duration::MAX).is_none());
        w.stats.recovering.store(false, Ordering::Release);
        burst(&w, &rx, &[7, 8, 9]);
        {
            let _slot = crate::sync::lock(&w.frame_slot);
            crate::sync::lock(&w.frame_state).earlier[0].1 = Instant::now() - age;
        }
        let batch = w.take_recent_for_pair(age).unwrap();
        assert_eq!(batch.latest.0.rgb[0], 9);
        assert_eq!(batch.earlier.len(), 1);
        assert_eq!(batch.earlier[0].0.rgb[0], 8);
        assert_eq!(batch.dropped, 5);
        w.stop();
    }

    #[test]
    fn pair_limits_allocated_bytes_moves_pixels_and_clears_on_resize() {
        let w = VideoWorker::new(|stats| Box::new(NullDecoder { stats }), 2);
        w.set_pair_buffering(true);
        let publish = |width, capacity| {
            let mut rgb = Vec::with_capacity(capacity);
            rgb.resize(width as usize * 3, 1);
            let ptr = rgb.as_ptr();
            let frame = RgbFrame {
                width,
                height: 1,
                rgb: rgb.into(),
            };
            let mut slot = crate::sync::lock(&w.frame_slot);
            crate::sync::lock(&w.frame_state).publish(&mut slot, frame, Instant::now(), &w.stats);
            ptr
        };
        let size = PAIR_BYTES / 3;
        publish(1, size);
        let second = publish(1, size);
        publish(1, size);
        let fourth = publish(1, size);
        let batch = w.take_recent_for_pair(Duration::MAX).unwrap();
        assert_eq!(batch.earlier.len(), 2);
        assert_eq!(batch.earlier[0].0.rgb.as_ptr(), second);
        assert_eq!(batch.latest.0.rgb.as_ptr(), fourth);
        assert_eq!(batch.dropped, 1);
        drop(batch);
        publish(1, 3);
        publish(1, 3);
        publish(2, 6);
        let batch = w.take_recent_for_pair(Duration::MAX).unwrap();
        assert!(batch.earlier.is_empty());
        assert_eq!(batch.latest.0.width, 2);
        assert_eq!(batch.dropped, 2);
    }

    #[test]
    fn network_frames_keep_arrival_time_and_in_flight_work_cannot_undo_a_gap() {
        struct PausedDecoder {
            started: mpsc::Sender<u8>,
            resume: mpsc::Receiver<()>,
            stats: Arc<VideoStats>,
        }
        impl Decoder for PausedDecoder {
            fn decode_latest(
                &mut self,
                es: &[u8],
                _: Option<(u32, u32, bool)>,
            ) -> Option<RgbFrame> {
                self.started.send(es[0]).unwrap();
                self.resume.recv_timeout(Duration::from_secs(5)).unwrap();
                self.stats.recovering.store(false, Ordering::Release);
                Some(RgbFrame {
                    width: 1,
                    height: 1,
                    rgb: vec![es[0]; 3].into(),
                })
            }

            fn last_full_frame(&mut self) -> Option<RgbFrame> {
                None
            }
        }
        let (started, rx) = mpsc::channel();
        let (tx, resume) = mpsc::channel();
        let resume = std::sync::Mutex::new(Some(resume));
        let w = VideoWorker::new(
            move |stats| {
                Box::new(PausedDecoder {
                    started: started.clone(),
                    resume: resume.lock().unwrap().take().expect("resume channel"),
                    stats,
                })
            },
            4,
        );
        let timeout = Duration::from_secs(5);
        w.submit(vec![1]);
        // Simulate a long queue delay without sleeping.
        crate::sync::lock(&w.queue)[0].received_at = Instant::now() - timeout;
        w.submit(vec![2]);
        w.start();
        assert_eq!(rx.recv_timeout(timeout).unwrap(), 1);
        tx.send(()).unwrap();
        assert_eq!(rx.recv_timeout(timeout).unwrap(), 2);
        assert!(w.take_recent_frame(timeout).is_none());
        assert!(crate::sync::lock(&w.frame_slot).is_none());

        let before = Instant::now();
        w.submit_with_gap(vec![3], true);
        let after = Instant::now();
        tx.send(()).unwrap();
        assert_eq!(rx.recv_timeout(timeout).unwrap(), 3);
        assert!(w.stats.recovering.load(Ordering::Acquire));
        assert!(crate::sync::lock(&w.frame_slot).is_none());

        w.submit(vec![4]);
        tx.send(()).unwrap();
        assert_eq!(rx.recv_timeout(timeout).unwrap(), 4);
        let (frame, stamp) = w.take_recent_frame(timeout).unwrap();
        assert_eq!(frame.rgb, vec![3; 3]);
        assert!((before..=after).contains(&stamp));
        assert!(w.take_recent_frame(timeout).is_none());
        tx.send(()).unwrap();
        w.stop();
    }

    #[test]
    fn resume_viewer_fences_pending_queued_and_in_flight_video_and_photos() {
        const TIMEOUT: Duration = Duration::from_secs(5);
        struct GateDecoder {
            ready: mpsc::Sender<()>,
            resume: mpsc::Receiver<()>,
            latest: u8,
        }
        impl GateDecoder {
            fn pause(&self) {
                self.ready.send(()).unwrap();
                self.resume.recv_timeout(TIMEOUT).unwrap();
            }

            fn rgb(&self) -> RgbFrame {
                RgbFrame {
                    width: 1,
                    height: 1,
                    rgb: vec![self.latest; 3].into(),
                }
            }
        }
        impl Decoder for GateDecoder {
            fn discontinuity(&mut self) {
                panic!("switching viewers must preserve decoder references");
            }

            fn decode_latest(
                &mut self,
                es: &[u8],
                _: Option<(u32, u32, bool)>,
            ) -> Option<RgbFrame> {
                if es[0] == 0 {
                    self.ready.send(()).unwrap();
                    return None;
                }
                assert_eq!(es[0], self.latest + 1);
                self.latest = es[0];
                if self.latest == 2 {
                    self.pause();
                }
                Some(self.rgb())
            }

            fn last_full_frame(&mut self) -> Option<RgbFrame> {
                if self.latest == 5 {
                    self.pause();
                }
                Some(self.rgb())
            }
        }

        let (ready, rx) = mpsc::channel();
        let (tx, resume) = mpsc::channel();
        let resume = std::sync::Mutex::new(Some(resume));
        let w = VideoWorker::new(
            move |_| {
                Box::new(GateDecoder {
                    ready: ready.clone(),
                    resume: resume.lock().unwrap().take().expect("resume channel"),
                    latest: 0,
                })
            },
            8,
        );
        w.start();
        for id in 1..=3 {
            w.submit(vec![id]);
        }
        // 1 is unread, 2 is decoding and 3 is queued before the source switch.
        rx.recv_timeout(TIMEOUT).unwrap();
        assert!(crate::sync::lock(&w.frame_slot).is_some());
        w.resume_viewer();
        assert!(w.take_recent_frame(TIMEOUT).is_none());
        tx.send(()).unwrap();
        burst(&w, &rx, &[]);
        assert!(w.take_recent_frame(TIMEOUT).is_none());
        assert!(w.request_photo(TIMEOUT).is_none());
        assert!(!w.stats.recovering.load(Ordering::Acquire));
        assert!(!w.take_keyframe_request());
        burst(&w, &rx, &[4]);
        assert_eq!(w.take_recent_frame(TIMEOUT).unwrap().0.rgb, [4; 3]);
        assert_eq!(w.request_photo(TIMEOUT).unwrap().rgb, [4; 3]);

        // The native conversion can also straddle the return from HDMI.
        burst(&w, &rx, &[5]);
        std::thread::scope(|scope| {
            let reply = scope.spawn(|| w.request_photo(TIMEOUT));
            rx.recv_timeout(TIMEOUT).unwrap();
            w.resume_viewer();
            tx.send(()).unwrap();
            assert!(reply.join().unwrap().is_none());
        });
        assert!(w.request_photo(TIMEOUT).is_none());
        burst(&w, &rx, &[6]);
        assert_eq!(w.request_photo(TIMEOUT).unwrap().rgb, [6; 3]);
        w.stop();
    }

    #[test]
    fn capture_keeps_arrival_time_across_slow_reads_and_discards_expired_rgb() {
        let w = VideoWorker::new(|_| unreachable!(), 2);
        let frame = |value| RgbFrame {
            width: 1,
            height: 1,
            rgb: vec![value; 3].into(),
        };
        let now = Instant::now();
        w.publish_capture_frame(frame(1), now - Duration::from_secs(2));
        assert!(w.take_recent_frame(Duration::from_millis(1500)).is_none());
        assert!(w.take_recent_frame(Duration::MAX).is_none());

        let first = now - Duration::from_millis(200);
        w.publish_capture_frame(frame(2), first);
        let (_, start) = w.take_recent_frame(Duration::MAX).unwrap();
        assert_eq!(start, first);
        w.publish_capture_frame(frame(3), first + Duration::from_millis(40));
        w.publish_capture_frame(frame(4), first + Duration::from_millis(80));
        let (latest, end) = w.take_recent_frame(Duration::MAX).unwrap();
        assert_eq!(latest.rgb, [4; 3]);
        assert_eq!(end.duration_since(start), Duration::from_millis(80));
        assert_eq!(w.stats.frames_replaced.load(Ordering::Relaxed), 0);

        w.set_pair_buffering(true);
        w.publish_capture_frame(frame(5), Instant::now());
        assert!(w.take_recent_for_pair(Duration::MAX).is_none());
        let (frames, lost) = w.finish_pair_buffering(Duration::MAX);
        assert!(frames.is_empty() && lost == 0);
    }

    #[test]
    fn direct_frames_use_read_time_but_are_discarded_during_recovery() {
        let w = VideoWorker::new(|stats| Box::new(NullDecoder { stats }), 2);
        let frame = RgbFrame {
            width: 1,
            height: 1,
            rgb: vec![1; 3].into(),
        };
        *crate::sync::lock(&w.frame_slot) = Some(frame.clone());
        w.set_pair_buffering(true);
        assert!(w.take_recent_for_pair(Duration::MAX).is_none());
        let (frames, lost) = w.finish_pair_buffering(Duration::MAX);
        assert!(frames.is_empty() && lost == 0);
        let before = Instant::now();
        let (_, stamp) = w.take_recent_frame(Duration::from_secs(5)).unwrap();
        assert!((before..=Instant::now()).contains(&stamp));
        *crate::sync::lock(&w.frame_slot) = Some(frame);
        w.stats.recovering.store(true, Ordering::Release);
        assert!(w.take_recent_frame(Duration::from_secs(5)).is_none());
        w.stats.recovering.store(false, Ordering::Release);
        assert!(w.take_recent_frame(Duration::from_secs(5)).is_none());
    }

    #[test]
    fn queue_overflow_drops_the_whole_gop_and_asks_for_keyframe() {
        let w = VideoWorker::new(|stats| Box::new(NullDecoder { stats }), 2);
        // Sin start: la cola se llena. Tirar un chunk suelto rompía la cadena
        // HEVC; ahora se vacía el GOP y se pide keyframe.
        for i in 0..5 {
            w.submit(vec![i as u8; 10]);
        }
        assert_eq!(w.queue_drops.load(Ordering::SeqCst), 4);
        assert_eq!(w.stats.frames_replaced.load(Ordering::Relaxed), 0);
        assert!(w.queue.lock().unwrap().front().unwrap().gap);
        assert!(
            w.take_keyframe_request(),
            "tras descartar un GOP hay que pedir keyframe"
        );
        assert!(!w.take_keyframe_request(), "el flag se consume una vez");
        // El worker sigue vivo y acepta el siguiente chunk.
        w.start();
        w.submit(vec![9u8; 10]);
        std::thread::sleep(Duration::from_millis(80));
        w.stop();
        assert_eq!(w.stats.frames_replaced.load(Ordering::Relaxed), 0);
    }

    // Keep the receiver idle until all the commands are queued. This models
    // a busy disk without relying on the writer losing a scheduling race.
    fn paused_recorder() -> (VideoWorker, mpsc::Receiver<RecItem>) {
        let w = VideoWorker::new(|stats| Box::new(NullDecoder { stats }), 8);
        let (tx, rx) = mpsc::channel();
        *crate::sync::lock(&w.rec_tx) = Some(tx);
        (w, rx)
    }

    #[test]
    fn rec_accepts_first_hevc_block_before_disk_worker_runs() {
        let dir = tempfile::tempdir().unwrap();
        let (w, rx) = paused_recorder();
        let vps = vec![0, 0, 0, 1, 0x40, 1, 0xaa];
        w.submit(vec![0]);
        assert!(w.set_record_path(Some(dir.path().join("first.hevc"))));
        w.submit(vps.clone());
        assert!(w.set_record_path(None));
        w.submit(vec![1]);
        assert!(w.set_record_path(Some(dir.path().join("second.hevc"))));
        w.submit(vec![2]);
        assert!(w.set_record_path(None));
        w.submit(vec![3]);
        assert!(matches!(rx.try_recv(), Ok(RecItem::Swap(Some(_), ..))));
        assert!(matches!(rx.try_recv(), Ok(RecItem::Data(data)) if data == vps));
        assert!(matches!(rx.try_recv(), Ok(RecItem::Swap(None, ..))));
        assert!(matches!(rx.try_recv(), Ok(RecItem::Swap(Some(_), ..))));
        assert!(matches!(rx.try_recv(), Ok(RecItem::Data(data)) if data == [2]));
        assert!(matches!(rx.try_recv(), Ok(RecItem::Swap(None, ..))));
        assert!(rx.try_recv().is_err());
        assert_eq!(w.rec_drops.load(Ordering::SeqCst), 0);
        assert!(!w.wait_rec_closed(Duration::ZERO));
    }

    #[test]
    fn rec_open_failure_keeps_previous_clip_and_send_failure_stops_it() {
        let dir = tempfile::tempdir().unwrap();
        let (w, rx) = paused_recorder();
        assert!(w.set_record_path(Some(dir.path().join("clip.hevc"))));
        assert!(!w.set_record_path(Some(dir.path().to_owned())));
        assert!(!crate::sync::lock(&w.rec_error).is_empty());
        w.submit(vec![4]);
        assert!(matches!(rx.try_recv(), Ok(RecItem::Swap(Some(_), ..))));
        assert!(matches!(rx.try_recv(), Ok(RecItem::Data(data)) if data == [4]));
        w.rec_pending.store(0, Ordering::SeqCst);
        crate::sync::lock(&w.rec_error).clear();
        drop(rx);
        w.submit(vec![5]);
        assert!(!w.recording.load(Ordering::SeqCst));
        assert!(w.wait_rec_closed(Duration::ZERO));
        assert_eq!(w.rec_pending.load(Ordering::SeqCst), 0);
        assert!(!crate::sync::lock(&w.rec_error).is_empty());
        assert!(!w.set_record_path(Some(dir.path().join("retry.hevc"))));
    }

    #[test]
    fn rec_write_failure_only_stops_the_affected_clip() {
        for restart in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            let first = dir.path().join("first.hevc");
            let second = dir.path().join("second.hevc");
            let w = VideoWorker::new(|stats| Box::new(NullDecoder { stats }), 4);
            w.start();
            // Hold the real writer's input until we have scheduled all the
            // commands. A read-only handle fails reliably even as root.
            let (tx, rx) = mpsc::channel();
            let writer = crate::sync::lock(&w.rec_tx).replace(tx).unwrap();
            assert!(w.set_record_path(Some(first.clone())));
            w.submit(vec![1]);
            if restart {
                assert!(w.set_record_path(None));
                assert!(w.set_record_path(Some(second.clone())));
                w.submit(vec![2]);
            }
            let RecItem::Swap(Some(file), id) = rx.try_recv().unwrap() else {
                panic!("expected a recording");
            };
            drop(file);
            let read_only = std::fs::File::open(&first).unwrap();
            assert!(writer.send(RecItem::Swap(Some(read_only), id)).is_ok());
            assert!(writer.send(rx.try_recv().unwrap()).is_ok());
            assert!(w.wait_rec_closed(Duration::from_secs(2)));
            assert_eq!(w.recording.load(Ordering::SeqCst), restart);
            assert_eq!(w.rec_closed.load(Ordering::SeqCst), !restart);
            assert_eq!(crate::sync::lock(&w.rec_error).is_empty(), restart);
            for item in rx.try_iter() {
                assert!(writer.send(item).is_ok());
            }
            *crate::sync::lock(&w.rec_tx) = Some(writer);
            w.submit(vec![3]);
            assert!(w.set_record_path(None));
            w.stop();
            assert!(w.rec_closed.load(Ordering::SeqCst));
            assert_eq!(w.rec_pending.load(Ordering::SeqCst), 0);
            assert!(std::fs::read(first).unwrap().is_empty());
            if restart {
                assert_eq!(std::fs::read(second).unwrap(), [2, 3]);
            }
        }
    }

    #[test]
    fn worker_rec_close_drops_handle_and_never_hangs_when_already_stopped() {
        let dir = std::env::temp_dir().join(format!("cometa-video-rec-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let rec_path = dir.join("clip.hevc");
        let w = VideoWorker::new(|stats| Box::new(NullDecoder { stats }), 4);
        // Sin arrancar: set_record_path devuelve false y deja rec_closed=true.
        assert!(!w.set_record_path(None));
        assert!(w.wait_rec_closed(Duration::from_millis(50)));

        w.start();
        assert!(w.set_record_path(Some(rec_path.clone())));
        assert!(w.recording.load(Ordering::SeqCst));
        w.submit(vec![0x00, 0x00, 0x00, 0x01, 0x40, 0x01, 0xAA, 0xBB]);
        assert!(w.set_record_path(None));
        assert!(w.wait_rec_closed(Duration::from_secs(1)));
        assert_eq!(
            std::fs::read(&rec_path).unwrap(),
            vec![0x00, 0x00, 0x00, 0x01, 0x40, 0x01, 0xAA, 0xBB]
        );
        // Parar de nuevo cuando ya estaba parado no deja rec_closed colgado en false.
        assert!(w.set_record_path(None));
        assert!(w.wait_rec_closed(Duration::from_millis(100)));
        w.stop();
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn secondary_picture_stays_within_426_by_240_and_workers_do_not_share_frames() {
        let wide = solid_frame(800, 450, 7);
        let fitted = fit_rgb(wide, PIP_MAX_W, PIP_MAX_H);
        assert!(fitted.width <= PIP_MAX_W && fitted.height <= PIP_MAX_H);
        assert!(fitted.width >= 1 && fitted.height >= 1);
        let native = solid_frame(320, 180, 3);
        let kept = fit_rgb(native, PIP_MAX_W, PIP_MAX_H);
        assert_eq!((kept.width, kept.height), (320, 180));

        let neo = VideoWorker::new(|stats| Box::new(NullDecoder { stats }), 2);
        let hdmi = VideoWorker::new(|stats| Box::new(NullDecoder { stats }), 2);
        *crate::sync::lock(&hdmi.size_provider) = Some((PIP_MAX_W, PIP_MAX_H, true));
        hdmi.publish_capture_frame(solid_frame(640, 360, 9), Instant::now());
        let shown = crate::sync::lock(&hdmi.frame_slot).take().unwrap();
        assert!(shown.width <= PIP_MAX_W && shown.height <= PIP_MAX_H);
        assert!(crate::sync::lock(&neo.frame_slot).is_none());
        neo.submit(vec![0, 0, 0, 1, 0x40]);
        assert_eq!(neo.queued(), 1);
        assert_eq!(hdmi.queued(), 0);
    }

    fn noisy(w: u32, h: u32) -> RgbFrame {
        RgbFrame {
            rgb: (0..w as usize * h as usize * 3)
                .map(|i| (i.wrapping_mul(31) >> 3) as u8)
                .collect::<Vec<_>>()
                .into(),
            width: w,
            height: h,
        }
    }

    #[test]
    fn fit_by_reference_matches_fit_by_value_and_borrows_when_it_fits() {
        let big = noisy(640, 360);
        let by_ref = fit_rgb_ref(&big, PIP_MAX_W, PIP_MAX_H).unwrap();
        let by_value = fit_rgb(big.clone(), PIP_MAX_W, PIP_MAX_H);
        assert_eq!(
            (by_ref.width, by_ref.height, &by_ref.rgb),
            (by_value.width, by_value.height, &by_value.rgb)
        );
        assert!(fit_rgb_ref(&noisy(320, 180), PIP_MAX_W, PIP_MAX_H).is_none());
        assert!(fit_rgb_ref(&big, 0, 10).is_none());
    }

    /// Numbers for the cost of the old per-tick copy: `cargo test -p cometa-core --lib --release -- --ignored --nocapture frame_copy`.
    #[test]
    #[ignore]
    fn frame_copy_cost_before_and_after() {
        let frame = noisy(1920, 1080);
        let time = |f: &mut dyn FnMut()| {
            f();
            let start = Instant::now();
            for _ in 0..30 {
                f();
            }
            start.elapsed().as_secs_f64() * 1000.0 / 30.0
        };
        let before = time(&mut || {
            std::hint::black_box(fit_rgb(frame.clone(), PIP_MAX_W, PIP_MAX_H));
        });
        let after = time(&mut || {
            std::hint::black_box(fit_rgb_ref(&frame, PIP_MAX_W, PIP_MAX_H));
        });
        eprintln!("pip preview 1080p: clone+fit {before:.2} ms, borrow+fit {after:.2} ms");
    }

    #[test]
    fn pipeline_bench_dry_is_short_and_does_not_approve_legion() {
        let report = PipelineReport::measure(0.05, true);
        assert_eq!(report.kind, "flight_pipeline");
        assert_eq!(report.separated_from, "demo_bench_3d");
        assert!(report.dry);
        assert!(!report.approved_on_legion);
        assert!(report.legion_p95_ms.is_none());
        assert!(report.cpu_percent.is_none() && report.gpu_percent.is_none());
        assert!(report.ui_samples > 0);
        assert!(report.duration_measured_s < 2.0);
        assert_eq!(report.stages.onnx, "not_measured");
        assert_eq!(report.stages.emit, "not_measured");
        assert_eq!(report.stages.pip, "measured_scale");
        let json = report.to_json();
        assert!(json.contains("\"approved_on_legion\":false"));
        assert!(json.contains("\"legion_p95_ms\":null"));
        assert!(!json.contains("gpu_render"));
        assert!(json.contains("COMETA_BENCH_FLIGHTS=600"));
        assert!(report.pending.iter().any(|line| line.contains("Legion")));
    }
}
