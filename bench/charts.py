"""Draw docs/*.svg from the measured results in bench/*.json. Nothing is typed by hand."""
import json,statistics
from pathlib import Path
from html import escape
HERE=Path(__file__).parent;OUT=HERE.parent/'docs'
NAMES={'livy':'Livy 0.3','brave':'Brave','chrome':'Chrome','edge':'Edge'}
MODES={'light':dict(bg='#ffffff',ink='#191919',soft='#666666',axis='#c2c2c2',main='#257de0',rest='#9a9a9a'),
       'dark':dict(bg='#191919',ink='#efefef',soft='#9c9c9c',axis='#474747',main='#338ced',rest='#7c7c7c')}
load=lambda n:json.loads((HERE/f'{n}.json').read_text())
med=lambda n,key:{b:statistics.median(key(r) for r in rows) for b,rows in load(n).items()}
def results():
    idle=load('idle')
    return dict(tabs=med('tabs',lambda r:r['ram']),sites=med('sites',lambda r:r['ram']),
        idle={b:r[0]['after']['ram'] for b,r in idle.items()},start=med('start',lambda r:r['ms']))
def chart(name,title,sub,data,unit):
    W,left,right,top,row=760,96,110,86,38
    H=top+row*len(data)+14;scale=(W-left-right)/max(data.values())
    for mode,c in MODES.items():
        o=[f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {W} {H}" width="{W}" height="{H}" role="img" aria-label="{escape(title)}: '+', '.join(f'{NAMES[b]} {v:.0f} {unit}' for b,v in data.items())+'" font-family="system-ui,-apple-system,Segoe UI,sans-serif">',
           f'<rect width="{W}" height="{H}" rx="12" fill="{c["bg"]}"/>',
           f'<text x="24" y="36" font-size="18" font-weight="600" fill="{c["ink"]}">{escape(title)}</text>',
           f'<text x="24" y="58" font-size="13" fill="{c["soft"]}">{escape(sub)}</text>']
        for i,(b,v) in enumerate(data.items()):
            y=top+i*row;w=v*scale;main=b=='livy'
            o+=[f'<text x="{left-12}" y="{y+15}" text-anchor="end" font-size="14" font-weight="{600 if main else 400}" fill="{c["ink"]}">{NAMES[b]}</text>',
                f'<path d="M{left} {y}h{w-4:.1f}q4 0 4 4v12q0 4-4 4h-{w-4:.1f}z" fill="{c["main" if main else "rest"]}"/>',
                f'<text x="{left+w+8:.1f}" y="{y+15}" font-size="14" font-weight="{600 if main else 400}" fill="{c["ink"]}">{v:,.0f} {unit}</text>']
        o+=[f'<path d="M{left} {top-6}V{top+row*len(data)-12}" stroke="{c["axis"]}"/>','</svg>']
        (OUT/f'{name}-{mode}.svg').write_text('\n'.join(o),encoding='utf-8',newline='\n')
if __name__=='__main__':
    r=results();order=lambda d:{b:d[b] for b in NAMES}
    chart('ram-40-tabs','RAM with 40 open tabs','Simple local pages, 4 MB of data each. Median of 3 runs. Lower is better.',order(r['tabs']),'MiB')
    chart('ram-10-sites','RAM with 10 real sites open','News, video, reference and code. Median of 3 runs. Lower is better.',order(r['sites']),'MiB')
    chart('ram-idle','RAM with the same 10 sites after 11 minutes','Only one tab in view. Single run, all browsers at once. Lower is better.',order(r['idle']),'MiB')
    chart('startup','Launch until a page has loaded','Local page, warm profile. Median of 3 runs of 5 launches. Lower is better.',order(r['start']),'ms')
    for k,d in r.items():print(k,{b:(round(v),f"{(d['livy']/v-1)*100:+.0f}%") for b,v in d.items()})
