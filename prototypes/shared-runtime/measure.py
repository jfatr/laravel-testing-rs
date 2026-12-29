#!/usr/bin/env python3
"""measure.py LOG LABEL -- command: wall, CPU and peak anonymous memory of the whole process tree (cgroup v1)."""
import json,os,subprocess,sys,time
log,label=sys.argv[1:3]; cmd=sys.argv[4:]
name=f"bench_{os.getpid()}"; M=f"/sys/fs/cgroup/memory/{name}"; C=f"/sys/fs/cgroup/cpuacct/{name}"
os.mkdir(M); os.mkdir(C)
def enter():
    for d in (M,C): open(d+"/cgroup.procs","w").write(str(os.getpid()))
def rss():
    v=0
    for l in open(M+"/memory.stat"):
        k,n=l.split()
        if k in("total_rss","total_shmem"): v+=int(n)
    return v
t=time.time(); p=subprocess.Popen(cmd,preexec_fn=enter); peak=0
while p.poll() is None:
    peak=max(peak,rss()); time.sleep(0.05)
wall=time.time()-t; cpu=int(open(C+"/cpuacct.usage").read())/1e9
row=dict(label=label,wall=round(wall,2),cpu=round(cpu,2),peak_mb=round(peak/2**20),code=p.returncode)
for d in (M,C):
    try: os.rmdir(d)
    except OSError: pass   # a daemon that the command left (sccache)
open(log,"a").write(json.dumps(row)+"\n"); print(json.dumps(row)); sys.exit(p.returncode)
