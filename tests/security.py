"""Certificates, other programs, full-screen notice, crashes and list updates (needs Internet)."""
import ssl,subprocess,threading
from http.server import BaseHTTPRequestHandler,ThreadingHTTPServer
from harness import *
class H(BaseHTTPRequestHandler):
    def do_GET(self):
        self.send_response(200);self.send_header('Content-Type','text/html');self.end_headers()
        self.wfile.write(("<title>S %s</title><a id=x href='ms-msdt:/id'>x</a><iframe id=i></iframe><button id=f onclick='document.body.requestFullscreen()'>f</button><script src=/ads-native.js></script>"%self.path).encode() if 'ads' not in self.path else b'window.ad=1')
    def log_message(self,*a):pass
def serve(tls=None):
    s=ThreadingHTTPServer(('127.0.0.1',0),H)
    if tls:s.socket=tls.wrap_socket(s.socket,server_side=True)
    threading.Thread(target=s.serve_forever,daemon=True).start();return s.server_port
tmp=Path(tempfile.mkdtemp(prefix='LivyCert'));openssl=shutil.which('openssl') or r'C:\Program Files\Git\usr\bin\openssl.exe'
subprocess.run([openssl,'req','-x509','-newkey','rsa:2048','-nodes','-days','2','-subj','/CN=localhost','-keyout',tmp/'k.pem','-out',tmp/'c.pem'],check=True,capture_output=True,env=dict(os.environ,MSYS_NO_PATHCONV='1'))
ctx=ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER);ctx.load_cert_chain(tmp/'c.pem',tmp/'k.pem')
B='http://127.0.0.1:%d'%serve();S='https://127.0.0.1:%d'%serve(ctx);check=Checks()
with sync_playwright() as pw:
    l=Livy(pw,19592)
    try:
        r=subprocess.run([EXE,'--update'],env=l.env,timeout=90);f=next(l.root.glob('filters-*.dat'),None);state=json.loads((l.root/'update.json').read_text())
        check('lists updated over HTTPS',r.returncode==0 and f and f.stat().st_size>1e6,(r.returncode,f and f.stat().st_size,state))
        l.start();born=time.monotonic();l.open(B+'/a')
        check('updated lists block',l.page('/a').evaluate("window.ad")is None)
        check('version shown',l.until("/^Versão \\d/.test($('#version').textContent)") and l.js("$('#release').hidden"),l.js("[$('#lists').textContent,$('#version').textContent]"))
        l.open(B+'/p');p=l.page('/p');p.evaluate("document.querySelector('#x').click()");p.evaluate("document.querySelector('#i').src='search-ms:query=x'");l.ui.wait_for_timeout(900)
        check('system protocols refused',l.js("tab.url.endsWith('/p')&&!tab.loading") and p.evaluate("document.title")=='S /p')
        # Playwright waits forever for a refused navigation, so continue in another page.
        l.js("closeTab(tab)");l.js("select(tabs.find(t=>t.url.endsWith('/a')))");p=l.page('/a')
        p.click('#f');check('full screen names the site',l.until("!$('#fullnote').hidden&&$('#fullnote').textContent.startsWith('127.0.0.1 ')&&innerHeight<60&&document.visibilityState==='visible'"),l.js("[innerHeight,$('#fullnote').textContent]"))
        check('notice leaves',l.until("$('#fullnote').hidden",7));p.evaluate("document.exitFullscreen()")
        check('interface returns',l.until("innerHeight>80&&document.visibilityState==='visible'"),l.js("[innerHeight,document.visibilityState]"))
        l.js("u=>{add(u)}",S+'/tls');l.until("tab.failed||!tab.loading");l.ui.wait_for_timeout(700)
        q=next(x for c in l.browser.contexts for x in c.pages if x.url.startswith(S) or 'chromewebdata' in x.url)
        warned=q.evaluate("!!document.querySelector('#proceed-link')");check('bad certificate stops the page',warned,q.title())
        q.evaluate("document.querySelector('#details-button').click()");q.evaluate("document.querySelector('#proceed-link').click()")
        check('no padlock after continuing',l.until("tab.title==='S /tls'&&!tab.loading") and l.until("$('#state').title==='Ligação não segura'"),l.js("[tab.url,tab.title,tab.failed,tab.insecure,$('#state').title]"))
        l.js("closeTab(tab)");cdp=l.browser.new_browser_cdp_session()
        kinds=lambda k:{i['id'] for i in cdp.send('SystemInfo.getProcessInfo')['processInfo'] if i['type']==k}
        # Another host gets its own process, so exactly that one can be stopped.
        before=kinds('renderer');l.open(B.replace('127.0.0.1','localhost')+'/b');new=kinds('renderer')-before
        assert len(new)==1,new
        subprocess.run(['taskkill','/F','/PID',str(new.pop())],capture_output=True)
        check('stopped page is reported',l.until("tab.failed&&!$('#note').hidden"),l.js("$('#note').textContent"));l.js("send('reload')")
        check('and reloads',l.until("tab.title==='S /b'&&!tab.loading&&!tab.failed"))
        n=l.js("tabs.filter(t=>t.url).length");time.sleep(max(0,32-(time.monotonic()-born)));l.ui.wait_for_timeout(1200)
        engine=kinds('browser').pop()
        old=l.proc;subprocess.run(['taskkill','/F','/PID',str(engine)],capture_output=True)
        check('Livy notices that the engine stopped',old.wait(10)==1);l.attach(25)
        check('and returns with the tabs',l.until(f"tabs.length==={n}"),l.js("tabs.length"))
        l.js("leave()");time.sleep(2)
        f.write_bytes(f.read_bytes()[:500000]);l.start();l.open(B+'/c')
        check('damaged lists fall back to the embedded ones',l.page('/c').evaluate("window.ad")is None)
    except Exception:
        import traceback;traceback.print_exc();check('script completed',False)
    finally:
        try:l.js("leave()")
        except Exception:pass
        l.kill()
check.finish()
