use super::*;
use adblock::{Engine, request::Request};
use std::{
    cell::{Cell, OnceCell},
    io::Read,
    rc::Rc,
};
use webview2_com::{WebResourceRequestedEventHandler, take_pwstr};
use windows_core::w;

thread_local! { static RULES:OnceCell<Engine>=const {OnceCell::new()}; }
fn engine() -> Engine {
    let mut bytes = Vec::new();
    flate2::read::GzDecoder::new(&include_bytes!(concat!(env!("OUT_DIR"), "/rules.gz"))[..])
        .read_to_end(&mut bytes)
        .expect("embedded filters");
    let mut e = Engine::default();
    // The private, immutable allocation is built from the embedded filter archive.
    // The engine owns it for its entire lifetime. No external files are deserialized.
    unsafe { e.deserialize_from_owner(bytes.into_boxed_slice()) }.expect("compiled filters");
    e
}
fn blocked(url: &str, source: &str, kind: &str, method: &str) -> bool {
    Request::new(url, source, kind, method).is_ok_and(|r| {
        RULES.with(|cell| {
            cell.get_or_init(engine)
                .check_network_request(&r)
                .should_block()
        })
    })
}
pub fn cosmetic(view: &WebView, url: &str) {
    let selectors = RULES.with(|cell| {
        cell.get_or_init(engine)
            .url_cosmetic_resources(url)
            .hide_selectors
    });
    if !selectors.is_empty() {
        let js = format!(
            "(()=>{{if(location.href!=={}||document.getElementById('livy-css'))return;let s=document.createElement('style');s.id='livy-css';s.textContent={}.map(x=>x+'{{display:none!important}}').join('\\n');document.documentElement.append(s)}})()",
            json!(url),
            json!(selectors)
        );
        let _ = view.evaluate_script(&js);
    }
}
pub fn install(
    view: &WebView,
    enabled: Rc<Cell<bool>>,
    count: Rc<Cell<u64>>,
) -> windows_core::Result<()> {
    let env = view.environment();
    let core = view.webview();
    unsafe {
        core.cast::<ICoreWebView2_22>()?
            .AddWebResourceRequestedFilterWithRequestSourceKinds(
                w!("*"),
                COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
                COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL,
            )?;
        let frame_enabled = enabled.clone();
        let frame_count = count.clone();
        core.add_FrameNavigationStarting(
            &webview2_com::NavigationStartingEventHandler::create(Box::new(move |sender, args| {
                if frame_enabled.get()
                    && let (Some(sender), Some(args)) = (sender, args)
                {
                    let mut ptr = Default::default();
                    args.Uri(&mut ptr)?;
                    let url = take_pwstr(ptr);
                    sender.Source(&mut ptr)?;
                    if blocked(&url, &take_pwstr(ptr), "subdocument", "GET") {
                        args.SetCancel(true)?;
                        frame_count.set(frame_count.get() + 1);
                    }
                }
                Ok(())
            })),
            &mut 0,
        )?;
        core.add_WebResourceRequested(
            &WebResourceRequestedEventHandler::create(Box::new(move |sender, args| {
                if !enabled.get() {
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
                    count.set(count.get() + 1);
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
