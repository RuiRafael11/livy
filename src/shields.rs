use super::*;
use adblock::{Engine, request::Request};
use std::{
    cell::RefCell,
    io::Read,
    path::PathBuf,
    rc::Rc,
    sync::{Mutex, OnceLock},
    thread::JoinHandle,
};
use webview2_com::{WebResourceRequestedEventHandler, take_pwstr};
use windows_core::w;

thread_local! { static RULES:RefCell<Option<Engine>>=const {RefCell::new(None)}; }
static UPDATED: OnceLock<PathBuf> = OnceLock::new();
/// Lists that the updater compiled replace the embedded ones.
pub fn updated_rules(file: PathBuf) {
    let _ = UPDATED.set(file);
    // The lists get ready while the window opens, so the first page does not wait for them.
    *EARLY.lock().unwrap() = Some(std::thread::spawn(stored));
}
static EARLY: Mutex<Option<JoinHandle<Vec<u8>>>> = Mutex::new(None);
pub fn reload() {
    EARLY.lock().unwrap().take();
    RULES.with(|cell| cell.borrow_mut().take());
}
fn with_rules<T>(run: impl FnOnce(&Engine) -> T) -> T {
    RULES.with(|cell| run(cell.borrow_mut().get_or_insert_with(engine)))
}
fn embedded() -> Vec<u8> {
    let mut bytes = Vec::new();
    flate2::read::GzDecoder::new(&include_bytes!(concat!(env!("OUT_DIR"), "/rules.gz"))[..])
        .read_to_end(&mut bytes)
        .expect("embedded filters");
    bytes
}
fn stored() -> Vec<u8> {
    UPDATED
        .get()
        .and_then(|file| std::fs::read(file).ok())
        .unwrap_or_else(embedded)
}
fn load(bytes: Vec<u8>) -> Option<Engine> {
    let mut e = Engine::default();
    // The boxed slice is private, never changes and lives as long as the engine.
    // Its checksum rejects truncated or damaged content.
    unsafe { e.deserialize_from_owner(bytes.into_boxed_slice()) }.ok()?;
    sane(&e).then_some(e)
}
fn engine() -> Engine {
    let early = EARLY.lock().unwrap().take();
    let bytes = early.and_then(|t| t.join().ok()).unwrap_or_else(stored);
    load(bytes).unwrap_or_else(|| load(embedded()).expect("compiled filters"))
}
fn blocked(url: &str, source: &str, kind: &str, method: &str) -> bool {
    with_rules(|rules| matches(rules, url, source, kind, method))
}
fn matches(rules: &Engine, url: &str, source: &str, kind: &str, method: &str) -> bool {
    Request::new(url, source, kind, method)
        .is_ok_and(|r| rules.check_network_request(&r).should_block())
}
/// Blocks a well-known advert and leaves an ordinary page alone.
pub fn sane(rules: &Engine) -> bool {
    let from = "https://example.org/";
    let ad = "https://pagead2.googlesyndication.com/pagead/js/adsbygoogle.js";
    matches(rules, ad, from, "script", "GET")
        && !matches(rules, "https://example.org/site.js", from, "script", "GET")
}
pub fn cosmetic(view: &WebView, url: &str) {
    let selectors = with_rules(|rules| rules.url_cosmetic_resources(url).hide_selectors);
    if !selectors.is_empty() {
        let js = format!(
            "(()=>{{if(location.href!=={}||document.getElementById('livy-css'))return;let s=document.createElement('style');s.id='livy-css';s.textContent={}.map(x=>x+'{{display:none!important}}').join('\\n');document.documentElement.append(s)}})()",
            json!(url),
            json!(selectors)
        );
        let _ = view.evaluate_script(&js);
    }
}
pub fn install(view: &WebView, shared: Rc<Shared>) -> windows_core::Result<()> {
    let env = view.environment();
    let core = view.webview();
    unsafe {
        core.cast::<ICoreWebView2_22>()?
            .AddWebResourceRequestedFilterWithRequestSourceKinds(
                w!("*"),
                COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
                COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL,
            )?;
        let frames = shared.clone();
        core.add_FrameNavigationStarting(
            &webview2_com::NavigationStartingEventHandler::create(Box::new(move |sender, args| {
                if frames.protection.get()
                    && let (Some(sender), Some(args)) = (sender, args)
                {
                    let mut ptr = Default::default();
                    args.Uri(&mut ptr)?;
                    let url = take_pwstr(ptr);
                    sender.Source(&mut ptr)?;
                    let source = take_pwstr(ptr);
                    if frames.shielded(&source) && blocked(&url, &source, "subdocument", "GET") {
                        args.SetCancel(true)?;
                        frames.blocked.set(frames.blocked.get() + 1);
                    }
                }
                Ok(())
            })),
            &mut 0,
        )?;
        core.add_WebResourceRequested(
            &WebResourceRequestedEventHandler::create(Box::new(move |sender, args| {
                if !shared.protection.get() {
                    return Ok(());
                }
                let (Some(sender), Some(args)) = (sender, args) else {
                    return Ok(());
                };
                let mut context = COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL;
                args.ResourceContext(&mut context)?;
                let kind = match context {
                    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT => {
                        let mut dest = Default::default();
                        if args
                            .Request()?
                            .Headers()?
                            .GetHeader(w!("Sec-Fetch-Dest"), &mut dest)
                            .is_err()
                            || !matches!(take_pwstr(dest).as_str(), "iframe" | "frame")
                        {
                            return Ok(());
                        }
                        "subdocument"
                    }
                    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_SCRIPT => "script",
                    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_IMAGE => "image",
                    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_STYLESHEET => "stylesheet",
                    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FONT => "font",
                    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_MEDIA => "media",
                    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_PING => "ping",
                    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_WEBSOCKET => "websocket",
                    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_XML_HTTP_REQUEST
                    | COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FETCH => "xmlhttprequest",
                    _ => "other",
                };
                let mut ptr = Default::default();
                args.Request()?.Uri(&mut ptr)?;
                let url = take_pwstr(ptr);
                if !url.starts_with("https://") && !url.starts_with("http://") {
                    return Ok(());
                }
                sender.Source(&mut ptr)?;
                let source = take_pwstr(ptr);
                if !shared.shielded(&source) {
                    return Ok(());
                }
                args.Request()?.Method(&mut ptr)?;
                let method = take_pwstr(ptr);
                if blocked(&url, &source, kind, &method) {
                    let response = env.CreateWebResourceResponse(
                        None,
                        403,
                        w!("Blocked by Livy"),
                        w!("Cache-Control: no-store\r\nContent-Length: 0"),
                    )?;
                    args.SetResponse(&response)?;
                    shared.blocked.set(shared.blocked.get() + 1);
                }
                Ok(())
            })),
            &mut 0,
        )?;
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn damaged_update_is_ignored() {
        let mut e = Engine::default();
        let mut bytes = engine().serialize();
        let middle = bytes.len() / 2;
        bytes[middle] ^= 0xff;
        assert!(e.deserialize(&bytes).is_err());
        assert!(!sane(&Engine::default()));
    }
    #[test]
    fn filters() {
        assert!(blocked(
            "http://127.0.0.1:1234/ads/300.html",
            "http://127.0.0.1:1234/",
            "subdocument",
            "GET"
        ));
        assert!(blocked(
            "https://pagead2.googlesyndication.com/pagead/js/adsbygoogle.js",
            "https://example.org/",
            "script",
            "GET"
        ));
        assert!(!blocked(
            "https://example.org/site.js",
            "https://example.org/",
            "script",
            "GET"
        ));
    }
}
