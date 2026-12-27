import os,subprocess,tempfile,time,threading,urllib.request,json
from http.server import BaseHTTPRequestHandler,ThreadingHTTPServer
from playwright.sync_api import sync_playwright
class Handler(BaseHTTPRequestHandler):
 def do_GET(self):
  self.send_response(200)
  self.send_header('Content-Type','text/html')
  self.end_headers()
  self.wfile.write(b'<title>Livy Test</title><a href="/next">next</a> <a href="/popup" target="_blank">popup</a>')
 def log_message(self,*a):pass
server=ThreadingHTTPServer(('127.0.0.1',0),Handler)
threading.Thread(target=server.serve_forever,daemon=True).start()
url='http://127.0.0.1:%s/'%server.server_port
tmp=tempfile.mkdtemp(prefix='LivyTest')
env=dict(os.environ,LOCALAPPDATA=tmp,WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS='--remote-debugging-port=19471')
proc=subprocess.Popen([os.path.abspath('target/release/Livy.exe')],env=env)
try:
 with sync_playwright() as pw:
  time.sleep(2)
  browser=pw.chromium.connect_over_cdp('http://127.0.0.1:19471',timeout=4000)
  ctx=browser.contexts[0]
  ui=ctx.pages[0]
  ui.set_default_timeout(3000)
  print(ui.title(),ui.locator('body').inner_text()[:200])
  os.makedirs('target/shots',exist_ok=True);ui.screenshot(path='target/shots/home.png')
  ui.locator('#address').fill(url)
  ui.locator('#address').press('Enter')
  time.sleep(1)
  print('pages',len(ctx.pages),ui.locator('body').inner_text()[:200])
  p=next(x for x in ctx.pages if x.url==url)
  p.get_by_text('next').click(timeout=3000)
  ui.wait_for_function("document.querySelector('#address').value.endsWith('/next')")
  ui.locator('button[title=Anterior]').click()
  ui.wait_for_timeout(500)
  assert ui.locator('#address').input_value()==url and p.url==url
  ui.locator('#bar button').click()
  ui.locator('nav>button').last.click()
  assert ui.locator('#list .row').count()==1
  ui.locator('aside button').first.click()
  p.get_by_text('popup').click(timeout=3000)
  ui.wait_for_function("document.querySelectorAll('.tab').length===2")
  ui.locator('.tab button').last.click()
  ui.wait_for_function("document.querySelectorAll('.tab').length===1")
  def shortcut(key):
   ui.evaluate("key=>receive(['key',key,false])",ord(key))
   ui.wait_for_timeout(300)
  shortcut('L')
  assert ui.evaluate('document.activeElement===bar')
  shortcut('T')
  assert ui.locator('.tab').count()==2
  shortcut('W')
  assert ui.locator('.tab').count()==1
  assert json.load(open(os.path.join(tmp,'Livy','settings.json')))['favs'][0]['url']==url
  print('OK')
finally:
 proc.terminate();proc.wait()




