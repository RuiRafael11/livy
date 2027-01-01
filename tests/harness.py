"""Starts a Livy with its own temporary profile and drives it through the debugging port."""
import ctypes,json,os,shutil,socket,subprocess,sys,tempfile,threading,time
from ctypes import wintypes
from pathlib import Path
from playwright.sync_api import sync_playwright
EXE=os.path.abspath(sys.argv[1]) if len(sys.argv)>1 else os.path.abspath('target/release/Livy.exe')
class Livy:
    def __init__(self,pw,port,folder=None):
        self.pw,self.port=pw,port;self.tmp=Path(folder or tempfile.mkdtemp(prefix='LivySec'));self.root=self.tmp/'Livy'
        self.env=dict(os.environ,LOCALAPPDATA=str(self.tmp),WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=f'--remote-debugging-port={port}')
        self.proc=None
        # A blocked call must not hang the whole run.
        guard=threading.Timer(110,lambda:(print('FAIL time limit',flush=True),self.kill(),os._exit(1)));guard.daemon=True;guard.start()
    def start(self,*args):
        for _ in range(60):
            with socket.socket() as k:
                if k.connect_ex(('127.0.0.1',self.port)):break
            time.sleep(.2)
        self.proc=subprocess.Popen([EXE,*args],env=self.env);self.attach();return self
    def attach(self,timeout=20):
        end=time.monotonic()+timeout
        while True:
            try:
                self.browser=self.pw.chromium.connect_over_cdp(f'http://127.0.0.1:{self.port}',timeout=4000)
                for c in self.browser.contexts:
                    for p in c.pages:
                        if p.evaluate("typeof ready!=='undefined'&&ready"):self.ui=p;[x.set_default_timeout(8000) for x in self.browser.contexts];return
            except Exception:pass
            if time.monotonic()>end:raise RuntimeError('Livy did not start')
            time.sleep(.3)
    def js(self,code,arg=None):return self.ui.evaluate(code,arg)
    def until(self,test,timeout=8):
        end=time.monotonic()+timeout
        while time.monotonic()<end:
            try:
                if self.js(test) if isinstance(test,str) else test():return True
            except Exception:pass
            self.ui.wait_for_timeout(80)
        return False
    def open(self,url,private=False):
        self.js("([u,p])=>{add(u,p)}",[url,private]);return self.until("!tab.loading&&!!tab.title")
    def aside(self):
        """Moves the windows away from the real pointer. Otherwise a tab that a test pulls out joins
        the window whose strip happens to be under the pointer, just as if the user had dropped it there."""
        user=ctypes.WinDLL('user32');user.SetWindowPos.argtypes=[wintypes.HWND]*2+[ctypes.c_int]*4+[wintypes.UINT]
        point=wintypes.POINT();user.GetCursorPos(ctypes.byref(point));half=user.GetSystemMetrics(1)//2
        def move(window,_):
            owner=wintypes.DWORD();user.GetWindowThreadProcessId(window,ctypes.byref(owner))
            if owner.value==self.proc.pid and user.IsWindowVisible(window):
                # SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE
                user.SetWindowPos(window,None,40,10 if point.y>half else half+100,0,0,0x15)
            return True
        user.EnumWindows(ctypes.WINFUNCTYPE(wintypes.BOOL,wintypes.HWND,wintypes.LPARAM)(move),0)
    def page(self,end):
        return next((p for c in self.browser.contexts for p in c.pages if p.url.endswith(end)),None)
    def quit(self):
        """A normal exit, which saves the session."""
        try:self.js("leave()")
        except Exception:pass
        self.proc.wait(10)
    def kill(self):
        if self.proc and self.proc.poll() is None:self.proc.kill();self.proc.wait()
class Checks(dict):
    def __call__(self,name,ok,info=''):self[name]=bool(ok);print('PASS' if ok else 'FAIL',name,info,flush=True)
    def finish(self):sys.exit(0 if self and all(self.values()) else 1)
