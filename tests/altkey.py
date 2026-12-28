"""Alt on its own must not put the window in menu mode, which stops every page."""
import ctypes,threading
from ctypes import wintypes
from http.server import BaseHTTPRequestHandler,ThreadingHTTPServer
from harness import *
class H(BaseHTTPRequestHandler):
    def do_GET(self):self.send_response(200);self.send_header('Content-Type','text/html');self.end_headers();self.wfile.write(b'<title>K</title>')
    def log_message(self,*a):pass
srv=ThreadingHTTPServer(('127.0.0.1',0),H);threading.Thread(target=srv.serve_forever,daemon=True).start()
u=ctypes.windll.user32;check=Checks()
class GUI(ctypes.Structure):_fields_=[('size',wintypes.DWORD),('flags',wintypes.DWORD),('h',wintypes.HWND*6),('r',wintypes.RECT)]
def window(pid):
    out=[]
    @ctypes.WINFUNCTYPE(wintypes.BOOL,wintypes.HWND,wintypes.LPARAM)
    def cb(h,_):
        p=wintypes.DWORD();t=u.GetWindowThreadProcessId(h,ctypes.byref(p));r=wintypes.RECT();u.GetWindowRect(h,ctypes.byref(r))
        if p.value==pid and u.IsWindowVisible(h) and r.right-r.left>300:out.append((h,t))
        return True
    u.EnumWindows(cb,0);return out[0]
with sync_playwright() as pw:
    l=Livy(pw,19597)
    try:
        l.start();l.open('http://127.0.0.1:%d/a'%srv.server_port);h,thread=window(l.proc.pid)
        # What Windows sends after Alt is pressed and released.
        u.PostMessageW(wintypes.HWND(h),0x112,0xF100,0);time.sleep(.8)
        g=GUI(size=ctypes.sizeof(GUI));u.GetGUIThreadInfo(thread,ctypes.byref(g))
        check('no menu mode after Alt',not g.flags&4,hex(g.flags))
        check('pages still open',l.open('http://127.0.0.1:%d/b'%srv.server_port))
    except Exception as e:check('script completed',False,type(e).__name__)
    finally:l.kill()
check.finish()
