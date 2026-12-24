//! The vision models: what there is, what is on this computer and how fast it runs here.
use super::*;
use crate::bridge::{slice, Answer, Args, Loan, Zone, DONE};
use crate::i18n::{t, text};
use crate::models::{self, Input, Kind, Library, TRIAL_SAMPLES};
use cometa_core::detect::{
    self,
    gpu::{self, Gpu},
    library::{self, Weight},
    Discovered,
};
use serde_json::{json, Value};

pub(crate) const ZONE: Zone = Zone {
    open,
    slices: &[slice("models", 200, catalogue)],
    command,
    #[cfg(test)]
    scenes,
};

const BLOCKED: &str = "Desconecta el dron antes de cambiar archivos.";

/// The example pictures and the pictures of the trials.
fn open(app: &CometaApp) {
    let pictures = app.library.pictures.clone();
    app.host.lend("model", move |address, _| {
        if let Some(id) = address.strip_prefix("trial/") {
            let jpeg = lock(&pictures).get(id)?.clone();
            return Some(Loan::Bytes("image/jpeg", jpeg.into()));
        }
        let id = library::SOURCES.iter().find(|one| **one == address)?;
        let example = models::has_example(id).then(|| models::example(id))?;
        Some(Loan::Bytes("image/jpeg", example.into()))
    });
}

/// Files do not change under a connected aircraft; the simulator is another thing.
pub(super) fn blocked(app: &CometaApp) -> bool {
    app.demo.is_none() && app.update_blocked()
}

/// Its name in plain words, what it is for and what it is not for.
fn about(id: &str) -> (&'static str, &'static str, &'static str) {
    match id {
        "yolo26n-coco" => (
            "Fauna y entorno",
            "Personas, animales y vehículos en el vídeo en color. El primero que conviene probar.",
            "No dice qué especie es. Con cámara térmica no sirve.",
        ),
        "megadetector-mit" => (
            "Fauna y entorno",
            "Animales, personas y vehículos. Nace para fotos de cámaras trampa.",
            "No dice qué especie es. Desde muy alto puede no verlos.",
        ),
        "rfdetr-medium" => (
            "Fauna y entorno",
            "Animales, personas y vehículos, con un modelo más grande.",
            "Va más lento. Mide la velocidad antes de volar.",
        ),
        "wildlife-na" => (
            "Fauna norteamericana",
            "26 clases de fauna de Norteamérica.",
            "Fuera de Norteamérica puede poner nombres equivocados.",
        ),
        "yolo26m-bambi" => (
            "Fauna en térmica",
            "Animales en la imagen de una cámara térmica.",
            "Solo térmica. No se descarga: hay que importar el archivo.",
        ),
        "forest-fire" => (
            "Fuego y humo",
            "Humo y llamas en el vídeo en color.",
            "Nubes o niebla pueden engañarlo. No sustituye a un sistema contra incendios.",
        ),
        "forest-smoke" => (
            "Humo forestal",
            "Columnas de humo en el monte.",
            "Solo humo, no llamas. Tarda más en confirmar.",
        ),
        "forest-smoke-nano" => (
            "Humo forestal",
            "Humo, con un modelo pequeño.",
            "Solo humo. Puede dibujar cajas donde no lo hay.",
        ),
        "thermal-fire" => (
            "Fuego térmico",
            "Fuego en la imagen de una cámara térmica.",
            "Solo térmica. No tiene imagen de ejemplo.",
        ),
        "forest-crowns" => (
            "Copas y verdor",
            "Copas de árbol vistas desde arriba, con su verdor.",
            "Las copas son candidatas sin revisar y el verdor cambia con la luz.",
        ),
        "tree-photo" => (
            "Especies de árboles",
            "La especie de un árbol en una foto de cerca.",
            "No analiza vídeo y siempre propone algo. Licencia no comercial.",
        ),
        "bird-photo" => (
            "Aves europeas",
            "El ave de una foto de cerca, entre 50 especies europeas.",
            "No analiza vídeo y siempre propone algo. Centra el ave en la foto.",
        ),
        _ => ("Modelo propio", "", ""),
    }
}

/// The themes the list can be filtered by.
fn topics(model: &Discovered) -> Vec<&'static str> {
    let spec = &model.spec;
    if spec.task == detect::Task::Classify {
        return vec![if spec.id == "bird-photo" {
            "fauna"
        } else {
            "plants"
        }];
    }
    let has = |names: &[&str]| {
        spec.classes
            .iter()
            .any(|class| names.iter().any(|name| class.eq_ignore_ascii_case(name)))
    };
    let mut out = Vec::new();
    if has(&["persona", "person"]) {
        out.push("people");
    }
    if has(&["fuego", "fire", "humo", "smoke"]) {
        out.push("fire");
    }
    if has(&["copa"]) {
        out.push("plants");
    }
    if has(&["animal"]) || out.is_empty() {
        out.push("fauna");
    }
    out
}

fn health(library: &Library, model: &Discovered) -> &'static str {
    use detect::manifest::Availability as A;
    let id = &model.spec.id;
    let bad_file = library
        .installed
        .iter()
        .any(|i| i.weight.id == id && i.availability.as_ref().is_some_and(|a| !a.is_available()));
    match model.available {
        _ if bad_file => "damaged",
        A::BadHash { .. } | A::BadSize { .. } => "damaged",
        A::Available => "ready",
        _ => "missing",
    }
}

fn speed(library: &Library, id: &str) -> Option<Value> {
    let trial = library.results.get(id)?.as_ref().ok()?;
    let m = &trial.measurement;
    let provider = m.provider.replace("ExecutionProvider", "");
    let provider = if cfg!(windows) && provider == "CPU" {
        "DirectML → CPU".into()
    } else {
        provider
    };
    Some(json!({
        "profile": models::profile(m),
        "p95": m.p95_ms.round(),
        "ms": m.ms.round(),
        "fps": (10_000. / m.ms.max(0.001)).round() / 10.,
        "late": m.over_deadline,
        "samples": m.samples,
        "provider": provider,
        "clip": trial.video,
    }))
}

fn outcome(library: &Library, model: &Discovered) -> Value {
    let id = &model.spec.id;
    let trial = match library.results.get(id) {
        None => return Value::Null,
        Some(Err(why)) => return json!({"error": crate::app::vision::plain(why)}),
        Some(Ok(trial)) => trial,
    };
    let m = &trial.measurement;
    let part = |v: f64| (v * 1e4).round() / 1e4;
    let boxes: Vec<Value> = trial
        .boxes
        .iter()
        .map(|found| {
            let [x1, y1, x2, y2] = found.area;
            json!({
                "x": part(x1),
                "y": part(y1),
                "w": part(x2 - x1),
                "h": part(y2 - y1),
                "label": format!("{} {:.0} %", crate::i18n::named(&found.label), found.conf * 100.),
            })
        })
        .collect();
    let top: Vec<Value> = m
        .predictions
        .iter()
        .map(|(name, value)| {
            let name = t(name).replace("___", " · ").replace('_', " ");
            json!({"label": name, "percent": (value * 1000.).round() / 10.})
        })
        .collect();
    let green = m.greenness.iter().flatten().copied().reduce(f64::min);
    json!({
        "picture": format!("model/trial/{id}?{}", library.revision),
        "boxes": boxes,
        "top": top,
        "green": green.map(|g| (g * 10.).round() / 10.),
    })
}

fn weights(library: &Library, model: &Discovered) -> Vec<Value> {
    let id = &model.spec.id;
    models::weights_of(id)
        .into_iter()
        .map(|w| {
            let have = library.installed.iter().find(|i| i.weight == w);
            let damaged =
                have.is_some_and(|i| i.availability.as_ref().is_some_and(|a| !a.is_available()));
            json!({
                "key": w.key,
                "name": w.name,
                "size": have.map_or(w.bytes, |i| i.bytes),
                "installed": have.is_some(),
                "active": have.is_some_and(|i| i.active),
                "damaged": damaged,
                "update": have.is_some_and(|i| i.active) && w.update_available(&model.spec),
                // Only worth a line when it is a warning.
                "advice": library.capacity.map(|c| c.advice(w))
                    .filter(|advice| !advice.starts_with("Recomendado"))
                    .map(t),
            })
        })
        .collect()
}

fn card(app: &CometaApp, model: &Discovered) -> Value {
    let library = &app.library;
    let id = &model.spec.id;
    let (title, good, bad) = about(id);
    let publisher = library::source(id);
    let classes = model.spec.classes.iter();
    let classes: Vec<&str> = classes.map(|c| crate::i18n::named(c)).collect();
    json!({
        "id": id,
        "name": t(&model.spec.display_name),
        "title": t(title),
        "good": t(good),
        "bad": t(bad),
        "video": model.spec.task == detect::Task::Detect,
        "classes": classes.iter().take(8).collect::<Vec<_>>(),
        "more": classes.len().saturating_sub(8),
        "license": t(model.spec.license.as_deref().unwrap_or("sin licencia")),
        "publisher": publisher.map(|w| w.publisher()),
        "file": publisher.is_none().then(|| model.spec.file.clone()),
        "size": model.spec.size_bytes,
        "state": health(library, model),
        "inUse": models::selected(app).contains(id),
        "watching": app.settings.detect && models::active(app).contains(id),
        "example": models::has_example(id).then(|| publisher.map(|_| format!("model/{id}"))),
        "result": outcome(library, model),
        "speed": speed(library, id),
        "weights": weights(library, model),
    })
}

/// The job under way, with how far it has got.
fn work(library: &Library) -> Value {
    if let Some((id, done)) = library.measuring() {
        return json!({
            "kind": "measure",
            "id": id,
            "value": done as f64 / TRIAL_SAMPLES as f64,
            "done": done,
            "of": TRIAL_SAMPLES,
            "cancel": true,
        });
    }
    let part = |done: u64, of: u64| (of > 0).then(|| (done as f64 / of as f64 * 1e3).round() / 1e3);
    let (kind, id, done, of, cancel) = match library.job() {
        None => return Value::Null,
        Some(Kind::Download(w)) => {
            let (done, of) = library.transfer.progress();
            ("download", w.id.to_owned(), done, of, true)
        }
        Some(Kind::Verify(id, check)) => {
            let done = check.read.load(std::sync::atomic::Ordering::Relaxed);
            // Read, the catalogue is loaded again: that part has no measure.
            let of = if done < check.total { check.total } else { 0 };
            ("verify", id.clone(), done, of, true)
        }
        Some(Kind::Import) => ("import", String::new(), 0, 0, false),
        Some(Kind::Files(w)) => ("files", w.id.to_owned(), 0, 0, false),
        Some(Kind::Gpu) => {
            let (done, _) = library.transfer.progress();
            // Once it is all here comes the trial, which has no measure.
            let of = if done < gpu::BYTES { gpu::BYTES } else { 0 };
            ("gpu", String::new(), done, of, true)
        }
    };
    json!({"kind": kind, "id": id, "value": part(done, of), "done": done, "of": of, "cancel": cancel})
}

/// The engine that uses the graphics card, where Cometa can add it.
pub(super) fn graphics(app: &CometaApp) -> Value {
    let library = &app.library;
    let Some(state) = (library.gpu)() else {
        return Value::Null;
    };
    let mine = matches!(library.job(), Some(Kind::Gpu));
    json!({
        "state": match state {
            Gpu::Off => "off",
            Gpu::On => "on",
            Gpu::Restart => "restart",
        },
        "size": gpu::BYTES,
        "work": mine.then(|| work(library)),
        "busy": library.busy(),
        "blocked": blocked(app).then(|| t(BLOCKED)),
        "restarts": super::system::restarts(app),
    })
}

fn catalogue(app: &mut CometaApp) -> Value {
    app.library.size_up();
    let library = &app.library;
    let listed = models::store_models(&library.catalog);
    let selected = models::selected(app);
    let items: Vec<Value> = listed
        .iter()
        .map(|model| {
            let id = &model.spec.id;
            let health = health(library, model);
            json!({
                "id": id,
                "name": t(&model.spec.display_name),
                "title": t(about(id).0),
                "topics": topics(model),
                "video": model.spec.task == detect::Task::Detect,
                "installed": health != "missing"
                    || library.installed.iter().any(|i| i.weight.id == id),
                "damaged": health == "damaged",
                "inUse": selected.contains(id),
                "size": library.installed.iter().find(|i| i.weight.id == id && i.active)
                    .map(|i| i.bytes)
                    .or_else(|| library::source(id).map(|w| w.bytes))
                    .or(model.spec.size_bytes),
            })
        })
        .collect();
    let shown = listed
        .iter()
        .find(|m| m.spec.id == library.shown)
        .or_else(|| listed.first());
    json!({
        "items": items,
        "card": shown.map(|model| card(app, model)),
        "work": work(library),
        "blocked": blocked(app).then(|| t(BLOCKED)),
        "warning": (!library.catalog.warning.is_empty())
            .then(|| text(&library.catalog.warning)),
    })
}

fn weight(args: &Args) -> Result<Weight, String> {
    let (id, key) = (args.str("id")?, args.str("key")?);
    let found = library::weights(id).find(|w| w.key == key);
    found.ok_or_else(|| "key".into())
}

fn command(app: &mut CometaApp, name: &str, args: &Args) -> Answer {
    // What only looks or stops is always allowed.
    match name {
        "models.show" => {
            let id = args.str("id")?;
            if app.library.catalog.by_id(id).is_none() {
                return Err("id".into());
            }
            app.library.shown = id.into();
            return DONE;
        }
        "models.cancel" => {
            app.library.cancel();
            return DONE;
        }
        "models.page" => {
            let w = library::source(args.str("id")?).ok_or("id")?;
            crate::app::open_url(&w.page());
            return DONE;
        }
        "models.gpu_license" => {
            crate::app::open_url(gpu::LICENSE);
            return DONE;
        }
        "models.download" | "models.activate" | "models.remove" | "models.verify"
        | "models.import" | "models.photo" | "models.measure" | "models.gpu" => {}
        _ => return Ok(None),
    }
    if blocked(app) {
        app.toast(BLOCKED, Tone::Warn);
        return DONE;
    }
    match name {
        "models.download" => app.library.download(weight(args)?),
        "models.activate" | "models.remove" => {
            let w = weight(args)?;
            let installed = app.library.installed.iter().any(|i| i.weight == w);
            if !installed {
                return Err("key".into());
            }
            if name == "models.remove" {
                app.library.remove(w);
            } else {
                app.library.activate(w);
            }
        }
        "models.verify" => app.library.verify(args.str("id")?),
        "models.gpu" => {
            if args.bool("on")? {
                let in_use = models::selected(app);
                app.library.download_gpu(in_use);
            } else {
                app.library.remove_gpu();
            }
        }
        "models.measure" => {
            let id = args.str("id")?;
            app.library.measure(id, Input::Sample);
        }
        "models.photo" => {
            let id = args.str("id")?.to_owned();
            if app.library.catalog.by_id(&id).is_none() {
                return Err("id".into());
            }
            app.host.dialog(
                |d| {
                    d.add_filter("JPG / PNG", &["png", "jpg", "jpeg"])
                        .pick_file()
                },
                move |app, path| {
                    if !blocked(app) {
                        app.library.measure(&id, Input::Photo(path));
                    }
                },
            );
        }
        _ => {
            // From a card, only that model's file is accepted.
            let expected = args.str("id").ok().map(str::to_owned);
            app.host.dialog(
                |d| d.add_filter("ONNX", &["onnx"]).pick_file(),
                move |app, path| {
                    if !blocked(app) {
                        app.library.import(path, expected);
                    }
                },
            );
        }
    }
    DONE
}

#[cfg(test)]
fn scenes() -> Vec<CometaApp> {
    use super::interaction::isolated_app;
    let empty = isolated_app();
    let mut full = isolated_app();
    tests::full(&mut full);
    let mut photo = isolated_app();
    tests::full(&mut photo);
    photo.library.shown = "bird-photo".into();
    let mut broken = isolated_app();
    broken
        .library
        .results
        .insert("yolo26n-coco".into(), Err("panic".into()));
    vec![empty, full, photo, broken]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::interaction::isolated_app;

    /// Pretends that two weights of the RGB model and the bird one are here.
    pub(super) fn full(app: &mut CometaApp) {
        crate::app::vision::tests::install(app, "yolo26n-coco");
        for (key, active) in [("n", true), ("x", false)] {
            let w = library::weights(library::RGB)
                .find(|w| w.key == key)
                .unwrap();
            app.library.installed.push(library::Installed {
                weight: w,
                active,
                bytes: w.bytes,
                file: format!("{key}.onnx"),
                availability: None,
                revision: None,
            });
        }
        app.library.capacity = Some(library::Capacity {
            free: 8_000_000_000,
            threads: 8,
        });
    }

    fn run(app: &mut CometaApp, name: &str, args: Value) -> Answer {
        command(app, name, &Args::of(args))
    }

    #[test]
    fn every_weight_of_the_card_can_be_picked_and_nothing_else() {
        let mut app = isolated_app();
        full(&mut app);
        let card = catalogue(&mut app)["card"].clone();
        let rows = card["weights"].as_array().unwrap();
        assert_eq!(rows.len(), 10);
        assert!(rows.iter().all(|row| {
            let args = json!({"id": library::RGB, "key": row["key"]});
            weight(&Args::of(args)).is_ok()
        }));
        for name in ["models.download", "models.activate", "models.remove"] {
            let args = json!({"id": library::RGB, "key": "nope"});
            assert!(run(&mut app, name, args).is_err());
        }
        // Only what is here can be used or removed.
        let absent = json!({"id": library::RGB, "key": "s-fp16"});
        assert!(run(&mut app, "models.remove", absent).is_err());
        assert!(run(&mut app, "models.show", json!({"id": "../x"})).is_err());
    }

    #[test]
    fn showing_a_model_opens_only_its_card() {
        let mut app = isolated_app();
        full(&mut app);
        run(&mut app, "models.show", json!({"id": "bird-photo"})).unwrap();
        let view = catalogue(&mut app);
        assert_eq!(view["card"]["id"], "bird-photo");
        assert_eq!(view["card"]["video"], false);
        assert_eq!(view["items"].as_array().unwrap().len(), 12);
    }

    #[test]
    fn files_stay_as_they_are_while_an_aircraft_is_connected() {
        let mut app = isolated_app();
        app.snapshot.stage = Stage::Live;
        assert!(catalogue(&mut app)["blocked"].is_string());
        for name in ["models.download", "models.verify", "models.measure"] {
            let args = json!({"id": library::RGB, "key": "n"});
            run(&mut app, name, args).unwrap();
            assert!(app.library.job().is_none() && app.library.measuring().is_none());
        }
    }

    #[test]
    fn the_graphics_card_is_offered_only_where_cometa_can_add_it() {
        let mut app = isolated_app();
        let add = json!({"on": true});
        // It is not Windows, or somebody already put the engine by hand.
        app.library.gpu = || None;
        assert_eq!(graphics(&app), Value::Null);
        run(&mut app, "models.gpu", add.clone()).unwrap();
        // It is already here, or waits for a restart.
        for (state, words) in [(Gpu::On, "on"), (Gpu::Restart, "restart")] {
            app.library.gpu = match state {
                Gpu::On => || Some(Gpu::On),
                _ => || Some(Gpu::Restart),
            };
            assert_eq!(graphics(&app)["state"], words);
            run(&mut app, "models.gpu", add.clone()).unwrap();
        }
        app.library.gpu = || Some(Gpu::Off);
        assert_eq!(graphics(&app)["state"], "off");
        assert_eq!(graphics(&app)["blocked"], Value::Null);
        // With an aircraft connected nothing changes.
        app.snapshot.stage = Stage::Live;
        assert!(graphics(&app)["blocked"].is_string());
        run(&mut app, "models.gpu", add).unwrap();
        assert!(app.library.job().is_none());
    }

    #[test]
    fn the_engine_of_the_graphics_card_tells_the_download_from_the_trial() {
        use std::sync::atomic::Ordering::Relaxed;
        let mut app = isolated_app();
        app.library.gpu = || Some(Gpu::Off);
        let (stop, wait) = std::sync::mpsc::channel::<()>();
        app.library.start(Kind::Gpu, move || {
            let _ = wait.recv();
            Err("stop".into())
        });
        let received = app.library.transfer.clone();
        received.received.store(gpu::BYTES / 2, Relaxed);
        let half = graphics(&app);
        assert_eq!(half["work"]["value"], 0.5, "{half}");
        assert_eq!(half["work"]["cancel"], true);
        // It has all arrived: how long the trial takes nobody knows.
        received.received.store(gpu::BYTES, Relaxed);
        assert_eq!(graphics(&app)["work"]["value"], Value::Null);
        run(&mut app, "models.cancel", json!({})).unwrap();
        assert!(received.check().is_err(), "it can be stopped");
        drop(stop);
    }

    #[test]
    fn a_check_can_be_stopped_and_leaves_the_library_as_it_was() {
        let mut app = isolated_app();
        run(&mut app, "models.verify", json!({"id": "bird-photo"})).unwrap();
        assert_eq!(catalogue(&mut app)["work"]["kind"], "verify");
        run(&mut app, "models.cancel", json!({})).unwrap();
        let until = Instant::now() + Duration::from_secs(20);
        while app.library.job().is_some() && Instant::now() < until {
            let _ = app.library.poll();
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(app.library.job().is_none());
    }

    #[test]
    fn each_model_belongs_to_at_least_one_theme() {
        for spec in detect::manifest::builtin_manifest().models {
            let id = spec.id.clone();
            let model = Discovered {
                spec,
                path: Default::default(),
                available: detect::manifest::Availability::Missing,
            };
            assert!(!topics(&model).is_empty(), "{id}");
            assert!(!about(&id).1.is_empty(), "{id}");
        }
    }
}
