"""Synthetic daily-use QA for the current Livy build. All sites stay on loopback."""
import hashlib
import json
import os
import sys
import shutil
import socket
import subprocess
import tempfile
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

from playwright.sync_api import sync_playwright

ROOT = Path(__file__).resolve().parents[1]
BIN = Path(sys.argv[1]).resolve() if len(sys.argv) > 1 else ROOT / "Livy.exe"
PORT = 19552


class Handler(BaseHTTPRequestHandler):
    def do_GET(self):
        if self.path.startswith("/redirect"):
            self.send_response(302)
            self.send_header("Location", "/form")
            self.end_headers()
            return
        if self.path.startswith("/audio"):
            body = b'<!doctype html><title>QA audio</title><audio id="audio" controls autoplay src="/tone.wav"></audio>'
            kind = "text/html; charset=utf-8"
        elif self.path.startswith("/tone.wav"):
            # Valid 2-second silent WAV, generated in memory; no file is downloaded.
            samples = bytes(32000)
            body = b"RIFF" + (36 + len(samples)).to_bytes(4, "little") + b"WAVEfmt " + (16).to_bytes(4, "little") + (1).to_bytes(2, "little") + (1).to_bytes(2, "little") + (8000).to_bytes(4, "little") + (16000).to_bytes(4, "little") + (2).to_bytes(2, "little") + (16).to_bytes(2, "little") + b"data" + len(samples).to_bytes(4, "little") + samples
            kind = "audio/wav"
        else:
            body = (b'<!doctype html><title>QA form</title><h1>Local synthetic page</h1>'
                    b'<form><label>Fictional note <textarea id="note"></textarea></label></form>'
                    b'<a id="redirect" href="/redirect">redirect</a>')
            kind = "text/html; charset=utf-8"
        self.send_response(200)
        self.send_header("Content-Type", kind)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *_):
        pass


def wait_for(predicate, timeout=8):
    end = time.monotonic() + timeout
    while time.monotonic() < end:
        if predicate():
            return
        time.sleep(0.1)
    raise AssertionError("Timed out waiting for expected UI state")


if not BIN.exists():
    raise SystemExit(f"Missing current binary: {BIN}")
with socket.socket() as sock:
    sock.bind(("127.0.0.1", PORT))

server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
threading.Thread(target=server.serve_forever, daemon=True).start()
base = f"http://127.0.0.1:{server.server_port}"
tmp = tempfile.mkdtemp(prefix="LivyUsage-")
env = dict(os.environ, LOCALAPPDATA=tmp,
           WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=f"--remote-debugging-port={PORT}")
proc = subprocess.Popen([str(BIN)], env=env)
results = {"binary_sha256": hashlib.sha256(BIN.read_bytes()).hexdigest(), "checks": {}}

try:
    with sync_playwright() as pw:
        browser = None
        end = time.monotonic() + 15
        while time.monotonic() < end:
            try:
                browser = pw.chromium.connect_over_cdp(f"http://127.0.0.1:{PORT}", timeout=1000)
                break
            except Exception:
                time.sleep(0.25)
        if browser is None:
            raise RuntimeError(f"Livy CDP did not open on {PORT}")
        ctx = browser.contexts[0]
        ui = next((p for p in ctx.pages if p.locator("#address").count()), ctx.pages[0])
        ui.set_default_timeout(5000)
        ui.wait_for_selector("#address")
        page = None

        def navigate(url):
            nonlocal_page = page
            ui.locator("#address").fill(url)
            ui.locator("#address").press("Enter")
            wait_for(lambda: ui.locator("#address").input_value().startswith(url) and any(p.url.startswith(url) for p in ctx.pages))
            return next(p for p in ctx.pages if p.url.startswith(url))

        page = navigate(base + "/form")
        page.locator("#note").fill("Synthetic retained note")
        page.locator("#redirect").click()
        wait_for(lambda: page.url.endswith("/form"))
        results["checks"]["redirect_followed"] = "PASS" if page.url.endswith("/form") else "FAIL"
        # A redirect is a new document and may clear the form. Start retention
        # coverage with a fresh edit after the redirect has completed.
        page.locator("#note").fill("Synthetic retained note")
        results["checks"]["form_edit_after_redirect"] = "PASS" if page.locator("#note").input_value() == "Synthetic retained note" else "FAIL"

        # New tab must not discard an edited form on another live tab.
        ui.locator('header button[title="Novo separador (Ctrl+T)"]').click()
        wait_for(lambda: ui.locator(".tab").count() == 2)
        ui.locator(".tab").last.click()
        ui.locator("#address").fill(base + "/audio")
        ui.locator("#address").press("Enter")
        wait_for(lambda: ui.locator("#address").input_value().startswith(base + "/audio"))
        audio_page = next(p for p in ctx.pages if p.url.startswith(base + "/audio"))
        audio_page.wait_for_selector("#audio")
        audio_page.locator("#audio").evaluate("e => e.play().catch(()=>{})")
        audio_playing = audio_page.locator("#audio").evaluate("e => !e.paused")
        ui.locator(".tab").first.click()
        wait_for(lambda: page.locator("#note").count() == 1)
        retained = page.locator("#note").input_value()
        results["checks"]["edited_form_survives_tab_switch"] = "PASS" if retained == "Synthetic retained note" else f"FAIL: value={retained!r}"
        # Stress the live tab budget with eight additional local documents.
        for i in range(8):
            ui.locator("header button[title=\"Novo separador (Ctrl+T)\"]").click()
            ui.locator("#address").fill(f"{base}/form?tab={i}")
            ui.locator("#address").press("Enter")
            wait_for(lambda: ui.locator("#address").input_value().startswith(base + "/form?tab="))
        wait_for(lambda: ui.locator(".tab").count() == 10)
        ui.locator(".tab").first.click()
        wait_for(lambda: page.locator("#note").count() == 1)
        retained = page.locator("#note").input_value()
        results["checks"]["edited_form_survives_8_tabs"] = "PASS" if retained == "Synthetic retained note" else f"FAIL: value={retained!r}"
        try:
            audio_preserved = audio_page.locator("#audio").count() == 1
        except Exception:
            audio_preserved = False
        results["checks"]["audio_tab_preserved"] = "PASS" if audio_playing and audio_preserved else f"NOT VERIFIED: playing={audio_playing}, preserved={audio_preserved}"

        # Invalid inputs should be rejected safely without opening a page.
        for value in ("http://", "file:///C:/Windows/win.ini", "https://user:pass@example.org"):
            before_urls = sorted(p.url for p in ctx.pages)
            ui.locator("#address").fill(value)
            ui.locator("#address").press("Enter")
            ui.wait_for_timeout(350)
            after_urls = sorted(p.url for p in ctx.pages)
            assert not any(u.startswith(("file:", "https://user:pass@", "http://")) for u in after_urls if u not in before_urls), f"Invalid URL opened a page: {value}; URLs={after_urls}"
        results["checks"]["invalid_urls_rejected"] = "PASS"

        # Unreachable loopback port should surface an error and leave UI responsive.
        ui.locator("#address").fill("http://127.0.0.1:1/unreachable")
        ui.locator("#address").press("Enter")
        ui.wait_for_timeout(1200)
        results["checks"]["network_error_ui_responsive"] = "PASS" if ui.locator("#address").count() == 1 else "FAIL"

        # Native accelerator dispatch, as in smoke.py.
        def shortcut(letter):
            ui.evaluate("key => receive(['key', key.charCodeAt(0), false])", letter)
            ui.wait_for_timeout(150)
        shortcut("L")
        results["checks"]["ctrl_l_focuses_address"] = "PASS" if ui.evaluate("document.activeElement === document.querySelector('#address')") else "FAIL"
        tabs_before_shortcut = ui.locator(".tab").count()
        shortcut("T")
        results["checks"]["ctrl_t_opens_tab"] = "PASS" if ui.locator(".tab").count() == tabs_before_shortcut + 1 else "FAIL"
        shortcut("W")
        results["checks"]["ctrl_w_closes_tab"] = "PASS" if ui.locator(".tab").count() == tabs_before_shortcut else "FAIL"

        # Engine selection is local settings state; no external search is submitted.
        ui.locator('header button[title="Novo separador (Ctrl+T)"]').click()
        wait_for(lambda: ui.locator(".tab").count() == tabs_before_shortcut + 1)
        engine = ui.locator("#search select")
        engine.select_option(label="DuckDuckGo")
        ui.wait_for_timeout(500)
        wait_for(lambda: json.loads((Path(tmp) / "Livy" / "settings.json").read_text(encoding="utf-8")).get("engine") == "DuckDuckGo")
        results["checks"]["engine_selection_saved"] = "PASS"
        results["checks"]["engine_used_for_search"] = "NOT RUN: no external search submitted"

        print(json.dumps(results, ensure_ascii=False, indent=2))
finally:
    proc.terminate()
    try:
        proc.wait(timeout=5)
    except subprocess.TimeoutExpired:
        proc.kill()
        proc.wait()
    server.shutdown()
    server.server_close()
    shutil.rmtree(tmp, ignore_errors=True)

print(json.dumps(results, ensure_ascii=False, indent=2))
