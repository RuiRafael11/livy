"""Tab groups and the sliding strip: create, rename, close, drag, move to another window and come back after a restart."""
import functools,http.server,json,threading,time
from harness import *
class H(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        name=self.path.strip('/');self.send_response(200);self.send_header('Content-Type','text/html');self.end_headers()
        self.wfile.write(f"<title>{name}</title><a id=p target=_blank href=/pop>x</a>".encode())
    def log_message(self,*a):pass
srv=http.server.ThreadingHTTPServer(('127.0.0.1',0),H);threading.Thread(target=srv.serve_forever,daemon=True).start()
base=f'http://127.0.0.1:{srv.server_port}/';check=Checks()
# a b [c d] e, with brackets for groups and * for hidden tabs
SHAPE="()=>{let s='';for(const n of strip.children){const g=groups().find(g=>g.chip===n);const t=tabs.find(t=>t.node===n);s+=g?' '+g.name+(g.closed?'-':'+')+':':(t.group?'':' ')+t.title+(n.hidden?'*':'')}return s.trim()}"
with sync_playwright() as pw:
    l=Livy(pw,19496)
    try:
        l.start();ui=l.ui
        shape=lambda want,name:check(name,l.until(lambda:l.js(SHAPE)==want),l.js(SHAPE))
        l.js("u=>go(u)",base+'a');l.until("!tab.loading&&tab.title==='a'")
        for n in 'bcde':l.open(base+n)
        tab=lambda n:ui.locator(f'.tab[title="{n}"]');side=lambda text:ui.locator('#joins button',has_text=text)
        shape('a b c d e','strip without groups')
        tab('c').click(button='right');side('Criar grupo').click()
        ui.keyboard.type('Faróis');ui.keyboard.press('Enter')
        shape('a b Faróis+:c d e','create and name');check('panel closes after the name',l.js("side.hidden"))
        tab('e').click(button='right');side('Juntar a Faróis').click();shape('a b Faróis+:ce d','join brings the tab to its group')
        ui.locator('#colors button').nth(3).click()
        check('colour',l.js("tab&&groups()[0].color===3&&getComputedStyle(groups()[0].chip).getPropertyValue('--group')==='#f0a3a8'"))
        ui.keyboard.press('Escape');l.js("()=>{if(!side.hidden)panel()}")
        tab('a').click();chip=ui.locator('.gname');chip.click();shape('a b Faróis-:c*e* d','close')
        check('count and state',chip.inner_text().split()==['Faróis','2'] and chip.get_attribute('aria-expanded')=='false',chip.inner_text())
        l.js("select(tabs.find(t=>t.title==='e'))");shape('a b Faróis-:c*e d','current tab of a closed group stays in sight')
        tab('a').click()
        box=lambda q:q.bounding_box();m=ui.mouse
        # The real pointer, when it rests over the window, can end a simulated drag. Then it is done again.
        l.js("()=>{strip.addEventListener('lostpointercapture',e=>window.stolen=Math.abs(e.clientY-dragY)>2)}")
        def drag(q,x):
            for _ in range(4):
                b=box(q);y=b['y']+b['height']/2;l.js("y=>{window.dragY=y;window.stolen=false}",y)
                m.move(b['x']+30,y);m.down();m.move(b['x']+45,y,steps=3);m.move(x,y,steps=12);m.up()
                if not l.js("stolen"):return
        b=box(chip);drag(tab('b'),b['x']+b['width']/2+30);shape('a Faróis-:c*e* b d','pass a closed group')
        chip.click();c=box(tab('c'));drag(tab('b'),c['x']+c['width']-5);shape('a Faróis+:cbe d','drop inside a group')
        d=box(tab('d'));drag(tab('b'),d['x']+d['width']+10);shape('a Faróis+:ce d b','drag out of a group')
        check('strip follows the list',l.js("[...strip.children].filter(n=>n.classList.contains('tab')).every((n,i)=>n===tabs[i].node)"))
        tab('c').click();l.until("!tab.loading");l.page('/c').click('#p');l.until("tab.title==='pop'")
        shape('a Faróis+:cepop d b','link opens in the group of its page')
        l.js("closeTab(tab)");shape('a Faróis+:ce d b','and closes')
        # restart
        l.js("()=>{groups()[0].chip.click()}");tab('a').click();l.js("store()");time.sleep(.5);l.quit();l.start();ui=l.ui;chip=ui.locator('.gname')
        shape('a Faróis-:c*e* d b','restart keeps groups');check('and the colour',l.js("groups()[0].color===3"))
        saved=json.loads((l.root/'settings.json').read_text(encoding='utf-8'))['session']
        check('session rows stay readable by older versions',all(isinstance(r[0],str) and isinstance(r[1],str) for r in saved) and len(saved[0])==2,saved[:2])
        # another window
        l.js("select(tabs.find(t=>t.title==='c'))");l.until("!tab.loading");l.aside();l.js("tear(tab)")
        two=lambda:[p for c in l.browser.contexts for p in c.pages if p!=ui and p.evaluate("typeof ready!=='undefined'&&ready")]
        l.until(lambda:len(two())==1);w=two()[0]
        check('tab leaves its group with the window',l.until(lambda:w.evaluate("tabs.length===1&&tab.title==='c'&&!tab.group")));shape('a Faróis-:e d b','and the rest stays, with the new current tab in sight')
        w.evaluate("closeTab(tab)");w.evaluate("leave()");ui.wait_for_timeout(500)
        # close all tabs of a group without loading them
        ui.locator('.gname').click(button='right');side('Fechar o separador').click();side('Confirmar').click();shape('a d b','close the tabs of a group')
        check('no page was loaded for it',l.js("tabs.find(t=>t.title==='d').sleep===true||tab.title==='a'"))
        l.js("()=>{tabs[0].group=newGroup('<b>x</b>',0);render()}");check('name is text',ui.locator('.gname b').count()==0)
        tab('a').click(button='right');side('Desfazer').click();shape('a d b','ungroup')
        check('no arrows when all tabs fit',not ui.locator('.slide').first.is_visible())
        l.js("()=>{for(let i=0;i<20;i++)add();select(tabs[0])}")
        more=ui.locator('.slide').last;check('arrows appear',l.until(lambda:more.is_visible() and ui.locator('.slide').first.is_disabled()))
        check('names keep their width',l.js("Math.min(...[...strip.children].map(n=>n.offsetWidth))>=140"))
        more.click();check('strip slides',l.until("strip.scrollLeft>200"));l.js("strip.scrollLeft=1e6");check('and stops at the end',l.until(lambda:more.is_disabled()))
        check('window does not overflow',l.js("document.documentElement.scrollWidth===innerWidth"))
    finally:l.kill()
check.finish()
