"""Run the real managed release callback against normal version 1 documents."""
from pathlib import Path
import hashlib, os, sys, subprocess, time, json, shutil, tempfile, platform
from capture_physics_parallel import ROOT, windows_metrics
out=ROOT/"evidence/studio-004"
fixtures=out/"workloads"
fixtures.mkdir(exist_ok=True)
source=ROOT/"sandbox/assets/studio"
mode=sys.argv[1]
rows=[]

def body(i,kind,shape,x,y,w,h,name,angle=0,vx=0,vy=0,spin=0,sensor='false',ccd='false'):
    return f"object {i} {kind} {shape} {x} {y} {angle} {w} {h} 1 {vx} {vy} {spin} 0.6 0.2 {sensor} {ccd}\t{name}"

def make(family):
    if family=='author':
        return [body(i,'Dynamic','box',i%32,i//32,.2,.2,f'Tile {i}') for i in range(1000)]
    if family=='towers':
        return [body(0,'Static','box',0,-3,33,.1,'Floor')]+[
            body(i+1,'Dynamic','box',-31+2*(i//6),-2.5+.805*(i%6),.4,.4,f'Stack {i}') for i in range(192)]
    if family=='reject':
        return [body(0,'Static','box',0,0,.04,4,'Barrier')]+[
            body(i+1,'Dynamic','circle',-.25-i*.035,-2+i*.45,.05,.05,f'Fast {i}',vx=225,ccd='true') for i in range(10)]
    if family=='factory':
        return [body(0,'Static','box',0,-3,6,.1,'Floor'),
            body(1,'Static','box',-2.7,1.1,1.7,.09,'Ramp',angle=-.32),
            body(2,'Kinematic','box',0,0,.8,.09,'Paddle',spin=1.3),
            body(3,'Static','box',0,-2,5,.06,'Gate',sensor='true'),
            body(4,'Static','box',2,-1,1.3,.08,'Return',angle=.2)]+[
            body(5+i,'Dynamic','circle',-4+i*.43,2.1,.15,.15,f'Marble {i}',vx=.8,ccd='true') for i in range(9)]
    return (source/(family+'.scene')).read_text(encoding='utf8').splitlines()[3:-1]

def case(family,ms,hz=240,workers=1,parallel='',mask=0,task='normal',detail=True):
    objects=make(family)
    flags=lambda b:str(b).lower()
    label=f'{family}-{hz}-{workers}{parallel}-{int(detail)}.scene'
    world=f"world {hz} 0 {0 if family in ('author','reject') else -9.81} 8 3 true Maximum Global {1 if family=='reject' else 16} 0 {flags(detail)} {flags('g' in parallel)} {flags('v' in parallel)} {workers} {len(objects)}"
    (fixtures/label).write_text('\n'.join(['GamoramaStudio 1',family,world,*objects,'end','']),encoding='utf8')
    rows.append(f'{label},{ms},{mask},{task}')

if mode=='soak':
    for i in range(int(sys.argv[2]) if len(sys.argv)>2 else 10):
        case('towers',15000,120,4,'gv',127 if i%2 else 0,'predict')
        case('pile',15000,240,2,'g',24)
        case('factory',15000,240,4,'gv',127,'predict')
        case('rotor',12000,240,1,'',32)
        case('author',3000,task='author')
elif mode=='matrix':
    for hz in (60,120,240):
        for family in ('towers','pile','factory','rotor'):
            case(family,1800,hz)
    for n in (1,2,4,8,12,16,24):
        for p in ([''] if n==1 else ['g','v','gv']):
            for task in ('normal','predict'):
                case('towers',1500,240,n,p,0,task)
    for mask in [0,1,2,4,8,16,32,64,127]:
        case('pile',1600,240,4,'gv',mask)
    case('pile',1600,240,4,'gv',detail=False)
    case('author',3000,task='author')
    case('author',1800,task='offscreen')
    case('author',1800)
    case('factory',1800,mask=127)
    case('pile',1800,240,4,'v',0)
    case('reject',1800)
    for task in ['quiet','normal','normal','quiet']:
        case('towers',2500,task=task)
else:
    case('towers',1200,120,4,'gv',127,'predict')
    case('reject',900)
    case('author',900,task='author')

plan=fixtures/(mode+'.csv')
plan.write_text('\n'.join(rows))
with tempfile.TemporaryDirectory(dir=ROOT/'target') as temp:
    binary=Path(temp)/'runner.exe'
    shutil.copyfile(ROOT/('target/studio-004/probed.exe' if mode=='matrix' else 'target/release/gamorama5000-sandbox.exe'),binary)
    env=dict(os.environ,GAMORAMA_STUDIO_PREFS=temp+'/prefs.txt',GAMORAMA_STUDIO_PLAN=str(plan))
    with (out/(mode+'.log')).open('wb') as log,(out/(mode+'-process.log')).open('w') as info:
        print(json.dumps(dict(sha256=hashlib.sha256(binary.read_bytes()).hexdigest(),os=platform.platform(),
            cpu=os.cpu_count(),model=subprocess.check_output(['powershell','-NoProfile','-Command',
            '(Get-ItemProperty HKLM:\\HARDWARE\\DESCRIPTION\\System\\CentralProcessor\\0).ProcessorNameString'],text=True).strip())),file=info,flush=True)
        start=time.perf_counter()
        with subprocess.Popen([str(binary),'--studio','--windowed'],cwd=ROOT,env=env,stdout=log,stderr=log) as proc:
            while proc.poll() is None:
                metrics=windows_metrics(proc,live=True)
                result=subprocess.run(['powershell','-NoProfile','-Command',f'$p=Get-Process -Id {proc.pid} -ErrorAction SilentlyContinue; if ($p) {{$p.Threads.Count; $p.HandleCount; $p.PrivateMemorySize64}}'],text=True,capture_output=True)
                if result.stdout.strip():
                    metrics['threads'],metrics['handles'],metrics['private']=map(int,result.stdout.split())
                print(json.dumps(dict(seconds=time.perf_counter()-start,**metrics)),file=info,flush=True)
                try:proc.wait(timeout=5)
                except subprocess.TimeoutExpired:pass
            print(json.dumps(dict(seconds=time.perf_counter()-start,exit=proc.returncode)),file=info)
            assert proc.returncode==0
print(mode,len(rows),time.perf_counter()-start)
