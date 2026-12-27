"""Ten public sites in a fixed order. Per-process private memory."""
import os,subprocess,sys,tempfile,time
import memory
from playwright.sync_api import sync_playwright
S=['https://pt.wikipedia.org/wiki/Lisboa','https://www.publico.pt/','https://github.com/brave/adblock-rust','https://www.theguardian.com/europe','https://duckduckgo.com/?q=clima','https://www.rust-lang.org/','https://www.bbc.com/','https://developer.mozilla.org/en-US/','https://www.youtube.com/watch?v=aqz-KE-bpKQ','https://en.wikipedia.org/wiki/Portugal']
env=dict(os.environ,LOCALAPPDATA=tempfile.mkdtemp(prefix='LivyReal'),WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS='--remote-debugging-port='+os.environ.get('PORT','19488'))
memory.proc=subprocess.Popen([os.path.abspath(sys.argv[1])],env=env)
try:
    with sync_playwright() as pw:
        time.sleep(2);b=pw.chromium.connect_over_cdp('http://127.0.0.1:'+os.environ.get('PORT','19488'))
        ctx=b.contexts[0];ui=ctx.pages[0]
        for i,u in enumerate(S):
            ui.evaluate("([i,u])=>i?add(u):go(u)",[i,u]);ui.wait_for_timeout(5000)
        for wait in [int(x) for x in sys.argv[2:]] or [5]:
            ui.wait_for_timeout(wait*1000)
            m,n=memory.measure();print(wait,'s: MiB',round(m/2**20),'commit',round(memory.commit/2**20),'proc',n,'tabs',ui.evaluate("tabs.map(t=>(t===tab?'*':'')+(t.sleep?'z':t.busy?'B':t.loading?'L':'.')).join('')"),flush=True)
finally:memory.proc.kill()
