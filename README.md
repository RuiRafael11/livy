<p align="center"><img src="brand/Livy.png" width="128" alt="Livy, a sphere split by a diagonal line"></p>
<h1 align="center">Livy</h1>
<p align="center">A light web browser for Windows, written in Rust.<br>Built for people who keep too many tabs open.</p>
<p align="center">
<a href="https://github.com/RuiRafael11/livy/releases/latest"><b>Download</b></a> ·
<a href="docs/BENCHMARKS.md">Benchmarks</a> ·
<a href="README.pt.md">Português</a> ·
<a href="LICENSE">MIT license</a>
</p>

![The Livy start page](docs/home.png)

> [!WARNING]
> **Livy is experimental.** It has had no professional security audit, and the executable is not signed.
> Do not use it for banking or other sensitive accounts.

## How it compares

Measured on 27 December 2026 on one PC (Core i5-12400F, 32 GB RAM, Windows 11). Every browser had a new
profile, default settings and no extensions, and opened the same addresses.

| | Livy 0.3 | Brave 159 | Chrome 159 | Edge 159 |
|---|---:|---:|---:|---:|
| RAM, 40 simple tabs | **145 MiB** | 711 MiB | 755 MiB | 812 MiB |
| RAM, 10 real sites | **798 MiB** | 1,264 MiB | 1,399 MiB | 1,350 MiB |
| RAM, same sites after 11 minutes | **506 MiB** | 1,553 MiB | 1,480 MiB | 1,291 MiB |
| Launch until a page has loaded | 553 ms | 441 ms | **313 ms** | 353 ms |

<picture><source media="(prefers-color-scheme: dark)" srcset="docs/ram-40-tabs-dark.svg"><img src="docs/ram-40-tabs-light.svg" alt="RAM with 40 open tabs: Livy 145 MiB, Brave 711, Chrome 755, Edge 812"></picture>

<picture><source media="(prefers-color-scheme: dark)" srcset="docs/ram-10-sites-dark.svg"><img src="docs/ram-10-sites-light.svg" alt="RAM with 10 real sites: Livy 798 MiB, Brave 1264, Chrome 1399, Edge 1350"></picture>

<picture><source media="(prefers-color-scheme: dark)" srcset="docs/ram-idle-dark.svg"><img src="docs/ram-idle-light.svg" alt="RAM after 11 minutes: Livy 506 MiB, Brave 1553, Chrome 1480, Edge 1291"></picture>

<picture><source media="(prefers-color-scheme: dark)" srcset="docs/startup-dark.svg"><img src="docs/startup-light.svg" alt="Launch until a page has loaded: Livy 553 ms, Brave 441, Chrome 313, Edge 353"></picture>

**Where the difference comes from.** Livy uses the same Chromium family of engine as the others. It saves
memory by releasing background pages much sooner. A released tab keeps its address, history and scroll
position, but **reloads when you return to it**. The others kept more pages ready, so going back to a tab
can be faster there. Chrome, Edge and Brave also have memory-saving options that these default-settings
tests did not tune.

These figures are from version 0.3. The larger filter lists of 0.5 added about 10 MiB with 40 simple tabs. On the same PC,
0.6 uses about 10 MiB less than 0.5 in that test (median of three runs: 123 and 132 MiB, measured with
`bench/memory.py`, which does not use the method of the table above).

The [benchmark page](docs/BENCHMARKS.md) has the method, every run and the limits.

## What you get, and what you don't

| | Livy | Brave | Chrome |
|---|---|---|---|
| Ad and tracker blocking built in | Yes, Brave's engine with EasyList, uBlock Origin and AdGuard lists | Yes, more complete | No |
| Automatic filter list updates | Yes, daily | Yes | Not applicable |
| Extensions | Unpacked Manifest V3 folders, partial support | Chrome Web Store | Chrome Web Store |
| Sync between devices | No | Yes | Yes |
| Private browsing | Private tabs | Private windows | Private windows |
| Saved passwords | Optional, off by default, no list to manage them | Yes | Yes |
| Dangerous-site warnings | Yes, Microsoft SmartScreen | Yes | Yes |
| Automatic browser updates | No, it only tells you about a new version | Yes | Yes |
| Platforms | Windows | Desktop and mobile | Desktop and mobile |
| Download | 7 MB, uses the engine already in Windows 11 | Includes its own engine | Includes its own engine |

Tabs can be muted from the tab itself, dragged into another order, pulled out into their own window anywhere on the
screen, and dropped on the tab strip of another Livy window. The page keeps running while it moves.

Right-click a tab to put it in a group with a name and a colour. Click the name to close the group, and click again to
open it in place. When the tabs do not fit, the strip slides with the arrows or the mouse wheel.

On Windows 11 22H2 or later the window is translucent. On older versions it has a solid colour.

Ad blocking includes YouTube, but sites change often and some ads may appear until the lists catch up. Some sites
leave an empty space or ask you to turn the blocker off.

Livy also has favourites, history with address completion, tab search, removal of site data, downloads, full screen, session restore and a
choice of Brave Search, DuckDuckGo or Google.

## For AI agents

Two separate, experimental tools read pages for agents with fewer tokens. Livy itself does not need them.

- [`tools/agent`](tools/agent/README.md): a Python script that searches shops and classifieds through Livy.
- [`tools/agent/blood`](tools/agent/blood/README.md): a command line and MCP server in Rust that reads public pages with
  Blood Browser, which is a separate download.

## Install

1. Download `Livy.exe` from the [latest release](https://github.com/RuiRafael11/livy/releases/latest).
2. Check it against the SHA-256 in the release notes: `Get-FileHash Livy.exe`
3. Run it. There is no installer. Windows may warn that the publisher is unknown, because the file is not signed.

Livy needs the Microsoft Edge WebView2 Runtime, which Windows 11 includes.

| Shortcut | Action |
|---|---|
| Ctrl+T, Ctrl+W, Ctrl+Shift+T | New, close and reopen tab |
| Ctrl+Tab, Ctrl+1 to Ctrl+9 | Switch tab |
| Ctrl+N, Ctrl+Shift+N | New window, new private tab |
| Ctrl+M | Mute or unmute the tab |
| Ctrl+L | Address bar |
| Ctrl+F, Ctrl+P | Find in page, print |
| Ctrl+D, Ctrl+H, Ctrl+J | Favourite, history, downloads |
| F5, F11 | Reload, full screen |

## How tabs are released

- Up to 12 tabs, Livy keeps about 4 pages loaded. Up to 24 tabs it keeps 2, and beyond that only the one you see.
- With more than 4 tabs, a page left alone for 10 minutes is released too.
- Pages with edited forms, audible media, active downloads or a sign-in window stay loaded.
- Each window counts its own tabs. The next launch reopens the tabs of all open windows in one.
- Detection is not perfect. **Keep this tab active** in the shield panel pins a page.

## Privacy

Livy has no telemetry of its own. Favourites, settings, open addresses and history are stored as plain text in
`%LOCALAPPDATA%\Livy`. You can turn off history and session restore, and delete site data, in the shield panel.
Cookies and cache are in the WebView2 profile beside it. Private tabs are not written to these files.

Livy contacts these services, and each can be turned off in the shield panel:

- **Microsoft SmartScreen** receives addresses in order to check them.
- **easylist.to, ublockorigin.github.io, filters.adtidy.org, raw.githubusercontent.com and api.github.com** are contacted
  about once a day, for filter lists and the latest version number.

The scripts that stop video ads run inside pages. Livy only accepts the exact file it was built for, checked by SHA-256.

The WebView2 Runtime has its own communication with Microsoft.

## Build

You need Rust with the MSVC toolchain and the Windows SDK.

```powershell
cargo build --release --locked
cargo test --release --locked
```

The interface tests need Python and Playwright: `pip install playwright`, then `python tests/run.py`.

| Folder | Contents |
|---|---|
| `src` | Browser window, tabs, ad blocker, extensions and interface |
| `tests` | Interface tests with local pages and temporary profiles |
| `bench` | Benchmark scripts and raw results |
| `tools` | Page-reading tools for AI agents |
| `docs` | Benchmark report, charts and screenshot |
| `brand`, `filters` | Logo sources and filter lists |

## Licence

The Livy code is [MIT](LICENSE). The filter lists and the Rust crates keep
[their own licences](THIRD_PARTY.md). Livy is not affiliated with Brave, Google, Microsoft, uBlock Origin, AdGuard or the EasyList authors.
