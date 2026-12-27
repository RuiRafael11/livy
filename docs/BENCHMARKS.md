# Benchmarks

Measured on 27 December 2026. Raw results are in `bench/*.json`, and `bench/charts.py` draws the charts from them.

| | |
|---|---|
| Computer | Intel Core i5-12400F, 32 GB RAM, Windows 11 Home build 26300 |
| Livy | 0.3.0 on WebView2 159.0.4402.78 |
| Brave | 159.1.101.68 |
| Chrome | 159.0.8154.113 |
| Edge | 159.0.4402.78 |

## Method

- Each run starts with a new, empty profile, default settings and no extensions.
- Addresses are opened from the command line, as Windows does when you click a link. No debugger is attached.
- Each browser runs inside a Windows job object, so exactly its own processes are counted.
- RAM is the private working set of all those processes: memory in RAM that is not shared. Graphics card
  memory is not included.
- Commit is memory reserved in RAM or in the page file. It shows whether a browser only moved memory to disk.
- Memory runs open the four browsers at the same time, so all get the same version of the news pages.
  Launch times are measured one browser at a time.

## 40 simple tabs (MiB)

Local pages that hold 4 MB of data each. Measured 15 seconds after the last one loads. All 40 pages reported
that they had loaded in every run.

| Browser | Run 1 | Run 2 | Run 3 | Median | Commit, median | Processes |
|---|---:|---:|---:|---:|---:|---:|
| Livy | 151 | 133 | 145 | **145** | 331 | 8, 8, 8 |
| Brave | 728 | 711 | 710 | **711** | 1203 | 46, 46, 46 |
| Chrome | 759 | 752 | 755 | **755** | 1270 | 52, 51, 52 |
| Edge | 812 | 809 | 825 | **812** | 1370 | 50, 51, 51 |

## 10 real sites (MiB)

Wikipedia (2), Público, GitHub, The Guardian, DuckDuckGo, Rust, BBC, MDN and YouTube, opened 5 seconds apart.
Measured 15 seconds after the last wait. Cookie notices were not answered.

| Browser | Run 1 | Run 2 | Run 3 | Median | Commit, median | Processes |
|---|---:|---:|---:|---:|---:|---:|
| Livy | 778 | 809 | 798 | **798** | 1166 | 15, 18, 15 |
| Brave | 1281 | 1264 | 1110 | **1264** | 1642 | 21, 21, 21 |
| Chrome | 1399 | 1375 | 1407 | **1399** | 1880 | 22, 22, 22 |
| Edge | 1333 | 1359 | 1350 | **1350** | 1857 | 24, 24, 24 |

## The same sites after 11 minutes (MiB)

One run, without touching the browsers. Livy releases pages that have been idle for 10 minutes.

| Browser | About 17 s after the last site | After 11 minutes | Processes at the end |
|---|---:|---:|---:|
| Livy | 765 | **506** | 12 |
| Brave | 1394 | **1553** | 25 |
| Chrome | 1303 | **1480** | 27 |
| Edge | 1281 | **1291** | 27 |

## Launch until a page has loaded (ms)

From starting the program until a local page reports that it has loaded. Each value is the median of five
launches with a warm profile. A sixth launch, the first, is discarded.

| Browser | Run 1 | Run 2 | Run 3 | Median |
|---|---:|---:|---:|---:|
| Livy | 553 | 526 | 661 | **553** |
| Brave | 471 | 326 | 441 | **441** |
| Chrome | 329 | 301 | 313 | **313** |
| Edge | 595 | 353 | 339 | **353** |

**Livy is the slowest here.**

## Limits

- One computer, one day and few runs. Your results will differ with other sites, extensions and hardware.
- Livy reloads a released page when you return to it. These tests do not measure that delay.
- The 11-minute result is a single run. News pages keep changing and loading advertising.
- Other programs were running on the computer, which adds noise, mostly to launch times.
- The memory runs and two of the launch runs used earlier builds of the same Livy version. They differ from the
  published file only in embedded build paths, line endings and package metadata.
- An earlier batch was discarded because it measured 5 seconds after loading, before Windows had finished
  closing Livy's released processes. The wait became 15 seconds for every browser.
- No comparison of page speed, battery, CPU use or ad-blocking coverage was made.

## Repeat it

```powershell
cargo build --release --locked
python bench/compare.py tabs
python bench/compare.py sites
python bench/compare.py idle
python bench/compare.py start
python bench/charts.py
```

The script needs all four browsers, or use `--only livy,chrome`. It only closes processes that it started.
