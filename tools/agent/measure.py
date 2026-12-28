"""Tokens and content of the usual ways of showing a page to an agent, on the same loaded pages.
Tokens use the o200k tokenizer as an approximation. Images use width*height/750."""
import sys,json,re,os,math
import tiktoken,livy_agent as L
enc=tiktoken.get_encoding('o200k_base');n=lambda s:len(enc.encode(s,disallowed_special=()))
# Independent list of what each page offers: addresses of products, with visible size.
LINK={'olx':'/d/anuncio/','backmarket':'/pt-pt/p/','refurbed':'/p/','swappie':None,'cex':'/product-detail','worten':'/produtos/'}
sites=list(L.SITES);urls={s:L.SITES[s].format('macbook',min=250,max=1000) for s in sites}
b=L.Browser(os.path.abspath(sys.argv[1]));rows=[];seen=[]
try:
    got=b.gather(list(urls.values()),'cards')
    for s,u in urls.items():
        p=b.page(u);r=got.get(u)
        if not p or not r:print(s,'failed');continue
        try:
            html=p.content();text=p.evaluate('document.body.innerText');tree=p.locator('body').aria_snapshot(timeout=9000)
            size=p.evaluate('[innerWidth,innerHeight,document.documentElement.scrollHeight]')
        except Exception as e:print(s,str(e)[:90]);continue
        shots=math.ceil(size[2]/size[1]);image=shots*round(size[0]*size[1]/750)
        compact='\n'.join(f"{i}|{L.money(c['price'])}|{c['title'][:110]}|{c['rest'][:90]}" for i,c in enumerate(r['cards']))
        want=set(p.evaluate("k=>[...document.querySelectorAll('a[href]')].filter(a=>a.getBoundingClientRect().height>1&&a.closest('main,body')).map(a=>new URL(a.href)).filter(x=>x.pathname.includes(k)).map(x=>x.pathname+(x.searchParams.get('id')||''))",LINK[s])) if LINK[s] else set()
        have={L.urlsplit(c['url']).path+(re.search(r'[?&]id=([^&]+)',c['url']) or [0,''])[1] for c in r['cards']}
        row=dict(site=s,html=n(html),tree=n(tree),image=image,shots=shots,text=n(text),livy=n(compact),cards=len(r['cards']),links=len(want),found=len(want&have))
        rows.append(row);print(row,flush=True)
        if len(sys.argv)>2:open(f'{sys.argv[2]}/{s}.missing','w',encoding='utf-8').write('\n'.join(sorted(want-have)))
finally:b.close()
print('TOTAL',{k:sum(r[k] for r in rows) for k in ('html','tree','image','shots','text','livy','cards','links','found')})
