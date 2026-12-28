//! Filter lists and version check. Runs in a short-lived process, so that the memory
//! used to compile the lists goes back to Windows as soon as it ends.
use crate::shields;
use adblock::{
    FilterSet,
    lists::ParseOptions,
    resources::{PermissionMask, Resource, ResourceType},
};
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
pub fn scripts_file(root: &Path) -> PathBuf {
    root.join(concat!("scripts-", env!("CARGO_PKG_VERSION"), ".dat"))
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
struct Source {
    host: &'static str,
    folder: &'static str,
    file: &'static str,
    /// Fewer rules than this means an error page or an incomplete list.
    lines: usize,
    /// These authors may use scripts that change page data, which video adverts need.
    trusted: bool,
    /// Livy still blocks adverts without the others.
    required: bool,
}
const fn ublock(file: &'static str, lines: usize) -> Source {
    Source {
        host: "ublockorigin.github.io",
        folder: "/uAssets/filters/",
        file,
        lines,
        trusted: true,
        required: false,
    }
}
const fn easy(file: &'static str) -> Source {
    Source {
        host: "easylist.to",
        folder: "/easylist/",
        file,
        lines: 20_000,
        trusted: false,
        required: true,
    }
}
const SOURCES: [Source; 8] = [
    easy("easylist.txt"),
    easy("easyprivacy.txt"),
    ublock("filters.txt", 1_000),
    ublock("badware.txt", 500),
    ublock("privacy.txt", 200),
    ublock("quick-fixes.txt", 50),
    ublock("unbreak.txt", 500),
    // Spanish and Portuguese sites.
    Source {
        host: "filters.adtidy.org",
        folder: "/extension/ublock/filters/",
        file: "9.txt",
        lines: 1_000,
        trusted: false,
        required: false,
    },
];
/// Scripts that the lists call by name. They run inside pages, so Livy accepts one exact file.
const SCRIPTS: (&str, &str, &str) = (
    "raw.githubusercontent.com",
    "/ghostery/adblocker/7f5784d0a1dc177171ee3d6d39a7e4ac7a7eecec/packages/adblocker/assets/ublock-origin/resources.json",
    "5ce0ce483f0e5514308ccb0240960a9dd7bfeab417debeef96960dce2c95f690",
);
const TRUST: u8 = 1;

/// An error page or half a list must never replace a working one.
fn plausible(list: &[u8], lines: usize) -> Option<&str> {
    let text = std::str::from_utf8(list).ok()?;
    let start = text.trim_start_matches('\u{feff}');
    ((start.starts_with('!') || start.starts_with('['))
        && text.lines().take(lines + 1).count() > lines)
        .then_some(text)
}
fn condition(text: &str) -> bool {
    text.split("||").any(|any| {
        any.split("&&").all(|one| {
            let one = one.trim().trim_matches(['(', ')']);
            let (name, wanted) = one.strip_prefix('!').map_or((one, true), |n| (n, false));
            matches!(
                name.trim(),
                "true" | "ext_ublock" | "env_chromium" | "env_edge" | "cap_user_stylesheet"
            ) == wanted
        })
    })
}
/// Keeps the parts of a list meant for this engine, and names the files that it includes.
fn prepare(text: &str) -> (String, Vec<&str>) {
    let (mut out, mut files) = (String::with_capacity(text.len()), Vec::new());
    let mut open: Vec<bool> = Vec::new();
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("!#if ") {
            open.push(condition(rest));
        } else if line.starts_with("!#else") {
            if let Some(last) = open.last_mut() {
                *last = !*last;
            }
        } else if line.starts_with("!#endif") {
            open.pop();
        } else if open.iter().all(|on| *on) {
            if let Some(file) = line.strip_prefix("!#include ") {
                let file = file.trim();
                if !file.contains(['/', ':', '\\', '?', '#']) {
                    files.push(file);
                }
            } else {
                out.push_str(line);
                out.push('\n');
            }
        }
    }
    (out, files)
}
fn download(source: &Source) -> Option<String> {
    let get = |file: &str| fetch(source.host, &format!("{}{file}", source.folder), 16 << 20).ok();
    let bytes = get(source.file)?;
    let (mut rules, files) = prepare(plausible(&bytes, source.lines)?);
    for file in files {
        rules.push_str(&prepare(plausible(&get(file)?, 5)?).0);
    }
    Some(rules)
}
fn scripts() -> Option<Vec<Resource>> {
    use base64::{Engine, prelude::BASE64_STANDARD};
    use sha2::{Digest, Sha256};
    let (host, path, hash) = SCRIPTS;
    let bytes = fetch(host, path, 1 << 20).ok()?;
    let found: String = Sha256::digest(&bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    if found != hash {
        return None;
    }
    let data: Value = serde_json::from_slice(&bytes).ok()?;
    let names = |v: &Value| -> Vec<String> {
        v.as_array()
            .into_iter()
            .flatten()
            .filter_map(|n| n.as_str().map(str::to_owned))
            .collect()
    };
    let mut out = Vec::new();
    for item in data["scriptlets"].as_array()? {
        let name = item["name"].as_str()?;
        let kind = if name.ends_with(".fn") {
            "fn/javascript"
        } else {
            "application/javascript"
        };
        out.push(Resource {
            name: name.to_owned(),
            aliases: names(&item["aliases"]),
            kind: ResourceType::Mime(kind.into()),
            content: BASE64_STANDARD.encode(item["body"].as_str()?),
            dependencies: names(&item["dependencies"]),
            permission: PermissionMask::from_bits(if item["requiresTrust"] == true {
                TRUST
            } else {
                0
            }),
        });
    }
    // Harmless stand-ins for blocked files, so that pages keep working.
    for item in data["redirects"].as_array()? {
        let (Some(name), Some(kind), Some(body)) = (
            item["name"].as_str(),
            item["contentType"].as_str(),
            item["body"].as_str(),
        ) else {
            continue;
        };
        let (mime, encoded) = kind
            .strip_suffix(";base64")
            .map_or((kind, false), |mime| (mime, true));
        out.push(Resource {
            name: name.to_owned(),
            aliases: names(&item["aliases"]),
            kind: ResourceType::Mime(mime.into()),
            content: if encoded {
                body.to_owned()
            } else {
                BASE64_STANDARD.encode(body)
            },
            dependencies: Vec::new(),
            permission: Default::default(),
        });
    }
    Some(out)
}
/// Returns whether everything arrived. Without the optional parts, an older file stays.
fn lists(root: &Path) -> Option<bool> {
    let mut set = FilterSet::new(false);
    let mut complete = true;
    // Side by side, because most of the time is spent waiting for the network.
    let (texts, scripts) = std::thread::scope(|scope| {
        let texts: Vec<_> = SOURCES
            .iter()
            .map(|s| scope.spawn(move || download(s)))
            .collect();
        let scripts = scripts();
        let texts: Vec<_> = texts.into_iter().map(|t| t.join().ok().flatten()).collect();
        (texts, scripts)
    });
    for (source, text) in SOURCES.iter().zip(texts) {
        match text {
            Some(text) => {
                set.add_filter_list(
                    text,
                    ParseOptions {
                        permissions: PermissionMask::from_bits(if source.trusted {
                            TRUST
                        } else {
                            0
                        }),
                        ..Default::default()
                    },
                );
            }
            None if source.required => return None,
            None => complete = false,
        }
    }
    complete &= scripts.is_some();
    if !complete && rules_file(root).is_file() {
        return None;
    }
    let engine = adblock::Engine::new_with_filter_set(set);
    if !shields::sane(&engine) {
        return None;
    }
    let scripts = serde_json::to_vec(&scripts.unwrap_or_default()).ok()?;
    replace(&scripts_file(root), &scripts).ok()?;
    replace(&rules_file(root), &engine.serialize()).ok()?;
    for old in fs::read_dir(root).ok()?.flatten() {
        let name = old.file_name().to_string_lossy().into_owned();
        if (name.starts_with("filters-") || name.starts_with("scripts-"))
            && name.ends_with(".dat")
            && old.path() != rules_file(root)
            && old.path() != scripts_file(root)
        {
            let _ = fs::remove_file(old.path());
        }
    }
    Some(complete)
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
    let result = lists(root);
    let done = result == Some(true);
    // An incomplete set works, but Livy tries again soon.
    if done {
        state["checked"] = json!(now());
    }
    if result.is_some() {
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
        assert!(plausible(b"<html>captive portal</html>", 0).is_none());
        assert!(plausible(b"[Adblock Plus 2.0]\n||ads.example^\n", 500).is_none());
        let full = format!("! Title: a\n{}", "||ads.example^\n".repeat(501));
        assert!(plausible(full.as_bytes(), 500).is_some());
    }
    #[test]
    fn only_rules_for_this_engine() {
        let (rules, files) = prepare(
            "a\n!#if env_firefox\nb\n!#else\nc\n!#endif\n!#if !env_mobile && env_chromium\nd\n!#if ext_ubol\ne\n!#endif\nf\n!#endif\n!#include g.txt\n!#include ../h.txt\n!#include https://i.test/i\n",
        );
        assert_eq!(rules, "a\nc\nd\nf\n");
        assert_eq!(files, ["g.txt"]);
    }
}
