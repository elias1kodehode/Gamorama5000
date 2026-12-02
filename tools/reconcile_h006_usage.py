"""Reproduce the H006 accounting snapshot from local Codex root logs."""
import argparse
from collections import Counter, defaultdict
from decimal import Decimal
from hashlib import sha256
import json
import ntpath
import os
from pathlib import Path

from extract_codex_usage import FIELDS, TOKEN_FIELDS, aggregate, extract
from summarize_codex_usage import cost, read, summarize, write

OLD = Path("evidence/h004")
START = "2026-12-01T13:39:30.777000+00:00"
END = "2026-12-02T17:01:54.995000+00:00"
NEXT = "2026-12-02T19:25:22.477000+00:00"
MAPPINGS = {
    "01a235cd-8e01-7702-87d0-f9665b526124": ("010B.2", "", "owner-approved dependency continuation"),
    "01a236fb-7548-74a1-b366-1b3de459a79c": ("010C.1", "A", "backend feasibility and Stage A handoff"),
    "01a23787-d443-7972-ac59-1f01590a57b1": ("010C.1", "B", "explicit Stage B approval"),
    "01a2379f-f9fc-7b61-b5de-e77880b3ee08": ("H005", "", "attached audit brief and blocked preflight"),
    "01a237a1-11c7-7671-9c4b-d0eda98e43bd": ("H005", "", "continuation after baseline commit"),
}
ALLOWANCE = [
    ("H004", "", "low", 2, 0), ("010A.0", "", "high", 8, 1),
    ("010B.1", "", "high", 21, 4), ("010B.2", "", "high", 58, 9),
    ("010B.3", "", "high", 19, 3), ("010C", "", "high", 15, 2),
    ("010C.1", "A", "high", 16, 3), ("010C.1", "B", "high", 20, 3),
    ("H005", "", "high", 22, 3),
]
RATES = dict(uncached_input="2.00", cached_input="0.10", output="10.00")


def dump(path, obj):
    path.write_text(json.dumps(obj, indent=2, sort_keys=True) + "\n", encoding="utf-8")


def pseudonym(value):
    return sha256(("Gamorama5000 usage:" + value).encode()).hexdigest()[:24]


def text_rows(rows):
    return [{k: "" if v is None else str(v) for k, v in row.items()} for row in rows]


def totals(rows, fields=()):
    return [dict(r, **cost(r, RATES)) for r in summarize(text_rows(rows), fields)]


def scan(home, workspace):
    counts, rows, sources, touches = Counter(), {}, {}, defaultdict(set)

    def trace(path, turn, timestamp, before, after, reported):
        if "2026-12-01T13:39:30.777Z" <= timestamp <= "2026-12-02T17:01:54.995Z":
            touches[turn].add((timestamp, before, after, reported))

    for name in ("sessions", "archived_sessions"):
        files = sorted((home / name).rglob("*.jsonl"))
        counts[name + "_files"] = len(files)
        for path in files:
            for row in extract(path, workspace, counts, mappings={k: v[:2] for k, v in MAPPINGS.items()},
                               trace=trace, include_unassigned=True):
                if not row["start_utc"] or row["start_utc"] >= NEXT:
                    continue
                key = row["turn_id"]
                prior = rows.get(key)
                if prior and prior != row and prior["end_utc"] and row["end_utc"]:
                    raise ValueError(f"Conflicting terminal copies: {pseudonym(key)}")
                if not prior or (prior["status"] == "open" and row["end_utc"]):
                    rows[key], sources[key] = row, path
    return rows, sources, touches, counts


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--codex-home", type=Path, default=Path(os.getenv("CODEX_HOME") or Path.home()/".codex"))
    parser.add_argument("--out", type=Path, default=Path("evidence/h006"))
    args = parser.parse_args()
    out = args.out
    assert not out.resolve().is_relative_to(args.codex_home.resolve())
    out.mkdir(parents=True, exist_ok=True)
    old = read(OLD / "attempts.csv")
    baseline = totals(old)[0]
    assert tuple(baseline[k] for k in ("working_ms", *TOKEN_FIELDS)) == (
        41771400, 467824730, 462525696, 1711811, 417033, 469536541, 5299034)
    assert baseline["estimated_usd"] == Decimal("73.9687476")
    assert baseline["hypothetical_uncached_usd"] == Decimal("952.76757")
    rows, sources, touches, counts = scan(args.codex_home, ntpath.normcase(ntpath.normpath(str(Path.cwd()))))
    replayed = {row["turn_id"] for row in rows.values() if row["assignment"] and row["end_utc"]
                and row["end_utc"] < START}
    assert replayed == {row["turn_id"] for row in old}
    for previous in old:
        current = rows[previous["turn_id"]]
        assert all(str(current[k]) == previous[k] for k in (*TOKEN_FIELDS, "working_ms"))
    new = sorted((r for r in rows.values() if r["start_utc"] >= START and
                  (not r["end_utc"] or r["end_utc"] <= END)), key=lambda r: r["start_utc"])
    intervals = [(r["start_utc"], r["end_utc"]) for r in new if r["end_utc"]]
    assert all(left[1] <= right[0] for left, right in zip(intervals, intervals[1:]))
    assert set(MAPPINGS) <= {r["turn_id"] for r in new}
    combined = [{**r, **{k: int(r[k]) if r[k] else None for k in
                        ("working_ms", "recorded_ms", *TOKEN_FIELDS)}} for r in old]
    selected, unassigned, events, mapping, source_paths = [], [], [], [], set()
    for row in new:
        turn = row.pop("turn_id")
        path = sources[turn]
        source_paths.add(path)
        sid = pseudonym(path.name)
        row.update(turn_id=pseudonym(turn), session_id=sid)
        row["owner_reported_interruption"] = row["assignment"] == "010B.2" and row["start_utc"].startswith("2026-12-01")
        (selected if row["assignment"] else unassigned).append(row)
        if turn in MAPPINGS:
            mapping.append(dict(turn_id=row["turn_id"], assignment=row["assignment"], phase=row["phase"],
                                evidence=MAPPINGS[turn][2], confidence="reviewed local prompt context"))
        sightings = sorted(touches[turn])
        for at, before, after, last in sightings:
            events.append(dict(turn_id=row["turn_id"], session_id=sid, timestamp=at,
                               preceding=dict(zip(FIELDS, before)), cumulative=dict(zip(FIELDS, after)),
                               incremental=dict(zip(FIELDS, last))))
        expected = tuple(sum(after[i] - before[i] for _, before, after, _ in sightings) for i in range(len(FIELDS)))
        if sightings:
            assert expected == tuple(row[k] for k in FIELDS)
        if row["input_tokens"] is not None:
            i, c, o, r, t, u = (row[k] for k in TOKEN_FIELDS)
            assert 0 <= c <= i and 0 <= r <= o and t == i + o and u == i - c
    combined.extend({k: r[k] for k in old[0]} for r in selected)
    for index, row in enumerate(combined):
        if index < len(old):
            row["turn_id"] = pseudonym(row["turn_id"])
        row["milestone"] = "Housekeeping" if row["assignment"].startswith("H") else row["assignment"][:3]
        row["model"] = row["model"] or "unknown"
        row["reasoning"] = row["reasoning"] or "unknown"
    for r in selected:
        r["cache_percent"] = (100 * r["cached_input_tokens"] / r["input_tokens"]) if r["input_tokens"] else None
    write(out / "incremental-attempts.csv", selected)
    if unassigned:
        write(out / "unassigned-attempts.csv", unassigned)
    else:
        dump(out / "unassigned-attempts.json", [])
    write(out / "attempts.csv", combined)
    write(out / "assignment-mappings.csv", mapping)
    dump(out / "usage-events.json", events)
    for name, fields in (("totals", ()), ("milestones", ("milestone",)), ("models", ("model",)),
                         ("reasoning", ("reasoning",)), ("model-reasoning", ("model", "reasoning")),
                         ("costs", ("assignment", "phase"))):
        write(out / f"{name}.csv", totals(combined, fields))
    allowance = {(a, p): (e, h, w) for a, p, e, h, w in ALLOWANCE}
    existing = {(r["assignment"], ""): (r["expected_reasoning"], int(r["five_hour_pp"]), int(r["weekly_pp"]))
                for r in read(OLD / "allowance.csv")}
    existing.update(allowance)
    assignment_totals = {(r["assignment"], r["phase"]): r for r in totals(combined, ("assignment", "phase"))}
    assignments = []
    for row in aggregate(combined):
        key = (row["assignment"], row["phase"])
        effort, five, week = existing.get(key, ("", None, None))
        additions = {k: v for k, v in assignment_totals[key].items() if k not in row}
        assignments.append(dict(row, **additions, owner_reported_reasoning=effort, five_hour_pp=five, weekly_pp=week))
    write(out / "assignments.csv", assignments)
    write(out / "incremental-totals.csv", totals(selected))
    write(out / "allowance.csv", [dict(assignment=a, phase=p, expected_reasoning=e, five_hour_pp=h, weekly_pp=w)
                                  for a, p, e, h, w in ALLOWANCE])
    assert tuple(sum(r[idx] for r in ALLOWANCE) for idx in (3, 4)) == (181, 28)
    breakdown = {"ultra": [291, 46], "high": [775, 120], "medium": [16, 3],
                 "low": [25, 4], "unassigned": [2, 0]}
    assert [sum(row[i] for row in breakdown.values()) for i in range(2)] == [1109, 173]
    historic = json.loads((OLD / "allowance-summary.json").read_text())["cumulative_pp"]
    assert [historic[0] + 181, historic[1] + 28] == [1109, 173]
    dump(out / "allowance-summary.json", dict(previous_pp=historic, increment_pp=[181, 28],
        cumulative_pp=[1109, 173], owner_reported_effort_pp=breakdown, owner_reported_assignments=55,
        h005_start_percent=[64, 80], h005_end_percent=[42, 77], h006_start_percent=[100, 77],
        h006_weekly_reconfirmed=False, unknown_extra_010b2_pre_reset_pp=True))
    project = totals(combined)[0]
    for field in ("working_ms", *TOKEN_FIELDS):
        assert project[field] == baseline[field] + sum(r[field] or 0 for r in selected)
    assert project["estimated_usd"] == Decimal(20*project["uncached_input_tokens"] +
        project["cached_input_tokens"] + 100*project["output_tokens"])/10_000_000
    assert project["hypothetical_uncached_usd"] == Decimal(
        2*project["input_tokens"] + 10*project["output_tokens"])/1_000_000
    identities = []
    locators = {}
    for path in sorted(source_paths):
        prefix = b"".join(line for line in path.read_bytes().splitlines(keepends=True)
                          if json.loads(line)["timestamp"] <= "2026-12-02T17:01:54.995Z")
        identities.append(dict(session_id=pseudonym(path.name), prefix_sha256=sha256(prefix).hexdigest(),
                               prefix_bytes=len(prefix)))
        locators[pseudonym(path.name)] = path.relative_to(args.codex_home).as_posix()
    dump(out / "local-source-locators.json", locators)
    dump(out / "coverage.json", dict(h004_cutoff=START, h005_last_terminal_inclusive=END, h006_start=NEXT,
                                    scan_counts=dict(counts), assignment_ids=len({r["assignment"] for r in combined}),
                                    accounting_rows=len(assignments), new_assigned=len(selected),
                                    new_unassigned=len(unassigned), sources=identities,
                                    complete_replay_metric_match=True, owner_count=55))
    dump(out / "pricing.json", RATES)
    print("Baseline replay, per-event conservation, incremental consolidation, decimal pricing and allowance checks passed.")
    print(project)


if __name__ == "__main__":
    main()
