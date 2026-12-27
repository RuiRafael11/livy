import sys;sys.path.insert(0,"bench")
from memory import *
env=dict(os.environ,LOCALAPPDATA=tempfile.mkdtemp(prefix="LivyLayout"),WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS='--remote-debugging-port=19475')
proc=subprocess.Popen([os.path.abspath("target/release/Livy.exe")],env=env)
try:
 with sync_playwright() as pw:
  time.sleep(2)
  ctx=pw.chromium.connect_over_cdp('http://127.0.0.1:19475').contexts[0]
  ui=ctx.pages[0]
  ui.set_default_timeout(4000)
  for w,h in [(560,420),(800,580),(1440,900)]:
   ui.set_viewport_size(dict(width=w,height=h))
   assert ui.evaluate('document.documentElement.scrollWidth===innerWidth && document.documentElement.scrollHeight===innerHeight')
   assert ui.locator('#address').bounding_box()['width']>100
   ui.locator('button[title^="Prote"]').click()
   assert ui.evaluate("document.querySelector('aside').scrollWidth<=260")
   assert ui.locator('#search input').bounding_box()['width']>100
   ui.locator('aside button').first.click()
   print(w,h,'OK')
  ui.evaluate("()=>{for(let i=0;i<1000;i++)add()}")
  assert ui.locator('.tab').count()==1001
  ui.locator('#tabcount').click()
  ui.locator('#find').fill('Novo')
  assert ui.locator('#results button').count()==1001
  ui.locator('#results button').first.click()
  assert ui.evaluate('tab.id===1')
  existing=list(ctx.pages);assert all(p==ui or p.url=='about:blank' for p in existing),[p.url for p in existing]
  ui.locator('#address').fill('file:///C:/test')
  ui.locator('#address').press('Enter')
  ui.locator('#note').wait_for(state='visible')
  assert list(ctx.pages)==existing and ui.evaluate('tab.url')==''
  print('1001 blank tabs, switcher, URL rejection OK')
finally:
 proc.terminate();proc.wait()

