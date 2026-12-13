"""One-shot stage probes. Restore only files still equal to our instrumented content."""
from pathlib import Path
import subprocess,sys
root=Path(__file__).resolve().parents[1]
out=root/'evidence/studio-004'
files={}
def inject(path,start,end,points):
    p=root/path
    data=p.read_bytes()
    t=data.decode().replace('\r\n','\n')
    i=t.index(start)
    j=t.index(end,i)
    part=t[i:j]
    for key,label in points:
        assert part.count(key)==1,key
        mark='let mut timer = std::time::Instant::now();' if label is None else (
            'println!("stage,{},'+label+',{}", SIZE, timer.elapsed().as_nanos()); timer=std::time::Instant::now();'
        ).replace('SIZE','edits.len()/2' if 'transaction' in path else 'self.doc.objects.len()')
        part=part.replace(key,mark+'\n'+key)
    new=(t[:i]+part+t[j:]).encode()
    files[p]=(files.get(p,(data,None))[0],new)
    p.write_bytes(new)
try:
    scene='sandbox/src/studio/scene.rs'
    inject(scene,'fn probe(','pub fn apply(', [('let mut doc',None),('let mut probe','clone'),('let mut edits','fork'),('if let Err(e)','lookup_and_patch'),('Ok(doc)','apply_edits')])
    inject(scene,'fn finish_manipulation','fn prediction_status',[('let proposals:',None),('let session =','proposal')])
    inject(scene,'fn commit(&mut','fn publish(',[('let author =',None),('self.publish','reconstruct')])
    inject(scene,'fn publish(','fn commit_group',[('let before =',None),('self.restore','history'),('self.undo.push_back','publish_select_invalidate')])
    inject('crates/engine/src/physics/transaction.rs','pub fn apply_edits(','fn check_clearance(',[
        ('let mut ordered',None),('let validation =','prepare'),('let mut report =','clearance'),('Ok(report)','write_rows')])
    p=list(files)[-1]
    data,new=files[p]
    new=new.replace(b'Ok(report)',b'println!("checks,{},{},{},{}" , edits.len()/2, clearance_checks,bounds_rejections,report.temporary_bytes); Ok(report)',1)
    files[p]=(files.get(p,(data,None))[0],new)
    p.write_bytes(new)
    with (out/('profile-'+sys.argv[1]+'.log')).open('wb') as log:
        subprocess.run('cargo test --locked --offline --release -p gamorama5000-sandbox --features text studio_release_workloads -- --ignored --nocapture'.split(),stdout=log,stderr=subprocess.STDOUT,check=True,cwd=root)
finally:
    for p,(data,new) in files.items():
        if p.read_bytes()==new:
            p.write_bytes(data)
        else:
            print('Concurrent edit, inspect probes in',p)
