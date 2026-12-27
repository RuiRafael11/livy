"""Private working set per engine flag set. Median of 3 runs: home, 1 page, 40 pages."""
import sys,statistics,io,contextlib,subprocess,os,json
import memory
real=subprocess.Popen
extra=''
def popen(a,**k):
    if 'env' in k and k['env'] and 'WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS' in k['env']:
        k['env']['WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS']+=' '+extra
    return real(a,**k)
memory.subprocess.Popen=popen
base='msWebOOUI,msPdfOOUI,msSmartScreenProtection'
sets={
 'safe':f'--disable-features={base},SpareRendererForSitePerProcess,Translate,OptimizationHints,MediaRouter --js-flags=--optimize-for-size --disable-breakpad --no-pings --disable-domain-reliability',
 'floor':'--disable-gpu --disable-software-rasterizer',
 'base':'',
 'nospare':f'--disable-features={base},SpareRendererForSitePerProcess',
 'feat':f'--disable-features={base},SpareRendererForSitePerProcess,Translate,OptimizationHints,MediaRouter,AutofillServerCommunication,msEdgeShopping,BackForwardCache,Prerender2,GlobalMediaControls,HardwareMediaKeyHandling',
 'jsopt':'--js-flags=--optimize-for-size',
 'nobg':'--disable-background-networking --disable-component-update --disable-breakpad --disable-crash-reporter --no-pings',
 'gpucache':'--disable-gpu-shader-disk-cache --gpu-program-cache-size-kb=1024 --force-gpu-mem-available-mb=64',
 'netinproc':'--enable-features=NetworkServiceInProcess2',
 'raster1':'--num-raster-threads=1 --renderer-process-limit=1',
}
pick=sys.argv[2].split(',') if len(sys.argv)>2 else sets
for name in pick:
    extra=sets[name] if name in sets else name
    rows=[]
    for _ in range(3):
        try:
            b=io.StringIO()
            with contextlib.redirect_stdout(b): rows.append(memory.run(sys.argv[1]))
            last=b.getvalue().splitlines()[-2]
        except Exception as e: print(name,'ERR',str(e)[:150],flush=True)
    if rows: print(name,{n:tuple(round(statistics.median(r[n][k] for r in rows)/2**20,1) for k in ('private','commit')) for n in rows[0]},[r[40]['processes'] for r in rows],last,flush=True)
