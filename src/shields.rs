use super::*;
use adblock::{
    Engine, blocker::BlockerResult, cosmetic_filter_cache::ProceduralOrActionFilter,
    request::Request, resources::Resource,
};
use std::{
    cell::RefCell,
    io::Read,
    path::PathBuf,
    rc::Rc,
    sync::{Mutex, OnceLock},
    thread::JoinHandle,
};
use webview2_com::{WebResourceRequestedEventHandler, take_pwstr};
use windows::Win32::UI::Shell::SHCreateMemStream;
use windows_core::{HSTRING, w};

thread_local! { static RULES:RefCell<Option<Engine>>=const {RefCell::new(None)}; }
static UPDATED: OnceLock<PathBuf> = OnceLock::new();
static SCRIPTS: OnceLock<PathBuf> = OnceLock::new();
/// Lists that the updater compiled replace the embedded ones.
pub fn updated_rules(file: PathBuf, scripts: PathBuf) {
    let _ = UPDATED.set(file);
    let _ = SCRIPTS.set(scripts);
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
    if let Some(scripts) = SCRIPTS
        .get()
        .and_then(|file| std::fs::read(file).ok())
        .and_then(|bytes| serde_json::from_slice::<Vec<Resource>>(&bytes).ok())
    {
        e.use_resources(scripts);
    }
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
fn blocked(url: &str, source: &str, kind: &str, method: &str) -> Option<BlockerResult> {
    with_rules(|rules| check(rules, url, source, kind, method))
}
fn check(
    rules: &Engine,
    url: &str,
    source: &str,
    kind: &str,
    method: &str,
) -> Option<BlockerResult> {
    let request = Request::new(url, source, kind, method).ok()?;
    Some(rules.check_network_request(&request)).filter(BlockerResult::should_block)
}
/// Blocks a well-known advert and leaves an ordinary page alone.
pub fn sane(rules: &Engine) -> bool {
    let from = "https://example.org/";
    let ad = "https://pagead2.googlesyndication.com/pagead/js/adsbygoogle.js";
    check(rules, ad, from, "script", "GET").is_some()
        && check(rules, "https://example.org/site.js", from, "script", "GET").is_none()
}
/// The lists can name a harmless file to answer with, as a data address.
fn stand_in(data: &str) -> Option<(&str, Vec<u8>)> {
    use base64::{Engine, prelude::BASE64_STANDARD};
    let (kind, body) = data.strip_prefix("data:")?.split_once(";base64,")?;
    Some((kind, BASE64_STANDARD.decode(body).ok()?))
}
/// Runs in the page before its own code: hides adverts and applies the scripts that the
/// lists name for this site. It checks the site, because a registered script also reaches frames.
pub fn startup(url: &str) -> Option<String> {
    let site = privacy::host(url)?;
    let found = with_rules(|rules| rules.url_cosmetic_resources(url));
    let mut css: Vec<String> = found
        .hide_selectors
        .iter()
        .map(|s| format!("{s}{{display:none!important}}"))
        .collect();
    css.extend(
        found
            .procedural_actions
            .iter()
            .filter_map(|text| serde_json::from_str::<ProceduralOrActionFilter>(text).ok())
            .filter_map(|rule| rule.as_css())
            .map(|(selector, style)| format!("{selector}{{{style}}}")),
    );
    if css.is_empty() && found.injected_script.is_empty() {
        return None;
    }
    // One invalid rule does not affect the others.
    Some(format!(
        "(()=>{{if(location.hostname!=={})return;const k=Symbol.for('livy');if(k in self)return;Object.defineProperty(self,k,{{value:1}});try{{const s=new CSSStyleSheet();s.replaceSync({});document.adoptedStyleSheets=[...document.adoptedStyleSheets,s]}}catch{{}}\nconst scriptletGlobals={{}};\n{}\n}})()",
        json!(site),
        json!(css.join("\n")),
        found.injected_script
    ))
}
/// Names in use on the page. The lists have too many general rules to send all of them.
pub const NAMES: &str = "(()=>{const c=new Set,i=new Set;for(const e of document.querySelectorAll('[class],[id]')){if(e.id&&i.size<3000)i.add(e.id);if(c.size<6000)for(const n of e.classList)c.add(n)}return[location.href,[...c],[...i]]})()";
/// Hides adverts that general rules recognise by those names.
pub fn general(url: &str, names: &Value) -> Option<String> {
    let list = |v: &Value| -> Vec<String> {
        v.as_array()
            .into_iter()
            .flatten()
            .filter_map(|n| n.as_str().map(str::to_owned))
            .collect()
    };
    let found = with_rules(|rules| {
        let site = rules.url_cosmetic_resources(url);
        if site.generichide {
            return Vec::new();
        }
        rules.hidden_class_id_selectors(list(&names[1]), list(&names[2]), &site.exceptions)
    });
    if found.is_empty() {
        return None;
    }
    let css: Vec<_> = found
        .iter()
        .map(|s| format!("{s}{{display:none!important}}"))
        .collect();
    Some(format!(
        "if(location.href==={}){{const k=Symbol.for('livy-css');if(!(k in self)){{Object.defineProperty(self,k,{{value:new CSSStyleSheet()}});document.adoptedStyleSheets=[...document.adoptedStyleSheets,self[k]]}}self[k].replaceSync({})}}",
        json!(url),
        json!(css.join("\n"))
    ))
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
                    if frames.shielded(&source)
                        && blocked(&url, &source, "subdocument", "GET").is_some()
                    {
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
                if let Some(result) = blocked(&url, &source, kind, &method) {
                    let response = match result.redirect.as_deref().and_then(stand_in) {
                        Some((kind, body)) => env.CreateWebResourceResponse(
                            SHCreateMemStream(Some(&body)).as_ref(),
                            200,
                            w!("OK"),
                            &HSTRING::from(format!(
                                "Cache-Control: no-store\r\nAccess-Control-Allow-Origin: *\r\nContent-Type: {kind}"
                            )),
                        )?,
                        None => env.CreateWebResourceResponse(
                            None,
                            403,
                            w!("Blocked by Livy"),
                            w!("Cache-Control: no-store\r\nContent-Length: 0"),
                        )?,
                    };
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
        let hit = |url, source, kind| blocked(url, source, kind, "GET").is_some();
        let local = "http://127.0.0.1:1234/";
        assert!(hit(
            "http://127.0.0.1:1234/ads/300.html",
            local,
            "subdocument"
        ));
        let from = "https://example.org/";
        assert!(hit(
            "https://pagead2.googlesyndication.com/pagead/js/adsbygoogle.js",
            from,
            "script"
        ));
        assert!(!hit("https://example.org/site.js", from, "script"));
    }
    #[test]
    fn general_rules_use_page_names() {
        let names = json!(["", ["PrintAd-Slider", "article"], []]);
        let js = general("https://example.org/", &names).unwrap();
        assert!(js.contains(".PrintAd-Slider") && !js.contains(".article"));
        assert!(general("https://example.org/", &json!(["", ["article"], []])).is_none());
    }
    #[test]
    fn stand_ins() {
        let (kind, body) = stand_in("data:text/plain;base64,b2s=").unwrap();
        assert_eq!((kind, body.as_slice()), ("text/plain", &b"ok"[..]));
        assert!(stand_in("https://example.org/").is_none());
    }
}
