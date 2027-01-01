from pathlib import Path
from playwright.sync_api import sync_playwright
import struct
base=Path(__file__).parent
with sync_playwright() as pw:
 browser=pw.chromium.launch()
 page=browser.new_page()
 def render(name,w,h):
  page.set_viewport_size(dict(width=w,height=h))
  page.set_content('<style>body{margin:0;background:transparent}svg{display:block;width:100%;height:100%}</style>'+(base/name).read_text(encoding="utf-8-sig"))
  return page.screenshot(omit_background=True)
 (base/'Livy.png').write_bytes(render("Livy.svg",1024,1024))
 icons=[]
 for n in (16,20,24,32,48,64,128,256):
  icons.append((n,render("Livy-small.svg" if n<=32 else "Livy.svg",n,n)))
  if n==64:
   raw=page.evaluate("""async()=>{let img=new Image();img.src='data:image/svg+xml;charset=utf-8,'+encodeURIComponent(document.querySelector('svg').outerHTML);await img.decode();let c=document.createElement('canvas');c.width=c.height=64;let g=c.getContext('2d');g.drawImage(img,0,0,64,64);return Array.from(g.getImageData(0,0,64,64).data)}""")
   (base.parent/'src/icon.rgba').write_bytes(bytes(raw))
 offset=6+16*len(icons)
 header=struct.pack('<HHH',0,1,len(icons))
 for size,png in icons:
  header+=struct.pack('<BBBBHHII',size%256,size%256,0,0,1,32,len(png),offset)
  offset+=len(png)
 (base.parent/'livy.ico').write_bytes(header+b''.join(png for _,png in icons))
 browser.close()
