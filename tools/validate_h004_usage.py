"""Validate the H004 snapshot and generate its incremental accounting tables."""
import argparse
import csv
import hashlib
import json
from datetime import timedelta
from pathlib import Path
from zipfile import ZipFile

from extract_codex_usage import TOKEN_FIELDS, aggregate, clock
from summarize_codex_usage import cost, read, summarize, write

CUTOFF = "2026-12-01T13:39:30.777Z"
ALLOWANCE = (
    ("H003", "low", 3, 1),
    ("009B.3A", "high", 18, 2),
    ("009B.3B.1", "high", 22, 4),
    ("009B.3B.2", "high", 30, 4),
    ("009C", "high", 29, 5),
)
PHYSICS = (
    ("Research", ("009A",), 168, 26),
    ("Core production", ("009B.1", "009B.2"), 84, 13),
    ("Runtime integration", ("009B.3",), 70, 10),
    ("Laboratory", ("009C",), 29, 5),
)


def index(rows, *keys):
    indexed = {tuple(row[key] for key in keys): row for row in rows}
    assert len(indexed) == len(rows)
    return indexed


def preserve_history(previous, current, *keys):
    old, new = index(previous, *keys), index(current, *keys)
    differences = [key for key, row in old.items() if new.get(key) != row]
    assert not differences, f"Changed or missing historical records: {differences}"
    return [row for key, row in new.items() if key not in old]


def metrics(rows, rates):
    result, = summarize(rows, ())
    estimates = [
        cost(row, rates.get(row["model"])) for row in summarize(rows, ("model",))
    ]
    for key in ("estimated_usd", "hypothetical_uncached_usd", "caching_savings_usd"):
        priced = [row[key] for row in estimates if row[key] is not None]
        result[key] = sum(priced) if priced else None
    result["unpriced_attempts"] = sum(row["model"] not in rates for row in rows)
    result["assignments"] = len({row["assignment"] for row in rows})
    return result


def table(rows, fields):
    lines = ["| " + " | ".join(label for _, label in fields) + " |",
             "| " + " | ".join("---" for _ in fields) + " |"]
    for row in rows:
        lines.append("| " + " | ".join(
            f"{row[key]:,}" if isinstance(row[key], int)
            else f"{row[key]:.7f}" if key.endswith(("_usd", "_percent")) and row[key] is not None
            else str(row[key]) for key, _ in fields
        ) + " |")
    return "\n".join(lines)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("--historical-hashes", type=Path, required=True)
    args = parser.parse_args()
    output = args.output
    for line in args.historical_hashes.read_text().splitlines():
        digest, path = line.split("  ", 1)
        assert hashlib.sha256(Path(path).read_bytes()).hexdigest() == digest, path
    with ZipFile("evidence/h003.zip") as archive:
        members = [name for name in archive.namelist() if not name.endswith("/")]
        assert set(members) == {f"h003/{path.name}" for path in Path("evidence/h003").iterdir()}
        for name in members:
            assert archive.read(name) == (Path("evidence") / name).read_bytes(), name

    attempts = read(output / "attempts.csv")
    old = read(Path("evidence/h003/attempts.csv"))
    incremental = preserve_history(old, attempts, "turn_id")
    phases = read(output / "assignments.csv")
    preserve_history(read(Path("evidence/h003/assignments.csv")), phases, "assignment", "phase")
    historical_costs = [row for row in read(Path("evidence/h003/costs.csv"))
                        if row["scope"] == "assignment"]
    preserve_history(historical_costs, [
        row for row in read(output / "costs.csv") if row["scope"] == "assignment"
    ], "assignment", "phase", "model")
    assert {row["assignment"] for row in incremental} == {row[0] for row in ALLOWANCE}
    assert len(incremental) == 5 and all(row["status"] == "completed" for row in incremental)
    assert len(old) == 49 and len(phases) == 48
    for row in attempts:
        start, end = clock(row["start_utc"]), clock(row["end_utc"])
        assert start <= end < clock(CUTOFF)
        assert int(row["timestamp_ms"]) == (end - start) // timedelta(milliseconds=1)
        assert int(row["working_ms"]) == int(row["recorded_ms"]) >= 0
        assert row["duration_source"] == "recorded" and row["token_coverage"] == "observed"
    typed = [
        {key: int(value) if key in (*TOKEN_FIELDS, "working_ms") else value
         for key, value in row.items()} for row in attempts
    ]
    assert [{key: "" if value is None else str(value) for key, value in row.items()}
            for row in aggregate(typed)] == phases
    coverage = json.loads((output / "coverage.json").read_text())
    assert clock(coverage["completed_before"]) == clock(CUTOFF)
    assert not any(row["assignment"] == "H004" for row in attempts)
    for row in attempts:
        i, c, o, r, total, uncached = (int(row[key]) for key in TOKEN_FIELDS)
        assert 0 <= c <= i and 0 <= r <= o and total == i + o and uncached == i - c
    rates = json.loads((output / "pricing.json").read_text())["models"]
    totals = [dict(scope=scope, **metrics(rows, rates)) for scope, rows in
              (("H003 snapshot", old), ("Increment", incremental), ("Cumulative", attempts))]
    first, added, cumulative = totals
    for key in ("working_ms", *TOKEN_FIELDS, "estimated_usd",
                "hypothetical_uncached_usd", "caching_savings_usd"):
        assert first[key] + added[key] == cumulative[key]
    for name, fields in (("totals", ()), ("milestones", ("assignment",)),
                         ("reasoning", ("reasoning",)), ("models", ("model",))):
        expected = [{key: str(value) if value is not None else "" for key, value in row.items()}
                    for row in summarize(attempts, fields)]
        assert expected == read(output / f"{name}.csv"), name
    assert tuple(first[key] for key in ("working_ms", *TOKEN_FIELDS)) == (
        36822914, 415502755, 410739456, 1528226, 388758, 417030981, 4763299)
    assert str(first["estimated_usd"]) == "65.8828036"
    assert str(first["hypothetical_uncached_usd"]) == "846.28777"
    assert str(first["caching_savings_usd"]) == "780.4049664"
    write(output / "incremental-attempts.csv", incremental)
    write(output / "incremental-totals.csv", totals)
    allowance = [dict(assignment=a, expected_reasoning=r, five_hour_pp=f, weekly_pp=w)
                 for a, r, f, w in ALLOWANCE]
    write(output / "allowance.csv", allowance)
    assert (sum(row[2] for row in ALLOWANCE), sum(row[3] for row in ALLOWANCE)) == (102, 16)
    allowance_summary = dict(previous_pp=[826, 129], increment_pp=[102, 16],
                             cumulative_pp=[928, 145], remaining_percent=[100, 15],
                             owner_reported_assignments=47,
                             order=["five_hour", "weekly"])
    (output / "allowance-summary.json").write_text(json.dumps(allowance_summary, indent=2) + "\n")
    physics = [dict(group=name, **metrics([row for row in attempts
                   if row["assignment"].startswith(prefixes)], rates),
                   five_hour_pp=f, weekly_pp=w) for name, prefixes, f, w in PHYSICS]
    physics.append(dict(group="Milestone 009", **metrics([row for row in attempts
                        if row["assignment"].startswith("009")], rates),
                        five_hour_pp=351, weekly_pp=54))
    for key in ("assignments", "attempts", "working_ms", *TOKEN_FIELDS, "estimated_usd",
                "five_hour_pp", "weekly_pp"):
        assert sum(row[key] for row in physics[:-1]) == physics[-1][key], key
    write(output / "physics.csv", physics)
    shares = {key: str(100 * physics[-1][key] / cumulative[key])
              for key in ("working_ms", "total_tokens", "estimated_usd")}
    (output / "physics-shares.json").write_text(json.dumps(shares, indent=2) + "\n")
    rollup_fields = (("attempts", "Attempts"), ("working_ms", "Working ms"),
                     ("total_tokens", "Total tokens"), ("reasoning_output_tokens", "Reasoning tokens"))
    output.joinpath("tables.md").write_text("\n\n".join((
        "## Newly recovered turns",
        table([{**r, **{k: int(r[k]) for k in ("working_ms", "total_tokens", "reasoning_output_tokens")},
                "attempts": 1} for r in incremental],
              (("assignment", "Assignment"), ("reasoning", "Reasoning"), *rollup_fields)),
        "## Usage and reference costs",
        table(totals, (("scope", "Scope"), *rollup_fields, ("input_tokens", "Input"),
                       ("cached_input_tokens", "Cached"), ("uncached_input_tokens", "Uncached"),
                       ("output_tokens", "Output"), ("cache_percent", "Input cached %"))),
        table(totals, (("scope", "Scope"), ("estimated_usd", "Standard USD"),
                       ("hypothetical_uncached_usd", "All input uncached USD"),
                       ("caching_savings_usd", "Savings USD"))),
        "## Physics milestone",
        table(physics, (("group", "Group"), ("assignments", "Assignments"), *rollup_fields,
                        ("estimated_usd", "Standard USD"), ("five_hour_pp", "Five-hour pp"),
                        ("weekly_pp", "Weekly pp"))),
        "## Reasoning and model",
        table(read(output / "reasoning.csv"), (("reasoning", "Reasoning"), *rollup_fields)),
        table(read(output / "models.csv"), (("model", "Model"), *rollup_fields)),
        "## Owner-reported increment",
        table(allowance, (("assignment", "Assignment"), ("expected_reasoning", "Expected reasoning"),
                         ("five_hour_pp", "Five-hour pp"), ("weekly_pp", "Weekly pp"))),
    )) + "\n", encoding="utf-8")
    print("Validated 49 historical attempts, 43 historical phases and five new completed turns.")
    print("Historical hashes and sealed H003 archive match. Accounting rollups reconcile.")
    print("Physics shares (%):", shares)


if __name__ == "__main__":
    main()
