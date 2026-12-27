"""No debugger attached. Ten medium pages opened by relaunching with an address.
Reports private memory, live tabs' timers (beats) and whether hidden pages stop."""
import os,subprocess,sys,tempfile,threading,time,collections,json
from http.server import BaseHTTPRequestHandler,ThreadingHTTPServer
import memory
EXE=os.path.abspath(sys.argv[1]);beats=collections.Counter();loads=collections.Counter()
class H(BaseHTTPRequestHandler):
    def do_GET(self):
        self.send_response(200);self.send_header('Content-Type','text/html');self.end_headers()
        if self.path.startswith('/beat'):beats[self.path[5:]]+=1;return
        if not self.path.startswith('/p'):return
        loads[self.path[2:]]+=1
        self.wfile.write(("<title>P</title><body><script>for(let i=0;i<6000;i++){let d=document.createElement('p');d.textContent='texto '+i;document.body.append(d)}"
          "window.a=Array.from({length:300000},(_, i)=>({i,s:'x'+i}));setInterval(()=>fetch('/beat%s'),200)</script>"%self.path[2:]).encode())
    def log_message(self,*a):pass
srv=ThreadingHTTPServer(('127.0.0.1',0),H);threading.Thread(target=srv.serve_forever,daemon=True).start()
B='http://127.0.0.1:%d/p'%srv.server_port
env=dict(os.environ,LOCALAPPDATA=tempfile.mkdtemp(prefix='LivyFreeze'));env.pop('WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS',None)
memory.proc=subprocess.Popen([EXE,B+'0'],env=env);time.sleep(4)
try:
    for i in range(1,10):subprocess.run([EXE,B+str(i)],env=env,timeout=8);time.sleep(1.2)
    time.sleep(6);beats.clear();time.sleep(3)
    print('beats in 3 s',dict(beats),'loads',dict(loads))
    mem,n=memory.measure();print('MiB',round(mem/2**20,1),'commit',round(memory.commit/2**20,1),'processes',n)
finally:memory.proc.kill();time.sleep(1)
