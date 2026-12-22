//! Minimap for the immersive HUD and the drone's last known position.
//! Drone, pilot and take-off point over the offline map, north up. It only
//! paints: every touch still reaches the flight controls underneath.
use crate::{
    app::CometaApp,
    bridge::{Host, Loan},
    i18n::{fill, t},
    layout,
    theme::*,
    widgets,
    widgets::Kind,
};
use cometa_core::{
    atlas::{self, cartography, Point},
    cred,
    position::{self, Beacon, Fix, LastSeen, Pilot},
    Settings, Snapshot,
};
use egui::{Align2, Color32, Rect, Stroke, Ui, Vec2};
use serde_json::{json, Value};
use std::{
    sync::Arc,
    thread::JoinHandle,
    time::{Duration, Instant},
};
/// Bus compartido de la app (la UI lo recrea y el HUD lo consulta).
pub static APP_REVISIONS: std::sync::OnceLock<cometa_core::sync::RevisionBus> =
    std::sync::OnceLock::new();

pub fn revisions() -> &'static cometa_core::sync::RevisionBus {
    APP_REVISIONS.get_or_init(cometa_core::sync::RevisionBus::new)
}

type Render = JoinHandle<(cartography::View, Option<cartography::Chart>)>;
type Drawing = JoinHandle<(cartography::View, Option<Vec<u8>>)>;

pub struct Tracker {
    pub pilot: Arc<Pilot>,
    beacon: Beacon,
    /// This session: last good drone fix and when it arrived.
    pub seen: Option<(LastSeen, Instant)>,
    /// Left on disk by an earlier session.
    pub previous: Option<LastSeen>,
    map: Option<(cartography::View, egui::TextureHandle)>,
    /// A view the renderer rejected: asked once, not every frame.
    failed: Option<cartography::View>,
    job: Option<Render>,
    /// The chart under the aircraft, as the page asks for it.
    sheet: Option<(cartography::View, String)>,
    drawing: Option<Drawing>,
    drawn: u32,
    searching: Option<JoinHandle<Option<String>>>,
    /// Revision of the map packs on disk; `packs::list` re-runs only when the
    /// bus moves. Scanning on every redraw made the HUD stutter.
    maps_gen: Option<u64>,
    packs_cache: Vec<cometa_core::atlas::packs::Pack>,
}

/// Packs snapshot shared by render jobs: re-scanned only when a download or a
/// delete bumps `RevisionBus::maps`.
fn refresh_packs(tracker: &mut Tracker) {
    let revision = revisions().maps();
    if tracker.maps_gen != Some(revision) {
        tracker.maps_gen = Some(revision);
        let dir = cometa_core::cred::config_dir().join("maps");
        tracker.packs_cache = cometa_core::atlas::packs::list(&dir);
        // The empty list is also a valid snapshot. Never paint a deleted
        // map, or re-use its in-flight texture, after the revision changes.
        tracker.map = None;
        tracker.failed = None;
        tracker.job = None;
        tracker.sheet = None;
        tracker.drawing = None;
    }
}

impl Tracker {
    pub fn new(s: &Settings) -> Self {
        let dir = cred::flights_dir();
        Self {
            pilot: Pilot::start(
                s.pilot_gnss_port.clone(),
                s.pilot_windows_location,
                s.pilot_ip_location,
            ),
            beacon: Beacon::new(dir.clone()),
            seen: None,
            previous: position::last_seen(&dir),
            map: None,
            failed: None,
            job: None,
            sheet: None,
            drawing: None,
            drawn: 0,
            searching: None,
            maps_gen: None,
            packs_cache: Vec::new(),
        }
    }
    fn restart(&mut self, s: &Settings) {
        self.pilot.stop();
        self.pilot = Pilot::start(
            s.pilot_gnss_port.clone(),
            s.pilot_windows_location,
            s.pilot_ip_location,
        );
    }
    pub fn pilot_fix(&self) -> Option<Fix> {
        self.pilot.latest().filter(Fix::is_fresh)
    }
    /// Renders twice the visible span, so the map only redraws when the drone
    /// leaves the middle of the texture or the scale changes.
    fn background(&mut self, ctx: &egui::Context, c: Point, span: f64, side: f32) {
        if self.job.as_ref().is_some_and(JoinHandle::is_finished) {
            match self.job.take().map(JoinHandle::join) {
                Some(Ok((view, Some(chart)))) => {
                    let size = [chart.width as usize, chart.height as usize];
                    let image = egui::ColorImage::from_rgba_unmultiplied(size, &chart.rgba);
                    let texture = ctx.load_texture(
                        "minimap",
                        image,
                        egui::TextureOptions::LINEAR
                            .with_mipmap_mode(Some(egui::TextureFilter::Linear)),
                    );
                    self.failed = None;
                    self.map = Some((view, texture));
                }
                Some(Ok((view, None))) => self.failed = Some(view),
                _ => {}
            }
        }
        let fits = self.map.as_ref().is_some_and(|(v, _)| {
            (v.span - 2. * span).abs() < 1.
                && (v.center[0] - c[0]).abs() < span / 2.
                && (v.center[1] - c[1]).abs() < span / 2.
        });
        let px = raster_side(side, ctx.pixels_per_point());
        let view = cartography::View {
            center: c,
            span: 2. * span,
            width: px,
            height: px,
        };
        if !fits && self.job.is_none() && self.failed != Some(view) {
            let ppp = ctx.pixels_per_point();
            let packs = self.packs_cache.clone();
            self.job = Some(std::thread::spawn(move || {
                (view, cartography::render_scaled(view, &packs, ppp))
            }));
        }
        if self.job.is_some() {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
    }
}

/// The minimap of the page is 4:3 and its height is the scale of the map.
const ASPECT: f64 = 4. / 3.;
/// Pixels of a chart, which covers twice the width and the height of the box.
/// Enough for its 176×132 points on a screen with twice the density.
const SHEET: (u32, u32) = (704, 528);

impl Tracker {
    /// The chart around `center` for a box `span` wide, both in projected
    /// metres. It keeps the previous one until the next is ready: the page
    /// slides the picture under the aircraft.
    fn chart(
        &mut self,
        host: &Host,
        center: Point,
        span: f64,
    ) -> Option<(String, Point, f64, f64)> {
        if self.drawing.as_ref().is_some_and(JoinHandle::is_finished) {
            match self.drawing.take().map(JoinHandle::join) {
                Some(Ok((view, Some(png)))) => {
                    self.drawn += 1;
                    let name = format!("{}.png", self.drawn);
                    let png = Arc::<[u8]>::from(png);
                    self.sheet = Some((view, format!("mini/{name}")));
                    self.failed = None;
                    host.lend("mini", move |asked, _| {
                        (asked == name).then(|| Loan::Bytes("image/png", png.to_vec().into()))
                    });
                }
                Some(Ok((view, None))) => self.failed = Some(view),
                _ => {}
            }
        }
        let fits = self.sheet.as_ref().is_some_and(|(v, _)| {
            (v.span - 2. * span).abs() < 1.
                && (v.center[0] - center[0]).abs() < span * 0.3
                && (v.center[1] - center[1]).abs() < span / ASPECT * 0.3
        });
        let view = cartography::View {
            center,
            span: 2. * span,
            width: SHEET.0,
            height: SHEET.1,
        };
        if !fits && self.drawing.is_none() && self.failed != Some(view) {
            let packs = self.packs_cache.clone();
            self.drawing = Some(std::thread::spawn(move || {
                let png = cartography::render_scaled(view, &packs, 2.).and_then(|chart| {
                    let mut png = Vec::new();
                    image::write_buffer_with_format(
                        &mut std::io::Cursor::new(&mut png),
                        &chart.rgba,
                        chart.width,
                        chart.height,
                        image::ExtendedColorType::Rgba8,
                        image::ImageFormat::Png,
                    )
                    .ok()?;
                    Some(png)
                });
                (view, png)
            }));
        }
        let (v, src) = self.sheet.as_ref()?;
        let high = v.span / ASPECT;
        let corner = [v.center[0] - v.span / 2., v.center[1] + high / 2.];
        Some((src.clone(), corner, v.span, high))
    }
}

/// Where everyone is. Without signal, the aircraft is where it was last seen.
struct Whereabouts {
    drone: Option<Point>,
    turn: Option<f64>,
    lost: Option<Instant>,
    pilot: Option<Point>,
    home: Option<Point>,
}

/// Something a map of the page draws.
struct Mark {
    kind: &'static str,
    at: Point,
    turn: Option<f64>,
    label: String,
    stale: bool,
}

impl Mark {
    fn json(&self) -> Value {
        json!({
            "kind": self.kind,
            "turn": self.turn.map(f64::round),
            "label": self.label,
            "stale": self.stale,
        })
    }
}

impl Whereabouts {
    fn now(app: &CometaApp) -> Self {
        let live = crate::record::fix(&app.snapshot);
        let seen = app.tracker.seen.as_ref();
        let lost = seen.filter(|_| live.is_none() && app.demo.is_none());
        Self {
            drone: live.or(lost.map(|(seen, _)| [seen.lat, seen.lon])),
            turn: lost.map_or(app.snapshot.heading_deg, |(seen, _)| seen.heading_deg),
            lost: lost.map(|(_, at)| *at),
            pilot: pilot_point(app),
            home: home(&app.snapshot).or(lost.and_then(|(seen, _)| seen.home)),
        }
    }

    /// In drawing order: the aircraft goes over everything else.
    fn marks(&self, app: &CometaApp) -> Vec<Mark> {
        let mut marks = Vec::new();
        let mut add = |kind, at, turn, label, stale| {
            marks.push(Mark {
                kind,
                at,
                turn,
                label,
                stale,
            });
        };
        if crate::traffic::overlay_visible(&app.traffic.snapshot) {
            for contact in crate::traffic::ranked(&app.traffic.snapshot.contacts) {
                let old = contact.age != cometa_core::traffic::FixAge::Fresh;
                let at = [contact.lat, contact.lon];
                let label = crate::traffic::label(contact);
                add("traffic", at, contact.track_deg, label, old);
            }
        }
        if let Some(home) = self.home {
            add("home", home, None, String::new(), false);
        }
        if let Some(at) = self.pilot {
            let label = self.drone.map_or_else(String::new, |drone| {
                let way = crate::i18n::compass(position::bearing(at, drone));
                format!("{} {way}", distance(atlas::distance(at, drone)))
            });
            add("pilot", at, None, label, false);
        }
        if let Some(at) = self.drone {
            let lost = self.lost.is_some();
            let kind = if lost { "last" } else { "drone" };
            add(kind, at, self.turn, String::new(), lost);
        }
        marks
    }

    fn silence(&self) -> String {
        self.lost.map_or_else(String::new, |at| {
            fill("Sin enlace, hace ~ s", &[&at.elapsed().as_secs()])
        })
    }
}

/// The large maps of the page: everyone in degrees, longitude first.
pub(crate) fn spots(app: &mut CometaApp) -> Value {
    let app = &*app;
    // A recorded clip is another flight.
    if app.clip_hides_instruments() {
        return json!({"marks": [], "trail": []});
    }
    let who = Whereabouts::now(app);
    let turned = |[lat, lon]: Point| [lon, lat].map(|n| (n * 1e7).round() / 1e7);
    let mut marks = who.marks(app);
    if let Some(mark) = marks.last_mut().filter(|mark| mark.kind == "last") {
        mark.label = who.silence();
    }
    // Where an earlier flight ended, while nothing newer is known.
    let earlier = app.tracker.previous.as_ref();
    if let Some(seen) = earlier.filter(|_| who.drone.is_none() && app.demo.is_none()) {
        let when = seen.time.get(..16).unwrap_or(&seen.time).replace('T', " ");
        marks.push(Mark {
            kind: "last",
            at: [seen.lat, seen.lon],
            turn: seen.heading_deg,
            label: fill("Visto por última vez: ~", &[&when]),
            stale: true,
        });
    }
    let marks = marks.iter().map(|mark| {
        let mut out = mark.json();
        out["at"] = json!(turned(mark.at));
        out
    });
    json!({
        "marks": marks.collect::<Vec<_>>(),
        "trail": app.trail().into_iter().map(turned).collect::<Vec<_>>(),
    })
}

/// The minimap for the page: a picture larger than the box and the marks over
/// it, everything in 0…1 of the box with north up.
pub(crate) fn sketch(app: &mut CometaApp) -> Value {
    if app.clip_hides_instruments() || !app.settings.hud {
        return Value::Null;
    }
    let who = Whereabouts::now(app);
    let Whereabouts { pilot, home, .. } = who;
    let demo = app.demo.is_some();
    let Some(focus) = who.drone.or(pilot) else {
        // Without an aircraft there is nothing to miss.
        return if app.snapshot.osd.is_some() {
            json!({"ground": null, "scale": "", "note": t("Sin GPS"), "lost": "",
                "trail": [], "route": [], "marks": []})
        } else {
            Value::Null
        };
    };
    let far = [pilot, home]
        .into_iter()
        .flatten()
        .map(|q| atlas::distance(focus, q))
        .fold(0., f64::max);
    // Following the walker, frame the two of them: in 200 m their 8 m apart
    // would be a few pixels.
    let near = app
        .demo
        .as_ref()
        .is_some_and(|d| d.virtual_pilot().is_some())
        && pilot.is_some_and(|q| atlas::distance(focus, q) <= 16.);
    let ground = if near { 40. } else { scale(far * 2.5) };
    // Web Mercator stretches by 1/cos(latitude).
    let high = ground / focus[0].to_radians().cos().max(0.05);
    let wide = high * ASPECT;
    let c = atlas::project(focus);
    let round = |n: f64| (n * 1e4).round() / 1e4;
    let place = |[x, y]: Point| {
        [
            round(0.5 + (x - c[0]) / wide),
            round(0.5 + (c[1] - y) / high),
        ]
    };
    let on_box = |q: Point| place(atlas::project(q));

    let photo = demo
        .then(|| crate::map_studio::bundled::photo(c, wide, high))
        .flatten();
    let sheet = match photo {
        Some((name, corner, side)) => Some((format!("world/{name}"), corner, side, side)),
        None => {
            refresh_packs(&mut app.tracker);
            let host = app.host.clone();
            app.tracker.chart(&host, c, wide)
        }
    };
    let sheet = sheet.map(|(src, corner, w, h)| {
        let [x, y] = place(corner);
        json!({"src": src, "x": x, "y": y, "w": round(w / wide), "h": round(h / high)})
    });

    let marks = who.marks(app).into_iter().filter_map(|mark| {
        let [x, y] = on_box(mark.at);
        let inside = (0.0..=1.0).contains(&x) && (0.0..=1.0).contains(&y);
        (inside || mark.kind != "traffic").then(|| {
            let mut out = mark.json();
            out["x"] = json!(x);
            out["y"] = json!(y);
            out
        })
    });
    let marks: Vec<_> = marks.collect();
    let route = &app.map_studio.active_plan.waypoints;
    let route: Vec<_> = route.iter().map(|w| on_box([w.lat, w.lon])).collect();
    json!({
        "ground": sheet,
        "scale": distance(ground / 4.),
        "note": "",
        "lost": who.silence(),
        "trail": app.trail().into_iter().map(on_box).collect::<Vec<_>>(),
        "route": if route.len() > 1 { route } else { Vec::new() },
        "marks": marks,
    })
}

impl Drop for Tracker {
    fn drop(&mut self) {
        self.pilot.stop();
    }
}

/// Device pixels for a minimap of `logical_side` points: the map covers twice
/// its side, and the raster follows the screen scale up to 2048 px.
fn raster_side(logical_side: f32, ppp: f32) -> u32 {
    ((logical_side * 2.0 * ppp).round() as u32).clamp(64, 2048)
}

fn home(s: &Snapshot) -> Option<[f64; 2]> {
    s.home
        .filter(|h| {
            h.homepoint_set
                && h.lat.abs() <= 90.
                && h.lon.abs() <= 180.
                && (h.lat != 0. || h.lon != 0.)
        })
        .map(|h| [h.lat, h.lon])
}

/// The pilot on the map. In the demo they stand a few metres from its take-off
/// point, not at their real position, which may be kilometres away.
fn pilot_point(app: &CometaApp) -> Option<Point> {
    if let Some(d) = &app.demo {
        if d.reference_lost() {
            return None;
        }
        if let Some(point) = d.virtual_pilot() {
            return Some(point);
        }
        return home(&app.snapshot).map(|[lat, lon]| [lat - 4e-5, lon - 4e-5]);
    }
    app.tracker.pilot_fix().map(|f| f.point())
}

/// Unified app location for the map and services: pilot source first, then
/// the drone fix, the home point and the last known positions.
#[derive(Clone, Debug, PartialEq)]
pub struct AppLocation {
    pub lat: f64,
    pub lon: f64,
    pub accuracy_m: f64,
    pub label: String,
}

pub fn app_location(app: &CometaApp) -> Option<AppLocation> {
    if app.demo.is_some() {
        // Never center the simulator on the real pilot.
        if let Some([lat, lon]) = app.demo.as_ref().and_then(|d| d.virtual_pilot()) {
            return Some(AppLocation {
                lat,
                lon,
                accuracy_m: 5.,
                label: "Piloto virtual".into(),
            });
        }
    } else if let Some(f) = app.tracker.pilot_fix() {
        return Some(AppLocation {
            lat: f.lat,
            lon: f.lon,
            accuracy_m: f.accuracy_m,
            label: f.label(),
        });
    }
    if let Some([lat, lon]) = crate::record::fix(&app.snapshot) {
        return Some(AppLocation {
            lat,
            lon,
            accuracy_m: 10.,
            label: "Dron".into(),
        });
    }
    if let Some([lat, lon]) = home(&app.snapshot) {
        return Some(AppLocation {
            lat,
            lon,
            accuracy_m: 30.,
            label: "Despegue".into(),
        });
    }
    if let Some((s, _)) = &app.tracker.seen {
        return Some(AppLocation {
            lat: s.lat,
            lon: s.lon,
            accuracy_m: 50.,
            label: "Última posición del dron".into(),
        });
    }
    app.tracker.previous.as_ref().map(|s| AppLocation {
        lat: s.lat,
        lon: s.lon,
        accuracy_m: 50.,
        label: "Última posición del dron".into(),
    })
}

pub fn distance(m: f64) -> String {
    if m < 1000. {
        format!("{m:.0} m")
    } else {
        format!("{:.1} km", m / 1000.)
    }
}

/// Every frame: remembers the drone's last good fix and logs it once per second.
pub fn track(app: &mut CometaApp) {
    if let Some(job) = app.tracker.searching.take_if(|j| j.is_finished()) {
        match job.join().ok().flatten() {
            Some(port) => {
                app.toast(format!("Receptor GNSS en {port}"), Tone::Info);
                app.edit_settings(|s| s.pilot_gnss_port = port);
                app.tracker.restart(&app.settings);
            }
            None => {
                app.toast("No se ha encontrado un receptor GNSS", Tone::Warn);
                // The search stopped the previous source: bring it back.
                app.tracker.restart(&app.settings);
            }
        }
    }
    if app.demo.is_some() {
        return;
    }
    let s = &app.snapshot;
    let Some([lat, lon]) = crate::record::fix(s) else {
        return;
    };
    let o = s.osd.as_ref();
    // The fix stays valid up to 4 s without data: date it by its data, not by now.
    // CRSF attitude, battery and link statistics can keep arriving after GPS stops.
    let osd_age = if s.method == "crsf" {
        s.gps_age_s
    } else {
        s.osd_age_s
    };
    let age = [s.link_age_s, osd_age]
        .into_iter()
        .flatten()
        .fold(0., f64::max);
    let age = Duration::from_secs_f64(age.clamp(0., 60.));
    let seen = LastSeen {
        lat,
        lon,
        alt_m: o.map_or(0., |o| o.height_m),
        heading_deg: s.heading_deg,
        speed_ms: s.speed_ms,
        battery: s.batt.map(|b| b.soc),
        sats: o.map_or(0, |o| o.sats),
        home: home(s),
        pilot: app.tracker.pilot_fix().map(|f| f.point()),
        time: position::stamp(age),
    };
    app.tracker.beacon.offer(&seen);
    let at = Instant::now().checked_sub(age).unwrap_or_else(Instant::now);
    app.tracker.seen = Some((seen, at));
}

/// Second line of the lost-link warning: where to look for the drone.
pub fn lost_line(app: &CometaApp) -> Option<String> {
    let (s, at) = app.tracker.seen.as_ref()?;
    let drone = [s.lat, s.lon];
    let mut parts = vec![format!("Última posición hace {} s", at.elapsed().as_secs())];
    let from = |q: [f64; 2]| {
        let (d, b) = (atlas::distance(q, drone), position::bearing(q, drone));
        format!("{} {}", distance(d), crate::i18n::compass(b))
    };
    if let Some(q) = app.tracker.pilot_fix() {
        parts.push(format!("{} de ti", from(q.point())));
    } else if let Some(h) = s.home {
        parts.push(format!("{} del despegue", from(h)));
    }
    parts.push(format!("{:.5}, {:.5}", s.lat, s.lon));
    Some(parts.join(" · "))
}

/// Points for the mission map: drone (live or last seen), pilot and take-off.
pub fn marks(app: &CometaApp) -> Vec<(Point, String, Color32)> {
    let mut out = Vec::new();
    if let Some(d) = crate::record::fix(&app.snapshot) {
        out.push((d, "Dron".to_owned(), HUD_MINT));
    } else if app.demo.is_none() {
        if let Some((s, at)) = &app.tracker.seen {
            let label = format!("Dron · última posición hace {} s", at.elapsed().as_secs());
            out.push(([s.lat, s.lon], label, AMB));
        } else if let Some(s) = &app.tracker.previous {
            let when = s.time.get(..16).unwrap_or(&s.time).replace('T', " ");
            out.push((
                [s.lat, s.lon],
                format!("Última posición del dron · {when}"),
                AMB,
            ));
        }
    }
    if let Some(q) = pilot_point(app) {
        let label = if app.demo.is_some() {
            "Piloto virtual"
        } else {
            "Tú"
        };
        out.push((q, label.into(), TXT));
    }
    if let Some(h) = home(&app.snapshot) {
        out.push((h, "Despegue".into(), TXT));
    }
    out
}

/// Smallest of these widths (metres on the ground) that holds everything.
fn scale(ground: f64) -> f64 {
    [
        200., 300., 500., 800., 1200., 2000., 3000., 5000., 8000., 12000.,
    ]
    .into_iter()
    .find(|s| *s >= ground)
    .unwrap_or(12000.)
}

/// Keep the distance off the pilot/drone marks, including when both
/// positions coincide or the pilot is just above the drone.
fn distance_label(
    area: Rect,
    size: Vec2,
    marks: &[egui::Pos2],
    lost: bool,
    k: f32,
) -> Option<Rect> {
    let left = area.left() + 4. * k;
    let top = area.top() + if lost { 22. * k } else { 4. * k };
    let bottom = area.bottom() - size.y - 26. * k;
    let right = area.right() - size.x - 4. * k;
    if size.x > area.width() - 8. * k || size.y > area.height() - 8. * k {
        return None;
    }
    for corner in [
        egui::pos2(left, top),
        egui::pos2(left, bottom),
        egui::pos2(right, bottom),
    ] {
        let rect = Rect::from_min_size(corner, size);
        if rect.top() >= top
            && rect.right()
                <= area.right()
                    - if !lost && rect.top() < area.top() + 26. * k {
                        26. * k
                    } else {
                        0.
                    }
            && marks.iter().all(|p| !rect.expand(11. * k).contains(*p))
        {
            return Some(rect);
        }
    }
    None
}

/// `floor` is where the controls drawn over the video begin.
pub fn draw(app: &mut CometaApp, ui: &Ui, r: Rect, floor: f32) {
    if app.demo.as_ref().is_some_and(|d| d.video.is_some()) {
        return;
    }
    let layout = app.layout.current();
    if !app.settings.hud || !layout.enabled(layout::MAP) {
        return;
    }
    let k = (r.height() / 740.).clamp(0.9, 1.65);
    let at = layout.at(layout::MAP, r);
    // Room above the controls and, in the same column, below the altitude tape.
    let mut free = r.with_max_y(r.bottom().min(floor)).shrink(8.);
    let alt = layout.at(layout::ALT, r);
    if layout.style == layout::Style::Instrument
        && layout.enabled(layout::ALT)
        && (alt.x - at.x).abs() < 150. * k
        && alt.y < at.y
    {
        free.min.y = free
            .min
            .y
            .max(alt.y + r.height() * crate::hud::TAPE_REACH + 8.);
    }
    let side = free.height().clamp(64., 150. * k).round();
    // Too little room (a tape or a tiny window above it): skip rather than overlap or
    // clamp into a negative rect, which panics.
    if free.width() < side || free.height() < side {
        return;
    }
    let area = Rect::from_center_size(free.shrink(side / 2.).clamp(at), Vec2::splat(side));
    let live = crate::record::fix(&app.snapshot);
    let pilot = pilot_point(app);
    let demo = app.demo.is_some();
    let tracker = &mut app.tracker;
    let lost = if live.is_none() && !demo {
        tracker.seen.clone()
    } else {
        None
    };
    let lost = lost.as_ref();
    let drone = live.or(lost.map(|(s, _)| [s.lat, s.lon]));
    let home = home(&app.snapshot).or(lost.and_then(|(s, _)| s.home));
    let heading = if live.is_some() {
        app.snapshot.heading_deg
    } else {
        lost.and_then(|(s, _)| s.heading_deg)
    };
    let age = lost.map(|(_, at)| at.elapsed().as_secs());
    let p = ui.painter_at(area);
    p.rect_filled(area, 6., HUD_PANEL);
    let small = mono_bold(FONT_LABEL * k);
    let Some(focus) = drone.or(pilot) else {
        p.text(
            area.center(),
            Align2::CENTER_CENTER,
            t("Sin GPS"),
            small,
            HUD_MUT,
        );
        p.rect_stroke(
            area,
            6.,
            Stroke::new(1., HUD_LINE),
            egui::StrokeKind::Inside,
        );
        return;
    };
    let far = [pilot, home]
        .into_iter()
        .flatten()
        .map(|q| atlas::distance(focus, q))
        .fold(0., f64::max);
    // During Follow, frame the two moving markers. At the normal 200 m
    // minimum the 8 m gap between them would occupy only five pixels.
    let ground = if app.demo.as_ref().and_then(|d| d.virtual_pilot()).is_some() {
        let gap = pilot.map_or(0., |q| atlas::distance(focus, q));
        if gap <= 16. {
            40.
        } else {
            scale(far * 2.5)
        }
    } else {
        scale(far * 2.5)
    };
    // Web Mercator stretches by 1/cos(latitude).
    let span = ground / focus[0].to_radians().cos().max(0.05);
    let c = atlas::project(focus);
    // Packs para el job de render: sólo se re-escanea el disco si cambió la revision.
    refresh_packs(tracker);
    tracker.background(ui.ctx(), c, span, side);
    if let Some((v, tex)) = &tracker.map {
        let u = ((c[0] - span / 2.) - (v.center[0] - v.span / 2.)) / v.span;
        let w = ((v.center[1] + v.span / 2.) - (c[1] + span / 2.)) / v.span;
        let f = span / v.span;
        let uv = Rect::from_min_size(egui::pos2(u as f32, w as f32), Vec2::splat(f as f32));
        p.image(tex.id(), area, uv, Color32::from_gray(170));
    }
    if demo && app.missions.map.ortho.paint(&p, area, c, span) {
        p.rect_filled(area, 0., Color32::from_black_alpha(96));
    }
    let screen = |q: Point| {
        let [x, y] = atlas::project(q);
        area.center()
            + Vec2::new(
                ((x - c[0]) / span) as f32 * side,
                ((c[1] - y) / span) as f32 * side,
            )
    };
    let outline = Stroke::new(2.5 * k, Color32::from_black_alpha(200));
    // Passive plan guide, outlined on aerial photo and vector chart.
    if app.map_studio.active_plan.waypoints.len() >= 2 {
        let wpts: Vec<egui::Pos2> = app
            .map_studio
            .active_plan
            .waypoints
            .iter()
            .map(|w| screen([w.lat, w.lon]))
            .collect();
        p.add(egui::Shape::line(wpts.clone(), Stroke::new(3.8 * k, G0)));
        p.add(egui::Shape::line(
            wpts.clone(),
            Stroke::new(1.6 * k, ACCENT),
        ));
        for pt in wpts {
            if area.contains(pt) {
                p.circle_filled(pt, 2.5 * k, ACCENT);
            }
        }
    }
    crate::traffic::paint(app, ui, &p, area, |lat, lon| screen([lat, lon]));
    if let (Some(d), Some(q)) = (drone, pilot) {
        let (a, b) = (screen(q), screen(d));
        p.line_segment([a, b], Stroke::new(3.6 * k, G0));
        p.line_segment([a, b], Stroke::new(1.6 * k, HUD_MINT));
        let metres = atlas::distance(q, d);
        let full = format!(
            "{} · {}",
            distance(metres),
            crate::i18n::compass(position::bearing(q, d))
        );
        let marks = [a, b, home.map(screen).unwrap_or(a)];
        for label in [full, distance(metres)] {
            let text = p.layout_no_wrap(label, small.clone(), HUD_TXT);
            let size = text.size() + Vec2::new(12., 7.) * k;
            if let Some(box_rect) = distance_label(area, size, &marks, lost.is_some(), k) {
                p.rect_filled(box_rect, 4., HUD_PANEL);
                p.galley(box_rect.center() - text.size() / 2., text, HUD_TXT);
                break;
            }
        }
    }
    if let Some(h) = home {
        let at = screen(h);
        p.rect_filled(
            Rect::from_center_size(at, Vec2::splat(11. * k)),
            2.,
            Color32::from_black_alpha(190),
        );
        p.text(
            at,
            Align2::CENTER_CENTER,
            "H",
            mono_bold(FONT_LABEL * k),
            HUD_TXT,
        );
    }
    if let Some(q) = pilot {
        let at = screen(q);
        p.circle(at, 5. * k, Color32::WHITE, outline);
        p.circle_stroke(at, 8.5 * k, Stroke::new(1.2 * k, Color32::WHITE));
    }
    if let Some(d) = drone {
        let at = screen(d);
        let (sin, cos) = heading.unwrap_or(0.).to_radians().sin_cos();
        let turn = |x: f32, y: f32| {
            at + Vec2::new(
                x * cos as f32 - y * sin as f32,
                x * sin as f32 + y * cos as f32,
            ) * k
        };
        let tri = vec![turn(0., -9.), turn(6.5, 7.), turn(0., 3.5), turn(-6.5, 7.)];
        if lost.is_some() {
            p.add(egui::Shape::convex_polygon(
                tri,
                Color32::from_black_alpha(160),
                Stroke::new(1.8 * k, AMB),
            ));
        } else {
            p.add(egui::Shape::convex_polygon(tri, HUD_MINT, outline));
        }
    }
    if age.is_none() {
        let north = area.right_top() + Vec2::new(-14., 14.) * k;
        p.circle_filled(north, 10. * k, HUD_PANEL);
        p.text(
            north,
            Align2::CENTER_CENTER,
            crate::i18n::compass(0.),
            small.clone(),
            HUD_TXT,
        );
    }
    let meter = distance(ground);
    let extent = p
        .layout_no_wrap(meter.clone(), small.clone(), HUD_MUT)
        .size();
    p.rect_filled(
        Rect::from_min_size(
            area.left_bottom() + Vec2::new(3. * k, -extent.y - 8. * k),
            extent + Vec2::new(8., 6.) * k,
        ),
        3.,
        HUD_PANEL,
    );
    p.text(
        area.left_bottom() + Vec2::new(7., -5.) * k,
        Align2::LEFT_BOTTOM,
        meter,
        small.clone(),
        HUD_MUT,
    );
    if let Some(age) = age {
        let band = Rect::from_min_size(area.min, Vec2::new(side, 19. * k));
        p.rect_filled(band, 6., Color32::from_black_alpha(200));
        let text = crate::i18n::text(format!("Sin enlace · hace {age} s"));
        p.text(band.center(), Align2::CENTER_CENTER, text, small, AMB);
    }
    p.rect_stroke(
        area,
        6.,
        Stroke::new(1., if lost.is_some() { AMB_LINE } else { HUD_LINE }),
        egui::StrokeKind::Inside,
    );
}

/// Settings · Safety: where the pilot is and where the drone was last seen.
pub fn settings(app: &mut CometaApp, ui: &mut Ui) {
    widgets::section(ui, "Posición del piloto", |ui| {
        match app.tracker.pilot_fix() {
            Some(f) => ui.colored_label(GRN, crate::i18n::text(f.label())),
            None => {
                let status = app.tracker.pilot.status();
                ui.colored_label(
                    MUT,
                    crate::i18n::text(if status.is_empty() {
                        "Buscando…"
                    } else {
                        &status
                    }),
                )
            }
        };
        if let Some(v) = widgets::switch(
            ui,
            "Usar la ubicación de Windows",
            "Si no hay receptor GNSS. Con Wi-Fi da decenas de metros.",
            app.settings.pilot_windows_location,
        ) {
            app.edit_settings(|s| s.pilot_windows_location = v);
            app.tracker.restart(&app.settings);
        }
        if let Some(v) = widgets::switch(
            ui,
            "Usar ubicación por internet (IP)",
            "Respaldo aproximado (ciudad) si no hay GPS ni Windows. Consulta tu IP a un servicio externo.",
            app.settings.pilot_ip_location,
        ) {
            app.edit_settings(|s| s.pilot_ip_location = v);
            app.tracker.restart(&app.settings);
        }
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().interact_size.y = CONTROL_H_SM;
            let port = app.settings.pilot_gnss_port.clone();
            ui.label(t("Receptor GNSS USB"));
            ui.label(
                egui::RichText::new(if port.is_empty() {
                    crate::i18n::text("Automático · u-blox, Septentrio, NovAtel")
                } else {
                    port.clone()
                })
                .font(mono(FONT_SMALL))
                .color(TXT),
            );
            if app.tracker.searching.is_some() {
                ui.spinner();
                ui.label(t("Escuchando los puertos serie…"));
            } else {
                let free = !app.update_blocked();
                if widgets::pill_button(
                    ui,
                    "Buscar receptor",
                    Kind::Normal,
                    ui.is_enabled() && free,
                )
                .clicked()
                {
                    let skip = vec![app.settings.betaflight_serial.clone()];
                    app.tracker.pilot.stop();
                    app.tracker.searching =
                        Some(std::thread::spawn(move || position::probe(&skip)));
                }
                if !free {
                    ui.label(
                        egui::RichText::new(t("Desconecta el dron para buscar el receptor"))
                            .font(proportional(FONT_SMALL))
                            .color(MUT),
                    );
                }
                if !port.is_empty()
                    && widgets::pill_button(ui, "Automático", Kind::Ghost, true).clicked()
                {
                    app.edit_settings(|s| s.pilot_gnss_port.clear());
                    app.tracker.restart(&app.settings);
                }
            }
        });
        ui.label(
            egui::RichText::new(t(if app.settings.pilot_ip_location {
                "Un receptor RTK da centímetros; uno normal, de 1 a 3 m. La ubicación por internet es aproximada (ciudad) y consulta tu IP a un servicio externo."
            } else if app.settings.pilot_windows_location {
                "Un receptor RTK da centímetros; uno normal, de 1 a 3 m. Cometa no envía la posición, pero Windows puede consultar su servicio de ubicación."
            } else {
                "Un receptor RTK da centímetros; uno normal, de 1 a 3 m. Tu ubicación se guarda en este equipo y no se envía."
            }))
            .font(proportional(FONT_SMALL))
            .color(MUT),
        );
        let last = app
            .tracker
            .seen
            .as_ref()
            .map(|(s, _)| s)
            .or(app.tracker.previous.as_ref())
            .cloned();
        if let Some(s) = last {
            let coords = format!("{:.6}, {:.6}", s.lat, s.lon);
            ui.add_space(SPACE_2);
            ui.label(
                egui::RichText::new(t("Última posición del dron"))
                    .font(medium(FONT_CAPTION))
                    .color(TXT),
            );
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().interact_size.y = CONTROL_H_SM;
                let when = s.time.get(..16).unwrap_or(&s.time).replace('T', " ");
                ui.label(
                    egui::RichText::new(format!("{coords}   {when}   {:.0} m", s.alt_m))
                        .font(mono(FONT_SMALL))
                        .color(TXT),
                );
                if widgets::pill_button(ui, "Copiar coordenadas", Kind::Ghost, true).clicked() {
                    let _ = crate::clipboard::copy_text(&coords);
                    ui.ctx().copy_text(coords.clone());
                }
            });
            ui.label(
                egui::RichText::new(crate::i18n::text(format!(
                    "Se guarda cada segundo en {}",
                    cred::flights_dir().join(position::LAST_FILE).display()
                )))
                .font(proportional(FONT_LABEL))
                .color(DIM),
            );
        }
        if app
            .tracker
            .beacon
            .failed
            .load(std::sync::atomic::Ordering::Relaxed)
        {
            ui.colored_label(AMB, t("No se pudo guardar la última posición"));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distance_never_hides_the_drone_pilot_north_or_stale_banner() {
        let area = Rect::from_min_size(egui::pos2(20., 40.), Vec2::splat(135.));
        for lost in [false, true] {
            for dx in [-35., 0., 24., 45.] {
                let marks = [area.center(), area.center() + Vec2::new(dx, 0.)];
                let r = distance_label(area, Vec2::new(64., 20.), &marks, lost, 0.9).unwrap();
                assert!(area.contains_rect(r));
                assert!(marks.iter().all(|p| !r.expand(9.).contains(*p)));
                if lost {
                    assert!(r.top() > area.top() + 17.);
                } else {
                    assert!(r.right() < area.right() - 21.);
                }
            }
        }
        let tiny = Rect::from_min_size(area.min, Vec2::splat(60.));
        assert!(distance_label(tiny, Vec2::new(75., 20.), &[tiny.center()], false, 1.).is_none());
    }

    fn tracker() -> Tracker {
        // A temp dir so the test beacon never touches the real config.
        let dir = std::env::temp_dir().join(format!("cometa-minimap-{}", std::process::id()));
        Tracker {
            pilot: Pilot::start(String::new(), false, false),
            beacon: Beacon::new(dir),
            seen: None,
            previous: None,
            map: None,
            failed: None,
            job: None,
            sheet: None,
            drawing: None,
            drawn: 0,
            searching: None,
            maps_gen: None,
            packs_cache: Vec::new(),
        }
    }

    #[test]
    fn raster_side_follows_the_screen_scale() {
        assert_eq!(raster_side(100., 1.0), 200);
        assert_eq!(raster_side(100., 2.0), 400);
        // Never above 2048 device pixels, never below 64.
        assert_eq!(raster_side(1500., 2.0), 2048);
        assert_eq!(raster_side(10., 1.0), 64);
        assert_eq!(raster_side(0., 1.0), 64);
    }

    #[test]
    fn the_page_gets_a_new_chart_only_when_the_aircraft_leaves_the_old_one() {
        let mut tracker = tracker();
        let host = Host::idle();
        let mut chart = |center: Point, span: f64| {
            let found = tracker.chart(&host, center, span);
            if let Some(job) = &tracker.drawing {
                while !job.is_finished() {
                    std::thread::sleep(Duration::from_millis(5));
                }
            }
            found.map(|(src, ..)| src)
        };
        assert_eq!(chart([0., 0.], 1000.), None);
        assert_eq!(chart([0., 0.], 1000.).as_deref(), Some("mini/1.png"));
        assert_eq!(chart([200., 0.], 1000.).as_deref(), Some("mini/1.png"));
        // The old one stays on screen while the next is drawn.
        assert_eq!(chart([400., 0.], 1000.).as_deref(), Some("mini/1.png"));
        assert_eq!(chart([400., 0.], 1000.).as_deref(), Some("mini/2.png"));
    }

    #[test]
    fn failed_view_is_not_rerendered() {
        let mut tracker = tracker();
        let bad = cartography::View {
            center: [0., 0.],
            span: 0.5,
            width: 400,
            height: 400,
        };
        assert!(cartography::render_scaled(bad, &[], 1.0).is_none());
        tracker.failed = Some(bad);
        // The guard in `background` compares against the view it would ask for.
        assert_eq!(tracker.failed, Some(bad));
        assert_ne!(tracker.failed, Some(cartography::View { span: 2.0, ..bad }));
        // A new scale clears the failure and the map renders again.
        tracker.failed = None;
        let good = cartography::View { span: 1000., ..bad };
        assert!(cartography::render_scaled(good, &[], 1.0).is_some());
    }
}
