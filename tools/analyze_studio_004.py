"""Reduce original samples with median and nearest-rank tails. Timings are ns."""
import csv, json, math, statistics as st
from pathlib import Path
from collections import defaultdict,Counter
out=Path(__file__).resolve().parents[1]/'evidence/studio-004'
def read(file):
    data=(out/(file+'.log')).read_bytes()
    return data.decode('utf16' if data.startswith(b'\xff\xfe') else 'utf8').splitlines()
def write(name,rows):
    with (out/(name+'.csv')).open('w',newline='',encoding='utf8') as f:
        w=csv.DictWriter(f,fieldnames=list(dict.fromkeys(k for r in rows for k in r)))
        w.writeheader()
        w.writerows(rows)
def summary(values):
    s=sorted(values)
    return dict(n=len(s),median=st.median(s),p95=s[math.ceil(.95*len(s))-1],p99=s[math.ceil(.99*len(s))-1],maximum=s[-1])
def latency():
    by=defaultdict(list)
    for run in ['baseline-group','candidate-group','profile-before','profile-after','group-reference','group-matrix','baseline-ui','candidate-ui','hit','lifecycle']:
        seen=set()
        for line in read(run):
            row=line.split(',')
            if row[0]=='bench': _,n,trial,key,v=row
            elif row[0]=='matrix':
                _,n,world,selected,family,tool,trial,stage,v=row
                key=f'{family}-{tool}-{stage}'
            elif row[0]=='ui-bench': _,n,key,trial,v=row
            elif row[0]=='stage':
                _,n,key,v=row
                if (n,key) not in seen:
                    seen.add((n,key))
                    continue
            elif row[0]=='cycle': _,trial,key,v=row;n='1000'
            else:continue
            if row[0]=='ui-bench' and trial=='0':continue
            by[run,n,key].append(int(v))
    write('latencies',[dict(run=r,count=n,stage=k,**summary(values)) for (r,n,k),values in by.items()])
def integrated(run):
    rows=[]
    stats=[]
    for line in read(run):
        data=line.split(',')
        if data[0]=='case':
            _,idx,scene,task,mask,digest=data
            hz=int(scene.split('-')[1])
            counts=Counter()
            stages=defaultdict(list)
            ticks=0
        elif data[0]=='exit-case':
            _,end,frames,ns,after,errors=data
            assert end==idx and after==digest and int(errors)==0
            seconds=int(ns)/1e9
            row=dict(index=idx,scene=scene,task=task,mask=mask,hz=hz,frames=frames,seconds=seconds,fps=int(frames)/seconds)
            if task!='quiet':
                assert len(stages['interval'])==int(frames)
                assert counts['commit']==ticks
                row.update(counts)
                row.update(attempts=counts['commit']+counts['reject'],sim_s=ticks/hz,ratio=ticks/hz/seconds)
            for key,values in stages.items():
                summary_stats=summary(values)
                stats.append(dict(index=idx,stage=key,**summary_stats))
                row[key]=summary_stats['median']
                if key in ('interval','callback','schedule','world','draw','canvas'):row[key+'_p95']=summary_stats['p95']
                if key in ('queued','active','remainder','recent','history','layout_nodes','impacts','transitions','batches','fallbacks','parallel_points','rollback_reserved'):row[key+'_max']=max(values)
            rows.append(row)
        elif data[0]=='frame':
            assert data[1]==idx
            v=list(map(int,data[2:]))
            assert len(v)==28
            for k,value in zip("interval routed prediction schedule labels layout draw callback commit reject discarded unexecuted remainder admitted canvas submit_prediction poll active queued history recent errors resolved layout_nodes impacts transitions tick micros".split(),v):
                if k in ['commit','reject','discarded','unexecuted','admitted']:counts[k]+=value
                elif k=='tick':ticks=value
                elif k=='submit_prediction' and value==0:continue
                else:stages[k].append(value)
        elif data[0] in ['solver','step-cost','overlay-cost','input-cost','render'] and 'stages' in locals():
            names={'solver':'inspections islands batches fallbacks parallel_points manifolds rollback_reserved','step-cost':'world collect','overlay-cost':'overlays','input-cost':'events event_count','render':'submit present vertices'}[data[0]]
            for k,value in zip(names.split(),data[2 if data[0]=='solver' else 1:]):stages[k].append(int(value))
    assert len(rows)==len((out/'workloads'/(run+'.csv')).read_text().splitlines())
    write(run+'-cases',rows)
    write(run+'-distributions',stats)
    samples=list(map(json.loads,read(run+'-process')))
    assert samples[-1]['exit']==0
    result=dict(seconds=samples[-1]['seconds'],frames=sum(int(r['frames']) for r in rows),cases=len(rows))
    for k in ['commit','reject','discarded','unexecuted','sim_s','admitted']:result[k]=sum(r.get(k,0) for r in rows)
    for k in ['active_max','queued_max','history_max','recent_max','layout_nodes_max','impacts_max','transitions_max']:
        result[k]=max(r.get(k,0) for r in rows)
    for k in ['working_bytes','private','handles','threads']:
        live=[r for r in samples if k in r and r['seconds']>=5]
        result[k]=dict(first=live[0][k],last=live[-1][k],peak=max(r[k] for r in live),early=st.median(r[k] for r in live[:10]),late=st.median(r[k] for r in live[-10:]))
    return result
latency()
totals={run:integrated(run) for run in ('matrix','soak')}
(out/'totals.json').write_text(json.dumps(totals,indent=2))
print(totals)
