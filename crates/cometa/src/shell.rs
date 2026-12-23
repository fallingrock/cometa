//! The native window: a frame around the page of `ui/`, on the main thread.
//!
//! It only knows about windows. What happens in the page and what closing means
//! is decided on the app's thread (`bridge`), so nothing here can hold a flight.

use crate::app::{open_url, AppOptions};
use crate::bridge::{self, Msg};
use cometa_core::session::LogSink;
use std::cell::OnceCell;
use std::rc::Rc;
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};
use tao::dpi::LogicalSize;
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoop, EventLoopBuilder, EventLoopProxy};
use tao::platform::run_return::EventLoopExtRunReturn;
use tao::window::{Fullscreen, Icon, Theme, Window, WindowBuilder};
use wry::{NewWindowResponse, PageLoadEvent, WebContext, WebView, WebViewBuilder};

/// The size every screen is designed for: the display of the Legion Go.
const DESIGN: LogicalSize<f64> = LogicalSize::new(1280., 800.);
/// The page never gets fewer points than these: with less, what lands the
/// aircraft would no longer fit.
const LEAST: LogicalSize<f64> = LogicalSize::new(640., 400.);
/// Smallest window the interface supports.
pub(crate) const SMALLEST: LogicalSize<f64> = LogicalSize::new(960., 600.);
/// A page that never finishes loading must not hide the window for ever.
const PATIENCE: Duration = Duration::from_secs(4);
/// Microsoft's own installer of what draws the page on Windows.
const WEBVIEW2: &str = "https://go.microsoft.com/fwlink/p/?LinkId=2124703";
/// `--color-night` of the interface, so nothing flashes before the first paint.
const NIGHT: (u8, u8, u8, u8) = (0, 0, 0, 0xff);

pub(crate) enum ShellEvent {
    Fullscreen(bool),
    /// Zoom chosen by the user, on top of the one that fits the window.
    Zoom(f64),
    /// The page stopped answering.
    Reload,
    /// Work that only the window's thread can do.
    Main(Box<dyn FnOnce(&Window) + Send>),
    /// The page is painted.
    Show,
    Exit(i32),
}

/// Opens the window and runs until the app has closed. Returns the exit code.
pub(crate) fn run(opts: AppOptions, icon: Icon) -> i32 {
    let log = opts.controller.log.clone();
    // Automated checks of a debug build talk to the page from another browser.
    let hidden = cfg!(debug_assertions) && std::env::var_os("COMETA_NO_WINDOW").is_some();
    if cfg!(windows) && !hidden && wry::webview_version().is_err() {
        return without_webview(&log);
    }
    let mut events = EventLoopBuilder::<ShellEvent>::with_user_event().build();
    #[cfg(target_os = "macos")]
    {
        use tao::platform::macos::{ActivationPolicy, EventLoopExtMacOS};
        if hidden {
            events.set_activation_policy(ActivationPolicy::Accessory);
        }
        // CoreLocation answers on a run loop, and Wi-Fi names need its permission.
        if !opts.args.demo {
            cometa_core::wifi::request_mac_location_permission();
        }
    }
    let proxy = events.create_proxy();
    let home = Rc::new(OnceCell::new());
    // Declared before the view: WebView2 keeps using it until it closes.
    let mut context = WebContext::new(Some(cometa_core::cred::config_dir().join("webview")));
    let built = window(&events, icon).and_then(|window| {
        let view = (!hidden)
            .then(|| view(&window, &mut context, &proxy, &home))
            .transpose()?;
        Ok((window, view))
    });
    let (window, view) = match built {
        Ok(built) => built,
        Err(err) => return failed(&log, &err),
    };
    let app = match bridge::start(proxy, opts) {
        Ok((url, app)) => {
            // Never in the log: whoever knows the address can fly.
            #[cfg(debug_assertions)]
            eprintln!("[ui] {url}");
            let _ = home.set(url);
            app
        }
        Err(err) => return failed(&log, &err),
    };
    #[cfg(target_os = "macos")]
    menu(app.clone());
    let go_home = || {
        if let (Some(view), Some(url)) = (&view, home.get()) {
            if let Err(err) = view.load_url(url) {
                log.error(&format!("[ui] load_failed err=\"{err}\""));
            }
        }
    };
    go_home();

    let mut chosen = 1.0;
    let mut applied = 0.0;
    let mut waiting = (!hidden).then(|| Instant::now() + PATIENCE);
    let code = events.run_return(|event, _, flow| {
        *flow = waiting.map_or(ControlFlow::Wait, ControlFlow::WaitUntil);
        let mut show = waiting.is_some_and(|until| Instant::now() >= until);
        match event {
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => {
                let _ = app.send(Msg::Quit);
            }
            Event::WindowEvent {
                event: WindowEvent::Resized(_),
                ..
            } => {
                let _ = app.send(Msg::Fullscreen(window.fullscreen().is_some()));
            }
            Event::UserEvent(ShellEvent::Fullscreen(on)) => {
                window.set_fullscreen(on.then_some(Fullscreen::Borderless(None)));
            }
            Event::UserEvent(ShellEvent::Zoom(zoom)) => chosen = zoom,
            Event::UserEvent(ShellEvent::Reload) if view.is_some() => {
                log.warn("[ui] page_reloaded");
                go_home();
            }
            Event::UserEvent(ShellEvent::Main(work)) => work(&window),
            Event::UserEvent(ShellEvent::Show) => show = true,
            Event::UserEvent(ShellEvent::Exit(code)) => *flow = ControlFlow::ExitWithCode(code),
            _ => {}
        }
        let zoom = zoom(
            window.inner_size().to_logical(window.scale_factor()),
            chosen,
        );
        if let Some(view) = view.as_ref().filter(|_| zoom != applied) {
            applied = zoom;
            let _ = view.zoom(zoom);
        }
        if show && waiting.take().is_some() {
            window.set_visible(true);
            window.set_focus();
            if let Some(view) = &view {
                let _ = view.focus();
            }
        }
    });
    // The view goes before the window and the context it lives in.
    drop(view);
    code
}

/// Bigger windows show the same design bigger, up to the point where it wastes
/// a desktop screen. Smaller ones have their own layout instead. The size the
/// pilot chose goes on top, as far as the window allows.
fn zoom(window: LogicalSize<f64>, chosen: f64) -> f64 {
    let times = |of: LogicalSize<f64>| (window.width / of.width).min(window.height / of.height);
    (times(DESIGN).clamp(1.0, 1.6) * chosen)
        .min(times(LEAST))
        .max(1.0)
}

type Failure = Box<dyn std::error::Error>;

fn window(events: &EventLoop<ShellEvent>, icon: Icon) -> Result<Window, Failure> {
    let builder = WindowBuilder::new()
        .with_title("Cometa")
        .with_inner_size(DESIGN)
        .with_min_inner_size(SMALLEST)
        .with_theme(Some(Theme::Dark))
        .with_background_color(NIGHT)
        .with_visible(false)
        .with_window_icon(Some(icon.clone()));
    #[cfg(target_os = "macos")]
    let builder = {
        use tao::platform::macos::WindowBuilderExtMacOS;
        builder.with_titlebar_transparent(true)
    };
    // The Legion is a console: no title bar and no taskbar (F11 toggles it).
    #[cfg(windows)]
    let builder = {
        use tao::platform::windows::WindowBuilderExtWindows;
        builder
            .with_taskbar_icon(Some(icon))
            .with_fullscreen(Some(Fullscreen::Borderless(None)))
    };
    Ok(builder.build(events)?)
}

fn view(
    window: &Window,
    context: &mut WebContext,
    proxy: &EventLoopProxy<ShellEvent>,
    home: &Rc<OnceCell<String>>,
) -> Result<WebView, Failure> {
    let (home, painted) = (Rc::clone(home), proxy.clone());
    let builder = WebViewBuilder::new_with_web_context(context)
        .with_background_color(NIGHT)
        .with_focused(true)
        // The address changes on every start: nothing it stores is ever read again.
        .with_incognito(true)
        .with_clipboard(true)
        .with_hotkeys_zoom(false)
        .with_general_autofill_enabled(false)
        .with_navigation_handler(move |to| {
            to == "about:blank" || home.get().is_some_and(|url| to.starts_with(url.as_str()))
        })
        .with_new_window_req_handler(|url, _| {
            open_url(&url);
            NewWindowResponse::Deny
        })
        .with_download_started_handler(|_, _| false)
        .with_on_page_load_handler(move |event, url| {
            if matches!(event, PageLoadEvent::Finished) && url != "about:blank" {
                let _ = painted.send_event(ShellEvent::Show);
            }
        });
    #[cfg(target_os = "macos")]
    let builder = {
        use wry::WebViewBuilderExtDarwin;
        builder.with_allow_link_preview(false)
    };
    #[cfg(windows)]
    let builder = {
        use wry::WebViewBuilderExtWindows;
        // F5, F11 or Ctrl+P belong to Cometa.
        builder
            .with_browser_accelerator_keys(false)
            .with_default_context_menus(false)
            .with_theme(wry::Theme::Dark)
    };
    Ok(builder.build(window)?)
}

/// Windows 11 always has WebView2. Windows 10 may not, and an update from a
/// Cometa that did not need it is the first to notice.
fn without_webview(log: &LogSink) -> i32 {
    log.error("[app] webview2_missing");
    let answer = rfd::MessageDialog::new()
        .set_title(crate::i18n::t("No se pudo iniciar Cometa"))
        .set_description(crate::i18n::t(
            "A este Windows le falta Microsoft Edge WebView2, que dibuja la interfaz. ¿Abrir la descarga de Microsoft? Cuando lo instales, vuelve a abrir Cometa.",
        ))
        .set_level(rfd::MessageLevel::Warning)
        .set_buttons(rfd::MessageButtons::YesNo)
        .show();
    if answer == rfd::MessageDialogResult::Yes {
        open_url(WEBVIEW2);
    }
    1
}

fn failed(log: &LogSink, err: &dyn std::fmt::Display) -> i32 {
    // The release exe has no console: without this the app just vanishes.
    log.error(&format!("[app] window_open_failed err=\"{err}\""));
    eprintln!("Cometa: {err}");
    let _ = rfd::MessageDialog::new()
        .set_title(crate::i18n::t("No se pudo iniciar Cometa"))
        .set_description(err.to_string())
        .set_level(rfd::MessageLevel::Error)
        .show();
    1
}

/// Without this menu a web view cannot copy, paste or select on a Mac. Called
/// again after a change of language.
#[cfg(target_os = "macos")]
pub(crate) fn menu(app: Sender<Msg>) {
    use crate::i18n::t;
    use muda::accelerator::{Accelerator, Code, Modifiers};
    use muda::{Menu, MenuEvent, MenuItem, PredefinedMenuItem as Item, Submenu};
    let quit = MenuItem::new(
        t("Salir de Cometa"),
        true,
        Some(Accelerator::new(Modifiers::META, Code::KeyQ)),
    );
    let id = quit.id().clone();
    MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |event: MenuEvent| {
        // Not the system's own item: that one ends the process with the drone up.
        if event.id == id {
            let _ = app.send(Msg::Quit);
        }
    })));
    let build = || -> muda::Result<Menu> {
        let menu = Menu::new();
        menu.append(&Submenu::with_items(
            "Cometa",
            true,
            &[
                &Item::hide(Some(t("Ocultar Cometa"))),
                &Item::hide_others(Some(t("Ocultar otros"))),
                &Item::show_all(Some(t("Mostrar todo"))),
                &Item::separator(),
                &quit,
            ],
        )?)?;
        menu.append(&Submenu::with_items(
            t("Edición"),
            true,
            &[
                &Item::undo(Some(t("Deshacer"))),
                &Item::redo(Some(t("Rehacer"))),
                &Item::separator(),
                &Item::cut(Some(t("Cortar"))),
                &Item::copy(Some(t("Copiar"))),
                &Item::paste(Some(t("Pegar"))),
                &Item::select_all(Some(t("Seleccionar todo"))),
            ],
        )?)?;
        menu.append(&Submenu::with_items(
            t("Ventana"),
            true,
            &[
                &Item::minimize(Some(t("Minimizar"))),
                &Item::fullscreen(Some(t("Pantalla completa"))),
            ],
        )?)?;
        Ok(menu)
    };
    match build() {
        Ok(menu) => {
            menu.init_for_nsapp();
            // AppKit holds the native menu; the handles must outlive this call.
            std::mem::forget((menu, quit));
        }
        Err(err) => eprintln!("[ui] menu_failed err=\"{err}\""),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_missing_webview_can_be_downloaded() {
        assert!(crate::app::browser_url_allowed(WEBVIEW2));
    }

    #[test]
    fn the_design_grows_with_the_window_and_never_shrinks() {
        let at = |w, h| zoom(LogicalSize::new(w, h), 1.0);
        assert_eq!(at(1280., 800.), 1.0);
        assert_eq!(at(960., 600.), 1.0);
        assert_eq!(at(1920., 1000.), 1.25);
        assert_eq!(at(3840., 2160.), 1.6);
        assert_eq!(at(0., 0.), 1.0, "minimised");
    }

    #[test]
    fn a_bigger_interface_leaves_room_for_the_flight_buttons() {
        let at = |w, h| zoom(LogicalSize::new(w, h), 2.0);
        assert_eq!(at(1280., 800.), 2.0);
        assert_eq!(at(SMALLEST.width, SMALLEST.height), 1.5);
        assert_eq!(at(960., 1080.), 1.5);
        assert_eq!(at(3840., 2160.), 3.2);
    }
}
