# Local research evidence

Use `evidence/<assignment-id>/` for durable raw measurements, assembly,
screenshots, validation logs, recovery records and archived reviews.
Git ignores this directory. Keep reproducible scripts, investigation
source and research conclusions in their tracked locations. Cargo builds,
temporary runs and reproduction outputs belong in `target/`.

H001 preserved 18 historical directories under their original names
and eight loose target-root research files under
`evidence/legacy-target-root/`. The fixed inventory lives at
`evidence/H001/inventory.json`. Each record maps a repo-relative source
to a destination relative to the archive root and records byte size
and SHA-256. It also lists the original directory structure, including
empty directories. The archive has its own H001 logs and prior review.
The migration excluded Cargo’s debug, release, target-specific build
and flycheck directories plus Cargo’s root metadata files.

## Verify and resume

From the repository root with Python 3.12 or later:

```powershell
python tools/preserve_evidence.py verify
python tools/preserve_evidence.py verify --originals
```

The first command reads the archive and inventory only. The second
also checks the retained target originals. If migration was interrupted,
rerun `python tools/preserve_evidence.py migrate` with the existing
inventory. Keep the source tree quiescent. The script verifies completed
copies, verifies new copies in a temporary sibling before publishing them,
and refuses to replace a conflicting destination. It uses the existing
inventory on resume. A hard interruption can leave a temporary file
outside the inventory. If one appears, inspect it separately after
verification. Use the script with a trusted inventory and local paths
you control.

Historical manifests retain their original paths. For a path that
starts at the old target tree, find its record in the H001 inventory.
Original commands in research reports document where runs took place.
Reproduction should read the archive and write new results to a fresh
temporary directory. Cargo library paths still point to Cargo’s outputs.

## Backup and restore

Git does not back up this archive. Copy the **entire** archive,
including H001, to a fresh directory on another drive while writers
are idle. For example, in PowerShell:

```powershell
$backup = 'E:\Gamorama5000-evidence'
if (Test-Path -LiteralPath $backup) { throw 'Choose a fresh backup directory' }
robocopy evidence $backup /E /COPY:DAT /R:2 /W:2
if ($LASTEXITCODE -ge 8) { throw 'Backup copy failed' }
python tools/preserve_evidence.py verify --archive $backup
if ($LASTEXITCODE) { throw 'Backup verification failed' }
```

The inventory covers the migrated files. Future assignments and H001
administrative artifacts are included in the copy, with integrity checks
using their own manifests where available. To recover from a backup,
verify it first. Copy it into a fresh `evidence/` directory in the
repository, or use `--archive` to check it in place. Preserve any
existing archive until the restored copy is verified. Keep the inventory
with the backup.

## Removing the duplicate originals later

H001 retained all originals. Only after explicit owner approval and
backup verification, stop writers and run `verify --originals` from the
repository root. Review the fixed inventory and remove only those listed
source files. Leave build outputs, unlisted files and directories alone.
The following checks the target boundary for every file before any
removal and uses literal, nonrecursive deletion:

```powershell
python tools/preserve_evidence.py verify --originals
if ($LASTEXITCODE) { throw 'Keep the originals until they verify' }
$inventory = Get-Content -Raw -LiteralPath 'evidence/H001/inventory.json' | ConvertFrom-Json
$prefix = (Resolve-Path -LiteralPath 'target').Path.TrimEnd('\') + '\'
$paths = foreach ($row in $inventory.files) {
    $path = (Resolve-Path -LiteralPath $row.source -ErrorAction Stop).Path
    if (!$path.StartsWith($prefix, [StringComparison]::OrdinalIgnoreCase) -or
        !(Test-Path -LiteralPath $path -PathType Leaf)) {
        throw "Unexpected source: $path"
    }
    $path
}
# After approval and with writers still stopped:
foreach ($path in $paths) { Remove-Item -LiteralPath $path -ErrorAction Stop }
```
