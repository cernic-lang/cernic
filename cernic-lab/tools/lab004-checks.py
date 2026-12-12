"""Reproduce LAB-004 checks without overwriting shipped evidence.

Usage: python tools/lab004-checks.py NEW_OUTPUT_DIRECTORY
"""
from pathlib import Path
import subprocess,sys,os,json,time,hashlib,platform
root=Path(__file__).resolve().parents[1]
out=Path(sys.argv[1]).resolve();out.mkdir(parents=True,exist_ok=False)
commands=[('rust',['rustc','--version','--verbose']),('cargo',['cargo','--version']),('fmt',['cargo','fmt','--all','--','--check']),('debug',['cargo','test','--all-targets']),('release',['cargo','test','--release','--all-targets']),('clippy',['cargo','clippy','--all-targets','--','-D','warnings']),('statistics',['cargo','test','--test','initialization','--','--nocapture'])]
records=[]
for name,cmd in commands:
 start=time.monotonic();p=subprocess.run(cmd,cwd=root,env=dict(os.environ,CARGO_INCREMENTAL='0'),capture_output=True,text=True)
 (out/(name+'.stdout.txt')).write_text(p.stdout,encoding='utf-8');(out/(name+'.stderr.txt')).write_text(p.stderr,encoding='utf-8')
 records.append(dict(command=cmd,cwd=str(root),exit_status=p.returncode,seconds=time.monotonic()-start,platform=platform.platform(),CARGO_INCREMENTAL='0'))
 print(name,p.returncode)
data=dict(commands=records,source_hashes={p.relative_to(root).as_posix():hashlib.sha256(p.read_bytes()).hexdigest() for folder in ['src','tests'] for p in (root/folder).rglob('*') if p.is_file()})
(out/'results.json').write_text(json.dumps(data,indent=2),encoding='utf-8')
sys.exit(int(any(r['exit_status'] for r in records)))
