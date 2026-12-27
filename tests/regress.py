"""Regressions found by the independent reviews of 0.3."""
import sys
src=open(__file__.replace('regress.py','features.py'),encoding='utf-8').read()
i=src.index("    op.click('#p');check(");j=src.index("except Exception:\n    import traceback")
src=src.replace("'/popup':","""'/rep':"<title>MyTitle</title><a id=h href='#x'>h</a><script>if(!location.search)history.replaceState(0,'','/rep?q=1')</script>",
 '/rep?q=1':"<title>MyTitle</title><a id=h href='#x'>h</a>",
 '/fr0':FR,'/fr1':FR,
 '/noisy':"<title>Noisy</title><script>let n=0;setInterval(()=>history.replaceState(0,'','/noisy?'+n++),300)</script>",
 '/popup':""",1)
i=src.index("    op.click('#p');check(");j=src.index("except Exception:\n    import traceback")
src=src.replace('class H(','FR="<title>F</title><iframe srcdoc=\'<input id=i>\'></iframe><script>onload=()=>document.querySelector(\\"iframe\\").focus()</script>"\nclass H(',1)
i=src.index("    op.click('#p');check(");j=src.index("except Exception:\n    import traceback")
body='''
    go=lambda u:(ui.evaluate("u=>go(u)",B+u),until(lambda:ui.evaluate("!tab.loading") and ui.evaluate("tab.url").startswith(B+u)))
    new=lambda u:(ui.evaluate("u=>add(u)",B+u),until(lambda:ui.evaluate("!tab.loading") and ui.evaluate("tab.url").startswith(B+u)))
    go('/rep');check('title kept after replaceState',until(lambda:ui.evaluate("tab.title==='MyTitle'&&tab.url.endsWith('?q=1')")),ui.evaluate("[tab.title,tab.url]"))
    pg('/rep?q=1').click('#h');check('title kept after anchor',until(lambda:ui.evaluate("tab.title==='MyTitle'&&tab.url.endsWith('#x')")),ui.evaluate("[tab.title,tab.url]"))
    go('/three');go('/four');ui.evaluate("travel(-1)");until(lambda:ui.evaluate("tab.url.endsWith('/three')&&!tab.loading"))
    ui.evaluate("()=>{for(let i=0;i<26;i++)add()}");new('/other')
    check('tab released',until(lambda:ui.evaluate("tabs[0].sleep===true")),ui.evaluate("[tabs[0].before,tabs[0].after]"))
    ui.evaluate("select(tabs[0])");until(lambda:ui.evaluate("tab.url.endsWith('/three')&&!tab.loading"))
    seen=[]
    for d in (1,-1,-1,-1,-1,1):
        ui.evaluate("d=>travel(d)",d);ui.wait_for_timeout(700);seen.append(ui.evaluate("tab.url").replace(B,'')+'|'+ui.evaluate("tab.title"))
    want=['/four','/three','/rep?q=1#x','/rep?q=1','/opener','/rep?q=1']
    check('exact history after release',[x.split('|')[0] for x in seen]==want and all(x.split('|')[1] for x in seen),seen)
    go('/five');check('new visit clears forward',ui.evaluate("tab.next===false&&tab.back===true"))
    go('/opener');op=pg('/opener')
    op.evaluate("()=>{const x=document.createElement('button');x.id='s';x.onclick=()=>{window.s=window.open('/popup')};document.body.append(x);const y=document.createElement('button');y.id='m';y.onclick=()=>{window.open('/a1');window.open('/a2')};document.body.append(y)}")
    op.click('#s');until(lambda:ui.evaluate("tab.title==='Popup'"));op.evaluate("()=>{s.location='about:blank';setTimeout(()=>s.document.write('fake login'),300)}")
    check('blank page cannot keep old address',until(lambda:ui.evaluate("tab.url==='about:blank'")) and ui.evaluate("$('#address').value==='about:blank'"),ui.evaluate("tab.url"))
    check('opener link tracked',ui.evaluate("tab.opener>0"));ui.evaluate("closeTab(tab)")
    op.click('#l');check('plain link not pinned',until(lambda:ui.evaluate("tab.url.endsWith('/link')&&!tab.opener")));ui.evaluate("closeTab(tab)")
    check('closing a link returns to its page',ui.evaluate("tab===tabs[0]"));until(lambda:ui.evaluate("!tab.loading"));ui.wait_for_timeout(500);op=pg('/opener')
    op.evaluate("()=>{const y=document.createElement('button');y.id='m2';y.onclick=()=>{window.open('/a1');window.open('/a2')};document.body.append(y)}");n=ui.evaluate("tabs.length");op.click('#m2');ui.wait_for_timeout(1500);check('burst of windows survives',proc.poll() is None and ui.evaluate("tabs.length")>n,ui.evaluate("tabs.length")-n)
    ui.evaluate("()=>{while(tabs.length>1)closeTab(tabs.at(-1))}")
    go('/idle');ui.evaluate("tabs[0].before=[];tabs[0].after=[]");new('/s0');ui.wait_for_timeout(500);ui.evaluate("()=>{const k=tab;for(let i=0;i<4;i++)add();select(k)}")
    a=ui.evaluate("tabs[0].sleep");ui.evaluate("tabs[0].left-=601000;trim()")
    check('idle page released after ten minutes',not a and until(lambda:ui.evaluate("tabs[0].sleep===true")))
    ui.evaluate("closeTab(tabs[1])")
    # Playwright's evaluate counts as a user gesture, so these pages focus the frame themselves.
    ui.evaluate("()=>{for(let i=0;i<4;i++)add();select(tabs[0])}")
    for touch in (True,):
        until(lambda:ui.evaluate("!tab.loading"));u='/fr%d'%touch;go(u);ui.wait_for_timeout(500);p=pg(u)
        if touch:p.frames[-1].click('#i');p.keyboard.type('x')
        new('/s0');ui.wait_for_timeout(400);ui.evaluate("tabs[0].left-=601000;trim()");ui.wait_for_timeout(1200)
        check('typing in frame protected' if touch else 'focused frame alone released',ui.evaluate("!!tabs[0].sleep")!=touch)
        ui.evaluate("closeTab(tabs.at(-1))");ui.wait_for_timeout(400);ui.evaluate("select(tabs[0])")
    ui.evaluate("()=>{while(tabs.length>1)closeTab(tabs.at(-1))}");until(lambda:ui.evaluate("!tab.loading"))
    go('/noisy');new('/s1');new('/s2');ui.wait_for_timeout(1800)
    f=Path(env['LOCALAPPDATA'])/'Livy/settings.json'
    check('noisy page does not block saving',len(json.loads(f.read_text(encoding='utf-8'))['session'])==3)
    new('/s3');ui.evaluate("select(tabs[1])");want=ui.evaluate("tabs.map(t=>t.url.split('?')[0])")
    u32.PostMessageW(hwnd(proc.pid)[0],0x10,0,0);proc.wait(8);time.sleep(1)
    proc,ctx,ui=start(pw,B+'/arg')
    until(lambda:ui.evaluate("tabs.length")==5)
    got=ui.evaluate("tabs.map(t=>t.url.split('?')[0])");strip=ui.evaluate("[...$('#tabs').children].map(d=>tabs.findIndex(t=>t.node===d))")
    check('Alt+F4 keeps session, launch address added',got==want+[B+'/arg'],got);check('strip order',strip==[0,1,2,3,4],strip)
    proc.kill();proc.wait();f.write_text('{broken',encoding='utf-8');time.sleep(1)
    proc,ctx,ui=start(pw);check('damaged settings kept as copy',(f.parent/'settings.bak').read_text(encoding='utf-8')=='{broken' and ui.evaluate("tabs.length")==1)
'''
exec(compile(src[:i]+body+src[j:],__file__,'exec'))
