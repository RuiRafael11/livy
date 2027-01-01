"""Run every interface test against target/release/Livy.exe.

Groups run side by side. Tests that share a debugging port,
or that fill the screen, stay in one group."""
import subprocess,sys,threading,os
os.environ['PYTHONIOENCODING']='utf-8';sys.stdout.reconfigure(encoding='utf-8')
from pathlib import Path
ROOT=Path(__file__).resolve().parent.parent
EXE='target/release/Livy.exe'
GROUPS=[['privacy.py','groups.py'],['security.py','features.py','regress.py'],['navigation.py','usage.py','windows.py'],['qa.py','layout.py','filter.py','smoke.py','altkey.py']]
failed=[]
def run(group):
    for name in group:
        r=subprocess.run([sys.executable,f'tests/{name}',EXE],cwd=ROOT,capture_output=True,text=True,encoding='utf-8',errors='replace')
        print('PASS' if r.returncode==0 else 'FAIL',name,flush=True)
        if r.returncode:failed.append(name);print((r.stdout+r.stderr)[-3000:],flush=True)
threads=[threading.Thread(target=run,args=(g,)) for g in GROUPS]
for t in threads:t.start()
for t in threads:t.join()
sys.exit(bool(failed))
