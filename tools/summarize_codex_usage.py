"""Summarize extracted root usage and apply explicitly configured model rates."""
import argparse
import csv
import json
from collections import defaultdict
from decimal import Decimal
from pathlib import Path

from extract_codex_usage import TOKEN_FIELDS


def read(path):
    with path.open(encoding="utf-8", newline="") as file:
        return list(csv.DictReader(file))


def summarize(rows, fields):
    groups = defaultdict(list)
    for row in rows:
        groups[tuple(row[field] for field in fields)].append(row)
    for key, group in sorted(groups.items()):
        result = dict(zip(fields, key, strict=True))
        result.update(attempts=len(group), token_attempts=sum(bool(r["total_tokens"]) for r in group),
                      duration_attempts=sum(bool(r["working_ms"]) for r in group))
        for field in ("working_ms", "recorded_ms", *TOKEN_FIELDS):
            values = [int(r[field]) for r in group if r[field]]
            result[field] = sum(values) if values else None
        total = result["input_tokens"]
        result["cache_percent"] = 100 * result["cached_input_tokens"] / total if total else None
        yield result


def cost(row, rates):
    if rates is None or row["input_tokens"] is None:
        return dict(estimated_usd=None, hypothetical_uncached_usd=None, caching_savings_usd=None)
    uncached, cached, output = (Decimal(rates[key]) for key in ("uncached_input", "cached_input", "output"))
    before = (row["input_tokens"] * uncached + row["output_tokens"] * output) / 1_000_000
    savings = row["cached_input_tokens"] * (uncached - cached) / 1_000_000
    return dict(estimated_usd=before-savings, hypothetical_uncached_usd=before, caching_savings_usd=savings)


def write(path, rows):
    with path.open("w", encoding="utf-8", newline="") as file:
        writer = csv.DictWriter(file, fieldnames=list(rows[0]))
        writer.writeheader()
        writer.writerows(rows)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    parser.add_argument("--pricing", type=Path, required=True)
    args = parser.parse_args()
    rows = read(args.directory / "attempts.csv")
    rates = json.loads(args.pricing.read_text(encoding="utf-8"))["models"]
    assert len({r["turn_id"] for r in rows}) == len(rows)
    for row in rows:
        if row["total_tokens"]:
            i, c, o, reasoning, total, uncached = (int(row[k]) for k in TOKEN_FIELDS)
            assert 0 <= c <= i and 0 <= reasoning <= o and total == i + o and uncached == i - c
    included = [r for r in rows if r["assignment"]]
    for name, fields in (("milestones", ("assignment",)), ("reasoning", ("reasoning",)),
                         ("models", ("model",)), ("totals", ())):
        write(args.directory / f"{name}.csv", list(summarize(included, fields)))
    estimates = []
    for scope, fields in (("model", ("model",)), ("assignment", ("assignment", "phase", "model"))):
        for row in summarize(included, fields):
            estimates.append(dict(scope=scope, assignment=row.get("assignment", ""), phase=row.get("phase", ""),
                                  model=row["model"], token_attempts=row["token_attempts"],
                                  input_tokens=row["input_tokens"], cached_input_tokens=row["cached_input_tokens"],
                                  uncached_input_tokens=row["uncached_input_tokens"], output_tokens=row["output_tokens"],
                                  **cost(row, rates.get(row["model"]))))
    write(args.directory / "costs.csv", estimates)


if __name__ == "__main__":
    main()
