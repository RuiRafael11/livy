"""Forty local pages with a real Page Down in each one: reading must not pin a page in memory.

python bench/reading.py target/release/Livy.exe result.json"""
import memory
from memory import *
def read(self):
 self.send_response(200)
 self.send_header('Content-Type','text/html')
 self.end_headers()
 self.wfile.write(b'<title>Read '+self.path.encode()+b'</title><body style="height:6000px">article<script>window.buf=new Uint8Array(4194304).fill(42)</script>')
Handler.do_GET=read
env=dict(os.environ,LOCALAPPDATA=tempfile.mkdtemp(prefix="LivyReading"),WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS='--remote-debugging-port=19478')
memory.proc=subprocess.Popen([os.path.abspath(sys.argv[1])],env=env)
try:
 with sync_playwright() as pw:
  time.sleep(2)
  ctx=pw.chromium.connect_over_cdp('http://127.0.0.1:19478').contexts[0]
  ui=ctx.pages[0]
  start=time.monotonic()
  for i in range(40):
   u=url+str(i)
   ui.evaluate("([i,u])=>i?add(u):go(u)",[i,u])
   ui.wait_for_function("u=>tab.url===u && tab.title.startsWith('Read ')",arg=u,timeout=8000)
   p=next(x for x in ctx.pages if x.url==u)
   p.wait_for_load_state('load');p.mouse.click(100,100);p.evaluate('window.addEventListener("keydown",e=>window.pressed=e.isTrusted)')
   p.keyboard.press('PageDown')
   assert p.evaluate('window.pressed')
   p.wait_for_function("scrollY>0",timeout=3000)
   p.wait_for_timeout(240)
  elapsed=time.monotonic()-start
  ui.wait_for_timeout(2500)
  mem,count=measure()
  result=dict(private=mem,processes=count,views=len(ctx.pages)-1,seconds=round(elapsed,2))
  print(result,flush=True)
  ui.evaluate("select(tabs[0])")
  ui.wait_for_timeout(800)
  first=next(p for p in ctx.pages if p.url==url+'0')
  assert first.evaluate("scrollY>0 && buf[0]===42")
  result['restored']=True
  with open(sys.argv[2],'w') as f:json.dump(result,f,indent=2)
finally:
 memory.proc.terminate();memory.proc.wait()


