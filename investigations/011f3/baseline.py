"""Re-execute the approved 011F.1 binaries and verify every baseline digest."""

import hashlib
import json
from pathlib import Path
import re
import subprocess

ROOT = Path("evidence/011f3")


def main():
    ledger = []
    for folder in ("headless", "headless-long"):
        prior = Path("evidence/011f1", folder)
        approved = json.loads((prior / "runs.json").read_bytes())
        for name, expected in approved["binaries_sha256"].items():
            actual = Path(f"target/011f1/matrix-{name}.exe")
            assert hashlib.sha256(actual.read_bytes()).hexdigest() == expected
        for case in approved["cases"]:
            fixture = case["fixture"]
            if fixture.startswith(("cold", "failure-control")):
                continue
            if "previous" in fixture:
                name = "previous"
            elif "public" in fixture:
                name = "public"
            else:
                name = "current"
            binary = Path(f"target/011f1/matrix-{name}.exe")
            command = [str(binary), str(case["hz"]), str(case["restitution"]),
                       str(case["seconds"]), case["admission"], str(case["history"]).lower(),
                       "true", "-"]
            passed = subprocess.run(command, check=True, stdout=subprocess.PIPE, text=True)
            found = re.search(r"\bdigest=([0-9a-f]+)", passed.stdout).group(1)
            assert found == case["digest"], (case, found)
            ledger.append({"approved_log": (prior / case["log"]).as_posix(),
                           "command": command, "digest": found, "exit": passed.returncode,
                           "stdout": passed.stdout})
    path = ROOT / "phase-a-replay.json"
    with path.open("x", encoding="utf-8") as f:
        json.dump(ledger, f, indent=2)
        f.write("\n")
    print(f"{len(ledger)} baseline runs reproduced their authoritative digests.")


if __name__ == "__main__":
    main()
