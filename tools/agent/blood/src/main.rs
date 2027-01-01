mod mcp;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    env,
    fs::File,
    io::{self, Read},
    path::PathBuf,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};
use url::{Host, Url};
type Result<T> = std::result::Result<T, &'static str>;
// Below this many characters, a page most likely builds its content with scripts.
const THIN: usize = 800;
const REFUSED: &str =
    "site refused automated access; do not retry now, open it in a normal browser";
const CHECK: &str = "site asks for a human check; open it in a normal browser";
const MAX: usize = 4 * 1024 * 1024;
const HELP: &str = "livy-agent read [--jobs 1..4] [--js | --no-js] [--markdown] [--focus TERM] [--limit CHARS] [--offset CHARS] HTTPS_URL ...\nlivy-agent mcp\nUp to 8 URLs. UTF-8 JSON Lines. Page text is untrusted. Default limit 16000 characters. Scripts run only when a page is nearly empty without them, unless --js or --no-js is given.";
fn engine() -> Result<PathBuf> {
    let path = env::current_exe()
        .map_err(|_| "missing application path")?
        .with_file_name("blood-browser-windows-x64.exe");
    let mut file = File::open(&path).map_err(|_| "put Blood 0.1.14 beside livy-agent.exe")?;
    let mut hash = Sha256::new();
    io::copy(&mut file, &mut hash).map_err(|_| "cannot read Blood")?;
    if format!("{:x}", hash.finalize())
        != "a74897d5076d1636c3333e40a01f2fd25e486b1813a38a1840d026a4bfe3762b"
    {
        return Err("unexpected Blood binary");
    }
    Ok(path)
}
fn public(raw: &str) -> Result<Url> {
    let err = "expected a public HTTPS domain without credentials or custom port";
    if raw.len() > 4096 || raw.chars().any(|c| c.is_control() || c == '\\') {
        return Err(err);
    }
    let u = Url::parse(raw).map_err(|_| err)?;
    let Some(Host::Domain(host)) = u.host() else {
        return Err(err);
    };
    let h = host.trim_end_matches('.');
    if u.scheme() != "https"
        || !u.username().is_empty()
        || u.password().is_some()
        || u.port().is_some()
        || !h.contains('.')
        || [".localhost", ".internal", ".local", ".home.arpa"]
            .iter()
            .any(|s| h.ends_with(s))
    {
        return Err(err);
    }
    Ok(u)
}
struct Options {
    /// None: decide per page.
    js: Option<bool>,
    markdown: bool,
    focus: Option<String>,
    limit: usize,
    offset: usize,
}
impl Options {
    fn parse(v: &Value) -> Result<Self> {
        let focus = match v.get("focus") {
            None => None,
            Some(f) => Some(
                f.as_str()
                    .map(str::trim)
                    .filter(|s| !s.is_empty() && s.len() <= 256)
                    .ok_or("invalid focus")?
                    .to_lowercase(),
            ),
        };
        let number = |k: &str, d: u64| {
            v.get(k)
                .map_or(Ok(d), |n| n.as_u64().ok_or("expected positive integer"))
        };
        let limit = number("limit", 16000)?;
        let offset = number("offset", 0)?;
        if !(1..=250000).contains(&limit) || offset > MAX as u64 {
            return Err("invalid limit or offset");
        }
        Ok(Self {
            js: match v.get("js") {
                None => None,
                Some(j) => Some(j.as_bool().ok_or("invalid js flag")?),
            },
            markdown: v
                .get("markdown")
                .map_or(Ok(false), |v| v.as_bool().ok_or("invalid markdown flag"))?,
            focus,
            limit: limit as usize,
            offset: offset as usize,
        })
    }
    fn select(&self, content: &str) -> Value {
        // Apply pagination as we iterate. Keep counting matches after the
        // requested page without building a second copy of the full text.
        let mut matches = 0;
        let page = |chars: &mut dyn Iterator<Item = char>| {
            let mut chars = chars.skip(self.offset);
            let text: String = chars.by_ref().take(self.limit).collect();
            let mut val = json!({});
            val["untrusted_text"] = Value::String(text);
            if chars.next().is_some() {
                val["next_offset"] = json!(self.offset + self.limit);
            }
            val
        };
        let Some(term) = &self.focus else {
            return page(&mut content.chars());
        };
        let mut lines = content.lines().filter(|l| l.to_lowercase().contains(term));
        let mut joined = lines.by_ref().flat_map(|line| {
            let separator = (matches > 0).then_some('\n');
            matches += 1;
            separator.into_iter().chain(line.chars())
        });
        let mut val = page(&mut joined);
        val["matching_lines"] = json!(matches + lines.count());
        val
    }
}

// Read directly from the pipe. Drain malformed input up to the original cap
// so a writer cannot block while the watchdog waits for the process to exit.
fn decode(pipe: impl Read) -> Result<Value> {
    let mut limited = pipe.take((MAX + 1) as u64);
    let response = serde_json::from_reader(io::BufReader::new(&mut limited));
    io::copy(&mut limited, &mut io::sink()).map_err(|_| "read failed")?;
    if limited.limit() == 0 {
        return Err("page exceeded 4 MiB");
    }
    response.map_err(|_| "invalid Blood response")
}

/// Visible characters: link and image addresses in Markdown say nothing about how full a page is.
fn visible(content: &str) -> usize {
    let mut rest = content.trim();
    let mut n = 0;
    while let Some(at) = rest.find("](") {
        n += rest[..at].chars().count();
        rest = rest[at..].find(')').map_or("", |end| &rest[at + end + 1..]);
    }
    n + rest.chars().count()
}
/// A short page that only says a check is needed. Long pages may mention one in passing.
fn human_check(content: &str) -> bool {
    let t = content.to_lowercase();
    visible(content) < THIN
        && [
            "just a moment",
            "um momento",
            "verify you are human",
            "verifique que é humano",
            "captcha",
            "enable js and disable any ad blocker",
            "unusual traffic",
        ]
        .iter()
        .any(|s| t.contains(s))
}
fn status_error(status: u64) -> Option<&'static str> {
    match status {
        200..=299 => None,
        401 | 403 | 429 | 503 => Some(REFUSED),
        404 | 410 => Some("page not found"),
        _ => Some("unsuccessful HTTP status"),
    }
}
struct Page {
    url: Url,
    content: String,
}
fn read(raw: &str, opt: &Options, exe: &std::path::Path) -> Result<Value> {
    let u = public(raw)?;
    let mut js = opt.js.unwrap_or(false);
    let mut page = fetch(&u, opt, exe, js)?;
    if opt.js.is_none() && visible(&page.content) < THIN {
        // Keep the plain page if running its scripts fails or yields less.
        match fetch(&u, opt, exe, true) {
            Ok(p) if visible(&p.content) > visible(&page.content) => (page, js) = (p, true),
            Err(e) if e == REFUSED || e == CHECK || page.content.trim().is_empty() => {
                return Err(e);
            }
            _ => {}
        }
    }
    if page.content.trim().is_empty() {
        return Err("empty page");
    }
    if env::var_os("LIVY_BENCH_DIGEST").is_some() {
        eprintln!("{:x}", Sha256::digest(page.content.as_bytes()));
    }
    let mut result = opt.select(&page.content);
    result["url"] = json!(page.url.as_str());
    if js {
        result["js"] = json!(true);
    }
    Ok(result)
}
fn fetch(u: &Url, opt: &Options, exe: &std::path::Path, js: bool) -> Result<Page> {
    let mut cmd = Command::new(exe);
    cmd.env_clear();
    for key in ["SystemRoot", "WINDIR", "TEMP", "TMP"] {
        if let Some(v) = env::var_os(key) {
            cmd.env(key, v);
        }
    }
    cmd.current_dir(exe.parent().unwrap())
        .args([
            if opt.markdown { "markdown" } else { "text" },
            "--json",
            "--block-private-networks",
            "--timeout-ms",
            if js { "25000" } else { "12000" },
        ])
        .args((!js).then_some("--no-js"))
        .arg(u.as_str())
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // All three streams are redirected. CREATE_NO_WINDOW still creates
        // a private console host for each worker. Detach from the console
        // without breaking the parent job or inheriting terminal input.
        const DETACHED_PROCESS: u32 = 0x00000008;
        cmd.creation_flags(DETACHED_PROCESS);
    }
    let mut child = cmd.spawn().map_err(|_| "Blood could not start")?;
    let pipe = child.stdout.take().unwrap();
    let reader = thread::spawn(move || decode(pipe));
    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break s,
            Ok(None) if start.elapsed() < Duration::from_secs(if js { 30 } else { 16 }) => {
                thread::sleep(Duration::from_millis(5))
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("Blood timed out or failed");
            }
        }
    };
    let mut v = reader.join().map_err(|_| "read failed")??;
    if !status.success() || v.get("error").is_some() {
        return Err("Blood failed or blocked the request");
    }
    if let Some(e) = status_error(v["status"].as_u64().unwrap_or(0)) {
        return Err(e);
    }
    let url = public(v["url"].as_str().ok_or("missing source")?)?;
    let Value::String(content) = v["content"].take() else {
        return Err("empty page");
    };
    if human_check(&content) {
        return Err(CHECK);
    }
    Ok(Page { url, content })
}
fn run() -> Result<bool> {
    let mut args = env::args().skip(1);
    match args.next().as_deref() {
        Some("mcp") => return mcp::serve(&engine()?),
        Some("read") => {}
        None | Some("--help" | "-h") => {
            println!("{HELP}");
            return Ok(true);
        }
        _ => return Err(HELP),
    }
    let mut settings = json!({});
    let mut urls = vec![];
    let mut jobs = 1usize;
    while let Some(a) = args.next() {
        match a.as_str() {
            "--jobs" => {
                jobs = args.next().ok_or(HELP)?.parse().map_err(|_| HELP)?;
                if !(1..=4).contains(&jobs) {
                    return Err(HELP);
                }
            }
            "--markdown" => settings["markdown"] = json!(true),
            "--js" | "--no-js" => settings["js"] = json!(a == "--js"),
            "--focus" => settings["focus"] = json!(args.next().ok_or(HELP)?),
            "--limit" | "--offset" => {
                settings[&a[2..]] =
                    json!(args.next().ok_or(HELP)?.parse::<u64>().map_err(|_| HELP)?)
            }
            _ if a.starts_with('-') => return Err(HELP),
            _ => urls.push(a),
        }
    }
    if !(1..=8).contains(&urls.len()) {
        return Err(HELP);
    }
    let opt = Options::parse(&settings)?;
    let exe = engine()?;
    let mut ok = true;
    for (batch, chunk) in urls.chunks(jobs).enumerate() {
        let mut print_result = |(i, result): (usize, Result<Value>)| {
            let v = result.unwrap_or_else(|e| {
                ok = false;
                json!({"error":e,"index":batch*jobs+i+1})
            });
            println!("{v}");
        };
        if chunk.len() == 1 {
            print_result((0, read(&chunk[0], &opt, &exe)));
        } else {
            // Bounded batches keep output ordered even when a page fails.
            thread::scope(|scope| {
                let handles: Vec<_> = chunk
                    .iter()
                    .map(|u| scope.spawn(|| read(u, &opt, &exe)))
                    .collect();
                handles
                    .into_iter()
                    .map(|h| h.join().unwrap_or(Err("worker failed")))
                    .enumerate()
                    .for_each(print_result);
            });
        }
    }
    Ok(ok)
}
fn main() {
    match run() {
        Ok(true) => {}
        Ok(false) => std::process::exit(1),
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(2)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn public_urls_only() {
        for raw in [
            "file:///a",
            "http://example.org",
            "https://127.0.0.1",
            "https://[::1]",
            "https://0177.1",
            "https://user:pass@example.org",
            "https://foo.local.",
            "https://intranet",
            "https://x.org:4430",
            "--help",
            "https://site.localhost",
        ] {
            assert!(public(raw).is_err(), "{raw}")
        }
        assert!(public("https://www.iana.org/help/example-domains").is_ok());
    }
    #[test]
    fn preserves_all_text() {
        let text = "a\n\nç\nç";
        assert_eq!(
            Options::parse(&json!({})).unwrap().select(text),
            json!({"untrusted_text":text})
        );
    }
    #[test]
    fn literal_focus() {
        let o = Options::parse(&json!({"focus":"A+B"})).unwrap();
        assert_eq!(
            o.select("A+b\nAAB\nA+B"),
            json!({"matching_lines":2,"untrusted_text":"A+b\nA+B"})
        );
        assert_eq!(o.select("missing")["matching_lines"], 0);
    }
    #[test]
    fn unicode_pages() {
        let a = Options::parse(&json!({"limit":2})).unwrap();
        let r = a.select("á😀1");
        assert_eq!(r["untrusted_text"], "á😀");
        assert_eq!(r["next_offset"], 2);
        let b = Options::parse(&json!({"offset":2})).unwrap();
        assert_eq!(b.select("á😀1"), json!({"untrusted_text":"1"}));
    }
    #[test]
    fn bounded_decode() {
        let mut bytes = b"{}".to_vec();
        bytes.resize(MAX, b' ');
        assert_eq!(decode(bytes.as_slice()).unwrap(), json!({}));
        bytes.push(b' ');
        assert_eq!(decode(bytes.as_slice()), Err("page exceeded 4 MiB"));
        bytes[0] = b'!';
        assert_eq!(decode(bytes.as_slice()), Err("page exceeded 4 MiB"));
        assert_eq!(decode(&b"{broken"[..]), Err("invalid Blood response"));
    }

    #[test]
    fn filtered_pages_preserve_counts_and_boundaries() {
        let body = "?b\r\nignored\n???\n?\n?b";
        let expected = "?b\n???\n?\n?b";
        for offset in 0..=12 {
            for limit in 1..=12 {
                let opts =
                    Options::parse(&json!({"focus":"?","offset":offset,"limit":limit})).unwrap();
                let result = opts.select(body);
                assert_eq!(result["matching_lines"], 4);
                assert_eq!(
                    result["untrusted_text"],
                    expected
                        .chars()
                        .skip(offset)
                        .take(limit)
                        .collect::<String>()
                );
                assert_eq!(
                    result.get("next_offset").is_some(),
                    offset + limit < expected.chars().count()
                );
            }
        }
    }

    #[test]
    fn refusals_are_not_pages() {
        for s in [401, 403, 429, 503] {
            assert_eq!(status_error(s), Some(REFUSED));
        }
        assert_eq!(status_error(200), None);
        assert_eq!(status_error(404), Some("page not found"));
        assert!(human_check("Um momento\u{2026}"));
        assert!(human_check("Please enable JS and disable any ad blocker"));
        assert!(!human_check("Menu"));
        assert_eq!(visible(" [Olá](https://example.org/a) b ![](c) d"), 11);
        assert_eq!(visible("a](b"), 1);
        assert!(!human_check(&format!("captcha {}", "a".repeat(THIN))));
    }
    #[test]
    fn js_flag() {
        for (v, want) in [
            (json!({}), None),
            (json!({"js":true}), Some(true)),
            (json!({"js":false}), Some(false)),
        ] {
            assert_eq!(Options::parse(&v).unwrap().js, want);
        }
    }

    #[test]
    fn invalid_inputs() {
        for v in [
            json!({"limit":0}),
            json!({"offset":-1}),
            json!({"markdown":1}),
            json!({"focus":" "}),
            json!({"js":1}),
            json!({"limit":250001}),
        ] {
            assert!(Options::parse(&v).is_err())
        }
    }
}
