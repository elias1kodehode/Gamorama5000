"""Validate and package the completed adjudication from the repository root."""
from hashlib import sha256
from pathlib import Path
import os
import re
import subprocess
import zipfile

REPO = Path(__file__).resolve().parents[2]
REPORTS = Path(__file__).resolve().parent
EVIDENCE = REPO / "evidence/REVIEW-001"
VERIFICATION = EVIDENCE / "verification"
ORIGINAL = EVIDENCE / "GAMORAMA5000_ENGINE_REVIEW.zip"
OUTPUT = EVIDENCE / "GAMORAMA5000_REVIEW_001.zip"
PROTOCOL = "GAMORAMA5000_REVIEW_PROTOCOL.md"
os.environ["GIT_OPTIONAL_LOCKS"] = "0"


def git(*args):
    return subprocess.check_output(["git", *args], cwd=REPO)


def digest(path):
    return sha256(path.read_bytes()).hexdigest()


def main():
    with zipfile.ZipFile(ORIGINAL) as archive:
        assert archive.testzip() is None
        manifest = archive.read("GAMORAMA5000_ENGINE_REVIEW/evidence/tracked.sha256").decode()
    tracked = git("ls-files", "-z").decode().split("\0")[:-1]
    expected = dict(row.split("  ", 1)[::-1] for row in manifest.splitlines())
    assert set(tracked) == set(expected)
    snapshot = REPO / "target/REVIEW-001/snapshot"
    for name in tracked:
        assert digest(REPO / name) == expected[name], name
        assert digest(snapshot / name) == expected[name], name
    assert git("rev-parse", "HEAD").decode().strip() == "2e59e9f5345727af73eb460e7342d70d5a5c6d02"
    assert not git("diff", "--check") and not git("diff", "--name-only") and not git("diff", "--cached", "--name-only")
    status = git("status", "--porcelain=v1", "--untracked-files=all").decode()
    assert all(line == "?? " + PROTOCOL or line.startswith("?? investigations/review-001/")
               for line in status.splitlines())
    assert (REPO / PROTOCOL).is_file()
    assert digest(REPO / PROTOCOL) == "9c7f2ec7e363bc41c11ea7cdb2203bdd5a4f5dea86ad0b607b4b5c39f7db854a"
    (VERIFICATION / "integrity.txt").write_text(
        f"HEAD unchanged. All {len(tracked)} tracked files match the source review manifest in checkout and snapshot.\n"
        "REVIEW.md is ignored and absent from the tracked manifest. The initial source-state log undercounted by one.\n"
        f"Protocol SHA-256 unchanged. No staged or unstaged tracked changes.\n\n{status}",
        encoding="utf8",
    )

    adjudication = (REPORTS / "REVIEW_ADJUDICATION.md").read_text(encoding="utf8")
    dispositions = re.findall(r"^\| (G5K-\d{3}) \| (ACCEPTED|NEEDS_VERIFICATION|DISPUTED|DEFERRED|REJECTED) \|",
                              adjudication, re.MULTILINE)
    assert dispositions == [(f"G5K-{i:03}", "DEFERRED" if i == 6 else "ACCEPTED") for i in range(1, 8)]
    plan = (REPORTS / "IMPLEMENTATION_PLAN.md").read_text(encoding="utf8")
    assert set(re.findall(r"G5K-\d{3}", plan)) == {finding for finding, _ in dispositions}
    logs = ("close-probe", "studio-probe", "default-test-list", "studio-tests", "pointer-tests")
    for log in logs:
        assert (VERIFICATION / (log + ".txt")).read_text(encoding="utf8").strip().endswith("exit=0")
    assert not re.search(r"^studio::.*: test$", (VERIFICATION / "default-test-list.txt").read_text(encoding="utf8"), re.M)
    assert "28 passed; 0 failed; 4 ignored" in (VERIFICATION / "studio-tests.txt").read_text(encoding="utf8")
    assert "9 passed; 0 failed; 0 ignored" in (VERIFICATION / "pointer-tests.txt").read_text(encoding="utf8")

    members = {p.name: p for p in REPORTS.iterdir() if p.is_file()}
    members.update({f"evidence/{p.name}": p for p in VERIFICATION.iterdir() if p.is_file()})
    members["evidence/git-before.txt"] = EVIDENCE / "git-before.txt"
    review_notes = (REPO / "REVIEW.md").read_text(encoding="utf-8-sig")
    progress = "## REVIEW-001 / A" + review_notes.split("## REVIEW-001 / A", 1)[1]
    progress_path = EVIDENCE / "progress.md"
    progress_path.write_text(progress, encoding="utf8")
    members["evidence/progress.md"] = progress_path
    for label, target in re.findall(r"\[([^\]]+)\]\(([^)]+)\)", adjudication):
        path = target.split("#", 1)[0]
        if path.startswith("../../"):
            assert (REPORTS / path).is_file(), label
        else:
            assert path in members, (label, path)

    with zipfile.ZipFile(OUTPUT, "x", compression=zipfile.ZIP_DEFLATED) as archive:
        for relative, path in sorted(members.items()):
            archive.write(path, arcname=relative)
    with zipfile.ZipFile(OUTPUT) as archive:
        assert sorted(archive.namelist()) == sorted(members)
        assert archive.testzip() is None
        for relative, path in members.items():
            assert archive.read(relative) == path.read_bytes(), relative
    print(f"Validated seven dispositions, five executed command logs, {len(tracked)} tracked hashes and {len(members)} ZIP entries.")
    print(OUTPUT)
    print(digest(OUTPUT))


if __name__ == "__main__":
    main()
