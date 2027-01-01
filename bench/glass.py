"""Cost of the window material. LIVY_GLASS: 0 today, 1 new look opaque, 2 acrylic, 3 mica.

python bench/glass.py target/release/Livy.exe result.json rounds [--look folder]"""
import ctypes,json,os,re,shutil,statistics as st,subprocess,sys,tempfile,threading,time
from ctypes import wintypes as W
from http.server import BaseHTTPRequestHandler,ThreadingHTTPServer
from playwright.sync_api import sync_playwright
U=ctypes.windll.user32;U.SetWindowPos.argtypes=[W.HWND,W.HWND]+[ctypes.c_int]*4+[W.UINT];U.GetForegroundWindow.restype=W.HWND;U.SetForegroundWindow.argtypes=[W.HWND];U.FindWindowW.restype=W.HWND;U.WindowFromPoint.argtypes=[W.POINT];U.WindowFromPoint.restype=W.HWND;U.GetAncestor.argtypes=[W.HWND,W.UINT];U.GetAncestor.restype=W.HWND;U.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
class H(BaseHTTPRequestHandler):
 def do_GET(s):
  s.send_response(200);s.send_header('Content-Type','text/html');s.end_headers()
  s.wfile.write(b'<title>Page</title><body style="font:16px sans-serif">'+b'<p>Lorem ipsum dolor sit amet consectetur</p>'*900)
 def log_message(s,*a):pass
srv=ThreadingHTTPServer(('127.0.0.1',0),H);threading.Thread(target=srv.serve_forever,daemon=True).start()
URL='http://127.0.0.1:%d/'%srv.server_port
PS=r'''$ErrorActionPreference='SilentlyContinue'
$ids=@(PID);$all=Get-CimInstance Win32_Process -Filter "Name='msedgewebview2.exe'" -Property ParentProcessId,ProcessId
1..4|%{$ids+=@($all|?{$_.ParentProcessId -in $ids -and $_.ProcessId -notin $ids}|select -Expand ProcessId)}
$dwm=@(Get-Process dwm|select -Expand Id)
$c=(Get-Counter '\GPU Engine(*engtype_3D)\Utilization Percentage','\GPU Process Memory(*)\Dedicated Usage' -SampleInterval 1 -MaxSamples NN).CounterSamples
$p=Get-CimInstance Win32_PerfFormattedData_PerfProc_Process|?{$_.IDProcess -in ($ids+$dwm)}|select IDProcess,WorkingSetPrivate
@{ids=$ids;dwm=$dwm;mem=@($p);gpu=@($c|%{@{i=$_.InstanceName;k=$(if($_.Path -like '*engine*'){'u'}else{'m'});v=$_.CookedValue}})}|ConvertTo-Json -Depth 4 -Compress'''
def sample(pid,n):
 d=json.loads(subprocess.check_output(['powershell','-NoProfile','-Command',PS.replace('PID)','%d)'%pid).replace('NN',str(n))]))
 o={}
 for who,ids in (('livy',d['ids']),('dwm',d['dwm'])):
  o[who+'_ram']=sum(m['WorkingSetPrivate'] for m in d['mem'] if m['IDProcess'] in ids)/2**20
  for k,name in (('u','gpu'),('m','vram')):
   v=sum(g['v'] for g in d['gpu'] if g['k']==k and int(re.search(r'pid_(\d+)',g['i'])[1]) in ids)/n
   o[f'{who}_{name}']=v/(2**20 if k=='m' else 1)
 return o
def window(pid):
 r=[]
 @ctypes.WINFUNCTYPE(W.BOOL,W.HWND,W.LPARAM)
 def f(h,_):
  p=W.DWORD();U.GetWindowThreadProcessId(h,ctypes.byref(p))
  if p.value==pid and U.IsWindowVisible(h):
   q=W.RECT();U.GetWindowRect(h,ctypes.byref(q))
   if q.right-q.left>300:r.append(h)
  return True
 U.EnumWindows(f,0);return r[0]
FR='''()=>{window.__f=[];let a=performance.now();window.__go=1;const s=t=>{const n=performance.now();__f.push(n-a);a=n;if(window.__go)requestAnimationFrame(s)};requestAnimationFrame(s)}'''
def frames(ui):
 f=sorted(ui.evaluate('()=>{window.__go=0;return __f.slice(1)}'));return dict(fps=1000*len(f)/sum(f),p95=f[int(len(f)*.95)],worst=f[-1])
ORIG=(-1920,96)
BACK=r'''import tkinter as t,sys,ctypes
from PIL import Image,ImageTk
ctypes.windll.user32.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
r=t.Tk();r.overrideredirect(1);r.geometry("1920x1080-1920+96".replace("-1920","+-1920"));r.title("LivyFundo")
i=ImageTk.PhotoImage(Image.open("C:/Windows/Web/Wallpaper/ThemeC/img28.jpg").resize((1920,1080)));t.Label(r,image=i,bd=0).pack();r.mainloop()'''
def backing():
 f=U.GetForegroundWindow();p=subprocess.Popen([sys.executable,'-c',BACK]);time.sleep(1.5);U.SetForegroundWindow(f);return p
def behind(h):
 b=U.FindWindowW(None,'LivyFundo');U.SetWindowPos(h,0,0,0,0,0,0x13);U.SetWindowPos(b,h,0,0,0,0,0x13);time.sleep(.3)
 ok={h,b}
 for x in range(ORIG[0]+210,ORIG[0]+1450,60):
  for y in range(ORIG[1]+90,ORIG[1]+920,60):
   w=U.GetAncestor(U.WindowFromPoint(W.POINT(x,y)),2)
   if w not in ok:
    n=ctypes.create_unicode_buffer(60);U.GetClassNameW(W.HWND(w),n,60);q=W.RECT();U.GetWindowRect(W.HWND(w),ctypes.byref(q));print('tapado por',n.value,(q.left,q.top,q.right,q.bottom),(x,y),[hex(i or 0) for i in ok],flush=True);return False
 return True
def one(exe,mode,port,look=None):
 tmp=tempfile.mkdtemp(prefix='LivyGlass')
 env=dict(os.environ,LOCALAPPDATA=tmp,LIVY_GLASS=str(mode),WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=f'--remote-debugging-port={port}')
 # a first launch creates the profile; the second one is measured
 for turn in (0,1):
  fg=U.GetForegroundWindow();t0=time.time();proc=subprocess.Popen([os.path.abspath(exe)],env=env)
  pw=sync_playwright().start()
  try:
   ui=None;end=time.time()+20
   while not ui and time.time()<end:
    try:
     b=pw.chromium.connect_over_cdp(f'http://127.0.0.1:{port}',timeout=3000)
     ui=next(p for c in b.contexts for p in c.pages if p.evaluate("typeof ready!=='undefined'&&ready"))
    except Exception:time.sleep(.2)
   assert ui,'no start'
   if turn==0 and not look:U.SetForegroundWindow(fg);time.sleep(1);continue
   U.SetForegroundWindow(fg)
   time.sleep(1.5)
   r={'start_ms':ui.evaluate("performance.timeOrigin+(performance.getEntriesByName('first-contentful-paint')[0]?.startTime||NaN)")-t0*1000}
   h=window(proc.pid);q=W.RECT();U.GetWindowRect(h,ctypes.byref(q))
   U.SetWindowPos(h,0,ORIG[0]+250,ORIG[1]+120,1150,760,0x10)
   time.sleep(.6)
   clear=behind(h)
   if look:
    assert clear,'outra janela por cima'
    from PIL import ImageGrab
    ImageGrab.grab((ORIG[0]+200,ORIG[1]+80,ORIG[0]+1450,ORIG[1]+920),all_screens=True).save(f'{look}/modo-{mode}.png')
    print(mode,ui.evaluate("[document.body.className,getComputedStyle(document.body).backgroundColor]"));return
   r['clear']=clear;r['idle']=sample(proc.pid,2)
   stop=[0]
   def move():
    i=0
    while not stop[0]:
     i+=1;a=i%120;a=a if a<60 else 120-a
     U.SetWindowPos(h,0,ORIG[0]+250+a*5,ORIG[1]+120+a*2,1150+a*3,760+a,0x10);time.sleep(.012)
   ui.evaluate(FR);t=threading.Thread(target=move);t.start();r['move']=sample(proc.pid,3);stop[0]=1;t.join();r['move_f']=frames(ui)
   U.SetWindowPos(h,0,ORIG[0]+250,ORIG[1]+120,1150,760,0x10)
   ui.evaluate("u=>go(u)",URL);ui.wait_for_function("()=>tab.title==='Page'")
   pg=next(p for c in b.contexts for p in c.pages if p.url==URL)
   pg.evaluate("()=>{let d=9;setInterval(()=>{scrollBy(0,d);if(scrollY<5||scrollY+innerHeight>document.body.scrollHeight-5)d=-d},8)}")
   pg.evaluate(FR);r['scroll']=sample(proc.pid,3);r['scroll_f']=frames(pg)
   return r
  finally:
   try:pw.stop()
   except Exception:pass
   proc.kill();proc.wait();time.sleep(.7)
   if turn or look:shutil.rmtree(tmp,ignore_errors=True)
if __name__=='__main__':
 exe,out,n=sys.argv[1:4];bk=backing();import atexit;atexit.register(bk.kill)
 if '--look' in sys.argv:
  for m in map(int,os.environ.get('MODES','0123')):one(exe,m,19490+m,sys.argv[sys.argv.index('--look')+1])
  sys.exit()
 R=json.load(open(out)) if os.path.exists(out) else {str(m):[] for m in range(4)}
 for k in range(int(n)):
  for m in ([0,1,2],[2,1,0],[1,2,0],[0,2,1],[2,0,1],[1,0,2])[len(R['0'])%6]:
   R[str(m)].append(one(exe,m,19490+m));json.dump(R,open(out,'w'));print(k,m,flush=True)
