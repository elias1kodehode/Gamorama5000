"""Run identical release fixtures with the cold bounds cache disabled and enabled."""
import subprocess
from pathlib import Path
root=Path(__file__).resolve().parents[1]
out=root/"evidence/studio-004"
f=root/"crates/engine/src/physics/transaction.rs"
original=f.read_bytes()
reference=original.replace(b"let validation = self.check_clearance(&drafts, clearance, true);",
                           b"let validation = self.check_clearance(&drafts, clearance, false);")
assert reference!=original
def run(name,test):
    log=out/(name+".log")
    with log.open("wb") as stream:
        subprocess.run(["cargo","test","--locked","--offline","--release","-p","gamorama5000-sandbox","--features","text",test,
                        "--","--ignored","--nocapture"],cwd=root,stdout=stream,stderr=subprocess.STDOUT,check=True)
    print(name,flush=True)
    return [line for line in log.read_text(encoding="utf8").splitlines() if line.startswith("outcome,")]
try:
    f.write_bytes(reference)
    baseline=run("group-reference","studio_group_matrix")
finally:
    if f.read_bytes()!=reference:
        raise RuntimeError("Concurrent edit, check validation switch before continuing")
    f.write_bytes(original)
candidate=run("group-matrix","studio_group_matrix")
assert baseline==candidate and len(candidate)==60
print("60 matching outcomes, documents, selection counts, histories and feedback")
run("candidate-group","studio_release_workloads")
