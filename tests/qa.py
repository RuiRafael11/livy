import json, os, shutil, socket, subprocess, tempfile, threading, time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from playwright.sync_api import sync_playwright

ROOT = Path(__file__).resolve().parents[1]
BIN = ROOT / 'target' / 'release' / 'Livy.exe'
EXT = ROOT / 'tests' / 'qa-extension'
OUT = ROOT / 'tests' / 'local-results.json'
PORT = 19474
if not BIN.exists():
    raise SystemExit('Missing tests/qa-livy.exe; copy target/release/Livy.exe first')

class Handler(BaseHTTPRequestHandler):
    def do_GET(self):
        if self.path.startswith('/ads-native.js'):
            body = b'window.qaAdScriptRan = true;'
            kind = 'application/javascript'
        else:
            body = (b'<!doctype html><title>QA local</title><h1>Local synthetic test</h1>'
                    b'<script src="/ads-native.js"></script>'
                    b'<form><label>Fictional note <textarea id="note"></textarea></label></form>')
            kind = 'text/html; charset=utf-8'
        self.send_response(200)
        self.send_header('Content-Type', kind)
        self.send_header('Content-Length', str(len(body)))
        self.end_headers(); self.wfile.write(body)
    def log_message(self, *args): pass

server = ThreadingHTTPServer(('127.0.0.1', 0), Handler)
threading.Thread(target=server.serve_forever, daemon=True).start()
url = f'http://127.0.0.1:{server.server_port}/'
EXT.mkdir(exist_ok=True)
(EXT / 'manifest.json').write_text(json.dumps({
    'manifest_version': 3, 'name': 'Livy QA Synthetic Extension', 'version': '1.0',
    'content_scripts': [{'matches': ['http://127.0.0.1/*'], 'js': ['content.js'], 'run_at': 'document_idle'}]
}), encoding='utf-8')
(EXT / 'content.js').write_text("document.documentElement.dataset.qaExtension='active';", encoding='utf-8')

tmp = tempfile.mkdtemp(prefix='LivyQATemp-')
env = dict(os.environ, LOCALAPPDATA=tmp,
           WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=f'--remote-debugging-port={PORT}')
proc = subprocess.Popen([str(BIN)], env=env)
results = {'binary_sha256': __import__('hashlib').sha256(BIN.read_bytes()).hexdigest(),
           'loopback_url': url, 'checks': {}, 'profile_temp': True}
try:
    with sync_playwright() as pw:
        deadline = time.time() + 15
        browser = None
        while time.time() < deadline:
            try:
                browser = pw.chromium.connect_over_cdp(f'http://127.0.0.1:{PORT}', timeout=1200)
                break
            except Exception: time.sleep(.25)
        if browser is None: raise RuntimeError('CDP not available on port 19474')
        ctx = browser.contexts[0]
        ui = next((p for p in ctx.pages if p.locator('#address').count()), ctx.pages[0])
        def wait_ui(code,timeout=5000):
            end=time.monotonic()+timeout/1000
            while not ui.evaluate(code):
                ui.wait_for_timeout(100)
                if time.monotonic()>end: raise AssertionError((code,ui.locator('body').inner_text()[:700]))
        ui.set_default_timeout(5000)
        ui.wait_for_selector('.tab[aria-selected=true]')
        ui.locator('#address').fill(url); ui.locator('#address').press('Enter')
        page = next((p for p in ctx.pages if p.url.startswith(url) and p.locator('#note').count()), None)
        if page is None:
            deadline=time.time()+8
            while time.time()<deadline:
                page=next((p for p in ctx.pages if p.url.startswith(url) and p.locator('#note').count()),None)
                if page: break
                ui.wait_for_timeout(100)
        if page is None: raise RuntimeError('Local page did not open; pages=' + repr([(p.url,p.title(),p.locator('#address').count(),p.locator('#note').count()) for p in ctx.pages]) + '; UI=' + ui.locator('body').inner_text()[:500])
        page.wait_for_load_state('domcontentloaded')
        # Extension install, inject, disable, re-enable, remove.
        ui.locator('button[title^="Prote"]').click()
        ui.locator('#folder').fill(str(EXT))
        ui.locator('#review').click()
        ui.locator('#trust').check()
        assert '127.0.0.1' in ui.locator('#manifest').inner_text()
        ui.locator('#install').click(); ui.wait_for_timeout(600);page.reload()
        wait_ui("document.querySelector('#addons').innerText.includes('Livy QA Synthetic Extension')", timeout=12000)
        page.wait_for_function("document.documentElement.dataset.qaExtension==='active'", timeout=8000)
        results['checks']['extension_install_and_content_script'] = 'PASS'
        row = ui.locator('#addons > div').filter(has_text='Livy QA Synthetic Extension')
        row.locator('button').nth(0).click();ui.wait_for_timeout(500)
        page.reload(); page.wait_for_load_state('domcontentloaded')
        try:
            page.wait_for_function("document.documentElement.dataset.qaExtension==='active'", timeout=1500)
            results['checks']['extension_disable'] = 'FAIL: script still injected after disable'
        except Exception: results['checks']['extension_disable'] = 'PASS'
        wait_ui("document.querySelector('#addons').innerText.includes('Ativar')")
        row = ui.locator('#addons > div').filter(has_text='Livy QA Synthetic Extension')
        row.locator('button').nth(0).click();ui.wait_for_timeout(500)
        page.reload(); page.wait_for_load_state('domcontentloaded')
        page.wait_for_function("document.documentElement.dataset.qaExtension==='active'", timeout=8000)
        row = ui.locator('#addons > div').filter(has_text='Livy QA Synthetic Extension')
        row.locator('button').nth(1).click(); row.locator('button').nth(1).click()
        wait_ui("!document.querySelector('#addons').innerText.includes('Livy QA Synthetic Extension')", timeout=10000)
        page.reload(); page.wait_for_load_state('domcontentloaded')
        try:
            page.wait_for_function("document.documentElement.dataset.qaExtension==='active'", timeout=1500)
            results['checks']['extension_remove'] = 'FAIL: script injected after removal'
        except Exception: results['checks']['extension_remove'] = 'PASS'

        # Verify protection for /ads-native.js when enabled and disabled.
        page.reload(); page.wait_for_load_state('domcontentloaded')
        page.wait_for_timeout(500)
        results['checks']['ads_script_enabled'] = ('PASS: blocked' if not page.evaluate('window.qaAdScriptRan===true') else 'FAIL: executed')
        ui.locator('#block').uncheck()
        page.wait_for_timeout(1000)
        results['checks']['ads_script_disabled'] = ('PASS: loaded' if page.evaluate('window.qaAdScriptRan===true') else 'FAIL: did not load')

        # Keep a dirty edited form across eight additional tabs and round trips.
        ui.locator('#block').check();ui.wait_for_timeout(700)
        page.locator('#note').fill('Synthetic unsaved value: QA-KEEP-827')
        for i in range(8):
            ui.locator('header button[title="Novo separador (Ctrl+T)"]').click()
            ui.locator('#address').fill(url + f'?tab={i}')
            ui.locator('#address').press('Enter')
            ui.wait_for_timeout(200)
        wait_ui("document.querySelectorAll('.tab').length >= 9", timeout=10000)
        # Click original tab; edited form must still exist and retain its value.
        original = ui.locator('.tab').filter(has_text='QA local').first
        original.click()
        page.wait_for_timeout(500)
        results['checks']['edited_form_after_8_tabs'] = ('PASS' if page.locator('#note').input_value() == 'Synthetic unsaved value: QA-KEEP-827' else 'FAIL: edited value lost')
        results['tab_count'] = ui.locator('.tab').count()
        results['checks']['control_normal'] = ('PASS' if ui.locator('#address').count() == 1 and page.title() == 'QA local' else 'FAIL')
        assert all(x.startswith('PASS') for x in results['checks'].values()), results
finally:
    proc.terminate()
    try: proc.wait(timeout=5)
    except subprocess.TimeoutExpired: proc.kill(); proc.wait()
    server.shutdown(); server.server_close()
    shutil.rmtree(tmp, ignore_errors=True)
OUT.write_text(json.dumps(results, ensure_ascii=False, indent=2), encoding='utf-8')
print(json.dumps(results, ensure_ascii=False, indent=2))





