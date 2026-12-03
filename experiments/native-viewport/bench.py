"""Run the controlled production shared-texture comparison on Windows."""
import argparse
import csv
from pathlib import Path
import statistics
import subprocess

EXE = Path("target/release/gamorama5000-benchmark.exe").resolve()
METRICS = (
    "geometry_projection", "vertex_serialization", "queue_write_buffer_cpu",
    "render_command_encoding", "render_total_all_redraws", "surface_acquisition_all_redraws",
    "presentation_call_cpu",
)


def read_metrics(path):
    with path.open(newline="", encoding="utf-8-sig") as stream:
        return {row["metric"]: row for row in csv.DictReader(stream)}


def summarize(out):
    data = []
    for count in (100, 10_000):
        for path in ("legacy", "presented"):
            runs = [read_metrics(out / f"{path}-{count}-{rep}.csv") for rep in (1, 2, 3)]
            for run in runs:
                expected = {
                    "physical_viewport": "1280x720", "logical_viewport": "1280.00x720.00",
                    "scale_factor": "1", "present_mode": "Fifo", "seed": "12345",
                    "controlled_comparison_valid": "true", "presentations": "180",
                    "draw_calls": "180", "texture_bind_calls": "180", "sprite_workload": "shared",
                    "textured_vertices": str(count * 6 * 180),
                    "textured_vertex_bytes": str(count * 6 * 32 * 180),
                }
                assert all(run[k]["value"] == value for k, value in expected.items()), (path, count)
                assert ("presentation_path" in run) == (path == "presented")
            for metric in METRICS:
                means = [float(run[metric]["mean"]) for run in runs]
                p95 = [float(run[metric]["p95"]) for run in runs]
                data.append([count, path, metric, statistics.mean(means), min(means), max(means), max(p95)])
    with (out / "summary.csv").open("w", newline="", encoding="utf-8") as stream:
        writer = csv.writer(stream)
        writer.writerow(["count", "path", "stage", "mean_ms", "minimum_run_mean_ms", "maximum_run_mean_ms",
                         "highest_run_p95_ms"])
        writer.writerows(data)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("out", type=Path)
    out = parser.parse_args().out.resolve()
    out.mkdir(parents=True, exist_ok=False)
    for rep in (1, 2, 3):
        for count in (100, 10_000):
            paths = ("presented", "legacy") if rep == 2 else ("legacy", "presented")
            for path in paths:
                tag = out / f"{path}-{count}-{rep}"
                command = [str(EXE), "--mode", "window", "--sprites", "shared",
                           "--count", str(count), "--seed", "12345", "--warmup", "1", "--duration", "3",
                           "--csv", str(tag.with_suffix(".csv"))]
                if path == "presented":
                    command.append("--presented")
                with tag.with_suffix(".log").open("wb") as stream:
                    stream.write((" ".join(command) + "\n").encode())
                    stream.flush()
                    result = subprocess.run(command, stdout=stream, stderr=subprocess.STDOUT, timeout=15)
                    stream.write(f"\nexit={result.returncode}\n".encode())
                result.check_returncode()
    summarize(out)


if __name__ == "__main__":
    main()
