"""Export assignment-only metrics from local Codex JSONL without exporting text."""
import argparse
import csv
import json
import ntpath
import os
import re
from collections import Counter, defaultdict
from datetime import datetime, timezone
from pathlib import Path

FIELDS = ("input_tokens", "cached_input_tokens", "output_tokens",
          "reasoning_output_tokens", "total_tokens")
TOKEN_FIELDS = (*FIELDS, "uncached_input_tokens")
IDENT = r"(?:(?!000)[0-9]{3}[A-Z]?(?:\.[0-9]+[A-Z]?)*|H[0-9]{3})"
HEADING = re.compile(r"\bassignment\s+(" + IDENT + r")(?![\w-]|\.[\w.])", re.I)
RESUME = re.compile(r"^\s*#*\s*(?:resume|continue)\s+(?:the\s+)?(?:current\s+)?assignment\b", re.I)
CORRECTIONS = re.compile(r"^\s*#*\s*009B\.2B\s+[—–-]\s+Minor external review corrections\b", re.I)


def assignment(messages, previous):
    labels = set()
    resume = False
    for message in messages:
        heading = message[:480].lstrip("\\# \n")
        if heading.startswith(("AGENTS.md", "<environment_", "<external_", "<assistant", "<tool",
                               "<send_user_message_question_reply>", "The following is the Codex")):
            continue
        if re.match(r"^(review|commit|push|create a file called REVIEW)\b", heading, re.I):
            continue
        m = HEADING.search(heading) or re.match(r"(" + IDENT + r")\s+[—–-]\s+Checkpoint", heading, re.I)
        if CORRECTIONS.match(message):
            labels.add("009B.2B")
        elif m:
            labels.add(m[1].upper())
        elif heading.startswith("We are starting a long-term software engineering project called Gamorama5000"):
            labels.add("001")
        resume |= bool(RESUME.match(heading))
    if len(labels) == 1:
        return labels.pop(), "explicit_resume" if resume else "identified"
    if not labels and resume and previous:
        return previous, "context_resume"
    return "", "ambiguous" if labels or resume else "unassigned"


def clock(value):
    if isinstance(value, (int, float)):
        return datetime.fromtimestamp(value, timezone.utc)
    return datetime.fromisoformat(value.replace("Z", "+00:00")) if value else None


def load(path, counts):
    with path.open(encoding="utf-8-sig") as file:
        for line in file:
            try:
                yield json.loads(line)
            except ValueError:
                counts["malformed_lines"] += 1


def extract(path, workspace, counts, *, mappings=None, trace=None, include_unassigned=False):
    records = iter(load(path, counts))
    first = next(records, {})
    meta = first.get("payload", {})
    if first.get("type") != "session_meta":
        counts["unrecognized_files"] += 1
        return
    if ntpath.normcase(ntpath.normpath(meta.get("cwd", ""))) != workspace:
        counts["other_workspace_files"] += 1
        return
    if meta.get("forked_from_id") or meta.get("parent_thread_id") or meta.get("thread_source") in {"guardian_review", "subagent"}:
        counts["auxiliary_or_fork_files"] += 1
        return
    counts["root_files"] += 1
    attempts = {}
    active = None
    previous = ""
    latest = (0,) * len(FIELDS)
    for record in records:
        p = record.get("payload", {})
        kind = record.get("type")
        event = p.get("type") if kind == "event_msg" else None
        timestamp = record.get("timestamp")
        if event == "task_started":
            active = attempts.setdefault(p["turn_id"], dict(turn_id=p["turn_id"], messages=[],
                start=timestamp or p.get("started_at"), status="open", deltas=[], anomalies=0,
                last=timestamp))
        elif event in {"task_complete", "turn_aborted"}:
            row = attempts.get(p.get("turn_id"))
            if row is not None:
                row.update(status="completed" if event == "task_complete" else "interrupted",
                           end=timestamp or p.get("completed_at"), recorded_ms=p.get("duration_ms"))
                if row is active:
                    active = None
        elif kind == "turn_context" and p.get("turn_id") in attempts:
            attempts[p["turn_id"]].update(model=p.get("model"), reasoning=p.get("effort"))
        elif event == "token_count" and p.get("info"):
            info = p["info"]
            totals = info.get("total_token_usage", {})
            now = tuple(totals.get(k) for k in FIELDS)
            if not all(isinstance(v, int) for v in now):
                if active:
                    active["anomalies"] += 1
                continue
            if now != latest:
                delta = tuple(a-b for a,b in zip(now, latest))
                expected = tuple(info.get("last_token_usage", {}).get(k) for k in FIELDS)
                if active and all(v >= 0 for v in delta) and delta == expected:
                    active["deltas"].append(delta)
                    if trace is not None:
                        trace(path, active["turn_id"], timestamp, latest, now, expected)
                elif active:
                    active["anomalies"] += 1
                else:
                    counts["unattributed_usage_changes"] += 1
                latest = now
        elif active and kind == "response_item" and p.get("role") == "user":
            active["messages"].extend(c.get("text", "") for c in p.get("content", []))
        if active and timestamp:
            active["last"] = timestamp
    for row in attempts.values():
        ident, method = assignment(row["messages"], previous)
        phase = ""
        if mappings and row["turn_id"] in mappings:
            ident, phase = mappings[row["turn_id"]]
            method = "reviewed_mapping"
        counts["turns_" + method] += 1
        if ident:
            previous = ident
        if not ident and method != "ambiguous" and not include_unassigned:
            continue
        if ident == "009B.2B":
            phase = "corrections" if any(CORRECTIONS.match(m) for m in row["messages"]) else "implementation"
        start,end,last = (clock(row.get(k)) for k in ("start","end","last"))
        elapsed = round((end-start).total_seconds()*1000) if start and end and end >= start else None
        recorded = row.get("recorded_ms")
        usage = tuple(map(sum, zip(*row["deltas"]))) if row["deltas"] else (None,)*len(FIELDS)
        yield dict(assignment=ident, phase=phase, turn_id=row["turn_id"], attribution=method,
                   status=row["status"], model=row.get("model"), reasoning=row.get("reasoning"),
                   start_utc=start.isoformat() if start else None, end_utc=end.isoformat() if end else None,
                   last_observed_utc=last.isoformat() if last else None, recorded_ms=recorded,
                   timestamp_ms=elapsed, working_ms=recorded if recorded is not None else elapsed,
                   duration_source="recorded" if recorded is not None else "timestamps" if elapsed is not None else "unknown",
                   token_coverage="partial" if row["anomalies"] or (row["status"] != "completed" and row["deltas"])
                   else "observed" if row["deltas"] else "missing",
                   **dict(zip(FIELDS, usage)), uncached_input_tokens=usage[0]-usage[1] if usage[0] is not None else None)


def aggregate(rows):
    groups = defaultdict(list)
    for row in rows:
        if row["assignment"]:
            groups[row["assignment"], row["phase"]].append(row)
    for (key, phase), group in sorted(groups.items()):
        durations = [r["working_ms"] for r in group if r["working_ms"] is not None]
        starts = [r["start_utc"] for r in group if r["start_utc"]]
        ends = [r["end_utc"] for r in group if r["end_utc"]]
        start = min(starts, default=None)
        end = max(ends, default=None)
        intervals = sorted((clock(r["start_utc"]), clock(r["end_utc"])) for r in group
                           if r["start_utc"] and r["end_utc"])
        overlap = any(a[1] > b[0] for a,b in zip(intervals, intervals[1:]))
        yield dict(assignment=key, phase=phase, attempts=len(group),
                   completed_turns=sum(r["status"]=="completed" for r in group),
                   interrupted_attempts=sum(r["status"] in {"interrupted","reported_interruption"} for r in group),
                   open_attempts=sum(r["status"]=="open" for r in group),
                   start_utc=start, last_attempt_end_utc=end,
                   completion_utc=end if group[-1]["status"]=="completed" else None,
                   working_ms=sum(durations) if durations and not overlap else None,
                   overlapping_attempts=overlap,
                   duration_attempts=len(durations),
                   elapsed_ms=round((clock(end)-clock(start)).total_seconds()*1000)
                   if len(starts)==len(ends)==len(group) else None,
                   models=";".join(sorted({r["model"] for r in group if r["model"]})),
                   reasoning_levels=";".join(sorted({r["reasoning"] for r in group if r["reasoning"]})),
                   partial_or_missing_token_attempts=sum(r["token_coverage"]!="observed" for r in group),
                   **{f:sum(r[f] for r in group if r[f] is not None)
                      if any(r[f] is not None for r in group) else None for f in TOKEN_FIELDS})


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--codex-home", type=Path, default=Path(os.getenv("CODEX_HOME") or Path.home()/".codex"))
    parser.add_argument("--workspace", default=str(Path.cwd()))
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--completed-before", type=clock, help="Include only terminal attempts ending before this ISO-8601 timestamp with timezone.")
    args = parser.parse_args()
    if args.completed_before and args.completed_before.utcoffset() is None:
        parser.error("--completed-before requires a timezone.")
    if args.output.resolve().is_relative_to(args.codex_home.resolve()):
        parser.error("Choose an output directory outside Codex home.")
    counts = Counter()
    indexed = {}
    workspace = ntpath.normcase(ntpath.normpath(args.workspace))
    for name in ("sessions", "archived_sessions"):
        files = sorted((args.codex_home/name).rglob("*.jsonl"))
        counts[name + "_files"] = len(files)
        for path in files:
            for row in extract(path, workspace, counts):
                old = indexed.get(row["turn_id"])
                if old is not None:
                    counts["duplicate_turns"] += 1
                    if old != row and old["status"] != "open" and row["status"] != "open":
                        raise ValueError("Conflicting terminal copies of a turn")
                if old is None or old["status"] == "open":
                    indexed[row["turn_id"]] = row
    rows = sorted(indexed.values(), key=lambda r: (r["start_utc"] or "", r["turn_id"]))
    if args.completed_before:
        selected = [r for r in rows if r["end_utc"] and clock(r["end_utc"]) < args.completed_before]
        counts["outside_terminal_cutoff"] = len(rows) - len(selected)
        rows = selected
    # These owner-reported allowance interruptions are distinct from the
    # logger closing the prior turn with a normal task_complete marker.
    last = {}
    for row in rows:
        key = row["assignment"]
        if key in {"007A.3A","007A.3B","007B.2","H001"} and row["attribution"] == "explicit_resume" and key in last:
            if last[key]["status"] == "completed":
                last[key]["status"] = "reported_interruption"
        last[key] = row
    summary = list(aggregate(rows))
    args.output.mkdir(parents=True, exist_ok=True)
    for name, data in (("attempts.csv",rows), ("assignments.csv",summary)):
        with (args.output/name).open("w", newline="", encoding="utf-8") as file:
            if data:
                writer = csv.DictWriter(file, fieldnames=data[0])
                writer.writeheader()
                writer.writerows(data)
    counts.update(attempts=len(rows), assignments=len(summary))
    coverage = dict(counts, completed_before=args.completed_before.isoformat() if args.completed_before else None)
    (args.output/"coverage.json").write_text(json.dumps(coverage, indent=2)+"\n", encoding="utf-8")
    print(json.dumps(counts, sort_keys=True))


if __name__ == "__main__":
    main()
