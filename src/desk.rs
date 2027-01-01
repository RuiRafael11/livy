//! Windows, and tabs that move between them.
use super::*;
use tao::{
    dpi::{LogicalSize as Size, PhysicalPosition, PhysicalSize},
    event_loop::EventLoopWindowTarget,
    platform::windows::{WindowBuilderExtWindows, WindowExtWindows},
    window::WindowBuilder,
};
use windows::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
    Graphics::Dwm::{
        DWMWA_CLOAKED, DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_USE_IMMERSIVE_DARK_MODE,
        DwmExtendFrameIntoClientArea, DwmGetWindowAttribute, DwmSetWindowAttribute,
    },
    UI::{
        Input::KeyboardAndMouse::{GetAsyncKeyState, VK_ESCAPE, VK_LBUTTON, VK_RBUTTON},
        Shell::{DefSubclassProc, SetWindowSubclass},
        WindowsAndMessaging::*,
    },
};

type Failure = Box<dyn std::error::Error>;
/// Experiment: 0 today's look, 1 new look without transparency, 2 acrylic, 3 mica.
pub fn glass() -> i32 {
    std::env::var("LIVY_GLASS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(0)
}
/// Height of the tab strip.
const STRIP: f64 = 40.0;
/// Page identifiers stay unique when a tab changes windows.
const RANGE: u64 = 1_000_000;

/// The window that the user activated last. It receives addresses from other programs.
static LAST: AtomicU64 = AtomicU64::new(1);
static MOVED: AtomicBool = AtomicBool::new(false);
static NOTIFIED: AtomicBool = AtomicBool::new(false);
thread_local!(static EVENTS: RefCell<Option<EventLoopProxy<(u64, Value)>>> = const { RefCell::new(None) });

pub struct Win {
    pub id: u64,
    pub pages: HashMap<u64, Page>,
    pub ui: WebView,
    pub active: u64,
    pub right: u32,
    // Page that asked for full screen, or the active page after F11.
    pub full: Option<u64>,
    // Only the notice of the current full screen may hide itself.
    pub notice: u64,
    pub strip: bool,
    pub clearing: bool,
    pub closing: bool,
    /// Number of tabs, including those without a page.
    pub count: u64,
    pub bus: Bus,
    // Messages wait until the interface is ready.
    waiting: RefCell<Option<Vec<Value>>>,
    // A window opened from another one starts with this instead of the last session.
    fresh: Value,
    session: Value,
    // Last, because the views above live inside it.
    pub window: Window,
}
impl Win {
    pub fn ready(&self) -> bool {
        self.waiting.borrow().is_none()
    }
    pub fn tell(&self, m: Value) {
        match &mut *self.waiting.borrow_mut() {
            Some(list) => list.push(m),
            None => emit(&self.ui, m),
        }
    }
    pub fn fit(&self) {
        let page = self.pages.get(&self.active);
        if self.strip {
            fit_strip(&self.ui, &self.window);
        } else {
            fit_shell(&self.ui, &self.window, page.is_some(), self.right);
        }
        if let Some(v) = page {
            let _ = v.set_bounds(if self.full.is_some() {
                rect(&self.window, 0, 0)
            } else {
                rect(&self.window, 88, self.right)
            });
        }
    }
    /// Menus and lists of a page open at the place that the engine last knew.
    pub fn moved(&self) {
        let page = self.pages.get(&self.active).map(|p| &p.view);
        for view in page.into_iter().chain([&self.ui]) {
            unsafe {
                let _ = view.controller().NotifyParentWindowPositionChanged();
            }
        }
    }
    fn hwnd(&self) -> HWND {
        HWND(self.window.hwnd() as _)
    }
    fn receive(&mut self, id: u64, page: Option<Page>) {
        if let Some(page) = page {
            page.owner.store(self.id, Relaxed);
            let _ = page.reparent(self.window.hwnd());
            self.pages.insert(id, page);
        }
    }
}
pub struct App {
    pub shared: Rc<Shared>,
    pub popups: Popups,
    root: PathBuf,
    file: PathBuf,
    past: PathBuf,
    requested: String,
    updates: Arc<AtomicBool>,
    proxy: EventLoopProxy<(u64, Value)>,
    prefs: Value,
    serial: u64,
    /// Window whose tab strip is under the one being moved.
    over: Option<u64>,
}
impl App {
    pub fn new(
        root: PathBuf,
        requested: String,
        updates: Arc<AtomicBool>,
        proxy: EventLoopProxy<(u64, Value)>,
    ) -> Self {
        EVENTS.set(Some(proxy.clone()));
        App {
            shared: Default::default(),
            popups: Default::default(),
            file: root.join("settings.json"),
            past: root.join("history.json"),
            root,
            requested,
            updates,
            proxy,
            prefs: Value::Null,
            serial: 0,
            over: None,
        }
    }
    pub fn window(
        &mut self,
        target: &EventLoopWindowTarget<(u64, Value)>,
        size: Option<PhysicalSize<u32>>,
        interface: impl FnOnce(&Window, &Bus) -> std::result::Result<WebView, Failure>,
    ) -> std::result::Result<Win, Failure> {
        self.serial += 1;
        let id = self.serial;
        let glass = glass();
        let mut builder = WindowBuilder::new()
            .with_title("Livy")
            .with_decorations(false)
            .with_undecorated_shadow(true)
            .with_window_icon(
                tao::window::Icon::from_rgba(include_bytes!("icon.rgba").to_vec(), 64, 64).ok(),
            )
            .with_inner_size(Size::new(1150, 760))
            .with_min_inner_size(Size::new(560, 420));
        builder = if glass >= 2 {
            builder
                .with_transparent(true)
                .with_no_redirection_bitmap(std::env::var_os("LIVY_KEEP").is_none())
        } else {
            builder.with_background_color((24, 29, 41, 255))
        };
        if let Some(size) = size {
            builder = builder.with_inner_size(size);
        }
        // Opened from another window: it appears in its place, not where Windows would put it.
        let window = builder.with_visible(id == 1).build(target)?;
        if glass >= 2 {
            let all = windows::Win32::UI::Controls::MARGINS {
                cxLeftWidth: -1,
                cxRightWidth: -1,
                cyTopHeight: -1,
                cyBottomHeight: -1,
            };
            unsafe { DwmExtendFrameIntoClientArea(HWND(window.hwnd() as _), &all)? };
            let (dark, kind) = (1i32, if glass == 2 { 3i32 } else { 2i32 });
            for (what, value) in [
                (DWMWA_USE_IMMERSIVE_DARK_MODE, &dark),
                (DWMWA_SYSTEMBACKDROP_TYPE, &kind),
            ] {
                unsafe {
                    DwmSetWindowAttribute(
                        HWND(window.hwnd() as _),
                        what,
                        value as *const i32 as _,
                        4,
                    )?;
                }
            }
        }
        unsafe {
            let _ = SetWindowSubclass(HWND(window.hwnd() as _), Some(watch), 1, id as usize);
        }
        if id != 1 {
            if let Some(size) = size {
                place(&window, size);
            }
            window.set_visible(true);
            window.set_focus();
        }
        let bus = Bus {
            proxy: self.proxy.clone(),
            window: Arc::new(AtomicU64::new(id)),
        };
        let ui = interface(&window, &bus)?;
        Ok(Win {
            id,
            pages: HashMap::new(),
            ui,
            active: 0,
            right: 0,
            full: None,
            notice: 0,
            strip: false,
            clearing: false,
            closing: false,
            count: 1,
            bus,
            waiting: RefCell::new(Some(Vec::new())),
            fresh: Value::Null,
            session: Value::Null,
            window,
        })
    }
    /// Everything that involves more than one window. The rest goes to `handle`.
    pub fn dispatch(
        &mut self,
        target: &EventLoopWindowTarget<(u64, Value)>,
        windows: &mut BTreeMap<u64, Win>,
        mut from: u64,
        m: Value,
    ) {
        let name = m[0].as_str().unwrap_or("").to_owned();
        let id = m[if name == "popup" { 2 } else { 1 }].as_u64().unwrap_or(0);
        if from == 0 || !windows.contains_key(&from) {
            let last = LAST.load(Relaxed);
            match name.as_str() {
                "open" | "updated" => {
                    from = if windows.contains_key(&last) {
                        last
                    } else {
                        windows.keys().next().copied().unwrap_or(0)
                    }
                }
                // Sent by a page just before it moved out of a window that then closed.
                _ if id != 0 => {}
                _ => return,
            }
        }
        // The same, while the previous window is still open.
        if id != 0
            && matches!(
                name.as_str(),
                "title"
                    | "loaded"
                    | "source"
                    | "loading"
                    | "complete"
                    | "audio"
                    | "download"
                    | "opener"
                    | "stopped"
                    | "names"
                    | "closed"
                    | "popup"
            )
            && let Some(owner) = windows.values().find(|w| w.pages.contains_key(&id))
        {
            from = owner.id;
        }
        let open = |id: &u64| *id != from && windows.contains_key(id);
        let to = m[3].as_u64().filter(open);
        let Some(w) = windows.get_mut(&from) else {
            return;
        };
        match name.as_str() {
            "exit" => {
                // The last window keeps its tabs for the next launch.
                windows.remove(&from);
                if !windows.is_empty() {
                    self.write(windows);
                }
            }
            "open" => {
                w.window.set_minimized(false);
                w.window.set_focus();
                if m[1].as_str().is_some_and(allowed) {
                    w.tell(m);
                }
            }
            "ready" => self.ready(w),
            "save" => {
                let mut prefs = m[1].clone();
                w.session = json!([prefs["session"].take(), prefs["active"].take()]);
                if prefs != self.prefs {
                    for other in windows.values().filter(|o| o.id != from) {
                        other.tell(json!(["sync", prefs]));
                    }
                    self.prefs = prefs;
                }
                if !self.write(windows) {
                    windows[&from].tell(json!([
                        "error",
                        "Não foi possível guardar as preferências."
                    ]));
                }
            }
            "past" => {
                let some = m[1].as_array().is_some_and(|a| !a.is_empty());
                let done = if some {
                    update::replace(&self.past, m[1].to_string().as_bytes())
                } else {
                    fs::remove_file(&self.past).or_else(|e| {
                        if e.kind() == std::io::ErrorKind::NotFound {
                            Ok(())
                        } else {
                            Err(e)
                        }
                    })
                };
                if done.is_err() {
                    w.tell(json!(["error", "Não foi possível guardar o histórico."]));
                }
                if some || m[2] == true {
                    for other in windows.values().filter(|o| o.id != from) {
                        other.tell(json!(["history", m[1]]));
                    }
                }
            }
            "options" => {
                self.shared.load(&m[1]);
                self.updates.store(m[1]["updates"] != false, Relaxed);
                if m[2] == true
                    && let Some(view) = w.pages.get(&w.active)
                {
                    let _ = view.reload();
                }
                for w in windows.values() {
                    for view in w.pages.values().map(|p| &p.view).chain([&w.ui]) {
                        let _ = self.shared.apply(view);
                    }
                }
            }
            "updated" => {
                shields::reload();
                for w in windows.values() {
                    self.version(w);
                }
            }
            "window" => {
                let size = normal_size(w);
                let env = w.ui.environment();
                if let Ok(mut new) = self.window(target, Some(size), |window, bus| {
                    interface(
                        WebViewBuilder::new().with_environment(env.clone()),
                        window,
                        bus,
                    )
                }) {
                    new.fresh = json!({ "private": m[1] == true });
                    windows.insert(new.id, new);
                }
            }
            "detach" => {
                let size = normal_size(w);
                let env = w.ui.environment();
                let page = w.pages.remove(&id);
                let made = self.window(target, Some(size), |window, bus| {
                    // The page is visible at once, while its new interface starts.
                    if let Some(page) = &page {
                        let _ = page.reparent(window.hwnd());
                        let _ = page.set_bounds(rect(window, 88, 0));
                        let _ = page.set_visible(true);
                    }
                    interface(
                        WebViewBuilder::new().with_environment(env.clone()),
                        window,
                        bus,
                    )
                });
                let Ok(mut new) = made else {
                    // Without a new window, the tab goes back to where it was.
                    let w = windows.get_mut(&from).unwrap();
                    w.receive(id, page);
                    w.tell(json!(["take", m[2], null]));
                    w.tell(json!(["error", "Não foi possível abrir outra janela."]));
                    return;
                };
                new.fresh = json!({ "tab": m[2] });
                new.active = id;
                new.receive(id, page);
                raise(&new.ui, false);
                new.fit();
                place(&new.window, size);
                if pressed() {
                    // Windows takes over the movement, including snapping to the edges.
                    let _ = new.window.drag_window();
                } else {
                    let _ = new.bus.send_event(json!(["dropped"]));
                }
                windows.insert(new.id, new);
            }
            "moving" => {
                NOTIFIED.store(false, Relaxed);
                let over = (w.count == 1).then(|| under(windows, from)).flatten();
                self.mark(windows, over.map(|(id, _)| id));
            }
            "dropped" => {
                self.mark(windows, None);
                let w = &windows[&from];
                if w.count == 1
                    && let Some((over, x)) = under(windows, from)
                {
                    w.tell(json!(["give", over, x]));
                }
            }
            "merge" => {
                let Some(to) = to else {
                    w.tell(json!(["take", m[2], null]));
                    return;
                };
                let page = w.pages.remove(&id);
                let over = windows.get_mut(&to).unwrap();
                over.receive(id, page);
                raise(&over.ui, false);
                over.tell(json!(["take", m[2], m[4]]));
                over.window.set_focus();
                windows.remove(&from);
                self.write(windows);
            }
            "version" => self.version(w),
            _ => handle(self, w, m),
        }
    }
    fn mark(&mut self, windows: &BTreeMap<u64, Win>, over: Option<u64>) {
        if self.over != over {
            for (id, on) in [(self.over, false), (over, true)] {
                if let Some(w) = id.and_then(|id| windows.get(&id)) {
                    w.tell(json!(["over", on]));
                }
            }
            self.over = over;
        }
    }
    fn ready(&mut self, w: &mut Win) {
        let waiting = w.waiting.take();
        let mut url = None;
        if w.fresh.is_null() {
            let bytes = fs::read(&self.file).unwrap_or_default();
            let data = serde_json::from_slice::<Value>(&bytes).ok();
            if data.is_none() && !bytes.is_empty() {
                let _ = fs::copy(&self.file, self.file.with_extension("bak"));
            }
            self.shared.load(data.as_ref().unwrap_or(&Value::Null));
            self.updates
                .store(data.as_ref().is_none_or(|d| d["updates"] != false), Relaxed);
            self.prefs = data.unwrap_or_default();
            url = destination(&self.requested, "").filter(|_| self.requested.contains("://"));
        }
        let _ = self.shared.apply(&w.ui);
        let fresh = w.fresh.take();
        w.tell(json!(["init", self.prefs, url, (w.id - 1) * RANGE, fresh]));
        let past = fs::read(&self.past)
            .ok()
            .and_then(|b| serde_json::from_slice::<Value>(&b).ok());
        if past.is_some() {
            w.tell(json!(["history", past]));
        }
        self.version(w);
        for m in waiting.into_iter().flatten() {
            w.tell(m);
        }
    }
    fn version(&self, w: &Win) {
        let state = update::status(&self.root);
        let lists = state["lists"]
            .as_u64()
            .filter(|_| update::rules_file(&self.root).is_file());
        let latest = state["latest"].as_str().filter(|v| update::newer(v));
        w.tell(json!([
            "version",
            env!("CARGO_PKG_VERSION"),
            env!("LIVY_LISTS"),
            lists,
            latest
        ]));
    }
    /// The next launch opens the tabs of all windows in one.
    fn write(&self, windows: &BTreeMap<u64, Win>) -> bool {
        let (session, active) = join(
            windows.values().map(|w| (w.id, &w.session)),
            LAST.load(Relaxed),
        );
        let mut data = self.prefs.clone();
        if !data.is_object() {
            return true;
        }
        data["session"] = session;
        data["active"] = active;
        update::replace(&self.file, data.to_string().as_bytes()).is_ok()
    }
}
fn join<'a>(sessions: impl Iterator<Item = (u64, &'a Value)>, last: u64) -> (Value, Value) {
    let (mut all, mut active) = (Vec::new(), -1);
    for (id, session) in sessions {
        let chosen = session[1].as_i64().unwrap_or(-1);
        if chosen >= 0 && (active < 0 || id == last) {
            active = all.len() as i64 + chosen;
        }
        all.extend(session[0].as_array().into_iter().flatten().cloned());
    }
    (all.into(), active.into())
}
fn normal_size(w: &Win) -> PhysicalSize<u32> {
    if w.window.is_maximized() || w.window.fullscreen().is_some() {
        Size::new(1150, 760).to_physical(w.window.scale_factor())
    } else {
        w.window.inner_size()
    }
}
fn cursor() -> POINT {
    let mut point = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut point);
    }
    point
}
/// Puts the first tab of a window under the pointer.
fn place(window: &Window, size: PhysicalSize<u32>) {
    let (point, scale) = (cursor(), window.scale_factor());
    let left = (110.0 * scale).min(size.width as f64 / 2.0);
    window.set_outer_position(PhysicalPosition::new(
        point.x - left as i32,
        point.y - (STRIP / 2.0 * scale) as i32,
    ));
}
fn pressed() -> bool {
    unsafe {
        let button = if GetSystemMetrics(SM_SWAPBUTTON) != 0 {
            VK_RBUTTON
        } else {
            VK_LBUTTON
        };
        GetAsyncKeyState(button.0 as i32) < 0
    }
}
/// The Livy window whose tab strip is right below the pointer and the moved window.
fn under(windows: &BTreeMap<u64, Win>, moved: u64) -> Option<(u64, f64)> {
    if windows.len() < 2 {
        return None;
    }
    let point = cursor();
    let mut next = windows[&moved].hwnd();
    unsafe {
        while let Ok(window) = GetWindow(next, GW_HWNDNEXT) {
            next = window;
            let mut area = RECT::default();
            let style = GetWindowLongPtrW(window, GWL_EXSTYLE) as u32;
            if !IsWindowVisible(window).as_bool()
                || IsIconic(window).as_bool()
                || style & WS_EX_TRANSPARENT.0 != 0
                || GetWindowRect(window, &mut area).is_err()
                || !(area.left..area.right).contains(&point.x)
                || !(area.top..area.bottom).contains(&point.y)
            {
                continue;
            }
            let mut cloaked = 0u32;
            let _ = DwmGetWindowAttribute(
                window,
                DWMWA_CLOAKED,
                &mut cloaked as *mut _ as *mut _,
                size_of::<u32>() as u32,
            );
            if cloaked != 0 {
                continue;
            }
            // Any other program in between hides the strip.
            let w = windows.values().find(|w| w.hwnd() == window)?;
            let scale = w.window.scale_factor();
            let inside = (point.y - area.top) as f64 <= STRIP * scale + 8.0;
            return (inside && w.full.is_none() && w.ready() && !w.closing)
                .then(|| (w.id, (point.x - area.left) as f64 / scale));
        }
    }
    None
}
fn post(id: usize, name: &str) {
    EVENTS.with_borrow(|events| {
        if let Some(events) = events {
            let _ = events.send_event((id as u64, json!([name])));
        }
    });
}
/// Alt on its own asks for a menu bar that Livy does not have. Windows would then wait inside
/// this window for a menu choice, and the engine would wait for the window. Alt+Space still works.
/// The other messages follow a window while the user moves it.
unsafe extern "system" fn watch(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _: usize,
    id: usize,
) -> LRESULT {
    match message {
        WM_SYSCOMMAND if wparam.0 as u32 & 0xfff0 == SC_KEYMENU && lparam.0 == 0 => {
            return LRESULT(0);
        }
        // Windows paints a flat colour instead of the glass in inactive windows.
        WM_NCACTIVATE if glass() >= 2 => {
            return unsafe { DefSubclassProc(window, message, WPARAM(1), lparam) };
        }
        WM_ACTIVATE if wparam.0 & 0xffff != 0 => LAST.store(id as u64, Relaxed),
        WM_ENTERSIZEMOVE => MOVED.store(false, Relaxed),
        WM_MOVING => {
            MOVED.store(true, Relaxed);
            if !NOTIFIED.swap(true, Relaxed) {
                post(id, "moving");
            }
        }
        // Escape puts the window back, so nothing was dropped.
        WM_EXITSIZEMOVE
            if MOVED.swap(false, Relaxed)
                && unsafe { GetAsyncKeyState(VK_ESCAPE.0 as i32) } >= 0 =>
        {
            post(id, "dropped");
        }
        _ => {}
    }
    unsafe { DefSubclassProc(window, message, wparam, lparam) }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn session_of_all_windows() {
        let (a, b) = (json!([[["a", ""], ["b", ""]], 1]), json!([[["c", ""]], 0]));
        let all = |last| join([(1, &a), (2, &b)].into_iter(), last);
        assert_eq!(all(1), (json!([["a", ""], ["b", ""], ["c", ""]]), json!(1)));
        assert_eq!(all(2).1, json!(2));
        assert_eq!(
            join([(1, &Value::Null)].into_iter(), 1),
            (json!([]), json!(-1))
        );
    }
}
