"""Focused Playwright checks for Livy tabs and favorites against the built app."""

from __future__ import annotations

import json
import os
import argparse
import socket
import subprocess
import tempfile
import threading
import time
import urllib.request
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

from playwright.sync_api import TimeoutError as PlaywrightTimeoutError
from playwright.sync_api import sync_playwright


ROOT = Path(__file__).resolve().parents[1]
CDP_PORT = 19551


class Handler(BaseHTTPRequestHandler):
    def do_GET(self):
        pages = {
            "/one": '<title>Page One</title><a href="/two">two</a>',
            "/two": '<title>Page Two</title><a href="/three">three</a>',
            "/three": '<title>Page Three</title><a href="/one">one</a>',
        }
        body = ("<!doctype html><meta charset=utf-8>" + pages.get(
            self.path.split("?", 1)[0], '<title>Page Home</title><a href="/one">one</a>'
        )).encode()
        self.send_response(200)
        self.send_header("Content-Type", "text/html; charset=utf-8")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *_args):
        pass


def wait_for_cdp(timeout=12):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        try:
            with urllib.request.urlopen(f"http://127.0.0.1:{CDP_PORT}/json/version", timeout=0.3):
                return
        except Exception:
            time.sleep(0.1)
    raise AssertionError(f"Livy CDP endpoint did not start on {CDP_PORT}")


def wait_for_cdp_down(timeout=12):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        try:
            urllib.request.urlopen(f"http://127.0.0.1:{CDP_PORT}/json/version", timeout=0.25).close()
        except Exception:
            return
        time.sleep(0.1)
    raise AssertionError(f"Old CDP endpoint on {CDP_PORT} remained active after app exit")


def stop(proc):
    if proc.poll() is None:
        proc.terminate()
        try:
            proc.wait(timeout=8)
        except subprocess.TimeoutExpired:
            proc.kill()
            proc.wait(timeout=3)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", nargs="?", type=Path, default=ROOT / "Livy.exe")
    args = parser.parse_args()
    app = args.binary.resolve()
    if not app.exists():
        raise AssertionError(f"Built app missing: {app}")
    with socket.socket() as sock:
        if sock.connect_ex(("127.0.0.1", CDP_PORT)) == 0:
            raise AssertionError(f"CDP port {CDP_PORT} is already in use")

    server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    base = f"http://127.0.0.1:{server.server_port}"
    profile = Path(tempfile.mkdtemp(prefix="LivyNavigation-"))
    env = dict(os.environ)
    env["LOCALAPPDATA"] = str(profile)
    env["WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS"] = f"--remote-debugging-port={CDP_PORT}"
    proc = None
    checks = []
    failures = []

    try:
        with sync_playwright() as pw:
            proc = subprocess.Popen([str(app)], cwd=ROOT, env=env)
            wait_for_cdp()
            browser = pw.chromium.connect_over_cdp(f"http://127.0.0.1:{CDP_PORT}", timeout=5000)
            ctx = browser.contexts[0]
            ui = ctx.pages[0]
            ui.set_default_timeout(5000)
            ui.wait_for_function("typeof receive === 'function' && tabs.length === 1")

            def key(code, shifted=False):
                ui.evaluate("([key,shift])=>receive(['key',key,shift])", [code, shifted])
                ui.wait_for_timeout(150)

            def go(path):
                ui.locator("#address").fill(base + path)
                ui.locator("#address").press("Enter")
                page = next((p for p in ctx.pages if p.url.startswith(base + path)), None)
                if page is None:
                    ui.wait_for_function("u=>tabs.some(t=>t.url===u)", arg=base + path)
                    page = next(p for p in ctx.pages if p.url.startswith(base + path))
                page.wait_for_load_state("domcontentloaded")
                return page

            page = go("/one")
            page.get_by_text("two", exact=True).click()
            ui.wait_for_function("u=>tab.url===u && tab.back", arg=base + "/two")
            ui.locator('button[title="Anterior"]').click()
            ui.wait_for_function("u=>tab.url===u", arg=base + "/one")
            assert page.url == base + "/one", f"Back did not navigate page: {page.url}"
            checks.append("navigation and back")

            # Closing the selected tab removes its page and leaves one live tab.
            ui.locator(".tab[aria-selected=true] button[title='Fechar separador']").click()
            ui.wait_for_function("tabs.length===1 && !tabs[0].url")
            assert not any(p.url == base + "/one" for p in ctx.pages)
            checks.append("close active tab")

            # Ctrl+T followed by Ctrl+Shift+T restores the most recently closed URL.
            key(84)
            ui.wait_for_function("tabs.length===2")
            key(84, True)
            ui.wait_for_function("u=>tabs.length===3 && tab.url===u", arg=base + "/one")
            restored = next(p for p in ctx.pages if p.url == base + "/one")
            checks.append("reopen discarded-by-close tab")

            # Favorite through the star, open/close its panel, and verify persisted settings.
            ui.locator("#bar button[title='Alternar favorito (Ctrl+D)']").click()
            ui.wait_for_function("u=>favs.length===1 && favs[0].url===u", arg=base + "/one")
            ui.locator("nav button[title='Favoritos']").click()
            ui.wait_for_function("!document.querySelector('aside').hidden && document.querySelectorAll('#list .row').length===1")
            favorite_row = ui.locator("#list .row")
            assert favorite_row.count() == 1
            assert favorite_row.locator("button").first.get_attribute("title") == base + "/one"
            ui.locator("aside button[title='Fechar favoritos']").click()
            ui.wait_for_function("document.querySelector('aside').hidden")
            settings_path = profile / "Livy" / "settings.json"
            deadline = time.monotonic() + 5
            while time.monotonic() < deadline and not settings_path.exists():
                time.sleep(0.1)
            settings = json.loads(settings_path.read_text(encoding="utf-8"))
            assert settings["favs"] == [{"url": base + "/one", "title": "Page One"}], settings
            checks.append("favorite panel and on-disk persistence")

            # Give a candidate a real back entry, then exercise trim()'s discard path.
            restored.get_by_text("two", exact=True).click()
            ui.wait_for_function("u=>tab.url===u && tab.back", arg=base + "/two")
            ui.evaluate("u=>select(tabs.find(t=>t.url===u))", base + "/two")

            # Exercise the actual discard path by adding pages until trim() probes
            # and evicts an inactive, restorable page.
            for path in ("/two", "/three", "/one", "/two", "/three"):
                key(84)
                ui.wait_for_function("tabs.length>=2")
                go(path)
            ui.locator(".tab.sleep").first.wait_for(timeout=10000)
            sleep_tab = next(t for t in ui.evaluate("tabs.map(t=>({url:t.url,sleep:t.sleep,back:t.back}))") if t["sleep"])
            assert sleep_tab["url"] in (base + "/one", base + "/two", base + "/three"), sleep_tab
            ui.evaluate("t=>select(tabs.find(x=>x.url===t))", sleep_tab["url"])
            ui.wait_for_function("u=>tab.url===u && !tab.sleep", arg=sleep_tab["url"])
            # If it had a prior back entry, it must still be usable after resume.
            if sleep_tab["back"]:
                if not ui.locator('button[title="Anterior"]').is_enabled():
                    failures.append("history back was lost when a discarded tab resumed")
                else:
                    ui.locator('button[title="Anterior"]').click()
                    ui.wait_for_function("u=>tab.url!==u", arg=sleep_tab["url"])
                    forward = ui.locator('button[title="Seguinte"]')
                    deadline = time.monotonic() + 2
                    while time.monotonic() < deadline and not forward.is_enabled():
                        ui.wait_for_timeout(100)
                    if not forward.is_enabled():
                        failures.append("history forward was unavailable after back on discarded tab")
                    else:
                        ui.locator('button[title="Seguinte"]').click()
                        ui.wait_for_function("u=>tab.url===u", arg=sleep_tab["url"])
                        checks.append("discard restore; back and forward history")
            if not sleep_tab["back"]:
                checks.append("discard and resume (candidate had no prior back history)")

            print("PASS: " + "; ".join(checks))
            browser.close()

            # Relaunch with the same isolated LOCALAPPDATA to verify startup loading.
            stop(proc)
            wait_for_cdp_down()
            proc = subprocess.Popen([str(app)], cwd=ROOT, env=env)
            wait_for_cdp()
            browser = pw.chromium.connect_over_cdp(f"http://127.0.0.1:{CDP_PORT}", timeout=5000)
            # The session is restored, so the interface may not be the first page.
            ui = None
            deadline = time.monotonic() + 10
            while ui is None and time.monotonic() < deadline:
                for p in browser.contexts[0].pages:
                    try:
                        if p.evaluate("typeof favs === 'object'"):
                            ui = p
                    except Exception:
                        pass
                time.sleep(0.1)
            ui.wait_for_function("u=>favs.some(f=>f.url===u)", arg=base + "/one")
            ui.locator("nav button[title='Favoritos']").click()
            ui.wait_for_function("document.querySelectorAll('#list .row').length===1")
            print("PASS: favorite survives app restart")
            browser.close()
            if failures:
                raise AssertionError("; ".join(failures))
    finally:
        stop(proc) if proc else None
        server.shutdown()
        server.server_close()


if __name__ == "__main__":
    main()
