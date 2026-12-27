import sys;sys.path.insert(0,"bench")
from memory import *
hits=[]
def get(self):
 hits.append(self.path)
 self.send_response(200)
 self.send_header('Cache-Control','no-store')
 self.send_header('Content-Type','application/javascript' if self.path.endswith('.js') else 'text/html')
 self.end_headers()
 self.wfile.write({'/ads-native.js':b'window.ad=true','/clean.js':b'window.clean=true','/':b'<script src="/ads-native.js"></script><script src="/clean.js"></script><iframe src="/ads/300.html"></iframe><div style="height:5000px">hello</div>'}.get(self.path,b'ok'))
Handler.do_GET=get
env=dict(os.environ,LOCALAPPDATA=tempfile.mkdtemp(prefix="LivyFilters"),WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS='--remote-debugging-port=19473')
proc=subprocess.Popen([os.path.abspath("target/release/Livy.exe")],env=env)
try:
 with sync_playwright() as pw:
  time.sleep(2)
  ctx=pw.chromium.connect_over_cdp('http://127.0.0.1:19473').contexts[0]
  ui=ctx.pages[0]
  ui.set_default_timeout(5000)
  ui.evaluate("u=>go(u)",url)
  ui.wait_for_timeout(1100)
  p=next(x for x in ctx.pages if x.url==url)
  print(hits)
  assert p.evaluate("window.clean===true && !window.ad")
  print([f.url for f in p.frames]);assert '/ads-native.js' not in hits and all('/ads/300.html' not in f.url for f in p.frames)
  ui.locator('button[title^="Prote"]').click()
  ui.wait_for_timeout(350)
  print(ui.locator('#stats').inner_text())
  os.makedirs('target/shots',exist_ok=True);ui.screenshot(path='target/shots/controls.png')
  ui.locator('#block').uncheck()
  ui.wait_for_timeout(900)
  print(hits)
  assert p.evaluate("window.clean===true && window.ad===true")
  assert '/ads/300.html' in hits
  ui.locator('#block').check()
  ui.wait_for_timeout(600)
  assert p.evaluate("window.clean===true && !window.ad")
  p.evaluate("scrollTo(0,700)")
  for i in range(8):
   ui.evaluate("u=>add(u)",url+str(i))
   ui.wait_for_function('u=>tab.url===u',arg=url+str(i))
  ui.wait_for_timeout(500);assert ui.evaluate('tabs[0].sleep===true')
  ui.evaluate('select(tabs[0])')
  ui.wait_for_timeout(800)
  p=next(x for x in ctx.pages if x.url==url)
  assert p.evaluate('scrollY')==700
  print("OK")
finally:
 proc.terminate();proc.wait()

