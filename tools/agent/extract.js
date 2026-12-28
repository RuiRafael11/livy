// Reads a page of results as short records. Works from what is visible and repeated, so it needs
// no rules for each site. Returns {title,url,cards:[{url,title,price,was,rest}],common,text}.
(mode)=>{
 const money=/(?:€\s?\d[\d.\s\u00a0]*(?:,\d{1,2})?|\d[\d.\s\u00a0]*(?:,\d{1,2})?\s?€)/g
 const clean=s=>s.replace(/[\s\u00a0]+/g,' ').trim()
 const shown=e=>{const r=e.getBoundingClientRect();return r.width>1&&r.height>1&&getComputedStyle(e).visibility!=='hidden'}
 const value=s=>{s=s.replace(/[^\d.,]/g,'');return parseFloat(/\.\d\d$/.test(s)?s.replace(/,/g,''):s.replace(/\./g,'').replace(',','.'))}
 const address=a=>{try{const u=new URL(a.href);return /^https?:/.test(u.protocol)&&u.pathname!=='/'?u.origin+u.pathname+(u.searchParams.get('id')?'?id='+encodeURIComponent(u.searchParams.get('id')):''):''}catch{return ''}}
 const out={title:clean(document.title),url:location.href,cards:[],common:[]}
 if(mode==='text'){
  // One item: structured data that the page publishes, then the visible text of its main part.
  const root=document.querySelector('main')||document.body,seen=new Set(),lines=[]
  for(const raw of root.innerText.split('\n')){const l=clean(raw);if(l.length>1&&!seen.has(l)){seen.add(l);lines.push(l)}}
  out.text=lines.join('\n');return out
 }
 const cards=new Map()
 for(const n of (()=>{const w=document.createTreeWalker(document.body,NodeFilter.SHOW_TEXT),r=[];while(w.nextNode())if(/€/.test(w.currentNode.data))r.push(w.currentNode.parentElement);return r})()){
  if(!shown(n))continue
  // The record is the largest block around a price that still leads to a single address.
  let e=n,best=null,url=''
  for(let i=0;e&&e!==document.body&&i<14;i++,e=e.parentElement){
   const links=new Set([...e.querySelectorAll('a[href]'),...(e.closest('a[href]')?[e.closest('a[href]')]:[])].map(address).filter(Boolean))
   if(links.size>1)break
   if(links.size===1){best=e;url=[...links][0]}
  }
  if(best&&/\d/.test(best.innerText)&&!cards.has(url))cards.set(url,best)
 }
 const count=new Map(),rows=[]
 for(const [url,e] of cards){
  const lines=[...new Set(e.innerText.split('\n').map(clean).filter(Boolean))]
  const prices=[],struck=new Set([...e.querySelectorAll('s,del,[class*=line-through],[class*=strike]')].map(x=>clean(x.textContent)))
  for(const l of lines)for(const m of l.match(money)||[]){const v=value(m);if(v)prices.push([v,struck.has(l)])}
  const head=e.querySelector('h1,h2,h3,h4,h5,h6')
  const alt=e.querySelector('img[alt]')?.alt||''
  const plain=lines.filter(l=>!l.match(money)&&l.length>5)
  const title=clean(head?.innerText||'')||plain.sort((a,b)=>/\d/.test(b)-/\d/.test(a)||b.length-a.length)[0]||clean(alt)
  if(!title||!prices.length)continue
  const now=prices.find(p=>!p[1])||prices[0]
  const was=prices.find(p=>p[0]>now[0])
  const rest=lines.filter(l=>l!==title&&!/€/.test(l)&&!/^[\d\s\W]*$/.test(l)&&!title.includes(l))
  for(const l of rest)count.set(l,(count.get(l)||0)+1)
  rows.push({url,title,price:now[0],was:was?.[0],rest})
 }
 // What nearly every record repeats says nothing about any of them.
 const common=new Set([...count].filter(([,n])=>rows.length>4&&n>rows.length*.6).map(([l])=>l))
 out.common=[...common]
 out.cards=rows.map(r=>({...r,rest:r.rest.filter(l=>!common.has(l)).join('; ').slice(0,220)}))
 return out
}
