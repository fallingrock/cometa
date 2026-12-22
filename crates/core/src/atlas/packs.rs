//! User-requested regional extracts of Protomaps daily OpenStreetMap archives.
//! Read only the directory and selected byte ranges. Browsing never contacts a tile service.
use crate::transfer::{self, Transfer, NETWORK};
use futures::{stream, StreamExt, TryStreamExt};
use pmtiles::{
    Compression, Directory, Header, PmTilesReader, PmTilesWriter, TileCoord, TileId, TileType,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering::Relaxed;
use std::time::Duration;

pub const WORLD: f64 = 2. * std::f64::consts::PI * super::R;
pub const ATTRIBUTION: &str = "© OpenStreetMap contributors · Protomaps";
const INDEX: &str = "https://build-metadata.protomaps.dev/builds.json";
const PLANET_SIZE: std::ops::Range<u64> = 16_384..1_000_000_000_000;
const INVALID: &str = "El servidor no devolvió un mapa válido";
const LARGE: &str = "Zona demasiado grande. Acerca el mapa o reduce el detalle.";
const MAX_TILES: usize = 75_000;
const MAX_DOWNLOAD: u64 = 2_000_000_000;
const BUFFER: u64 = 4 * 1024 * 1024;
type Result<T> = std::result::Result<T, String>;
fn error(e: impl ToString) -> String {
    e.to_string()
}

/// Web Mercator metres in west, south, east, north order.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub struct Area(pub [f64; 4]);
impl Area {
    pub fn from_view([x, y]: super::Point, width: f64, height: f64) -> Self {
        Self(
            [
                x - width * 0.5,
                y - height * 0.5,
                x + width * 0.5,
                y + height * 0.5,
            ]
            .map(|n| n.clamp(-WORLD / 2., WORLD / 2.)),
        )
    }
    pub fn gps(w: f64, s: f64, e: f64, n: f64) -> Self {
        let [w, s] = super::project([s, w]);
        let [e, n] = super::project([n, e]);
        Self([w, s, e, n])
    }
    pub fn center(self) -> super::Point {
        let [w, s, e, n] = self.0;
        [(w + e) / 2., (s + n) / 2.]
    }
    pub fn fit(self, aspect: f64) -> f64 {
        let [w, s, e, n] = self.0;
        (e - w).max((n - s) * aspect) * 1.06
    }
    pub fn overlaps(self, other: Self) -> bool {
        let [w, s, e, n] = self.0;
        let [a, b, c, d] = other.0;
        w < c && s < d && a < e && b < n
    }
    pub(super) fn valid(self) -> bool {
        let [w, s, e, n] = self.0;
        w < e && s < n && self.0.iter().all(|n| n.abs() <= WORLD / 2. + 1.)
    }
    pub(super) fn grid(self, z: u8) -> [u32; 4] {
        let [w, s, e, n] = self.0;
        let size = (1u32 << z) as f64;
        [w, -n, e, -s].map(|f| ((f / WORLD + 0.5) * size).clamp(0., size - 1.) as u32)
    }
}

/// A contiguous mainland and Balearic selection plus separate extents for
/// the Canaries and the two autonomous cities. No ocean-sized bounding box.
pub fn spain() -> Vec<Area> {
    vec![
        Area::gps(-9.45, 35.9, 3.37, 43.91),
        Area::gps(1.05, 38.52, 4.42, 40.16),
        Area::gps(-18.22, 27.56, -13.31, 29.45),
        Area::gps(-5.41, 35.85, -5.24, 35.95),
        Area::gps(-3., 35.16, -2.88, 35.34),
    ]
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Selection {
    pub spain: bool,
    pub areas: Vec<Area>,
    pub zoom: u8,
}
impl Selection {
    pub fn country(zoom: u8) -> Self {
        Self {
            spain: true,
            areas: spain(),
            zoom,
        }
    }
    pub fn view(area: Area, zoom: u8) -> Self {
        Self {
            spain: false,
            areas: vec![area],
            zoom,
        }
    }
    // Platform math libraries differ by a few nanometres when projecting
    // the same latitude. Accept that rounding only on import, then use the
    // local preset for tile selection, equality and update detection.
    fn normalize_stored(&mut self) -> bool {
        if self.spain {
            let expected = spain();
            if self.areas.len() != expected.len()
                || !self.areas.iter().zip(&expected).all(|(stored, local)| {
                    stored
                        .0
                        .iter()
                        .zip(local.0)
                        .all(|(a, b)| (a - b).abs() <= 1e-6)
                })
            {
                return false;
            }
            self.areas = expected;
        }
        self.valid()
    }

    fn valid(&self) -> bool {
        (4..=15).contains(&self.zoom)
            && if self.spain {
                self.areas == spain()
            } else {
                self.areas.len() == 1 && self.areas[0].valid()
            }
    }
    fn ids(&self) -> Result<BTreeSet<u64>> {
        if !self.valid() {
            return Err(INVALID.into());
        }
        let mut ids = BTreeSet::new();
        for z in 0..=self.zoom {
            for a in &self.areas {
                let [x0, y0, x1, y1] = a.grid(z);
                if u64::from(x1 - x0 + 1) * u64::from(y1 - y0 + 1) > MAX_TILES as u64 {
                    return Err(LARGE.into());
                }
                for y in y0..=y1 {
                    for x in x0..=x1 {
                        ids.insert(TileId::from(TileCoord::new(z, x, y).map_err(error)?).value());
                        if ids.len() > MAX_TILES {
                            return Err(LARGE.into());
                        }
                    }
                }
            }
        }
        Ok(ids)
    }
    pub fn label(&self) -> String {
        let [lat, lon] = super::unproject(self.areas[0].center());
        format!("{lat:.4}, {lon:.4}")
    }
    fn filename(&self) -> String {
        let slug = if self.spain {
            "es".to_string()
        } else {
            crate::update::sha256_hex(&serde_json::to_vec(&self.areas).unwrap_or_default())[..18]
                .into()
        };
        format!("cometa-{slug}-z{}.pmtiles", self.zoom)
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
struct Record {
    selection: Selection,
    date: String,
    attribution: String,
}
#[derive(Debug, Clone)]
pub struct Pack {
    pub path: PathBuf,
    pub selection: Selection,
    pub date: String,
    pub size: u64,
}
impl Pack {
    fn read(path: &Path) -> Option<Self> {
        let file = path.symlink_metadata().ok()?;
        if !file.is_file() || file.len() > MAX_DOWNLOAD + 10_000_000 {
            return None;
        }
        let reader = PmTilesReader::new_with_path(path).ok()?;
        let header = reader.get_header();
        if header.tile_type != TileType::Mvt || header.metadata_length() > 64_000 {
            return None;
        }
        let mut record: Record = serde_json::from_str(&reader.get_metadata().ok()?).ok()?;
        if !record.selection.normalize_stored()
            || record.selection.zoom != header.max_zoom
            || !date_ok(&record.date)
        {
            return None;
        }
        Some(Self {
            path: path.into(),
            selection: record.selection,
            date: record.date,
            size: file.len(),
        })
    }
    /// One vector tile, inflated. The archive is only open while it is read:
    /// on Windows an open file cannot be replaced by a newer map.
    pub fn tile(&self, z: u8, x: u32, y: u32) -> Option<Vec<u8>> {
        let coord = TileCoord::new(z, x, y).ok()?;
        let reader = PmTilesReader::new_with_path(&self.path).ok()?;
        inflate(&reader.get_tile(coord).ok()??).ok()
    }
    pub fn remove(&self, dir: &Path) -> Result<()> {
        if self.path != dir.join(self.selection.filename()) {
            return Err(INVALID.into());
        }
        std::fs::remove_file(&self.path).map_err(error)
    }
}
pub fn list(dir: &Path) -> Vec<Pack> {
    let mut list = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|f| {
            let p = f.path();
            if p.extension()?.to_str()? != "pmtiles"
                || !f.file_name().to_str()?.starts_with("cometa-")
            {
                return None;
            }
            let pack = Pack::read(&p)?;
            (dir.join(pack.selection.filename()) == p).then_some(pack)
        })
        .collect::<Vec<_>>();
    list.sort_by(|a, b| {
        b.selection
            .zoom
            .cmp(&a.selection.zoom)
            .then(b.date.cmp(&a.date))
            .then(a.path.cmp(&b.path))
    });
    list
}
fn date_ok(date: &str) -> bool {
    date.len() == 8
        && date.bytes().all(|b| b.is_ascii_digit())
        && chrono::NaiveDate::parse_from_str(date, "%Y%m%d").is_ok()
}
#[derive(Deserialize)]
struct Build {
    key: String,
    size: u64,
    version: String,
}
impl Build {
    fn date(&self) -> Option<&str> {
        self.key.strip_suffix(".pmtiles").filter(|d| {
            date_ok(d) && self.version.starts_with("4.") && PLANET_SIZE.contains(&self.size)
        })
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
struct Range {
    off: u64,
    len: u64,
}
impl Range {
    fn end(self) -> u64 {
        self.off + self.len
    }
    fn checked(base: u64, length: u64, rel: u64, len: u64, total: u64) -> Result<Self> {
        if len == 0
            || len > BUFFER
            || rel.checked_add(len).is_none_or(|end| end > length)
            || base.checked_add(length).is_none_or(|end| end > total)
        {
            return Err(INVALID.into());
        }
        Ok(Self {
            off: base + rel,
            len,
        })
    }
}
fn groups(parts: impl Iterator<Item = Range>) -> Vec<Range> {
    let mut result: Vec<Range> = vec![];
    for r in parts.collect::<BTreeSet<_>>() {
        if let Some(last) = result.last_mut() {
            if r.off <= last.end() + 32_768 && r.end() - last.off <= BUFFER {
                last.len = last.len.max(r.end() - last.off);
                continue;
            }
        }
        result.push(r);
    }
    result
}

struct Archive {
    client: reqwest::Client,
    date: String,
    size: u64,
}
fn archive_url(date: &str) -> String {
    format!("https://build.protomaps.com/{date}.pmtiles")
}
fn probe_size(content_range: &str) -> Result<u64> {
    content_range
        .strip_prefix("bytes 0-16383/")
        .filter(|s| s.bytes().all(|c| c.is_ascii_digit()))
        .and_then(|n| n.parse().ok())
        .filter(|n| PLANET_SIZE.contains(n))
        .ok_or_else(|| INVALID.into())
}
fn check_basemap(metadata: &[u8]) -> Result<()> {
    #[derive(Deserialize)]
    struct Metadata {
        name: String,
        version: String,
    }
    let m: Metadata = serde_json::from_slice(metadata).map_err(|_| INVALID)?;
    if m.name != "Protomaps Basemap" || !m.version.starts_with("4.") {
        return Err(INVALID.into());
    }
    Ok(())
}
impl Archive {
    async fn latest() -> Result<(Self, Vec<u8>)> {
        let client = transfer::client()?;
        match Self::indexed(client.clone()).await {
            Ok(archive) => {
                let bytes = archive.read(Range { off: 0, len: 16384 }).await?;
                Ok((archive, bytes))
            }
            Err(e) if e == NETWORK => Self::daily(client).await,
            Err(e) => Err(e),
        }
    }
    async fn indexed(client: reqwest::Client) -> Result<Self> {
        let response = client
            .get(INDEX)
            .timeout(Duration::from_secs(6))
            .send()
            .await
            .map_err(|_| NETWORK)?;
        if response.status().is_server_error() {
            return Err(NETWORK.into());
        }
        let data = transfer::limited(response, 2_000_000).await?;
        let builds: Vec<Build> = serde_json::from_slice(&data).map_err(|_| INVALID)?;
        let (date, size) = builds
            .iter()
            .filter_map(|b| Some((b.date()?, b.size)))
            .max()
            .ok_or(INVALID)?;
        Ok(Self {
            client,
            date: date.into(),
            size,
        })
    }
    // The metadata host can be offline while the daily archives are reachable.
    // Probe only the initial directory, never a full planet. Today's build may
    // still be in progress. Only a missing file warrants trying an older date.
    async fn daily(client: reqwest::Client) -> Result<(Self, Vec<u8>)> {
        let today = chrono::Utc::now().date_naive();
        for days in 0..3 {
            let date = (today - chrono::Days::new(days))
                .format("%Y%m%d")
                .to_string();
            let response = client
                .get(archive_url(&date))
                .header("Range", "bytes=0-16383")
                .header("Accept-Encoding", "identity")
                .send()
                .await
                .map_err(|_| NETWORK)?;
            match response.status().as_u16() {
                404 => continue,
                206 => (),
                200 => return Err(INVALID.into()),
                status => return Err(format!("HTTP {status}")),
            }
            let size = probe_size(
                response
                    .headers()
                    .get("content-range")
                    .and_then(|v| v.to_str().ok())
                    .ok_or(INVALID)?,
            )?;
            let bytes = transfer::limited(response, 16_384).await?;
            if bytes.len() != 16_384 {
                return Err(INVALID.into());
            }
            // Validate the same basemap major version as the index would.
            let h = Header::try_from_bytes(bytes[..127].to_vec().into()).map_err(|_| INVALID)?;
            if h.internal_compression() != Compression::Gzip || h.metadata_length() > 64_000 {
                return Err(INVALID.into());
            }
            let range = Range::checked(
                h.metadata_offset(),
                h.metadata_length(),
                0,
                h.metadata_length(),
                size,
            )?;
            let archive = Self { client, date, size };
            check_basemap(&inflate(&archive.read(range).await?)?)?;
            return Ok((archive, bytes));
        }
        Err(NETWORK.into())
    }
    async fn read(&self, r: Range) -> Result<Vec<u8>> {
        let url = archive_url(&self.date);
        let last = r.end() - 1;
        let expected = format!("bytes {}-{last}/{}", r.off, self.size);
        for attempt in 0..=2 {
            let response = self
                .client
                .get(&url)
                .header("Range", format!("bytes={}-{last}", r.off))
                .header("Accept-Encoding", "identity")
                .send()
                .await;
            match response {
                Ok(res)
                    if res.status() == 206
                        && res
                            .headers()
                            .get("content-range")
                            .is_some_and(|v| v == expected.as_str()) =>
                {
                    if let Ok(bytes) = transfer::limited(res, r.len as usize).await {
                        if bytes.len() == r.len as usize {
                            return Ok(bytes);
                        }
                    }
                }
                Ok(res) if res.status().as_u16() == 408 || res.status().as_u16() == 429 => {
                    // Transient throttling: fall through and retry the range.
                }
                Ok(res) if !res.status().is_server_error() => return Err(INVALID.into()),
                _ => {}
            }
            if attempt < 2 {
                tokio::time::sleep(Duration::from_millis(450 * (attempt + 1))).await;
            }
        }
        Err(NETWORK.into())
    }
}
pub(super) fn inflate(bytes: &[u8]) -> Result<Vec<u8>> {
    const LIMIT: u64 = 12 * 1024 * 1024;
    let mut output = vec![];
    flate2::read::GzDecoder::new(bytes)
        .take(LIMIT + 1)
        .read_to_end(&mut output)
        .map_err(|_| INVALID)?;
    if output.len() as u64 > LIMIT {
        return Err(INVALID.into());
    }
    Ok(output)
}
fn directory(bytes: &[u8]) -> Result<Directory> {
    Directory::try_from(bytes::Bytes::from(inflate(bytes)?)).map_err(|_| INVALID.into())
}

pub struct Plan {
    archive: Archive,
    pub selection: Selection,
    pub bytes: u64,
    pub stored: u64,
    tiles: BTreeMap<u64, Range>,
    chunks: Vec<Range>,
}
impl Plan {
    pub fn date(&self) -> &str {
        &self.archive.date
    }
    pub fn count(&self) -> usize {
        self.tiles.len()
    }
    pub fn space(&self) -> u64 {
        self.bytes + self.stored + 4_000_000
    }
    /// Peak space needed in `dir`: on an update the previous pack stays on
    /// disk alongside the scratch download until the new pack replaces it.
    pub fn space_in(&self, dir: &Path) -> u64 {
        let previous = std::fs::metadata(dir.join(self.selection.filename()))
            .map(|m| m.len())
            .unwrap_or(0);
        self.space() + previous
    }
    pub fn available(&self, dir: &Path) -> Option<u64> {
        dir.ancestors().find_map(|p| fs2::available_space(p).ok())
    }
    /// Read only the index and directories first, so the UI can show the
    /// size of this exact extract before requesting a single tile.
    pub async fn prepare(selection: Selection, progress: &Transfer) -> Result<Self> {
        let ids = selection.ids()?;
        progress
            .run(async {
                let (archive, bytes) = Archive::latest().await?;
                let h =
                    Header::try_from_bytes(bytes[..127].to_vec().into()).map_err(|_| INVALID)?;
                if h.tile_type != TileType::Mvt
                    || h.internal_compression() != Compression::Gzip
                    || h.tile_compression != Compression::Gzip
                    || h.max_zoom < selection.zoom
                    || h.root_offset() != 127
                    || h.root_length() > 16384 - 127
                {
                    return Err(INVALID.into());
                }
                let root = directory(&bytes[127..127 + h.root_length() as usize])?;
                let mut leaves = BTreeMap::<Range, Vec<TileId>>::new();
                let mut tiles = BTreeMap::new();
                let data = |r: &pmtiles::DirEntry| {
                    Range::checked(
                        h.data_offset(),
                        h.data_length(),
                        r.offset(),
                        u64::from(r.length()),
                        archive.size,
                    )
                };
                for raw in ids {
                    let id = TileId::new(raw).map_err(error)?;
                    let Some(entry) = root.find_tile_id(id) else {
                        continue;
                    };
                    if entry.is_leaf() {
                        let r = Range::checked(
                            h.leaf_offset(),
                            h.leaf_length(),
                            entry.offset(),
                            u64::from(entry.length()),
                            archive.size,
                        )?;
                        leaves.entry(r).or_default().push(id);
                    } else {
                        tiles.insert(raw, data(entry)?);
                    }
                }
                let ranges = groups(leaves.keys().copied());
                if ranges.iter().map(|r| r.len).sum::<u64>() > 32_000_000 {
                    return Err(LARGE.into());
                }
                let remote = &archive;
                let mut reads = stream::iter(ranges)
                    .map(|r| async move { Ok::<_, String>((r, remote.read(r).await?)) })
                    .buffered(3);
                while let Some((r, bytes)) = reads.try_next().await? {
                    for (offset, requested) in leaves
                        .range(Range { off: r.off, len: 0 }..)
                        .take_while(|(k, _)| k.off < r.end())
                    {
                        let start = (offset.off - r.off) as usize;
                        let leaf = directory(
                            bytes
                                .get(start..start + offset.len as usize)
                                .ok_or(INVALID)?,
                        )?;
                        for &id in requested {
                            if let Some(entry) = leaf.find_tile_id(id) {
                                if entry.is_leaf() {
                                    return Err(INVALID.into());
                                }
                                tiles.insert(id.value(), data(entry)?);
                            }
                        }
                    }
                }
                drop(reads);
                if tiles.is_empty() {
                    return Err("Sin cartografía en esta zona".into());
                }
                let chunks = groups(tiles.values().copied());
                let bytes = chunks.iter().map(|r| r.len).sum();
                let stored = tiles
                    .values()
                    .copied()
                    .collect::<BTreeSet<_>>()
                    .iter()
                    .map(|r| r.len)
                    .sum();
                if bytes > MAX_DOWNLOAD || chunks.len() > 2600 {
                    return Err(LARGE.into());
                }
                Ok(Self {
                    archive,
                    selection,
                    tiles,
                    chunks,
                    bytes,
                    stored,
                })
            })
            .await
    }

    pub async fn download(&self, dir: &Path, progress: &Transfer) -> Result<Pack> {
        progress.check()?;
        std::fs::create_dir_all(dir).map_err(error)?;
        if self.available(dir).is_some_and(|n| n < self.space_in(dir)) {
            return Err("Espacio insuficiente".into());
        }
        progress.total.store(self.bytes, Relaxed);
        let mut scratch = tempfile::tempfile_in(dir).map_err(error)?;
        let mut offsets = BTreeMap::new();
        progress
            .run(async {
                let mut reads = stream::iter(self.chunks.iter().copied())
                    .map(|r| async move { Ok::<_, String>((r, self.archive.read(r).await?)) })
                    .buffered(3);
                let mut pos = 0;
                while let Some((r, bytes)) = reads.try_next().await? {
                    scratch.write_all(&bytes).map_err(error)?;
                    offsets.insert(r.off, (pos, r.end()));
                    pos += r.len;
                    progress.received.store(pos, Relaxed);
                }
                Ok(())
            })
            .await?;
        progress.check()?;
        let meta = Record {
            selection: self.selection.clone(),
            date: self.date().into(),
            attribution: ATTRIBUTION.into(),
        };
        let mut tmp = tempfile::NamedTempFile::new_in(dir).map_err(error)?;
        let [mut w, mut s, mut e, mut n] = self.selection.areas[0].0;
        for Area([a, b, c, d]) in self.selection.areas.iter().copied() {
            w = w.min(a);
            s = s.min(b);
            e = e.max(c);
            n = n.max(d);
        }
        let [s, w] = super::unproject([w, s]);
        let [n, e] = super::unproject([e, n]);
        let mut out = PmTilesWriter::new(TileType::Mvt)
            .precompressed(Compression::Gzip)
            .bounds(w, s, e, n)
            .center((w + e) / 2., (s + n) / 2.)
            .center_zoom(5.min(self.selection.zoom))
            .min_zoom(0)
            .max_zoom(self.selection.zoom)
            .metadata(serde_json::to_string(&meta).map_err(error)?)
            .create(tmp.as_file_mut())
            .map_err(error)?;
        let mut buf = vec![];
        for (&id, part) in &self.tiles {
            progress.check()?;
            let (&start, &(pos, end)) = offsets.range(..=part.off).next_back().ok_or(INVALID)?;
            if part.end() > end {
                return Err(INVALID.into());
            }
            scratch
                .seek(SeekFrom::Start(pos + part.off - start))
                .map_err(error)?;
            buf.resize(part.len as usize, 0);
            scratch.read_exact(&mut buf).map_err(error)?;
            // Reject truncated gzip streams (including CRC mismatches) before publication.
            let decoded = inflate(&buf)?;
            fast_mvt::MvtLazyReader::new(&decoded).map_err(|_| INVALID)?;
            out.add_tile(TileId::new(id).map_err(error)?.into(), &buf)
                .map_err(error)?;
        }
        out.finalize().map_err(error)?;
        tmp.as_file().sync_all().map_err(error)?;
        // Close the write handle first: on Windows the PMTiles reader opens with
        // read/delete sharing only and fails while it is open. Dropping still deletes it.
        let tmp = tmp.into_temp_path();
        let mut pack = Pack::read(&tmp).ok_or(INVALID)?;
        progress.check()?;
        pack.path = dir.join(self.selection.filename());
        tmp.persist(&pack.path).map_err(error)?;
        Ok(pack)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn daily_archive_requires_an_exact_bounded_range() {
        assert_eq!(
            probe_size("bytes 0-16383/140476832858").unwrap(),
            140476832858
        );
        for v in [
            "bytes 1-16384/30000",
            "bytes 0-127/30000",
            "bytes 0-16383/*",
            "bytes 0-16383/+20000",
            "bytes 0-16383/16383",
            "bytes 0-16383/1000000000000",
        ] {
            assert!(probe_size(v).is_err(), "{v}");
        }
    }
    #[test]
    fn daily_archive_checks_the_basemap_version_without_an_index() {
        assert!(check_basemap(br#"{"name":"Protomaps Basemap","version":"4.15.2"}"#).is_ok());
        for invalid in [
            r#"{"name":"Other","version":"4.15.2"}"#,
            r#"{"name":"Protomaps Basemap","version":"5.0.0"}"#,
            r#"{"name":"Protomaps Basemap"}"#,
            "not json",
        ] {
            assert!(check_basemap(invalid.as_bytes()).is_err());
        }
    }
    #[test]
    fn spain_pack_from_another_platform_recovers_exact_local_bounds() {
        let local = Selection::country(10);
        for north in [5_451_525.023_131_51, 5_451_525.023_131_511] {
            let mut saved = local.clone();
            saved.areas[0].0[3] = north;
            saved.areas[2].0[1] += 1.4e-9;
            assert!(saved.normalize_stored());
            assert_eq!(saved, local);
        }
        for invalid in [0.001, f64::NAN, f64::INFINITY] {
            let mut saved = local.clone();
            saved.areas[0].0[3] += invalid;
            assert!(!saved.normalize_stored());
        }
        let mut incomplete = local.clone();
        incomplete.areas.pop();
        assert!(!incomplete.normalize_stored());
        let mut custom = Selection::view(local.areas[0], 14);
        custom.areas[0].0[3] += 2e-9;
        let untouched = custom.clone();
        assert!(custom.normalize_stored());
        assert_eq!(custom, untouched);
    }

    #[test]
    fn spain_covers_islands_mainland_and_autonomous_cities() {
        let ids = Selection::country(10).ids().unwrap();
        for [y, x] in [
            [40.42, -3.7],
            [28.69, -17.78],
            [39.88, 4.30],
            [35.29, -2.94],
            [35.89, -5.32],
            [43.39, -8.4],
        ] {
            let [x, y, _, _] = Area::from_view(super::super::project([y, x]), 1., 1.).grid(10);
            assert!(ids.contains(&TileId::from(TileCoord::new(10, x, y).unwrap()).value()));
        }
        assert!(Selection::view(Area::from_view([0., 0.], WORLD, WORLD), 15)
            .ids()
            .is_err());
        assert!(Selection::view(Area::from_view([0., 0.], WORLD, WORLD), 6)
            .ids()
            .is_ok());
    }
    #[test]
    fn reject_invalid_ranges_and_paths() {
        assert!(!date_ok("../demo1"));
        assert!(!date_ok("20250229"));
        assert!(Range::checked(1, 56, u64::MAX, 12, 10000).is_err());
        assert!(Range::checked(1, 56, 1, 56, 10000).is_err());
        let r = Range { off: 100, len: 10 };
        assert_eq!(
            groups([r, r, Range { off: 111, len: 12 }].into_iter()),
            [Range { off: 100, len: 23 }]
        );
    }
    #[test]
    #[ignore = "explicit network extract for Spain and Tokyo"]
    fn real_extract() {
        let dir = PathBuf::from(std::env::var_os("COMETA_PACK_TEST").unwrap());
        assert!(dir.ends_with("pack-test"));
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            for selection in [
                Selection::view(Area::gps(139.70, 35.66, 139.79, 35.72), 14),
                Selection::country(10),
            ] {
                let progress = Transfer::default();
                let plan = Plan::prepare(selection.clone(), &progress)
                    .await
                    .expect("index");
                println!(
                    "{} z{} {} tiles, {} requests, {} bytes, {} stored",
                    plan.date(),
                    selection.zoom,
                    plan.count(),
                    plan.chunks.len(),
                    plan.bytes,
                    plan.stored
                );
                let pack = plan.download(&dir, &progress).await.expect("extract");
                assert!(list(&dir).iter().any(|p| p.selection == selection));
                assert_eq!(progress.progress(), (plan.bytes, plan.bytes));
                let local = PmTilesReader::new_with_path(&pack.path).unwrap();
                for a in selection.areas {
                    let [x, y, _, _] = Area::from_view(a.center(), 1., 1.).grid(selection.zoom);
                    let coord = TileCoord::new(selection.zoom, x, y).unwrap();
                    let bytes = local.get_tile(coord).unwrap().unwrap();
                    assert!(fast_mvt::MvtReaderRef::new(&inflate(&bytes).unwrap()).is_ok());
                }
            }
        });
    }
}
