"""Run focused probes on a byte-for-byte snapshot of the audited paths."""
from hashlib import sha256
from pathlib import Path
import os
import shutil
import subprocess
import zipfile

REPO = Path(__file__).resolve().parents[2] if Path(__file__).parent.name == "review-001" else Path.cwd()
SOURCE = Path(__file__).resolve().parent
ARCHIVE = REPO / "evidence/REVIEW-001"
ORIGINAL = ARCHIVE / "GAMORAMA5000_ENGINE_REVIEW.zip"
SNAPSHOT = REPO / "target/REVIEW-001/snapshot"
LOGS = ARCHIVE / "verification"
EXPECTED_ZIP = "5b44f1175b8c0b9785c697d27be954813d282a2db22e6cb2bc6abea4f21dd0db"


def snapshot():
    assert sha256(ORIGINAL.read_bytes()).hexdigest() == EXPECTED_ZIP
    with zipfile.ZipFile(ORIGINAL) as archive:
        assert archive.testzip() is None
        raw = archive.read("GAMORAMA5000_ENGINE_REVIEW/evidence/tracked.sha256")
    reviewed = dict(row.split("  ", 1)[::-1] for row in raw.decode().splitlines())
    paths = subprocess.check_output(["git", "ls-files", "-z"], cwd=REPO).decode().split("\0")[:-1]
    assert set(paths) == set(reviewed)
    LOGS.mkdir(parents=True, exist_ok=True)
    SNAPSHOT.mkdir(parents=True)
    for relative in paths:
        data = (REPO / relative).read_bytes()
        signature = sha256(data).hexdigest()
        assert signature == reviewed[relative], relative
        destination = SNAPSHOT / relative
        destination.parent.mkdir(parents=True, exist_ok=True)
        destination.write_bytes(data)
    (LOGS / "source-state.txt").write_text(
        f"Review ZIP SHA-256 {EXPECTED_ZIP}; all entries passed CRC.\n"
        f"{len(paths)} tracked files match the archived manifest. REVIEW.md is ignored.\n"
        f"Git HEAD {subprocess.check_output(['git','rev-parse','HEAD'], cwd=REPO, text=True)}",
        encoding="utf8",
    )
    examples = SNAPSHOT / "sandbox/examples"
    examples.mkdir(exist_ok=True)
    studio_module = (SNAPSHOT / "sandbox/src/studio/mod.rs").read_text(encoding="utf8")
    start = studio_module.index("#[derive(Clone, Copy, Debug)]\nenum ToolMode {")
    end = studio_module.index("\n}", start) + 2
    tool_mode = studio_module[start:end]
    (examples / "adjudicate_studio.rs").write_text(
        (SOURCE / "studio.rs").read_text(encoding="utf8").replace("/* TOOL_MODE */", tool_mode),
        encoding="utf8",
    )
    shutil.copyfile(SOURCE / "close.rs", examples / "adjudicate_close.rs")


def run(name, *args):
    temp = SNAPSHOT / "test-tmp"
    temp.mkdir(exist_ok=True)
    env = dict(os.environ, CARGO_NET_OFFLINE="true", GIT_OPTIONAL_LOCKS="0",
               CARGO_TARGET_DIR=str(SNAPSHOT / "target"), TEMP=str(temp), TMP=str(temp),
               LOCALAPPDATA=str(temp), GAMORAMA_STUDIO_PREFS=str(temp / "studio.prefs"))
    command = ["cargo", *args]
    print(name, subprocess.list2cmdline(command), flush=True)
    result = subprocess.run(command, cwd=SNAPSHOT, env=env, stdout=subprocess.PIPE,
                            stderr=subprocess.STDOUT, timeout=240)
    output = result.stdout.decode("utf8", errors="replace")
    for original, masked in [(str(SNAPSHOT), "<snapshot>"), (os.environ.get("USERPROFILE"), "<profile>")]:
        if original:
            output = output.replace(original, masked)
    (LOGS / (name + ".txt")).write_text(
        subprocess.list2cmdline(command) + "\n" + output + f"\nexit={result.returncode}\n", encoding="utf8")
    print(name, "exit", result.returncode, flush=True)
    result.check_returncode()


if __name__ == "__main__":
    snapshot()
    run("studio-probe", "run", "--locked", "--offline", "-p", "gamorama5000-sandbox", "--features", "text",
        "--example", "adjudicate_studio")
    run("close-probe", "run", "--locked", "--offline", "-p", "gamorama5000-sandbox", "--features", "text",
        "--example", "adjudicate_close")
    run("default-test-list", "test", "--locked", "--offline", "--workspace", "--", "--list")
    run("studio-tests", "test", "--locked", "--offline", "-p", "gamorama5000-sandbox", "--features", "text", "studio::")
    run("pointer-tests", "test", "--locked", "--offline", "-p", "gamorama5000-engine", "--lib", "presentation::pointer::tests")
