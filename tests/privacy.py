"""Private tabs, stored history, completion, removal of data and per-site blocking."""
import json,threading
from http.server import BaseHTTPRequestHandler,ThreadingHTTPServer
from harness import *
hits=[]
class H(BaseHTTPRequestHandler):
    def do_GET(self):
        hits.append(self.path);self.send_response(200)
        if self.path.startswith('/set'):self.send_header('Set-Cookie','who=%s; Max-Age=9999; Path=/'%self.path[5:])
        self.send_header('Content-Type','text/html');self.end_headers()
        self.wfile.write(("<title>T %s</title><button id=p onclick=\"window.open('/child')\">p</button><script src=/ads-native.js></script>"%self.path).encode())
    def log_message(self,*a):pass
srv=ThreadingHTTPServer(('127.0.0.1',0),H);threading.Thread(target=srv.serve_forever,daemon=True).start()
B='http://127.0.0.1:%d'%srv.server_port
check=Checks()
with sync_playwright() as pw:
    l=Livy(pw,19591)
    try:
        l.start();cookie=lambda end:l.page(end).evaluate("document.cookie")
        l.open(B+'/set?normal');l.open(B+'/plain')
        l.open(B+'/set?secret',True);l.open(B+'/see',True)
        check('private tabs share their own cookies',cookie('/see')=='who=secret',cookie('/see'))
        check('normal cookies untouched',cookie('/plain')=='who=normal',cookie('/plain'))
        check('private tab is marked',l.js("document.body.classList.contains('priv')&&tab.node.classList.contains('priv')"))
        l.page('/see').click('#p')
        check('window opened by a private page is private',l.until("tab.url.endsWith('/child')&&tab.priv&&!tab.loading"))
        l.js("()=>{tabs.filter(t=>t.priv).forEach(t=>t.left=0);trim()}");l.ui.wait_for_timeout(800)
        check('private pages are not released',l.js("tabs.filter(t=>t.priv).every(t=>!t.sleep)"))
        l.js("()=>{for(const t of tabs.filter(t=>t.priv))closeTab(t)}")
        check('private address not reopened',l.js("!closed.some(u=>/secret|see|child/.test(u))&&!visits.some(v=>/secret|see|child/.test(v.url))"))
        l.ui.wait_for_timeout(1500);l.open(B+'/again',True)
        check('private cookies end with the last private tab',cookie('/again')=='',cookie('/again'))
        l.js("select(tabs.find(t=>t.url.endsWith('/plain')))")
        # Per-site blocking
        n=hits.count('/ads-native.js');l.js("panel(true)");l.ui.locator('#site').uncheck();l.until("!tab.loading");l.ui.wait_for_timeout(900)
        a=hits.count('/ads-native.js');l.ui.locator('#site').check();l.ui.wait_for_timeout(1200);b=hits.count('/ads-native.js')
        check('blocking off for one site only',n==0 and a>0 and b==a,(n,a,b));l.js("panel(true)")
        l.js("send('show',tab.id,false)")
        l.quit()
        files={p.name:p.read_text(encoding='utf-8') for p in l.root.glob('*.json')}
        check('no private address on disk',not any(x in t for t in files.values() for x in ('secret','/see','/child','/again')),list(files))
        check('history on disk','/plain' in files.get('history.json',''))
        l.start()
        check('history survives a restart',l.until("visits.some(v=>v.url.endsWith('/plain')&&v.title==='T /plain')"))
        l.js("()=>{visits.unshift({url:'https://www.example.org/long/path',title:'E',time:1});add()}")
        bar=l.ui.locator('#address');bar.click();l.ui.keyboard.type('exam')
        v=l.js("[bar.value,bar.selectionStart,pick&&pick.url]")
        check('completes the site first',v==['example.org',4,'https://www.example.org/'],v)
        l.ui.keyboard.type('ple.org/l');v=l.js("[bar.value,pick&&pick.url]")
        check('then the whole address',v==['example.org/long/path','https://www.example.org/long/path'],v)
        l.ui.keyboard.press('Backspace');v=l.js("[bar.value,pick]")
        check('deleting stops completion',v==['example.org/l',None],v)
        bar.fill('');l.ui.keyboard.type('exam ple');check('words are searched, not completed',l.js("bar.value")=='exam ple',l.js("bar.value"))
        l.js("()=>{panel(true)}");l.ui.locator('#wipe').click();l.ui.wait_for_timeout(300)
        check('one press removes nothing',l.js("visits.length>0"));l.ui.locator('#wipe').click()
        check('removal confirmed',l.until("$('#note').textContent.includes('apagados')"),l.js("$('#note').textContent"))
        l.open(B+'/after');check('cookies removed',cookie('/after')=='',cookie('/after'))
        l.ui.wait_for_timeout(5600);t=(l.root/'history.json').read_text(encoding='utf-8')
        check('old history removed from disk','/plain' not in t and '/after' in t,t[:120])
        l.js("()=>{record.checked=false;record.onchange()}");l.ui.wait_for_timeout(5600)
        check('history off deletes the file',not (l.root/'history.json').exists())
    except Exception:
        import traceback;traceback.print_exc();check('script completed',False)
    finally:l.kill()
check.finish()
