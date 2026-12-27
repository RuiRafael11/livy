"""Livy memory with 0, 1, 40, 200 and 400 local pages.

python bench/memory.py target/release/Livy.exe result.json [--stress|--large]"""
import json,os,sys,threading,subprocess,tempfile,time
from http.server import BaseHTTPRequestHandler,ThreadingHTTPServer
from playwright.sync_api import sync_playwright
class Handler(BaseHTTPRequestHandler):
 def do_GET(self):
  self.send_response(200)
  self.send_header('Content-Type','text/html')
  self.end_headers()
  self.wfile.write(b'<title>Tab '+self.path.encode()+b'</title><script>window.buf=new Uint8Array(4194304).fill(42)</script>')
 def log_message(self,*a):pass
server=ThreadingHTTPServer(('127.0.0.1',0),Handler)
threading.Thread(target=server.serve_forever,daemon=True).start()
url='http://127.0.0.1:%s/'%server.server_port
def measure():
 cmd=r"""
 $ids=@(PIDHERE)
 $procs=Get-CimInstance Win32_Process -Filter "Name='msedgewebview2.exe'" -Property ParentProcessId,ProcessId
 1..5 | ForEach-Object {$ids+=@($procs | Where-Object { $_.ParentProcessId -in $ids -and $_.ProcessId -notin $ids } | Select-Object -ExpandProperty ProcessId)}
 $perf=Get-CimInstance Win32_PerfFormattedData_PerfProc_Process | Where-Object IDProcess -in $ids
 $perf | Select-Object Name,IDProcess,WorkingSetPrivate,PrivateBytes | ConvertTo-Json -Compress | Write-Output
 ($perf|Measure-Object WorkingSetPrivate -Sum).Sum
 $perf.Count
 """.replace('PIDHERE',str(proc.pid))
 data=subprocess.check_output(['powershell','-NoProfile','-Command',cmd]).decode().splitlines()
 global commit
 commit=sum(p["PrivateBytes"] for p in json.loads(data[0]))
 print([(int(p["WorkingSetPrivate"]/1024),int(p["PrivateBytes"]/1024)) for p in json.loads(data[0])],flush=True)
 return list(map(int,data[1:]))
def run(exe):
 global proc
 env=dict(os.environ,LOCALAPPDATA=tempfile.mkdtemp(prefix="LivyBench"),WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS='--remote-debugging-port=19472')
 proc=subprocess.Popen([os.path.abspath(exe)],env=env)
 try:
  with sync_playwright() as pw:
   time.sleep(2)
   browser=pw.chromium.connect_over_cdp('http://127.0.0.1:19472',timeout=8000)
   ctx=browser.contexts[0]
   ui=ctx.pages[0]
   ui.set_default_timeout(12000)
   assert ui.evaluate('!!window.receive && !!tab')
   result={}
   previous=0
   for n in ([0,1,40,200,400] if '--large' in sys.argv else [0,1,40,200] if '--stress' in sys.argv else [0,1,40]):
    start=time.monotonic()
    for i in range(previous,n):
     ui.evaluate("([i,u])=>i?add(u):go(u)",[i,url+str(i)])
     ui.wait_for_function("u=>tab.url===u && tab.title.startsWith('Tab ')",arg=url+str(i))
    previous=n
    seconds=time.monotonic()-start
    if n: assert ui.evaluate("tabs.length")==n
    ui.wait_for_timeout(2500)
    mem,count=measure()
    result[n]=dict(private=mem,commit=commit,processes=count,seconds=round(seconds,2),views=len(ctx.pages)-1)
    print(n,result[n],flush=True)
   ui.evaluate("select(tabs[0])")
   assert ui.evaluate("tab.url.endsWith('/0')")
   ui.wait_for_timeout(700)
   assert any(p.url==url+'0' and p.evaluate('buf[0]===42') for p in ctx.pages)
   return result
 finally:
  proc.terminate();proc.wait()
if __name__=='__main__':
 result=run(sys.argv[1])
 with open(sys.argv[2],'w') as f:json.dump(result,f,indent=2)


