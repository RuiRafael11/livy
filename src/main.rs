#![windows_subsystem = "windows"]
mod extensions;
mod instance;
mod privacy;
mod shields;
mod update;
use privacy::Shared;
use serde_json::{Value, json};
use std::{
    cell::{Cell, RefCell},
    os::windows::process::CommandExt,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
};
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::PathBuf,
};
use tao::platform::windows::{WindowBuilderExtWindows, WindowExtWindows};
use tao::{
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy},
    window::{Fullscreen, Window, WindowBuilder},
};
use url::Url;
use webview2_com::{
    AcceleratorKeyPressedEventHandler, HistoryChangedEventHandler,
    Microsoft::Web::WebView2::Win32::*,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_CONTROL, VK_MENU, VK_SHIFT};
use windows::Win32::UI::WindowsAndMessaging::{
    HWND_BOTTOM, HWND_TOP, SC_KEYMENU, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetWindowPos,
    WM_SYSCOMMAND,
};
use windows::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, WPARAM},
    UI::Shell::{DefSubclassProc, SetWindowSubclass},
};
use windows_core::Interface;
use wry::{
    dpi::{LogicalPosition, LogicalSize},
    *,
};

type Bus = EventLoopProxy<Value>;
// New windows wait here until the interface has created the tab that adopts them.
type Popups = Rc<
    RefCell<
        HashMap<
            u64,
            (
                ICoreWebView2NewWindowRequestedEventArgs,
                ICoreWebView2Deferral,
                bool,
            ),
        >,
    >,
>;
fn allowed(s: &str) -> bool {
    Url::parse(s).is_ok_and(|u| {
        matches!(u.scheme(), "http" | "https")
            && u.has_host()
            && u.username().is_empty()
            && u.password().is_none()
    })
}
// Pages may also open documents they generated themselves, such as PDF files.
fn openable(s: &str) -> bool {
    allowed(s) || s.strip_prefix("blob:").is_some_and(allowed)
}
// Other programs. The engine asks before it opens them, except for the email program.
fn external(s: &str) -> bool {
    Url::parse(s).is_ok_and(|u| {
        matches!(
            u.scheme(),
            "mailto"
                | "tel"
                | "sms"
                | "zoommtg"
                | "msteams"
                | "slack"
                | "discord"
                | "spotify"
                | "tg"
                | "whatsapp"
                | "steam"
                | "vscode"
                | "magnet"
        )
    })
}
fn destination(input: &str, engine: &str) -> Option<String> {
    let s = input.trim();
    if s.is_empty() || s.chars().any(char::is_control) {
        return None;
    }
    let first = s.split(['/', '?', '#']).next()?;
    let local = Url::parse(&format!("https://{first}"))
        .ok()
        .is_some_and(|url| match url.host() {
            // Routers and other devices at home rarely have a certificate.
            Some(url::Host::Ipv4(ip)) => ip.is_loopback() || ip.is_private(),
            Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
            Some(url::Host::Domain(host)) => host == "localhost",
            _ => false,
        });
    if s.contains('\\')
        || s.chars()
            .any(|c| matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
    {
        return None;
    }
    let addr = if s.contains("://") {
        s.to_owned()
    } else if !first.contains(char::is_whitespace)
        && (first.contains('.') || local || first.starts_with('['))
    {
        format!("{}://{s}", if local { "http" } else { "https" })
    } else {
        if first.contains(':') && !first.contains(' ') {
            return None;
        }
        let mut u = Url::parse(match engine {
            "Google" => "https://www.google.com/search",
            "DuckDuckGo" => "https://duckduckgo.com/",
            _ => "https://search.brave.com/search",
        })
        .ok()?;
        u.query_pairs_mut().append_pair("q", s);
        return Some(u.into());
    };
    allowed(&addr).then(|| Url::parse(&addr).unwrap().to_string())
}
// Windows keeps resize borders on three sides. The interface must leave the top one free.
fn edge(window: &Window) -> u32 {
    if window.is_maximized() || window.fullscreen().is_some() {
        0
    } else {
        4
    }
}
fn rect(window: &Window, top: u32, right: u32) -> Rect {
    let size = window.inner_size().to_logical::<u32>(window.scale_factor());
    let edge = edge(window);
    Rect {
        position: LogicalPosition::new(0, top + edge).into(),
        size: LogicalSize::new(
            size.width.saturating_sub(right).max(1),
            size.height.saturating_sub(top + edge).max(1),
        )
        .into(),
    }
}
// A toolbar over an open page does not need a full-window backing surface.
fn fit_shell(ui: &WebView, window: &Window, page_open: bool, right: u32) {
    let mut bounds = rect(window, 0, 0);
    if page_open && right == 0 {
        let w = window
            .inner_size()
            .to_logical::<u32>(window.scale_factor())
            .width;
        bounds.size = LogicalSize::new(w, 88).into();
    }
    let _ = ui.set_bounds(bounds);
}
// The full-screen notice only takes the top of the screen.
fn fit_strip(ui: &WebView, window: &Window) {
    let mut bounds = rect(window, 0, 0);
    let size = window.inner_size().to_logical::<u32>(window.scale_factor());
    bounds.size = LogicalSize::new(size.width, 44).into();
    let _ = ui.set_bounds(bounds);
}
fn emit(ui: &WebView, msg: Value) {
    let _ = ui.evaluate_script(&format!("window.receive({msg})"));
}
const PROBE: &str = "window.__livyRestorable===true ? Math.max(0,Math.round(scrollY)) : null";
fn quiet(view: &WebView) -> bool {
    let mut audio = Default::default();
    unsafe {
        view.webview()
            .cast::<ICoreWebView2_8>()
            .and_then(|v| v.IsDocumentPlayingAudio(&mut audio))
            .is_ok()
            && !audio.as_bool()
    }
}
fn sweep(view: &WebView, bus: &Bus, shared: &Shared, id: u64) {
    if view
        .url()
        .is_ok_and(|url| allowed(&url) && shared.shielded(&url))
    {
        let out = bus.clone();
        let _ = view.evaluate_script_with_callback(shields::NAMES, move |names| {
            if let Ok(names) = serde_json::from_str::<Value>(&names) {
                let _ = out.send_event(json!(["names", id, names]));
            }
        });
    }
}
// AltGr reports Ctrl+Alt and must keep typing @, [, ] and similar.
fn shortcut(key: u32, ctrl: bool, alt: bool) -> bool {
    !alt && (matches!(key, 116 | 122)
        || ctrl
            && matches!(
                key,
                9 | 49..=57 | 68 | 72 | 74 | 76 | 77 | 78 | 82 | 84 | 87
            ))
}
// Pages have their own search and print. The interface forwards them to the page.
fn shortcuts(view: &WebView, bus: Bus, shell: bool) -> windows_core::Result<()> {
    unsafe {
        view.controller().add_AcceleratorKeyPressed(
            &AcceleratorKeyPressedEventHandler::create(Box::new(move |_, args| {
                if let Some(a) = args {
                    let mut key = 0;
                    let mut kind = COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN;
                    a.VirtualKey(&mut key)?;
                    a.KeyEventKind(&mut kind)?;
                    let ctrl = GetKeyState(VK_CONTROL.0 as i32) < 0;
                    let alt = GetKeyState(VK_MENU.0 as i32) < 0;
                    if kind == COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN
                        && (shortcut(key, ctrl, alt)
                            || shell && ctrl && !alt && matches!(key, 70 | 80))
                    {
                        a.SetHandled(true)?;
                        let _ =
                            bus.send_event(json!(["key", key, GetKeyState(VK_SHIFT.0 as i32) < 0]));
                    }
                }
                Ok(())
            })),
            &mut 0,
        )
    }
}
#[allow(clippy::too_many_arguments)]
fn page(
    window: &Window,
    env: ICoreWebView2Environment,
    id: u64,
    bus: Bus,
    right: u32,
    shared: Rc<Shared>,
    popups: Popups,
    private: bool,
) -> std::result::Result<WebView, Box<dyn std::error::Error>> {
    let titles = bus.clone();
    let source = bus.clone();
    let popup = bus.clone();
    let v = WebViewBuilder::new()
        .with_environment(env)
        .with_incognito(private)
        .with_browser_extensions_enabled(true)
        .with_visible(id != 0)
        .with_focused(id != 0)
        .with_initialization_script(include_str!("restorable.js"))
        .with_bounds(rect(window, 88, right))
        .with_navigation_handler(|s| openable(&s) || s == "about:blank" || external(&s))
        .with_document_title_changed_handler(move |s| {
            let _ = titles.send_event(json!([
                "title",
                id,
                s.chars().take(180).collect::<String>()
            ]));
        })
        .with_on_page_load_handler(move |event, url| {
            if matches!(event, PageLoadEvent::Finished) {
                let _ = source.send_event(json!(["loaded", id, url]));
            }
            let _ = source.send_event(json!(["source", id]));
        })
        .with_hotkeys_zoom(true)
        .with_devtools(false)
        .with_general_autofill_enabled(false)
        .build_as_child(window)?;
    shields::install(&v, shared.clone())?;
    shared.apply(&v)?;
    let rules = shared.clone();
    shortcuts(&v, bus.clone(), false)?;
    unsafe {
        let core = v.webview();
        let settings = core.Settings()?;
        settings.SetIsWebMessageEnabled(false)?;
        settings.SetAreHostObjectsAllowed(false)?;
        core.cast::<ICoreWebView2_18>()?
            .add_LaunchingExternalUriScheme(
                &webview2_com::LaunchingExternalUriSchemeEventHandler::create(Box::new(
                    |_, args| {
                        if let Some(args) = args {
                            let mut uri = Default::default();
                            args.Uri(&mut uri)?;
                            if !external(&webview2_com::take_pwstr(uri)) {
                                args.SetCancel(true)?;
                            }
                        }
                        Ok(())
                    },
                )),
                &mut 0,
            )?;
        // The engine still shows its own warning. If the user continues, no padlock appears.
        core.cast::<ICoreWebView2_14>()?
            .add_ServerCertificateErrorDetected(
                &webview2_com::ServerCertificateErrorDetectedEventHandler::create(Box::new(
                    move |_, args| {
                        if let Some(args) = args {
                            let mut uri = Default::default();
                            args.RequestUri(&mut uri)?;
                            if let Some(host) = privacy::host(&webview2_com::take_pwstr(uri)) {
                                shared.invalid.borrow_mut().insert(host);
                            }
                        }
                        Ok(())
                    },
                )),
                &mut 0,
            )?;
        let tickets = Cell::new(0u64);
        core.add_NewWindowRequested(
            &webview2_com::NewWindowRequestedEventHandler::create(Box::new(move |_, args| {
                if let Some(args) = args {
                    args.SetHandled(true)?;
                    let mut user = Default::default();
                    args.IsUserInitiated(&mut user)?;
                    let mut uri = Default::default();
                    args.Uri(&mut uri)?;
                    let target = webview2_com::take_pwstr(uri);
                    let blank = target.is_empty() || target == "about:blank";
                    if user.as_bool() && (blank || openable(&target)) {
                        let deferral = args.GetDeferral()?;
                        let ticket = tickets.replace(tickets.get() + 1) * 1_000_000 + id;
                        popups
                            .borrow_mut()
                            .insert(ticket, (args, deferral, private));
                        let _ = popup.send_event(json!(["popup", ticket, id, blank, private]));
                    }
                }
                Ok(())
            })),
            &mut 0,
        )?;
        // Results of a navigation that was replaced must not end the current one.
        let latest = Rc::new(Cell::new(0));
        let current = latest.clone();
        let starting = bus.clone();
        // The page's own code runs only after these. Each visit replaces the previous ones.
        let scripts: Rc<RefCell<Vec<String>>> = Default::default();
        let sound = bus.clone();
        let report = move |sender: Option<ICoreWebView2>| -> windows_core::Result<()> {
            if let Some(page) = sender.and_then(|s| s.cast::<ICoreWebView2_8>().ok()) {
                let (mut playing, mut muted) = Default::default();
                page.IsDocumentPlayingAudio(&mut playing)?;
                page.IsMuted(&mut muted)?;
                let _ = sound.send_event(json!(["audio", id, playing.as_bool(), muted.as_bool()]));
            }
            Ok(())
        };
        let other = report.clone();
        let audio = core.cast::<ICoreWebView2_8>()?;
        audio.add_IsDocumentPlayingAudioChanged(
            &webview2_com::IsDocumentPlayingAudioChangedEventHandler::create(Box::new(
                move |sender, _| report(sender),
            )),
            &mut 0,
        )?;
        audio.add_IsMutedChanged(
            &webview2_com::IsMutedChangedEventHandler::create(Box::new(move |sender, _| {
                other(sender)
            })),
            &mut 0,
        )?;
        core.add_NavigationStarting(
            &webview2_com::NavigationStartingEventHandler::create(Box::new(move |sender, args| {
                if let Some(args) = args {
                    let mut uri = Default::default();
                    args.Uri(&mut uri)?;
                    let uri = webview2_com::take_pwstr(uri);
                    if external(&uri) {
                        return Ok(());
                    }
                    if let Some(sender) = sender {
                        for old in scripts.borrow_mut().drain(..) {
                            let _ = sender.RemoveScriptToExecuteOnDocumentCreated(
                                &windows_core::HSTRING::from(old),
                            );
                        }
                        if rules.shielded(&uri)
                            && let Some(js) = shields::startup(&uri)
                        {
                            let scripts = scripts.clone();
                            sender.AddScriptToExecuteOnDocumentCreated(
                                &windows_core::HSTRING::from(js),
                                &webview2_com::AddScriptToExecuteOnDocumentCreatedCompletedHandler::create(
                                    Box::new(move |_, id| {
                                        scripts.borrow_mut().push(id);
                                        Ok(())
                                    }),
                                ),
                            )?;
                        }
                    }
                    let mut navigation = 0;
                    args.NavigationId(&mut navigation)?;
                    latest.set(navigation);
                    let _ = starting.send_event(json!(["loading", id]));
                }
                Ok(())
            })),
            &mut 0,
        )?;
        let closing = bus.clone();
        core.add_WindowCloseRequested(
            &webview2_com::WindowCloseRequestedEventHandler::create(Box::new(move |_, _| {
                let _ = closing.send_event(json!(["closed", id]));
                Ok(())
            })),
            &mut 0,
        )?;
        let screen = bus.clone();
        core.add_ContainsFullScreenElementChanged(
            &webview2_com::ContainsFullScreenElementChangedEventHandler::create(Box::new(
                move |sender, _| {
                    if let Some(sender) = sender {
                        let mut full = Default::default();
                        sender.ContainsFullScreenElement(&mut full)?;
                        let _ = screen.send_event(json!(["fullscreen", id, full.as_bool()]));
                    }
                    Ok(())
                },
            )),
            &mut 0,
        )?;
        let completed = bus.clone();
        core.add_NavigationCompleted(
            &webview2_com::NavigationCompletedEventHandler::create(Box::new(move |_, args| {
                if let Some(args) = args {
                    let mut navigation = 0;
                    args.NavigationId(&mut navigation)?;
                    if current.get() != 0 && navigation != current.get() {
                        return Ok(());
                    }
                    let mut ok = Default::default();
                    let mut status = COREWEBVIEW2_WEB_ERROR_STATUS_UNKNOWN;
                    args.IsSuccess(&mut ok)?;
                    args.WebErrorStatus(&mut status)?;
                    let _ = completed.send_event(json!([
                        "complete",
                        id,
                        ok.as_bool(),
                        // Downloads and replaced navigations are aborted, not failed.
                        matches!(
                            status,
                            COREWEBVIEW2_WEB_ERROR_STATUS_OPERATION_CANCELED
                                | COREWEBVIEW2_WEB_ERROR_STATUS_CONNECTION_ABORTED
                        )
                    ]));
                    let _ = completed.send_event(json!(["source", id]));
                }
                Ok(())
            })),
            &mut 0,
        )?;
        let failed = bus.clone();
        core.add_ProcessFailed(
            &webview2_com::ProcessFailedEventHandler::create(Box::new(move |_, args| {
                // Never leave the interface hidden behind a page that stopped.
                let _ = failed.send_event(json!(["fullscreen", id, false]));
                if let Some(args) = args {
                    let mut kind = COREWEBVIEW2_PROCESS_FAILED_KIND::default();
                    args.ProcessFailedKind(&mut kind)?;
                    if kind == COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED {
                        let _ = failed.send_event(json!(["stopped", id]));
                    }
                }
                Ok(())
            })),
            &mut 0,
        )?;
        let downloads = bus.clone();
        core.cast::<ICoreWebView2_4>()?.add_DownloadStarting(
            &webview2_com::DownloadStartingEventHandler::create(Box::new(move |_, args| {
                if let Some(args) = args {
                    let operation = args.DownloadOperation()?;
                    let events = downloads.clone();
                    let running = Cell::new(true);
                    operation.add_StateChanged(
                        &webview2_com::StateChangedEventHandler::create(Box::new(
                            move |sender, _| {
                                if let Some(op) = sender {
                                    let mut state = COREWEBVIEW2_DOWNLOAD_STATE_IN_PROGRESS;
                                    op.State(&mut state)?;
                                    let active = state == COREWEBVIEW2_DOWNLOAD_STATE_IN_PROGRESS;
                                    if running.replace(active) != active {
                                        let _ = events.send_event(json!(["download", id, active]));
                                    }
                                }
                                Ok(())
                            },
                        )),
                        &mut 0,
                    )?;
                    let _ = downloads.send_event(json!(["download", id, true]));
                }
                Ok(())
            })),
            &mut 0,
        )?;
        core.cast::<ICoreWebView2_13>()?
            .Profile()?
            .cast::<ICoreWebView2Profile3>()?
            .SetPreferredTrackingPreventionLevel(COREWEBVIEW2_TRACKING_PREVENTION_LEVEL_STRICT)?;
        core.add_HistoryChanged(
            &HistoryChangedEventHandler::create(Box::new(move |_, _| {
                let _ = bus.send_event(json!(["source", id]));
                Ok(())
            })),
            &mut 0,
        )?;
    }
    Ok(v)
}
// The interface is created first, so pages cover it. This brings it above them for a moment.
fn raise(ui: &WebView, up: bool) {
    let mut handle = Default::default();
    unsafe {
        if ui.controller().ParentWindow(&mut handle).is_ok() {
            let _ = SetWindowPos(
                handle,
                Some(if up { HWND_TOP } else { HWND_BOTTOM }),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
    }
}
/// Alt on its own asks for a menu bar that Livy does not have. Windows would then wait inside
/// this window for a menu choice, and the engine would wait for the window. Alt+Space still works.
unsafe extern "system" fn no_menu(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    if message == WM_SYSCOMMAND && wparam.0 as u32 & 0xfff0 == SC_KEYMENU && lparam.0 == 0 {
        return LRESULT(0);
    }
    unsafe { DefSubclassProc(window, message, wparam, lparam) }
}
// When the engine itself stops, every page is gone. The saved session brings them back.
fn restart(started: std::time::Instant) -> ! {
    // A failure right after opening would only repeat itself.
    if started.elapsed().as_secs() > 30
        && let Ok(exe) = std::env::current_exe()
    {
        let _ = std::process::Command::new(exe).arg("--restart").spawn();
    }
    std::process::exit(1)
}
fn main() -> std::result::Result<(), Box<dyn std::error::Error>> {
    let root = PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap()).join("Livy");
    fs::create_dir_all(&root)?;
    let mut requested = std::env::args().nth(1).unwrap_or_default();
    if requested == "--update" {
        std::process::exit(update::run(&root));
    }
    if requested == "--restart" {
        // The previous process needs a moment to let go of the profile.
        std::thread::sleep(std::time::Duration::from_millis(800));
        requested.clear();
    }
    let started = std::time::Instant::now();
    shields::updated_rules(update::rules_file(&root), update::scripts_file(&root));
    let events = EventLoopBuilder::<Value>::with_user_event().build();
    let bus = events.create_proxy();
    // A second launch hands its address to the open window. Two processes would
    // otherwise overwrite each other's preferences.
    if !instance::claim(&root, &requested, bus.clone()) {
        return Ok(());
    }
    let file = root.join("settings.json");
    let past = root.join("history.json");
    let mut ctx = WebContext::new(Some(root.join("WebView")));
    let ipc = bus.clone();
    let window = WindowBuilder::new()
        .with_title("Livy")
        .with_decorations(false)
        .with_undecorated_shadow(true)
        .with_background_color((24, 29, 41, 255))
        .with_window_icon(
            tao::window::Icon::from_rgba(include_bytes!("icon.rgba").to_vec(), 64, 64).ok(),
        )
        .with_inner_size(tao::dpi::LogicalSize::new(1150, 760))
        .with_min_inner_size(tao::dpi::LogicalSize::new(560, 420))
        .build(&events)?;
    unsafe {
        let _ = SetWindowSubclass(HWND(window.hwnd() as _), Some(no_menu), 1, 0);
    }
    let initial = std::cell::Cell::new(true);
    let ui = WebViewBuilder::new_with_web_context(&mut ctx)
        .with_bounds(rect(&window, 0, 0))
        .with_browser_extensions_enabled(true)
        // The library turns SmartScreen off unless its arguments are replaced.
        .with_additional_browser_args("--disable-features=msWebOOUI,msPdfOOUI")
        .with_profile_name("LivyUI")
        // Engine-wide: sites need a click before playing sound.
        .with_autoplay(false)
        .with_html(
            include_str!("home.html")
                .replace("LIVY_SVG", include_str!("../brand/Livy.svg"))
                .replace(
                    "LIVY_SMALL",
                    &include_str!("../brand/Livy.svg")
                        .replace("id=\"", "id=\"mini-")
                        .replace("#tile", "#mini-tile")
                        .replace("url(#", "url(#mini-"),
                )
                .replace("SKY_SVG", include_str!("../brand/sky.svg")),
        )
        .with_navigation_handler(move |s| {
            initial.replace(false) && (s == "about:blank" || s.starts_with("data:text/html"))
        })
        .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
        .with_devtools(false)
        .with_hotkeys_zoom(false)
        .with_ipc_handler(move |req| {
            if req.body().len() <= 4_194_304
                && let Ok(cmd) = serde_json::from_str::<Value>(req.body())
                && cmd.is_array()
            {
                let _ = ipc.send_event(cmd);
            }
        })
        .build_as_child(&window)?;
    unsafe {
        let settings = ui.webview().Settings()?;
        settings.SetAreDefaultContextMenusEnabled(false)?;
        settings
            .cast::<ICoreWebView2Settings3>()?
            .SetAreBrowserAcceleratorKeysEnabled(false)?;
    }
    shortcuts(&ui, bus.clone(), true)?;
    unsafe {
        let failed = bus.clone();
        ui.webview().add_ProcessFailed(
            &webview2_com::ProcessFailedEventHandler::create(Box::new(move |_, args| {
                if let Some(args) = args {
                    let mut kind = COREWEBVIEW2_PROCESS_FAILED_KIND::default();
                    args.ProcessFailedKind(&mut kind)?;
                    if matches!(
                        kind,
                        COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED
                            | COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED
                    ) {
                        let _ = failed.send_event(json!(["crashed"]));
                    }
                }
                Ok(())
            })),
            &mut 0,
        )?;
    }
    let mut pages: HashMap<u64, WebView> = HashMap::new();
    // Private pages use a separate profile that only exists in memory.
    let mut privates: HashSet<u64> = HashSet::new();
    let shared: Rc<Shared> = Default::default();
    let updates = Arc::new(AtomicBool::new(false));
    {
        let (root, bus, updates) = (root.clone(), bus.clone(), updates.clone());
        std::thread::spawn(move || {
            loop {
                // Well after launch, so that it never competes with the first pages.
                std::thread::sleep(std::time::Duration::from_secs(
                    if update::rules_file(&root).is_file() {
                        20
                    } else {
                        2
                    },
                ));
                if updates.load(Relaxed)
                    && update::due(&root)
                    && let Ok(exe) = std::env::current_exe()
                {
                    let done = std::process::Command::new(exe)
                        .arg("--update")
                        .creation_flags(0x4000) // BELOW_NORMAL_PRIORITY_CLASS
                        .status();
                    if done.is_ok() && bus.send_event(json!(["updated"])).is_err() {
                        return;
                    }
                }
                std::thread::sleep(std::time::Duration::from_secs(1800));
            }
        });
    }
    // Only the notice of the current full screen may hide itself.
    let mut notice = 0u64;
    let mut strip = false;
    let mut clearing = false;
    let mut active = 0;
    let mut right = 0;
    let mut closing = false;
    // Addresses from other launches wait until the interface is ready.
    let mut waiting = Some(Vec::new());
    // Page that asked for full screen, or the active page after F11.
    let mut full: Option<u64> = None;
    let popups: Popups = Default::default();
    events.run(move |e, _, flow| {
        *flow = ControlFlow::Wait;
        match e {
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => {
                if closing || waiting.is_some() {
                    *flow = ControlFlow::Exit;
                } else {
                    closing = true;
                    emit(&ui, json!(["exit"]));
                }
            }
            Event::WindowEvent {
                event: WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. },
                ..
            } => {
                if strip {
                    fit_strip(&ui, &window);
                } else {
                    fit_shell(&ui, &window, active != 0 && pages.contains_key(&active), right);
                }
                if let Some(v) = pages.get(&active) {
                    let _ = v.set_bounds(if full.is_some() { rect(&window, 0, 0) } else { rect(&window, 88, right) });
                }
            }
            Event::UserEvent(m) => {
                let id = m[1].as_u64().unwrap_or(0);
                match m[0].as_str().unwrap_or("") {
                    "exit" => *flow = ControlFlow::Exit,
                    "crashed" => restart(started),
                    "minimize" => window.set_minimized(true),
                    "maximize" => window.set_maximized(!window.is_maximized()),
                    "drag" => {
                        let _ = window.drag_window();
                    }
                    "fullscreen" | "f11" => {
                        let target = if m[0] == "f11" { active } else { id };
                        let on = if m[0] == "f11" { full.is_none() } else { m[2] == true };
                        if target == active && let Some(v) = pages.get(&active) {
                            let was = full.is_some();
full = on.then_some(active);
                            notice += 1;
                            // Say which site filled the screen, so that it cannot pose as Windows.
                            let site = if on && m[0] != "f11" { v.url().ok().and_then(|u| privacy::host(&u)) } else { None };
                            emit(&ui, json!(["full", site, notice]));
                            let _ = ui.set_visible(!on || site.is_some());
                            raise(&ui, on && site.is_some());
                            window.set_fullscreen(on.then_some(Fullscreen::Borderless(None)));
                            let _ = v.set_bounds(if on { rect(&window, 0, 0) } else { rect(&window, 88, right) });
                            strip = on && site.is_some();
                            if strip {
                                fit_strip(&ui, &window);
                            } else {
                                fit_shell(&ui, &window, true, right);
                            }
                            if on || was {
 let _ = v.focus();
}
                        }
                    }
                    "fulldone" => {
                        if full.is_some() && m[1] == notice {
                            strip = false;
                            let _ = ui.set_visible(false);
                            raise(&ui, false);
                        }
                    }
                    "open" => {
                        window.set_minimized(false);
                        window.set_focus();
                        if m[1].as_str().is_some_and(allowed) {
                            match &mut waiting {
                                Some(list) => list.push(m),
                                None => emit(&ui, m),
                            }
                        }
                    }
                    "adopt" => {
                        // Creating a page pumps messages, so the borrow must end first.
                        let pending = popups.borrow_mut().remove(&m[2].as_u64().unwrap_or(0));
                        if let Some((args, deferral, private)) = pending {
                            let made = page(&window, ui.environment(), id, bus.clone(), right, shared.clone(), popups.clone(), private);
                            if let Ok(v) = made {
                                unsafe {
                                    let _ = args.SetNewWindow(&v.webview());
                                }
                                pages.insert(id, v);
                                if private {
                                    privates.insert(id);
                                }
                                fit_shell(&ui, &window, true, right);
                                let _ = ui.set_memory_usage_level(MemoryUsageLevel::Low);
                            } else {
                                emit(&ui, json!(["closed", id]));
                                emit(&ui, json!(["error", "Falha ao abrir a página."]));
                            }
                            unsafe {
                                let _ = deferral.Complete();
                            }
                        }
                    }
                    "linked" => {
                        if let Some(view) = pages.get(&id) {
                            let out = bus.clone();
                            let _ = view.evaluate_script_with_callback("!!window.opener", move |r| {
                                let _ = out.send_event(json!(["opener", id, r == "true"]));
                            });
                        }
                    }
                    "ready" => {
                        let bytes = fs::read(&file).unwrap_or_default();
                        let data = serde_json::from_slice::<Value>(&bytes).ok();
                        if data.is_none() && !bytes.is_empty() {
                            let _ = fs::copy(&file, file.with_extension("bak"));
                        }
                        shared.load(data.as_ref().unwrap_or(&Value::Null));
                        let _ = shared.apply(&ui);
                        updates.store(data.as_ref().is_none_or(|d| d["updates"] != false), Relaxed);
                        emit(&ui, json!(["init", data, destination(&requested, "").filter(|_| requested.contains("://"))]));
                        let past = fs::read(&past).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok());
                        emit(&ui, json!(["history", past]));
                        let _ = bus.send_event(json!(["version"]));
                        for m in waiting.take().into_iter().flatten() {
                            emit(&ui, m);
                        }
                    }
                    "save" => {
                        if update::replace(&file, m[1].to_string().as_bytes()).is_err() {
                            emit(
                                &ui,
                                json!(["error", "Não foi possível guardar as preferências."]),
                            );
                        }
                    }
                    "past" => {
                        let done = if m[1].as_array().is_some_and(|a| !a.is_empty()) {
                            update::replace(&past, m[1].to_string().as_bytes())
                        } else {
                            fs::remove_file(&past).or_else(|e| if e.kind() == std::io::ErrorKind::NotFound { Ok(()) } else { Err(e) })
                        };
                        if done.is_err() {
                            emit(&ui, json!(["error", "Não foi possível guardar o histórico."]));
                        }
                    }
                    "updated" | "version" => {
                        if m[0] == "updated" {
                            shields::reload();
                        }
                        let state = update::status(&root);
                        let lists = state["lists"].as_u64().filter(|_| update::rules_file(&root).is_file());
                        let latest = state["latest"].as_str().filter(|v| update::newer(v));
                        emit(&ui, json!(["version", env!("CARGO_PKG_VERSION"), env!("LIVY_LISTS"), lists, latest]));
                    }
                    "loaded" => {
                        if let Some(view) = pages.get(&id)
                            && let Some(url) = m[2].as_str()
                            && allowed(url)
                        {
                            sweep(view, &bus, &shared, id);
                            emit(&ui, m);
                        }
                    }
                    // Adverts often arrive after the page.
                    "sweep" => {
                        if let Some(view) = pages.get(&id) {
                            sweep(view, &bus, &shared, id);
                        }
                    }
                    "names" => {
                        if let Some(view) = pages.get(&id)
                            && let Some(js) = m[2][0].as_str().and_then(|url| shields::general(url, &m[2]))
                        {
                            let _ = view.evaluate_script(&js);
                        }
                    }
                    "mute" => {
                        if let Some(view) = pages.get(&id) {
                            unsafe {
                                let _ = view.webview().cast::<ICoreWebView2_8>().and_then(|v| v.SetIsMuted(m[2] == true));
                            }
                        }
                    }
                    "options" => {
                        shared.load(&m[1]);
                        updates.store(m[1]["updates"] != false, Relaxed);
                        for view in pages.values().chain([&ui]) {
                            let _ = shared.apply(view);
                        }
                        if m[2] == true && let Some(view) = pages.get(&active) {
                            let _ = view.reload();
                        }
                    }
                    "cleared" => {
                        clearing = false;
                        emit(&ui, m);
                    }
                    "find" => {
                        if let Some(view) = pages.get(&active) {
                            let _ = view.focus();
                            unsafe {
                                let _ = (|| {
                                    let options = ui.environment().cast::<ICoreWebView2Environment15>()?.CreateFindOptions()?;
                                    view.webview().cast::<ICoreWebView2_28>()?.Find()?.Start(
                                        &options,
                                        &webview2_com::FindStartCompletedHandler::create(Box::new(|_| Ok(()))),
                                    )
                                })();
                            }
                        }
                    }
                    "print" => {
                        if let Some(view) = pages.get(&active) {
                            unsafe {
                                let _ = view.webview().cast::<ICoreWebView2_16>().and_then(|v| v.ShowPrintUI(COREWEBVIEW2_PRINT_DIALOG_KIND_BROWSER));
                            }
                        }
                    }
                    "stats" => emit(
                        &ui,
                        json!([
                            "stats",
                            shared.blocked.get(),
                            pages.keys().filter(|&&id| id != 0).count()
                        ]),
                    ),
                    "extensions" | "error" | "download" | "manifest" => emit(&ui, m),
                    "refresh" | "enable" | "remove" | "install" | "review" | "clear" => {
                        // Extensions and stored data belong to the normal profile.
                        if pages.keys().all(|id| privates.contains(id))
                            && let Ok(v) = page(
                                &window,
                                ui.environment(),
                                0,
                                bus.clone(),
                                right,
                                shared.clone(),
                                popups.clone(),
                                false,
                            )
                        {
                            pages.insert(0, v);
                        }
                        let normal = pages.iter().find(|(id, _)| !privates.contains(id)).map(|(_, v)| v);
                        if m[0] == "clear" {
                            clearing = normal.is_some_and(|v| privacy::clear(v, bus.clone(), m[1] == true).is_ok());
                            if !clearing {
                                emit(&ui, json!(["cleared", m[1], false]));
                            }
                            return;
                        }
                        if normal
                            .is_none_or(|v| extensions::command(v, bus.clone(), m.clone()).is_err())
                        {
                            emit(
                                &ui,
                                json!([
                                    "error",
                                    "Extensões indisponíveis. Verifica o WebView2 e a pasta."
                                ]),
                            );
                        }
                    }
                    // The engine knows the exact history. Keep it before the page is released.
                    "scrolled" => {
                        let (stamp, y) = (m[2].clone(), m[3].clone());
                        if id != active && !y.is_null() && let Some(view) = pages.get(&id) {
                            let out = bus.clone();
                            let (s, p) = (stamp.clone(), y.clone());
                            let handler = webview2_com::CallDevToolsProtocolMethodCompletedHandler::create(
                                Box::new(move |_, text| {
                                    let h = serde_json::from_str::<Value>(&text).unwrap_or_default();
                                    let now = h["currentIndex"].as_u64().unwrap_or(0) as usize;
                                    let side = |keep: &dyn Fn(usize) -> bool| -> Vec<&str> {
                                        h["entries"].as_array().into_iter().flatten().enumerate()
                                            .filter(|(i, _)| keep(*i))
                                            .filter_map(|(_, e)| e["url"].as_str())
                                            .filter(|u| allowed(u))
                                            .collect()
                                    };
                                    let _ = out.send_event(json!(["safe", id, s, p, side(&|i| i < now), side(&|i| i > now)]));
                                    Ok(())
                                }),
                            );
                            if unsafe {
                                view.webview().CallDevToolsProtocolMethod(
                                    windows_core::w!("Page.getNavigationHistory"),
                                    windows_core::w!("{}"),
                                    &handler,
                                )
                            }.is_ok() {
                                return;
                            }
                        }
                        emit(&ui, json!(["safe", id, stamp, null]));
                    }
                    "scroll" if id == active => {
                        if let Some(view) = pages.get(&id)
                            && let Some(y) = m[2].as_u64()
                            && let Some(url) = m[3].as_str()
                        {
                            let _ = view.evaluate_script(&format!(
                                "if(location.href==={})window.scrollTo(0,{y})",
                                json!(url)
                            ));
                        }
                    }
                    "probe" if id != active => {
                        if let Some(view) = pages.get(&id) {
                            let out = bus.clone();
                            let stamp = m[2].clone();
                            if quiet(view) && view.evaluate_script_with_callback(PROBE,move|result|{let _=out.send_event(json!(["scrolled",id,stamp,result.parse::<u64>().ok()]));}).is_ok(){return}
                        }
                        emit(&ui, json!(["safe", id, m[2], null]));
                    }
                    "safe" => emit(&ui, m),
                    "discard" if id != active => {
                        pages.remove(&id);
                    }
                    "focus" => {
                        let _ = ui.focus();
                    }
                    "close" => {
                        pages.remove(&id);
                        privates.remove(&id);
                    }
                    "show" => {
                        if active != id
                            && let Some(v) = pages.get(&active)
                        {
                            let _ = v.set_visible(false);
                            let _ = v.set_memory_usage_level(MemoryUsageLevel::Low);
                        }
                        if let Some(old) = full.take() {
                            window.set_fullscreen(None);
                            strip = false;
                            let _ = ui.set_visible(true);
                            raise(&ui, false);
                            emit(&ui, json!(["full", null, 0]));
                            if let Some(v) = pages.get(&old) {
                                let _ = v.evaluate_script("document.fullscreenElement&&document.exitFullscreen()");
                            }
                        }
                        active = id;
                        let _ = ui.set_memory_usage_level(if pages.contains_key(&active) {
                            MemoryUsageLevel::Low
                        } else {
                            MemoryUsageLevel::Normal
                        });
                        right = if m[2] == true { 260 } else { 0 };
                        fit_shell(&ui,&window,pages.contains_key(&active),right);
                        if let Some(v) = pages.get(&id) {
                            let _ = v.set_bounds(rect(&window, 88, right));
                            let _ = v.set_memory_usage_level(MemoryUsageLevel::Normal);
                            let _ = v.set_visible(true);
                            let _ = v.focus();
                        } else {
                            let _ = ui.focus();
                        }
                    }
                    "go" if id == active => {
                        let Some(url) =
                            destination(m[2].as_str().unwrap_or(""), m[3].as_str().unwrap_or(""))
                        else {
                            emit(
                                &ui,
                                json!(["error", "Endereço inválido. Usa HTTP ou HTTPS."]),
                            );
                            return;
                        };
                        if let std::collections::hash_map::Entry::Vacant(slot) = pages.entry(id) {
                            match page(
                                &window,
                                ui.environment(),
                                id,
                                bus.clone(),
                                right,
                                shared.clone(),
                                popups.clone(),
                                m[4] == true,
                            ) {
                                Ok(v) => {
                                    if m[4] == true {
                                        privates.insert(id);
                                    }
                                    slot.insert(v);
                                }
                                Err(_) => {
                                    emit(
                                        &ui,
                                        json!([
                                            "error",
                                            "Não foi possível iniciar o WebView2 com proteção de rastreio."
                                        ]),
                                    );
                                    return;
                                }
                            }
                        }
                        if !clearing {
                            pages.remove(&0);
                        }
                        let v = &pages[&id];
                        if v.load_url(&url).is_ok() {fit_shell(&ui,&window,true,right);
                            let _ = ui.set_memory_usage_level(MemoryUsageLevel::Low);
                            let _ = v.focus();
                        } else {
                            emit(&ui, json!(["error", "Falha ao abrir a página."]));
                        }
                    }
                    "source" => {
                        if let Some(v) = pages.get(&id)
                            && let Ok(url) = v.url()
                            // A blank document must not keep showing the previous address.
                            && (openable(&url) || url == "about:blank")
                        {
                            let (mut back, mut next) = Default::default();
                            let mut title = Default::default();
                            unsafe {
                                let _ = v.webview().CanGoBack(&mut back);
                                let _ = v.webview().CanGoForward(&mut next);
                                let _ = v.webview().DocumentTitle(&mut title);
                            }
                            let title = webview2_com::take_pwstr(title);
                            emit(&ui, json!(["url", id, url, back.as_bool(), next.as_bool(), title.chars().take(180).collect::<String>(), shared.certificate_failed(&url)]));
                        }
                    }
                    "downloads" => unsafe {
                        if pages
                            .get(&active)
                            .unwrap_or(&ui)
                            .webview()
                            .cast::<ICoreWebView2_9>()
                            .and_then(|d| d.OpenDefaultDownloadDialog())
                            .is_err()
                        {
                            emit(&ui, json!(["error", "Transferências indisponíveis."]));
                        }
                    },
                    "back" | "forward" | "reload" => {
                        if let Some(v) = pages.get(&active) {
                            let _ = match m[0].as_str() {
                                Some("back") => v.go_back(),
                                Some("forward") => v.go_forward(),
                                _ => v.reload(),
                            };
                        }
                    }
                    "stop"=>if let Some(view)=pages.get(&active){unsafe{let _=view.webview().Stop();}},
                    "key" | "title" | "popup" | "loading" | "complete" | "closed" | "opener" | "stopped" | "audio" => emit(&ui, m),
                    _ => {}
                }
            }
            _ => {}
        }
 })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn web() {
        assert_eq!(
            destination("example.org/a b", "").unwrap(),
            "https://example.org/a%20b"
        );
        assert_eq!(
            destination("localhost:9000", "").unwrap(),
            "http://localhost:9000/"
        );
    }
    #[test]
    fn search() {
        assert_eq!(
            destination("olá & tu", "").unwrap(),
            "https://search.brave.com/search?q=ol%C3%A1+%26+tu"
        );
    }
    #[test]
    fn loopback_only() {
        assert_eq!(
            destination("127.test.example", "").unwrap(),
            "https://127.test.example/"
        );
        assert_eq!(destination("[::1]:8080", "").unwrap(), "http://[::1]:8080/");
        assert!(destination("https://example.org/\u{202e}a", "").is_none());
        assert_eq!(
            destination("192.168.1.1", "").unwrap(),
            "http://192.168.1.1/"
        );
        assert_eq!(destination("8.8.8.8", "").unwrap(), "https://8.8.8.8/");
    }
    #[test]
    fn altgr_types() {
        assert!(shortcut(50, true, false));
        assert!(!shortcut(50, true, true));
        assert!(shortcut(122, false, false));
        assert!(!shortcut(84, false, false));
    }
    #[test]
    fn generated_documents() {
        assert!(openable("blob:https://example.org/1234"));
        assert!(!openable("blob:file:///C:/test"));
        assert!(!openable("javascript:alert(1)"));
    }
    #[test]
    fn other_programs() {
        assert!(external("mailto:a@example.org"));
        for s in [
            "ms-msdt:/id",
            "search-ms:query=a",
            "file:///C:/a",
            "javascript:a",
            "https://a.pt",
        ] {
            assert!(!external(s));
        }
    }
    #[test]
    fn schemes() {
        for s in [
            "file:///C:/test",
            "javascript:alert(1)",
            "https://user:pass@example.org",
            "data:text/html,test",
            "",
        ] {
            assert!(destination(s, "").is_none());
            assert!(!allowed(s));
        }
    }
}
