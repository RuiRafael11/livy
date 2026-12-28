//! Filter lists and version check. Runs in a short-lived process, so that the memory
//! used to compile the lists goes back to Windows as soon as it ends.
use crate::shields;
use serde_json::{Value, json};
use std::{
    fs, io,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};
use windows::Win32::Networking::WinHttp::*;
use windows_core::{HSTRING, PCWSTR, w};

pub const DAY: u64 = 86_400;
pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}
/// The compiled format belongs to one version of Livy. Another version ignores the file.
pub fn rules_file(root: &Path) -> PathBuf {
    root.join(concat!("filters-", env!("CARGO_PKG_VERSION"), ".dat"))
}
pub fn status(root: &Path) -> Value {
    fs::read(root.join("update.json"))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_else(|| json!({}))
}
pub fn due(root: &Path) -> bool {
    let last = status(root)["checked"].as_u64().unwrap_or(0);
    // A clock that moved back must not stop updates.
    let now = now();
    last > now || now - last > DAY || !rules_file(root).is_file()
}
/// Replaces the file in one step, so that a crash leaves the old or the new content.
pub fn replace(file: &Path, bytes: &[u8]) -> io::Result<()> {
    let tmp = file.with_extension("tmp");
    fs::write(&tmp, bytes)?;
    // Antivirus or backup tools can hold the file for a moment.
    for _ in 0..4 {
        if fs::rename(&tmp, file).is_ok() {
            return Ok(());
        }
        std::thread::sleep(std::time::Duration::from_millis(15));
    }
    fs::rename(&tmp, file)
}

struct Handle(*mut core::ffi::c_void);
impl Drop for Handle {
    fn drop(&mut self) {
        let _ = unsafe { WinHttpCloseHandle(self.0) };
    }
}
fn handle(raw: *mut core::ffi::c_void) -> windows_core::Result<Handle> {
    if raw.is_null() {
        Err(windows_core::Error::from_thread())
    } else {
        Ok(Handle(raw))
    }
}
/// HTTPS only. Windows validates the certificate and refuses a redirect to HTTP.
fn fetch(host: &str, path: &str, limit: usize) -> windows_core::Result<Vec<u8>> {
    let fail = || windows_core::Error::from_hresult(windows_core::HRESULT(0x80004005u32 as i32));
    unsafe {
        let session = handle(WinHttpOpen(
            w!("Livy"),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        ))?;
        WinHttpSetTimeouts(session.0, 10_000, 10_000, 10_000, 20_000)?;
        let server = handle(WinHttpConnect(session.0, &HSTRING::from(host), 443, 0))?;
        let request = handle(WinHttpOpenRequest(
            server.0,
            w!("GET"),
            &HSTRING::from(path),
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        ))?;
        WinHttpSendRequest(request.0, None, None, 0, 0, 0)?;
        WinHttpReceiveResponse(request.0, std::ptr::null_mut())?;
        let (mut code, mut size) = (0u32, 4u32);
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some((&raw mut code).cast()),
            &mut size,
            std::ptr::null_mut(),
        )?;
        if code != 200 {
            return Err(fail());
        }
        let mut out = Vec::new();
        let mut part = vec![0u8; 65_536];
        loop {
            let mut read = 0;
            WinHttpReadData(
                request.0,
                part.as_mut_ptr().cast(),
                part.len() as u32,
                &mut read,
            )?;
            if read == 0 {
                return Ok(out);
            }
            out.extend_from_slice(&part[..read as usize]);
            if out.len() > limit {
                return Err(fail());
            }
        }
    }
}
/// An error page or half a list must never replace a working one.
fn plausible(list: &[u8]) -> Option<&str> {
    let text = std::str::from_utf8(list).ok()?;
    (text.starts_with("[Adblock") && text.lines().take(100_001).count() > 20_000).then_some(text)
}
fn lists(root: &Path) -> Option<()> {
    let mut rules = String::new();
    for path in ["/easylist/easylist.txt", "/easylist/easyprivacy.txt"] {
        let bytes = fetch("easylist.to", path, 16 << 20).ok()?;
        rules.push_str(plausible(&bytes)?);
        rules.push('\n');
    }
    let engine = adblock::Engine::new_with_list_text(rules);
    if !shields::sane(&engine) {
        return None;
    }
    replace(&rules_file(root), &engine.serialize()).ok()?;
    for old in fs::read_dir(root).ok()?.flatten() {
        let name = old.file_name().to_string_lossy().into_owned();
        if name.starts_with("filters-") && name.ends_with(".dat") && old.path() != rules_file(root)
        {
            let _ = fs::remove_file(old.path());
        }
    }
    Some(())
}
fn version(text: &str) -> Option<[u32; 3]> {
    let mut parts = text.trim_start_matches('v').split('.').map(str::parse);
    let out = [
        parts.next()?.ok()?,
        parts.next()?.ok()?,
        parts.next()?.ok()?,
    ];
    parts.next().is_none().then_some(out)
}
pub fn newer(latest: &str) -> bool {
    version(latest) > version(env!("CARGO_PKG_VERSION"))
}
fn latest() -> Option<String> {
    let bytes = fetch(
        "api.github.com",
        "/repos/RuiRafael11/livy/releases/latest",
        1 << 20,
    )
    .ok()?;
    let data: Value = serde_json::from_slice(&bytes).ok()?;
    let tag = data["tag_name"].as_str()?.trim_start_matches('v');
    version(tag).map(|_| tag.to_owned())
}
pub fn run(root: &Path) -> i32 {
    let mut state = status(root);
    let done = lists(root).is_some();
    if done {
        state["checked"] = json!(now());
        state["lists"] = json!(now());
    }
    if let Some(tag) = latest() {
        state["latest"] = json!(tag);
    }
    let saved = replace(&root.join("update.json"), state.to_string().as_bytes()).is_ok();
    i32::from(!(done && saved))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn versions() {
        assert_eq!(version("v1.2.3"), Some([1, 2, 3]));
        for bad in ["", "1.2", "1.2.3.4", "1.2.x", "<b>1.2.3"] {
            assert_eq!(version(bad), None);
            assert!(!newer(bad));
        }
        assert!(newer("99.0.0"));
        assert!(!newer("0.3.0"));
        assert!(!newer(env!("CARGO_PKG_VERSION")));
    }
    #[test]
    fn rejects_broken_lists() {
        assert!(plausible(b"<html>captive portal</html>").is_none());
        assert!(plausible(b"[Adblock Plus 2.0]\n||ads.example^\n").is_none());
        let full = format!("[Adblock Plus 2.0]\n{}", "||ads.example^\n".repeat(20_001));
        assert!(plausible(full.as_bytes()).is_some());
    }
}
