"""Muting, reordering tabs, and moving them between windows, without using the real mouse."""
import functools,http.server,json,threading,time
from harness import *
class Quiet(http.server.SimpleHTTPRequestHandler):
    def log_message(self,*a):pass
    def do_GET(self):
        name=self.path.strip('/')
        body=(f"<title>{name}</title><input id=i><script>let n=0;setInterval(()=>n++,50);"
          "function beep(){const c=new AudioContext(),o=c.createOscillator(),g=c.createGain();g.gain.value=.002;o.connect(g).connect(c.destination);o.start()}</script><button onclick=beep()>x</button>").encode()
        self.send_response(200);self.send_header('Content-Type','text/html');self.send_header('Content-Length',str(len(body)));self.end_headers();self.wfile.write(body)
site=http.server.ThreadingHTTPServer(('127.0.0.1',0),Quiet);threading.Thread(target=site.serve_forever,daemon=True).start()
base=f'http://127.0.0.1:{site.server_port}/'
check=Checks()
def windows(b):
    found=[]
    for c in b.browser.contexts:
        for p in c.pages:
            try:
                if p.evaluate("typeof ready!=='undefined'&&ready"):found.append(p)
            except Exception:pass
    return found
def other(b):
    b.until(lambda:len(windows(b))==2,15);return next((w for w in windows(b) if w!=b.ui),None)
def soon(p,test,t=8):
    end=time.monotonic()+t
    while time.monotonic()<end:
        try:
            if p.evaluate(test):return True
        except Exception:pass
        p.wait_for_timeout(80)
    return False
titles="tabs.map(t=>t.title).join()"
with sync_playwright() as pw:
    b=Livy(pw,9391)
    try:
        b.start();b.js("record.checked=true;changed()")
        for n in 'abcd':b.open(base+n)
        b.js("tabs[0].url||closeTab(tabs[0])")
        b.until("tabs.length===4");print(b.js(titles))
        # Sound
        d=b.page('/d');d.click('button')
        check('speaker appears',b.until("tab.audio&&!!tab.node.querySelector('.speaker')"))
        b.ui.click('.tab[aria-selected=true] .speaker')
        check('tab button mutes',b.until("tab.muted&&tab.node.dataset.sound==='muted'"))
        b.js("send('reload')");b.ui.wait_for_timeout(1200)
        check('stays muted after reload',b.js("tab.muted&&tab.node.dataset.sound==='muted'"))
        b.js("receive(['key',77,false])")
        check('Ctrl+M brings sound back',b.until("!tab.muted&&!tab.node.querySelector('.speaker')"))
        # Order
        box=lambda i:b.ui.locator('.tab').nth(i).bounding_box()
        mid=lambda x:(x['x']+40,x['y']+x['height']/2)
        m=b.ui.mouse;m.move(*mid(box(3)));m.down();x,y=mid(box(0))
        m.move(x+300,y,steps=4);m.move(x-20,y,steps=12);m.up()
        check('drag changes order',b.js(titles)=='d,a,b,c',b.js(titles))
        check('order matches the strip',b.js("[...strip.children].every((n,i)=>n===tabs[i].node&&!n.style.transform)"))
        check('dragged tab is selected',b.js("tab.title")=='d')
        x,y=mid(box(1));m.click(x,y);check('click still selects',b.until("tab.title==='a'"))
        # Out of the strip
        a=b.page('/a');a.fill('#i','kept text');a.evaluate("window.mark=42");ident=b.js("tab.id")
        b.aside();t0=time.monotonic();m.move(x,y);m.down();m.move(x+10,y+10,steps=3);m.move(x+60,y+160,steps=6);m.up()
        w=other(b);took=time.monotonic()-t0
        check('drag out opens a window',w is not None,f'{took:.2f}s')
        check('tab moved',soon(w,"tabs.length===1&&tab.title==='a'&&!tab.loading") and b.js(titles)=='d,b,c',(w.evaluate(titles),b.js(titles)))
        check('page was not reloaded',a.evaluate("window.mark===42&&document.querySelector('#i').value==='kept text'"))
        check('page is visible',a.evaluate("document.visibilityState")=='visible')
        n=a.evaluate('n');a.wait_for_timeout(300);check('page keeps running',a.evaluate('n')>n)
        # The moved page answers to its new window
        a.evaluate("document.title='renamed'")
        check('title goes to the new window',soon(w,"tab.title==='renamed'"))
        w.evaluate("u=>go(u)",base+'e');check('navigates there',soon(w,"tab.title==='e'&&!tab.loading&&tab.back"))
        w.evaluate("travel(-1)");check('history came along',soon(w,"tab.title==='a'"))
        w.evaluate("u=>{add(u)}",base+'f');check('new tab in the second window',soon(w,"tab.title==='f'") and b.js("tabs.length")==3)
        ids=w.evaluate("tabs.map(t=>t.id)")+b.js("tabs.map(t=>t.id)");check('identifiers are unique',len(set(ids))==5,ids)
        # Preferences and history
        w.evaluate("favorite()");check('favourites reach the other window',b.until("favs.length===1&&favs[0].url.endsWith('/f')"))
        b.js("engine.value='Google';save()");check('options too',soon(w,"engine.value==='Google'"))
        w.evaluate("remember(true)");check('history too',b.until("visits.some(v=>v.url.endsWith('/f'))"))
        b.js("store()");w.evaluate("store()");b.ui.wait_for_timeout(400)
        saved=json.loads((b.root/'settings.json').read_text('utf-8'));check('session has all windows',sorted(r[1] for r in saved['session'])==['a','b','c','d','f'],saved['session'])
        b.js("forgetVisits()");check('clearing history reaches it',soon(w,"visits.length===0"))
        # Back into the first window
        w.evaluate("closeTab(tab)");w.wait_for_timeout(300);page=b.page('/a');page.evaluate("window.mark=7")
        first=b.js("send.length>=0&&1")
        w.evaluate("receive(['give',1,60])")
        check('window closes when its tab joins another',b.until("tabs.length===4") and b.until(lambda:len(windows(b))==1),b.js(titles))
        check('joined tab is shown',b.js("tab.title")=='a' and page.evaluate("window.mark===7&&document.visibilityState==='visible'"))
        check('placed where it was dropped',b.js("tabs.indexOf(tab)")==0,b.js(titles))
        # Empty and private windows
        b.js("send('window')");w=other(b);check('Ctrl+N window starts empty',soon(w,"tabs.length===1&&!tab.url&&engine.value==='Google'"))
        w.evaluate("u=>{add(u,true)}",base+'p');soon(w,"tab.title==='p'");b.aside();w.evaluate("tear(tab)")
        b.until(lambda:len(windows(b))==3);p=next(x for x in windows(b) if x.evaluate("tabs.some(t=>t.priv)"))
        check('private tab stays private',p.evaluate("tab.priv&&document.body.classList.contains('priv')"))
        p.evaluate("leave()");check('closing one window keeps the others',b.until(lambda:len(windows(b))==2) and b.proc.poll() is None)
        w.evaluate("leave()");b.until(lambda:len(windows(b))==1)
        saved=json.loads((b.root/'settings.json').read_text('utf-8'));check('session keeps the remaining window',len(saved['session'])==4 and not any(r[1]=='p' for r in saved['session']),saved['session'])
        # Released tabs
        b.aside();b.js("tabs[2].sleep||send('discard',tabs[2].id);tabs[2].sleep=true;render(tabs[2]);tear(tabs[2])");w=other(b)
        check('sleeping tab wakes in its window',soon(w,"tab.title&&!tab.sleep&&!tab.loading"))
        b.quit();check('closing the first window leaves the second',False)
    except subprocess.TimeoutExpired:
        check('closing the first window leaves the second',soon(w,"tabs.length===1"));w.evaluate("leave()")
        try:b.proc.wait(10);check('last window ends the program',True)
        except Exception:check('last window ends the program',False)
        saved=json.loads((b.root/'settings.json').read_text('utf-8'));check('and keeps its session',len(saved['session'])==1)
    finally:b.kill()
check.finish()
