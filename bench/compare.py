"""Compare browsers the way a person uses them: addresses opened from the command line,
new profile, no debugger, no extensions, default settings.

python bench/compare.py sites|tabs|start|idle [--runs 3] [--only livy,brave,chrome,edge]

RAM is the private working set of the whole process tree, from Windows counters.
Only processes started here are measured and closed."""
import argparse,collections,ctypes,json,os,re,shutil,sqlite3,statistics,subprocess,sys,tempfile,threading,time
from http.server import BaseHTTPRequestHandler,ThreadingHTTPServer
from pathlib import Path
from ctypes import wintypes
k32=ctypes.WinDLL('kernel32',use_last_error=True)
k32.CreateJobObjectW.restype=wintypes.HANDLE
k32.CreateJobObjectW.argtypes=[wintypes.LPVOID,wintypes.LPCWSTR]
k32.AssignProcessToJobObject.argtypes=[wintypes.HANDLE,wintypes.HANDLE]
k32.TerminateJobObject.argtypes=[wintypes.HANDLE,wintypes.UINT]
k32.QueryInformationJobObject.argtypes=[wintypes.HANDLE,ctypes.c_int,wintypes.LPVOID,wintypes.DWORD,wintypes.LPVOID]
k32.CloseHandle.argtypes=[wintypes.HANDLE]
ROOT=Path(__file__).resolve().parent.parent
PF=os.environ['ProgramFiles'];PF86=os.environ['ProgramFiles(x86)']
EXE={'livy':ROOT/'target/release/Livy.exe','brave':Path(PF)/'BraveSoftware/Brave-Browser/Application/brave.exe',
 'chrome':Path(PF)/'Google/Chrome/Application/chrome.exe','edge':Path(PF86)/'Microsoft/Edge/Application/msedge.exe'}
SITES=['https://pt.wikipedia.org/wiki/Lisboa','https://www.publico.pt/','https://github.com/brave/adblock-rust','https://www.theguardian.com/europe','https://duckduckgo.com/?q=clima','https://www.rust-lang.org/','https://www.bbc.com/','https://developer.mozilla.org/en-US/','https://www.youtube.com/watch?v=aqz-KE-bpKQ','https://en.wikipedia.org/wiki/Portugal']
seen=collections.Counter()
class H(BaseHTTPRequestHandler):
    def do_GET(self):
        self.send_response(200);self.send_header('Content-Type','text/html');self.end_headers()
        if self.path.startswith('/loaded'):seen[self.path[7:]]=time.perf_counter();return
        if self.path.startswith('/t'):
            self.wfile.write(b"<title>Tab</title><p>text</p><script>window.buf=new Uint8Array(4194304).fill(42);onload=()=>fetch('/loaded"+self.path.encode()+b"')</script>")
    def log_message(self,*a):pass
srv=ThreadingHTTPServer(('127.0.0.1',0),H);threading.Thread(target=srv.serve_forever,daemon=True).start()
LOCAL='http://127.0.0.1:%d'%srv.server_port
class Browser:
    def __init__(self,name,tmp=None):
        self.name=name;self.tmp=tmp or tempfile.mkdtemp(prefix='bench-'+name);self.env=dict(os.environ);self.job=None
        if name=='livy':self.env['LOCALAPPDATA']=self.tmp;self.args=[]
        else:self.args=['--user-data-dir='+self.tmp,'--no-first-run','--no-default-browser-check','--window-size=1150,760']
    def open(self,*urls):
        # Suspended until it belongs to the job, so no child can start outside it.
        p=subprocess.Popen([str(EXE[self.name]),*self.args,*urls],env=self.env,stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL,creationflags=4)
        if self.job is None:self.job=k32.CreateJobObjectW(None,None)
        if not self.job or not k32.AssignProcessToJobObject(self.job,int(p._handle)):
            p.kill();raise OSError('could not isolate the browser')
        ctypes.WinDLL('ntdll').NtResumeProcess(wintypes.HANDLE(int(p._handle)))
    def tree(self):
        """Exactly the processes of this job. Parent ids are not used: Windows reuses them,
        and following them can reach unrelated programs."""
        buf=(ctypes.c_size_t*4097)()
        if not k32.QueryInformationJobObject(self.job,3,buf,ctypes.sizeof(buf),None):raise ctypes.WinError(ctypes.get_last_error())
        return list(buf[1:1+(buf[0]>>32)])
    def measure(self):
        ids=self.tree()
        out=subprocess.check_output(['powershell','-NoProfile','-Command',"$i=@(%s);Get-CimInstance Win32_PerfFormattedData_PerfProc_Process | ? {$_.IDProcess -in $i} | %% {\"$($_.WorkingSetPrivate) $($_.PrivateBytes)\"}"%','.join(map(str,ids))],text=True)
        r=[tuple(map(int,l.split())) for l in out.split('\n') if l.strip()]
        return dict(ram=round(sum(a for a,_ in r)/2**20,1),commit=round(sum(b for _,b in r)/2**20,1),processes=len(r))
    def pages(self):
        """How many addresses the browser itself recorded, as proof that they opened."""
        try:
            if self.name=='livy':return len(json.loads((Path(self.tmp)/'Livy/settings.json').read_text(encoding='utf-8'))['session'])
            c=Path(self.tmp)/'h.db';shutil.copy(Path(self.tmp)/'Default/History',c)
            q=sqlite3.connect(c);n=q.execute('select count(distinct url) from urls').fetchone()[0];q.close();return n
        except Exception as e:return type(e).__name__
    def close(self):
        if self.job:k32.TerminateJobObject(self.job,1);k32.CloseHandle(self.job);self.job=None
        time.sleep(2)
def sites(b):
    for u in SITES:b.open(u);time.sleep(5 if b.job and u!=SITES[0] else 7)
    time.sleep(15);return dict(b.measure(),pages=b.pages())
def tabs(b,n=40):
    keys=[f'/t{b.name}{i}' for i in range(n)]
    for k in keys:seen.pop(k,None)
    for k in keys:
        b.open(LOCAL+k);end=time.time()+20
        while k not in seen and time.time()<end:time.sleep(.02)
    time.sleep(15);return dict(b.measure(),loaded=sum(k in seen for k in keys))
def start(b):
    """Launch to page loaded, with a warm profile."""
    times=[];tmp=b.tmp
    for i in range(6):
        x=Browser(b.name,tmp);seen.clear();t=time.perf_counter();x.open(f'{LOCAL}/t{i}')
        while f'/t{i}' not in seen and time.perf_counter()-t<20:time.sleep(.002)
        times.append(round((seen[f'/t{i}']-t)*1000));time.sleep(2);x.close()
    return dict(ms=statistics.median(times[1:]),all=times)
if __name__=='__main__':
    a=argparse.ArgumentParser();a.add_argument('what');a.add_argument('--runs',type=int,default=3);a.add_argument('--only',default=','.join(EXE));a=a.parse_args()
    names=a.only.split(',');out=collections.defaultdict(list)
    if a.what=='idle':
        # All at once, so every browser sees the same moment and the same news pages.
        bs=[Browser(n) for n in names]
        try:
            for u in SITES:
                for b in bs:b.open(u)
                time.sleep(9)
            time.sleep(8);first=[b.measure() for b in bs];time.sleep(660)
            for b,f in zip(bs,first):out[b.name].append(dict(first=f,after=b.measure(),pages=b.pages()));print(b.name,out[b.name][-1],flush=True)
        finally:
            for b in bs:b.close()
    else:
        def one(n):
            b=Browser(n)
            try:out[n].append(globals()[a.what](b));print(n,out[n][-1],flush=True)
            finally:
                if a.what!='start':b.close()
        for r in range(a.runs):
            order=names[r%len(names):]+names[:r%len(names)]
            # Memory runs share the same minute and the same news. Timing runs are alone.
            if a.what=='start':
                for n in order:one(n)
            else:
                ts=[threading.Thread(target=one,args=(n,)) for n in order]
                for t in ts:t.start()
                for t in ts:t.join()
    (Path(__file__).parent/f'{a.what}.json').write_text(json.dumps(out,indent=1))
