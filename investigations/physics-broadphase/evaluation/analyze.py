"""Independently audit frozen raw records and write lossless-ns comparison tables."""
import csv
import json
import math
import sys
from collections import Counter, defaultdict
from pathlib import Path
from statistics import mean, median

from run import read, sha


def keyed(line):
    return dict(field.split("=",1) for field in line.split(",")[1:])


def tagged(lines, key):
    columns=next(l.split(",")[1:] for l in lines if l.startswith(key+"_columns,"))
    return [(i, dict(zip(columns, l.split(",")[1:], strict=True)))
            for i,l in enumerate(lines,1) if l.startswith(key+",")]


def distribution(data):
    ordered=sorted(data)
    n=len(ordered)
    return dict(samples=n,min_ns=ordered[0],max_ns=ordered[-1],
                mean_ns=mean(ordered),median_ns=median(ordered),
                p95_ns=ordered[math.ceil(.95*n)-1] if n>=20 else None,
                p99_ns=ordered[math.ceil(.99*n)-1] if n>=100 else None)


def check_published(lines, key, data):
    result=distribution(data)
    row=next(l.split(",") for l in lines if l.startswith("stats,"+key+","))
    assert list(map(int,row[2:5]))==[result["samples"],result["min_ns"],result["max_ns"]], (key,row)
    assert abs(float(row[5])-result["mean_ns"])<=0.050001 and float(row[6])==result["median_ns"], (key,row)
    for field,value in zip(row[7:],(result["p95_ns"],result["p99_ns"]),strict=True):
        assert field==("n/a" if value is None else str(value)), (key,row)


def phase(r, workload):
    t=r["tick"]
    if t==1: return "first"
    if r["remove_ops"]: return "contraction" if not r["insert_ops"] else "replacement"
    if r["insert_ops"]: return "regrowth"
    if workload=="teleports" and t%4==2: return "teleport-burst"
    if workload=="axis-transition" and r["bounds_ops"]: return "axis-transition-motion"
    if r["bounds_ops"]: return "full-motion" if r["bounds_ops"]==r["live"] else "partial-motion"
    return "policy-only" if r["policy_ops"] else "unchanged"


def dump(root,name,rows):
    if not rows:
        return
    columns=list(dict.fromkeys(k for row in rows for k in row))
    with (root/name).open("w",encoding="utf-8",newline="") as handle:
        output=csv.DictWriter(handle,fieldnames=columns)
        output.writeheader()
        output.writerows(rows)


def audit(root):
    manifest=read(root/"manifest.json")
    assert sha(root/"manifest.json")== (root/"manifest.sha256").read_text().strip()
    planned={}
    for c in manifest["cases"]:
        planned[c["id"]+"-preflight"]=(c,"preflight",c["preflight"])
        for j in c["initial_checks"]:
            planned[j["id"]]=(c,"initial",j["args"])
        for all_jobs in c["blocks"]:
            for j in all_jobs:
                planned[j["id"]]=(c,"measurement",j["args"])
    attempts=sorted((read(file) for file in (root/"attempts").glob("*.json")),
                    key=lambda a:a["started_utc"])
    source={}
    raw_index=[]
    latest={}
    for a in attempts:
        c,kind,argv=planned[a["id"]]
        assert (a["case"],a["kind"],a["argv"])==(c["id"],kind,[manifest["executable"],*argv])
        latest[a["id"]]=a
        if "raw" in a:
            path=root/a["raw"]
            assert sha(path)==a["raw_sha256"]
            lines=path.read_text(encoding="utf-8",errors="replace").splitlines()
            assert json.loads(lines[0].split(",",1)[1])==a["argv"]
            if a["status"]=="complete":
                assert any(l.startswith("complete,") for l in lines)
            for i,line in enumerate(lines,1):
                if line.startswith("sample,"):
                    p,t=map(int,line.split(",",3)[1:3])
                    raw_index.append(dict(id=a["id"],attempt=a["attempt"],raw=a["raw"],line=i,pass_no=p,tick=t,status=a["status"]))
            if a["status"]=="complete":
                source[a["id"]]=lines
    assert set(latest)==set(planned), "Frozen plan has unresolved launch IDs"
    assert all(a["status"] not in ("running","interrupted","correctness-failure") for a in latest.values())
    dumps={name:[] for name in (
        "launch-summary.csv","phase-summary.csv","memory-summary.csv","coverage-summary.csv","candidate-diagnostics.csv")}
    signatures={}
    orders={}
    checks={}
    for ident,lines in source.items():
        a=latest[ident]
        c,kind,_=planned[ident]
        order=next(keyed(line)["digest"] for line in lines if line.startswith("trace_order,"))
        assert orders.setdefault(c["id"],order)==order
        if kind=="initial":
            row=next(keyed(line) for line in lines if line.startswith("verified,"))
            geometry=c["analytical_pairs"]
            assert row["tick"]=="0" and (geometry is None or int(row["accepted"])==geometry)
            signature=(row["accepted"],row["pair_digest"])
            assert signatures.setdefault((c["id"],0),signature)==signature
        if kind!="measurement":
            continue

        label=dict(id=ident,phase=c["phase"],case=c["id"],workload=c["workload"],seed=c["seed"],population=c["population"],
                   ticks=c["ticks"],density=c["density"],coverage=c["coverage"],candidate=a["candidate"],block=a["block"])
        raw=[{k:int(v) if v.isdecimal() else v for k,v in r.items()} for _,r in tagged(lines,"sample")]
        snaps=[r for _,r in tagged(lines,"snapshot")]
        assert len(raw)==3*c["ticks"] and len(snaps)==1+c["ticks"]
        assert [(r["pass"],r["tick"]) for r in raw]==[(p,t) for p in (1,2,3) for t in range(1,c["ticks"]+1)]
        build=[int(keyed(l)["ns"]) for l in lines if l.startswith("build,")]
        startups=[keyed(l) for l in lines if l.startswith("startup,")]
        assert len(build)==len(startups)==3
        first=[r["tick_ns"] for r in raw if r["tick"]==1]
        combined=[int(s["combined_ns"]) for s in startups]
        assert combined==[a+b for a,b in zip(build,first,strict=True)]
        for key, series in [("build",build),("first_tick",first),("build_plus_first",combined)]:
            check_published(lines,key,series)
        for key in ("remove","insert","bounds","policy","pairs","tick"):
            check_published(lines,key,[r[key+"_ns"] for r in raw])

        exact=c["coverage"]=="exact"
        header=f"coverage,exact_ticks=1..{c['ticks']}" if exact else f"coverage,sampled_ticks=1|{c['ticks']},soundness_and_integrity=all,exact_ticks=none"
        assert header in lines
        planned_preflight=source[c["id"]+"-preflight"]
        expected={int(r["tick"]):r for l in planned_preflight if l.startswith("oracle_tick,") for r in [keyed(l)]}
        audits=[keyed(l) for l in lines if l.startswith("sampled_observation,")]
        storage=next(keyed(l) for l in lines if l.startswith("oracle_storage,"))
        if exact:
            assert len(expected)==c["ticks"] and not audits
            assert sum(int(r["accepted"]) for r in expected.values())==int(storage["exact_pairs_retained"])
        else:
            assert len(audits)==8 and not expected
            assert [(int(r["pass"]),int(r["tick"])) for r in audits]==[(p,t) for p in range(4) for t in (1,c["ticks"])]
            for r in audits:
                t=int(r["tick"])
                n=int(r["live"])
                ids=r["selection"].split("|")
                assert len(set(ids))==len(ids)==32 and int(r["comparisons"])==32*(n-1)
                values=(r["selection"],r["seed"],r["covered_pairs"],r["pair_digest"])
                assert checks.setdefault((c["id"],t),values)==values
                sample=next(s for s in raw if s["tick"]==t)
                assert (r["pair_digest"],int(r["final_pairs"]))==(sample["pair_digest"],sample["accepted"])
        for r in raw:
            p,t=r["pass"],r["tick"]
            snap=snaps[t]
            geometry=c["analytical_pairs"]
            cols=("live","remove_ops","insert_ops","bounds_ops","policy_ops","state_digest")
            assert all(str(r[k])==snap[k] for k in cols)
            assert r["tick_ns"]>=r["pairs_ns"] and r["accepted"]<=r["raw"]
            assert r["accepted"]*16==r["output_live_bytes"]<=r["output_reserved_bytes"]
            assert r["live"]*56==r["proxy_live_bytes"]<=r["proxy_reserved_bytes"]
            assert r["index_live_bytes"]<=r["index_reserved_bytes"]
            assert geometry is None or r["accepted"]==geometry
            signature=(str(r["accepted"]),r["pair_digest"])
            assert signatures.setdefault((c["id"],t),signature)==signature, (ident,t)
            if exact:
                assert (expected[t]["accepted"],expected[t]["pair_digest"])==signature
            dumps["memory-summary.csv"].append(dict(label,pass_no=p,tick=t,live=r["live"],phase_kind=phase(r,c["workload"]),
                **{k:v for k,v in r.items() if k.endswith("_bytes")}))
        for line in lines:
            if line.startswith("build_memory,"):
                _,p,*mem=line.split(",")
                names=("proxy_live_bytes","proxy_reserved_bytes","index_live_bytes","index_reserved_bytes","scratch_live_bytes","scratch_reserved_bytes")
                dumps["memory-summary.csv"].append(dict(label,pass_no=int(p),tick=0,live=c["population"],phase_kind="build",
                    temporary_order_request_bytes=c["population"]*4 if a["candidate"]=="tree" else 0,
                    **dict(zip(names,map(int,mem),strict=True))))
            if line.startswith(("diagnostic,","quality,")):
                tag,p,t,key,value=line.split(",")
                if int(t) in (0,1,2,c["ticks"]) or (c["workload"]=="long-churn" and int(t)%8 in (2,5)):
                    dumps["candidate-diagnostics.csv"].append(dict(label,pass_no=int(p),tick=int(t),kind=tag,key=key,value=value))

        stats=distribution([r["tick_ns"] for r in raw])
        launch=dict(label,**stats,build_med_ns=median(build),first_med_ns=median(first),startup_med_ns=median(combined),
                    pairs_med_ns=median(r["pairs_ns"] for r in raw),
                    bounds_med_ns=median(r["bounds_ns"] for r in raw),
                    accepted_min=min(r["accepted"] for r in raw),accepted_max=max(r["accepted"] for r in raw),
                    peak_candidate_reserved_bytes=max(sum(r[k] for k in ("proxy_reserved_bytes","index_reserved_bytes","scratch_reserved_bytes")) for r in raw),
                    peak_output_reserved_bytes=max(r["output_reserved_bytes"] for r in raw),
                    exact_oracle_pair_bytes=int(storage["pair_bytes"]))
        dumps["launch-summary.csv"].append(launch)
        groups=defaultdict(list)
        for r in raw:
            groups[phase(r,c["workload"])].append(r)
        for tag,group in groups.items():
            dumps["phase-summary.csv"].append(dict(label,phase_kind=tag,**distribution([r["tick_ns"] for r in group]),
                **{f"{stage}_median_ns":median(r[stage+"_ns"] for r in group) for stage in ("remove","insert","bounds","policy","pairs")}))
        dumps["coverage-summary.csv"].append(dict(label,ordinary_ticks_per_pass=c["ticks"],
            full_exact_ticks=(4*c["ticks"] if exact else 0),
            soundness_and_integrity_ticks=4*c["ticks"],sampled_audits=len(audits),
            neighborhood_comparisons=sum(int(a["comparisons"]) for a in audits),
            covered_pair_min=min((int(a["covered_pairs"]) for a in audits), default=None),
            covered_pair_max=max((int(a["covered_pairs"]) for a in audits), default=None)))

    matched=[]
    byblock=defaultdict(list)
    for r in dumps["launch-summary.csv"]:
        byblock[r["case"],r["block"]].append(r)
    for group in byblock.values():
        optimized=[r for r in group if r["candidate"]!="reference"]
        if not optimized:
            continue
        fastest=min(optimized,key=lambda r:(r["median_ns"],r["candidate"]))
        for r in group:
            matched.append(dict(r,fastest_optimized=fastest["candidate"],
                                ratio_vs_fastest_optimized=r["median_ns"]/fastest["median_ns"],
                                complete_optimized_in_block=len(optimized)))
    dumps["matched-summary.csv"]=matched
    bycase=defaultdict(list)
    for r in matched:
        bycase[r["case"],r["candidate"]].append(r)
    cases=[]
    for group in bycase.values():
        r=group[0]
        cases.append(dict(**{k:r[k] for k in ("phase","case","workload","seed","population","ticks","density","coverage","candidate")},
            complete_blocks=len(group),launch_median_ns=median(x["median_ns"] for x in group),
            launch_median_min_ns=min(x["median_ns"] for x in group),launch_median_max_ns=max(x["median_ns"] for x in group),
            startup_med_ns=median(x["startup_med_ns"] for x in group),
            median_matched_ratio=median(x["ratio_vs_fastest_optimized"] for x in group),
            median_retained_bytes=median(x["peak_candidate_reserved_bytes"] for x in group)))
    dumps["case-summary.csv"]=cases
    dumps["holdout-summary.csv"]=[r for r in cases if r["phase"]=="holdout"]
    dumps["attempt-ledger.csv"]=[dict(a,invocation=json.dumps(a["argv"])) for a in attempts]
    dumps["raw-sample-index.csv"]=raw_index
    for name,data in dumps.items():
        dump(root,name,data)
    timed=[a for a in latest.values() if a["kind"]=="measurement"]
    print(f"Audited {len(attempts)} records and {len(planned)} planned IDs")
    for phase_name in ("primary","supplemental","large","holdout"):
        statuses=Counter(a["status"] for a in timed if a["phase"]==phase_name)
        valid=[r for r in dumps["launch-summary.csv"] if r["phase"]==phase_name]
        print(phase_name,dict(statuses),"measured_ticks",sum(r["samples"] for r in valid))
    print(f"Complete measured rows: {sum(r['samples'] for r in dumps['launch-summary.csv'])}")


if __name__=="__main__":
    audit(Path(sys.argv[1]))
