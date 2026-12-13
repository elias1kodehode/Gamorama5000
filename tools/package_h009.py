"""Produce the H009 human review and package only approved accounting files."""
import csv
import hashlib
import json
from pathlib import Path
from zipfile import ZIP_DEFLATED, ZipFile

OUT=Path("evidence/h009")
OLD=Path("evidence/h008")
def read(name):
    with (OUT/name).open(encoding="utf-8",newline="") as f:return list(csv.DictReader(f))
def duration(ms):
    n=round(int(ms)/1000)
    return f"{n//3600}h {n//60%60}m {n%60}s"
def table(rows,key):
    return "\n".join(f"| {r[key]} | {int(r['total_tokens']):,} | {duration(r['working_ms'])} | {float(r['cache_percent']):.3f}% | ${float(r['estimated_usd']):.2f} |" for r in rows)
def report():
    baseline,increment,total=read("summary.csv")
    validation=json.loads((OUT/"validation.json").read_text())
    ledger=[
        ("Bugorama5000",None,11),("Marbleworks5000",None,23),("Physics expansion and optimization",None,40),
        ("CCD scalability",None,7),("Parallel geometry and predictions",None,8),("Parallel contact solver",None,5),
        ("Native input and lifecycle",None,12),("STUDIO-001 initial",89,14),
        ("STUDIO-001 promotional restart",100,16),("STUDIO-001 final validation",13,2),
        ("STUDIO-002 combined",62,9)]
    assert sum(r[2] for r in ledger)==147
    with (OUT/"allowance.csv").open("w",encoding="utf-8",newline="") as f:
        writer=csv.writer(f)
        writer.writerow(["owner_reported_group","five_hour_pp","weekly_pp"])
        writer.writerows(ledger)
    history=json.loads((OLD/"allowance-summary.json").read_text())["cumulative"]
    assert history==[1728,273]
    (OUT/"allowance-reconciliation.json").write_text(json.dumps({
        "h008_sealed":history,"h008_brief_comparison":[1737,274],
        "difference":[9,1],"recent_weekly_owner_report":147,
        "historical_and_recent_not_combined":True,
        "studio_001_windows":[
            {"start":[89,68],"end":[0,54],"reset":None},
            {"start":[100,100],"end":[0,84],"reset":"promotional","start_assumed":True},
            {"start":[100,84],"end":[87,82],"reset":"natural five-hour"}],
        "studio_002":{"start":[87,82],"end":[25,73],"segment_split":None},
    },indent=2)+"\n",encoding="utf-8")
    lines=["# H009 resource accounting","",
    f"The verified cumulative processed count exceeds one billion. H008 contributed {int(baseline['total_tokens']):,} and newly closed roots contributed {int(increment['total_tokens']):,}, for **{int(total['total_tokens']):,} tokens**.",
    "", "| Scope | Processed tokens | Recorded duration | Weighted input cache | Reference cost |",
    "| --- | ---: | ---: | ---: | ---: |",table([baseline,increment,total],"scope"),"",
    f"Cumulative tokens comprise {int(total['cached_input_tokens']):,} cached input, {int(total['uncached_input_tokens']):,} uncached input and {int(total['output_tokens']):,} output. Output includes {int(total['reasoning_output_tokens']):,} reasoning tokens. The cost components are ${total['uncached_input_usd']} uncached input, ${total['cached_input_usd']} cached input and ${total['output_usd']} output.","",
    "The historical reference prices per million are $2 uncached input, $0.10 cached input and $10 output. The normalized estimate is a comparison under those rates. Actual Codex charges and model-specific hypothetical prices are unobserved.","",
    f"The H008 archive SHA-256 is `{validation['archive_hash']}`. All {validation['manifest_entries']} manifest entries match. H008 closes at {validation['historical_cutoff']}. H008's own completed execution enters the increment as accounting. H009 itself is excluded from {validation['current_h009_excluded_from']}.","",
    "## Project totals","","| Project | Tokens | Duration | Cache | Reference cost |","| --- | ---: | ---: | ---: | ---: |",table(read("projects.csv"),"project"),"",
    "No controlled benchmark root was identified in the available accounting records. Its ten-run usage is unavailable here and is excluded from project totals. Blind-review identities were not inferred. The Marbleworks follow-up without a heading is assigned to MARBLE-001 provisionally. The other reviewed continuations use thread order, assignment markers and commit boundaries.","",
    "## Recorded models and reasoning","","| Model and effort | Tokens | Duration | Cache | Reference cost |","| --- | ---: | ---: | ---: | ---: |",
    table([dict(r,label=f"{r['model']} / {r['reasoning']}") for r in read("models.csv")],"label"),"",
    "## Studio segments","","| Phase and recorded configuration | Tokens | Duration | Cache | Reference cost |","| --- | ---: | ---: | ---: | ---: |",
    table([dict(r,label=f"{r['assignment']} {r['phase']} / {r['model']} {r['reasoning']}") for r in read("studio-segments.csv")],"label"),"",
    "These executions differ in scope, duration and reuse. They are observations of actual assignments.","",
    "## Rankings",""]
    rankings=read("rankings.csv")
    for key,title in (("total_tokens","Tokens"),("working_ms","Duration"),("estimated_usd","Cost")):
        lines.extend([f"### {title}","","| Assignment | Tokens | Duration | Cache | Reference cost |",
        "| --- | ---: | ---: | ---: | ---: |",table([r for r in rankings if r["metric"]==key][:10],"assignment"),""])
    lines.extend(["## Allowance","","The sealed H008 ledger records 1,728 five-hour and 273 weekly percentage points. The assignment's comparison targets are 1,737 and 274. The differences of 9 and 1 points remain unresolved. H009 does not revise the sealed ledger.",
        "", "The owner-reported development ledger totals 147 weekly points. Its scope starts with the recent game-development period. The amounts are provisional and are not added to the verified historical allowance ledger. Missing five-hour endpoints prevent a complete incremental five-hour total.",
        "", "STUDIO-001 was reported at 89/68 to 0/54, then an assumed promotional reset to 100/100 followed by 0/84, then a natural five-hour refresh to 100/84 followed by 87/82. The resulting 202 five-hour and 32 weekly points depend on the assumed promotional opening balance. STUDIO-002 was reported at 87/82 to 25/73, giving 62 and 9 points across its two segments. No per-segment STUDIO-002 allowance split is available. Displays round percentages. Additional natural weekly refreshes and intermediate consumption are unknown.",
        "", "## Method and reproducibility","","Run `python -B tools/account_h009.py` from the repository root with the authorized local telemetry and H008 archive present. The extractor reuses H008's cumulative-versus-last-counter rule and historical arithmetic. Child, guardian-review and fork records are excluded from root totals. Auxiliary records may reflect parent work and have no added token or duration charge here. A logger-completed root can have a separate owner interruption observation. Durations use recorded working milliseconds, with historical timestamp fallback where available. Time between roots is not added. Calendar coverage is separate from active elapsed duration.",
        "", "The sanitized token events contain before, after and last-usage values in this order: input, cached input, output, reasoning output, total. SHA-256 pseudonyms link evidence to turns and sessions. Execution CSV columns retain the historical token and timing fields with project, confidence, and continuation fields added. Full private logs remain on the local system. Historical counters and the original manifest are referenced by the H008 archive.",
        "", "The increment is based on accepted observed deltas. The next assignment should reconcile H009 beginning at the excluded root start once its final telemetry is available."])
    (OUT/"REPORT.md").write_text("\n".join(lines)+"\n",encoding="utf-8")
def package():
    files=[Path(x) for x in ("AGENTS.md","CHECKPOINT.md","REVIEW.md","tools/account_h009.py","tools/package_h009.py",
       "tools/extract_codex_usage.py","tools/test_extract_codex_usage.py","evidence/h008/verify.py",
       "evidence/h008/accounting-verification.json","evidence/h008/allowance-summary.json","evidence/h008/manifest.json","evidence/h008/cumulative-segments.csv")]
    files+=sorted(p for p in OUT.iterdir() if p.suffix in {".csv",".json",".md",".log",".txt"} and not p.name.startswith(("discovery","archive","manifest")))
    temporary=Path("target/h009-review.zip")
    index={}
    with ZipFile(temporary,"w",ZIP_DEFLATED) as z:
        for p in files:
            data=p.read_bytes()
            z.writestr(p.as_posix(),data)
            index[p.as_posix()]=dict(bytes=len(data),sha256=hashlib.sha256(data).hexdigest())
        z.writestr("evidence/h009/manifest.json",json.dumps(index,indent=2))
    with ZipFile(temporary) as z:
        assert z.testzip() is None
        for name,value in index.items():
            data=z.read(name)
            assert len(data)==value["bytes"] and hashlib.sha256(data).hexdigest()==value["sha256"]
    final=OUT/"external-review.zip"
    temporary.replace(final)
    seal=f"{final.resolve()}\n{final.stat().st_size} bytes\nSHA-256 {hashlib.sha256(final.read_bytes()).hexdigest()}\n"
    (OUT/"archive.txt").write_text(seal,encoding="utf-8")
    print(seal,end="")
if __name__=="__main__":
    report()
    package()
