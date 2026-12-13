"""Extract and reconcile sanitized H009 counters without exporting prompts."""
import csv
import hashlib
import json
import ntpath
import re
import sys
from collections import Counter, defaultdict
from pathlib import Path
from zipfile import ZipFile
import extract_codex_usage as ex

ROOT=Path.cwd()
OUT=ROOT/"evidence/h009"
HOME=Path.home()/".codex"
OLD=ROOT/"evidence/h008"
def read(p):
    with p.open(encoding="utf-8-sig",newline="") as f:return list(csv.DictReader(f))
def write(p,rows):
    with p.open("w",encoding="utf-8",newline="") as f:
        if rows:
            writer=csv.DictWriter(f,fieldnames=list(dict.fromkeys(k for r in rows for k in r)))
            writer.writeheader()
            writer.writerows(rows)
def dump(p,o):
    p.write_text(json.dumps(o,indent=2,default=str)+"\n",encoding="utf-8")
def alias(value):
    return hashlib.sha256(value.encode()).hexdigest()[:24]
def extract(cutoff):
    rows, events, duplicates, excluded = {}, defaultdict(set), 0, []
    counts=Counter()
    original=ex.assignment
    marks=defaultdict(set)
    def classify(messages,previous):
        for message in messages:
            for key in re.findall(r"(?im)^#{1,4}\s*(?:GAMORAMA5000\s*[—-]\s*)?(STUDIO-00[12]|MARBLE-00[1-5]|BUG-001|H009)\b",message):
                marks["current"].add(key.upper())
            for name in re.findall(r"attachments[/\\\\]([a-f0-9-]{36})",message,re.I):
                p=HOME/"attachments"/name/"Pasted text.txt"
                if p.is_file():
                    body=p.read_text(encoding="utf-8-sig",errors="replace")[:500]
                    for key in re.findall(r"(?i)\b(STUDIO-00[12]|MARBLE-00[1-5]|BUG-001|H009)\b",body):
                        marks["current"].add(key.upper())
        tag,how=original(messages,previous)
        if len(marks["current"])==1:return next(iter(marks["current"])),"assignment heading"
        return tag,how
    ex.assignment=classify
    try:
        for folder in ("sessions","archived_sessions"):
            for p in sorted((HOME/folder).rglob("*.jsonl")):
                with p.open(encoding="utf-8-sig") as stream:
                    meta=json.loads(stream.readline()).get("payload",{})
                cwd=ntpath.normcase(ntpath.normpath(meta.get("cwd","")))
                sid=meta.get("id")
                if not sid:continue
                session=alias(sid)
                project=next((name for name in ("marbleworks5000","bugorama5000","gamorama5000") if name in cwd.split("\\")),"other")
                def trace(_path,turn,t,b,a,r):
                    if t and ex.clock(t).isoformat()>cutoff:
                        events[alias(turn)].add((t,b,a,r))
                marks.clear()
                for row in ex.extract(p,cwd,counts,trace=trace,include_unassigned=True):
                    keys=";".join(sorted(marks.pop("current",set())))
                    if not row["start_utc"] or row["start_utc"]<=cutoff:continue
                    row.update(turn_id=alias(row["turn_id"]),session=session,project=project,markers=keys)
                    key=row["turn_id"]
                    if key in rows:
                        duplicates+=1
                        if row!=rows[key]:counts["divergent_copies"]+=1
                        if rows[key]["status"]!="open":continue
                    rows[key]=row
                if meta.get("thread_source") in {"subagent","guardian_review"} or meta.get("forked_from_id") or meta.get("parent_thread_id"):
                    stamp=meta.get("timestamp")
                    if stamp and ex.clock(stamp).isoformat()>cutoff:
                        parent=(meta.get("source") or {}).get("subagent",{}).get("thread_spawn",{}).get("parent_thread_id") or meta.get("parent_thread_id") or meta.get("forked_from_id")
                        excluded.append(dict(session=session,parent=alias(parent) if parent else "",start=stamp,reason="auxiliary or fork"))
    finally:ex.assignment=original
    return sorted(rows.values(),key=lambda r:r["start_utc"]),events,excluded,dict(counts,duplicate_copies=duplicates)


# Reviewed boundaries from assignment headings, same-thread continuation order,
# and corresponding engine commit milestones. Prefixes below are UTC.
MAPPING={
"2026-12-10T18:24:53":("MARBLE-001","follow-up","uncertain"),
"2026-12-10T18:38:59":("MARBLE-001","continuation","heading"),
"2026-12-10T19:08:18":("MARBLE-002","implementation","reviewed"),
"2026-12-10T21:12:17":("MARBLE-003","implementation","reviewed"),
"2026-12-11T06:56:38":("MARBLE-005","implementation","reviewed"),
"2026-12-11T07:33:48":("Material policies and impulses","implementation","reviewed"),
"2026-12-11T09:47:25":("Physics queries and contacts","implementation","reviewed"),
"2026-12-11T11:11:07":("Translational CCD","implementation","reviewed"),
"2026-12-11T17:18:44":("Rotational CCD","implementation","reviewed"),
"2026-12-11T18:23:20":("Continuous sensors and snapshots","implementation","reviewed"),
"2026-12-11T20:41:17":("Transactions and rotational queries","implementation","reviewed"),
"2026-12-11T22:28:35":("Physics performance","implementation","reviewed"),
"2026-12-12T09:42:15":("CCD scalability","implementation","reviewed"),
"2026-12-12T10:42:47":("Parallel geometry and predictions","implementation","reviewed"),
"2026-12-12T16:03:27":("Parallel contact solver","implementation","reviewed"),
"2026-12-12T16:55:17":("Native input and lifecycle","initial","reviewed"),
"2026-12-12T17:54:49":("Native input and lifecycle","continuation","reviewed"),
"2026-12-12T21:10:31":("Native input and lifecycle","verification continuation","reviewed"),
"2026-12-12T21:21:43":("Native input and lifecycle","guarded clipboard","reviewed"),
"2026-12-12T21:30:40":("STUDIO-001","initial","heading"),
"2026-12-12T21:51:06":("STUDIO-001","promotional reset continuation","owner report and heading"),
"2026-12-13T06:02:21":("STUDIO-001","final validation","heading"),
"2026-12-13T09:48:10":("STUDIO-002","implementation","reviewed"),
"2026-12-13T10:19:02":("STUDIO-002","responsive extension","heading"),
}

def accounting():
    sys.path.insert(0,str(OLD))
    from verify import aggregate, grouped
    baseline=json.loads((OLD/"accounting-verification.json").read_text(encoding="utf-8"))
    archive=OLD/"external-review.zip"
    archive_hash=hashlib.file_digest(archive.open("rb"),"sha256").hexdigest()
    with ZipFile(archive) as z:
        manifest=json.loads(z.read("evidence/h008/manifest.json"))
        assert all(hashlib.sha256(z.read(p)).hexdigest()==h for p,h in manifest.items())
        for name in ("accounting-verification.json","cumulative-segments.csv","allowance-summary.json"):
            assert z.read("evidence/h008/"+name)==(OLD/name).read_bytes()
    historical=read(OLD/"cumulative-segments.csv")
    prior=aggregate(historical)
    assert all(str(prior[k])==str(v) for k,v in baseline["cumulative"].items())
    rows,events,excluded,counts=extract(baseline["cutoff"])
    cutoff=min(r["start_utc"] for r in rows if r["assignment"]=="H009")
    selected=[]
    raw=[]
    for row in rows:
        if row["start_utc"]>=cutoff or not row["end_utc"] or row["end_utc"]>cutoff or row["project"]=="other":
            excluded.append(dict(session=row["session"],turn=row["turn_id"],start=row["start_utc"],reason="boundary or unrelated workspace"))
            continue
        key=row["start_utc"][:19]
        tag,phase,confidence=MAPPING.get(key,(row["assignment"],"implementation","heading"))
        row.update(assignment=tag or "Unassigned",phase=phase,classification=confidence if tag else "uncertain",
                   owner_status="allowance exhaustion" if key in ("2026-12-12T21:30:40","2026-12-12T21:51:06","2026-12-12T17:54:49") else "")
        if tag=="H008":row["project"]="accounting"
        row["previous_turn"]=next((r["turn_id"] for r in reversed(selected) if r["session"]==row["session"] and r["assignment"]==row["assignment"]),"")
        selected.append(row)
        observed=sorted(events[row["turn_id"]])
        for ts,b,a,d in observed:
            assert tuple(y-x for x,y in zip(b,a))==d and all(n>=0 for n in d)
            raw.append(dict(turn=row["turn_id"],timestamp=ts,before=b,after=a,reported=d))
        assert tuple(sum(e[3][i] for e in observed) for i in range(len(ex.FIELDS)))==tuple((row[k] or 0) for k in ex.FIELDS)
        aggregate([row])
    assert not ({r["turn_id"] for r in historical}&{r["turn_id"] for r in selected})
    assert len({r["turn_id"] for r in historical+selected})==len(historical+selected)
    assert all(r["end_utc"]<=n["start_utc"] for r,n in zip(selected,selected[1:]))
    for row in historical:
        row["project"]="accounting" if row["assignment"].startswith("H") else "gamorama5000"
    combined=historical+selected
    work=aggregate(selected)
    total=aggregate(combined)
    project=grouped(combined,lambda r:(r["project"],),("project",))
    assignments=grouped(combined,lambda r:(r["assignment"],),("assignment",))
    models=grouped(combined,lambda r:(r["model"] or "unknown",r["reasoning"] or "unknown"),("model","reasoning"))
    reasoning=grouped(combined,lambda r:(r["reasoning"] or "unknown",),("reasoning",))
    for table in (project,assignments,models,reasoning):
        for key in (*ex.TOKEN_FIELDS,"working_ms","estimated_usd"):
            assert sum(r[key] for r in table)==total[key]
    for key in (*ex.TOKEN_FIELDS,"working_ms","estimated_usd"):
        assert prior[key]+work[key]==total[key]
    write(OUT/"execution-segments.csv",selected)
    write(OUT/"cumulative-segments.csv",combined)
    write(OUT/"excluded-executions.csv",excluded)
    write(OUT/"uncertain.csv",[r for r in selected if r["classification"]=="uncertain"])
    write(OUT/"assignments.csv",assignments)
    write(OUT/"projects.csv",project)
    write(OUT/"models.csv",models)
    write(OUT/"reasoning.csv",reasoning)
    write(OUT/"rankings.csv",[dict(metric=key,rank=i,**r)
          for key in ("total_tokens","working_ms","estimated_usd")
          for i,r in enumerate(sorted(assignments,key=lambda r:r[key],reverse=True),1)])
    studio=[dict(assignment=r["assignment"],phase=r["phase"],model=r["model"],reasoning=r["reasoning"],**aggregate([r])) for r in selected if r["assignment"].startswith("STUDIO")]
    write(OUT/"studio-segments.csv",studio)
    dump(OUT/"token-events.json",raw)
    dump(OUT/"validation.json",dict(manifest_entries=len(manifest),archive_hash=archive_hash,
         historical_cutoff=baseline["cutoff"],current_h009_excluded_from=cutoff,
         counter_events=len(raw),extraction=counts,checks=["sealed baseline","unique roots","counter replay","token identities","nonoverlapping incremental duration","group and cumulative conservation"]))
    write(OUT/"summary.csv",[dict(scope=k,**v) for k,v in (("H008",prior),("increment",work),("H009",total))])
    dump(OUT/"summary.json",dict(baseline=prior,increment=work,cumulative=total))
    return prior,work,total

if __name__=="__main__":
    accounting()
