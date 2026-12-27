"""Popups with opener, full screen, resize border, session restore, single instance."""
import ctypes,json,os,subprocess,sys,tempfile,threading,time
from ctypes import wintypes
from http.server import BaseHTTPRequestHandler,ThreadingHTTPServer
from pathlib import Path
from playwright.sync_api import sync_playwright
EXE=os.path.abspath(sys.argv[1]);PORT=19481
class H(BaseHTTPRequestHandler):
    def do_GET(self):
        body={'/opener':"""<title>Opener</title><button id=p onclick="window.w=open('/popup','x','width=300,height=300')">p</button>
<button id=b onclick="window.open(window.URL.createObjectURL(new Blob(['<title>Blob</title>ok'],{type:'text/html'})))">b</button>
<a id=l target=_blank href=/link>l</a><div id=v>v</div><button id=f onclick="v.requestFullscreen()">f</button>
<a id=d href=/file>d</a><script>onmessage=e=>window.got=e.data</script>""",
 '/popup':"<title>Popup</title><button id=c onclick=\"opener.postMessage('token','*');window.close()\">c</button>",
 '/tick':"<title>Tick</title><script>window.n=0;setInterval(()=>n++,50)</script>"}.get(self.path,'<title>Page %s</title>ok'%self.path)
        self.send_response(200)
        if self.path=='/file':self.send_header('Content-Disposition','attachment; filename=livy-test.bin')
        self.send_header('Content-Type','text/html');self.end_headers();self.wfile.write(body.encode())
    def log_message(self,*a):pass
srv=ThreadingHTTPServer(('127.0.0.1',0),H);threading.Thread(target=srv.serve_forever,daemon=True).start()
B='http://127.0.0.1:%d'%srv.server_port
env=dict(os.environ,LOCALAPPDATA=tempfile.mkdtemp(prefix='LivyFeat'),WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=f'--remote-debugging-port={PORT}')
res={};u32=ctypes.windll.user32;u32.SetProcessDPIAware()
def check(n,ok,info=''):res[n]=bool(ok);print('PASS' if ok else 'FAIL',n,info,flush=True)
def until(f,t=6):
    end=time.monotonic()+t
    while time.monotonic()<end:
        try:
            if f():return True
        except Exception:pass
        ui.wait_for_timeout(80)
    return False
def hwnd(pid):
    out=[]
    @ctypes.WINFUNCTYPE(wintypes.BOOL,wintypes.HWND,wintypes.LPARAM)
    def cb(h,_):
        p=wintypes.DWORD();u32.GetWindowThreadProcessId(h,ctypes.byref(p))
        r=wintypes.RECT();u32.GetWindowRect(h,ctypes.byref(r))
        if p.value==pid and u32.IsWindowVisible(h) and r.right-r.left>300:out.append((h,r.left,r.top,r.right,r.bottom))
        return True
    u32.EnumWindows(cb,0);return out[0]
def start(pw,*a):
    import socket
    for _ in range(50):
        with socket.socket() as k:
            if k.connect_ex(('127.0.0.1',PORT)):break
        time.sleep(.2)
    p=subprocess.Popen([EXE,*a],env=env);time.sleep(2)
    t0=time.monotonic()
    while True:
        try:c=pw.chromium.connect_over_cdp(f'http://127.0.0.1:{PORT}',timeout=8000).contexts[0];break
        except Exception:
            if p.poll() is not None or time.monotonic()-t0>10:print('no start; exit code',p.poll());raise
            time.sleep(.3)
    if time.monotonic()-t0>1:print('slow start',round(time.monotonic()-t0,1))
    for _ in range(50):
        for x in c.pages:
            try:
                if x.evaluate("typeof tab==='object'"):return p,c,x
            except Exception:pass
        time.sleep(.1)
    raise RuntimeError('no ui')
def pg(end):return next((p for p in ctx.pages if p.url.endswith(end)),None)
proc=None
try:
  with sync_playwright() as pw:
    proc,ctx,ui=start(pw)
    ui.evaluate("u=>go(u)",B+'/opener');until(lambda:ui.evaluate("tab.title")=='Opener')
    op=pg('/opener')
    op.click('#p');check('popup opens as tab',until(lambda:ui.evaluate("tabs.length===2&&tab.title==='Popup'") and op.evaluate("!!w.opener")))
    check('popup address shown',until(lambda:ui.evaluate("tab.url").endswith('/popup')))
    # Playwright does not list adopted windows, so drive it through its opener.
    op.evaluate("w.document.querySelector('#c').click()")
    check('popup posts to opener',until(lambda:op.evaluate("window.got")=='token'))
    check('popup closes itself',until(lambda:ui.evaluate("tabs.length===1&&tab.title==='Opener'")))
    op.click('#l');check('target=_blank link',until(lambda:ui.evaluate("tabs.length===2&&tab.url.endsWith('/link')&&tab.title==='Page /link'")))
    ui.evaluate("closeTab(tab)");op.click('#b')
    check('blob document',until(lambda:ui.evaluate("tabs.length===2&&tab.title==='Blob'")))
    ui.evaluate("closeTab(tab)")
    pid=proc.pid;h,l,t,r,b=hwnd(pid)
    def hit(x,y):
        # The hit test only reaches the window when no visible web view covers the point.
        views=[]
        @ctypes.WINFUNCTYPE(wintypes.BOOL,wintypes.HWND,wintypes.LPARAM)
        def cb(c,_):
            w=wintypes.RECT();u32.GetWindowRect(c,ctypes.byref(w))
            views.append(u32.IsWindowVisible(c) and w.left<=x<w.right and w.top<=y<w.bottom);return True
        u32.EnumChildWindows(h,cb,0)
        # Children are clipped to the client area, whatever their own size.
        c=wintypes.RECT();u32.GetClientRect(h,ctypes.byref(c));q=wintypes.POINT(x,y);u32.ScreenToClient(h,ctypes.byref(q))
        inside=0<=q.x<c.right and 0<=q.y<c.bottom
        return 'covered' if inside and any(views) else u32.SendMessageW(h,0x84,0,((y&0xffff)<<16)|(x&0xffff))
    my=(t+b)//2;mx=(l+r)//2;edges=[hit(l+2,my),hit(r-3,my),hit(mx,b-3),hit(mx,t+2)]
    check('resize border',edges==[10,11,15,12],edges)
    op.click('#f');sw,sh=u32.GetSystemMetrics(0),u32.GetSystemMetrics(1)
    check('video full screen',until(lambda:hwnd(pid)[1:]==(0,0,sw,sh) or hwnd(pid)[3]-hwnd(pid)[1]>=sw) and until(lambda:op.evaluate("innerWidth")>=op.evaluate("screen.width")-1),hwnd(pid))
    op.evaluate("document.exitFullscreen()");check('full screen exit restores',until(lambda:hwnd(pid)[1:]==(l,t,r,b)) and until(lambda:ui.evaluate("innerHeight")<120),hwnd(pid))
    ui.evaluate("receive(['key',122,false])");ok=until(lambda:hwnd(pid)[3]-hwnd(pid)[1]>=sw)
    ui.evaluate("receive(['key',84,false])");check('F11, left by new tab',ok and until(lambda:hwnd(pid)[1:]==(l,t,r,b)))
    ui.evaluate("closeTab(tab)")
    ui.evaluate("$('#note').hidden=true");op.click('#d');ui.wait_for_timeout(1500)
    check('download shows no false error',ui.evaluate("$('#note').hidden&&!tab.loading"),ui.evaluate("$('#note').textContent"))
    ui.evaluate("u=>add(u)",B+'/tick');until(lambda:pg('/tick').evaluate("n")>3)
    ui.evaluate("select(tabs[0])");tk=pg('/tick');n=tk.evaluate("n");ui.wait_for_timeout(1500);n2=tk.evaluate("n")
    check('recent hidden page keeps running',n2>n,(n,n2))
    subprocess.run([EXE,B+'/second'],env=env,timeout=8)
    check('second launch reuses window',until(lambda:ui.evaluate("tabs.length===3&&tab.url.endsWith('/second')")))
    ui.wait_for_timeout(1500);proc.kill();proc.wait();time.sleep(1.5)
    proc,ctx,ui=start(pw)
    s=ui.evaluate("({n:tabs.length,a:tab.url,sleep:tabs.filter(t=>t.sleep).length,nodes:$('#tabs').children.length})")
    check('session restored after kill',s['n']==3 and s['a'].endswith('/second') and s['sleep']==2 and s['nodes']==3,s)
    ui.evaluate("select(tabs[0])");check('restored tab loads',until(lambda:ui.evaluate("tab.title==='Opener'&&!tab.loading") and pg('/opener')))
    ui.evaluate("restore.checked=false;restore.onchange()");ui.wait_for_timeout(400);proc.kill();proc.wait();time.sleep(1.5)
    d=json.loads((Path(env['LOCALAPPDATA'])/'Livy/settings.json').read_text(encoding='utf-8'))
    check('restore off stores no addresses',d['session']==[] and d['restore'] is False)
except Exception:
    import traceback;traceback.print_exc();res['script completed']=False
finally:
    if proc:proc.kill()
    print(json.dumps(res));sys.exit(0 if res and all(res.values()) else 1)
