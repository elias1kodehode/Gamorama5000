# Dependency licensing policy

Gamorama5000's independently authored engine and game code remain under
owner control. This policy grants no open-source license for them. It
governs selection and distribution review of third-party dependencies.

## Review policy

- Generally permitted runtime licenses are MIT, Apache-2.0,
  BSD-2-Clause, BSD-3-Clause, ISC and Zlib.
- Review MPL-2.0, LGPL variants, other copyleft, unknown or custom
  licenses, and unusual exceptions or additional terms before adoption.
- Avoid GPL and AGPL runtime dependencies unless the owner explicitly
  approves a compatible distribution strategy.
- Use Cargo metadata and the actual packaged license, copyright and
  notice files. Assess build scripts and host tools separately from
  runtime, and review development and target-specific code in the
  context in which it is used or redistributed.

In SPDX, an OR expression offers a choice. Choose and document one
permitted branch for each release as applicable. For AND, meet each
requirement in the chosen branch. WITH modifies a specific license.
Review the combined terms if considering that alternative. The
inventory lists the first fully permitted option when available, a
review candidate for a future distribution. A slash expression is a
legacy declaration here and remains flagged until verified against the
package's terms. Missing or custom metadata does not imply permission.
[SPDX expression grammar](https://spdx.github.io/spdx-spec/v2.3.1/SPDX-license-expressions/)

## Distribution records

Before distributing a target build, generate a matching third-party
notices bundle from the exact lockfile, features, package files and
distributed contents. Preserve applicable copyright, license,
attribution and disclaimer text. For Apache-2.0, account for applicable
NOTICE entries and changed-file notices. BSD-3-Clause also includes a
non-endorsement condition. Zlib includes source notice and altered-version
conditions. Review source-availability, relinking and corresponding
source obligations when a selected license can impose them. Inspect
bundled sources, shader tools, runtime binaries, copied code, and
redistributed build tools separately. The Cargo inventory is one input
to this review. It cannot establish what the linker included or prove
distribution compliance.
[Apache-2.0 text](https://www.apache.org/licenses/LICENSE-2.0) ·
[MIT text](https://opensource.org/license/mit) ·
[SPDX license list](https://spdx.org/licenses/)

Externally sourced art, sound, fonts and music require separate asset
provenance and license review. Record original creator or licensor,
source, license grant, required attribution, and redistribution or
modification terms before releasing third-party content.

## 010B.1 inventory baseline

The preserved 010B.1 inventory covers the 267 locked packages and the sandbox release target
`x86_64-pc-windows-msvc` with `asset-png` and the existing
`scene-json` engine feature. The tree with PNG reports 88 normal
packages with proc-macro edges excluded, including the two local
packages. The normal/build and host tree contains 104 packages.
The corresponding normal tree with PNG disabled has 80 packages.

The full resolved features/targets columns describe workspace metadata
under all features. Incoming edge kinds and predicates describe direct
edges. They do not establish end-to-end applicability on every target.
Windows status comes from the sandbox's target-specific Cargo trees.
A normal Windows row can also have a host/build use of the same
package. A package outside both Windows trees is marked inactive for
this configuration. A lock entry alone does not imply distribution.

The full inventory finds 250 records with a permitted alternative,
12 with legacy slash syntax, one requiring separate policy review and
four owner-controlled packages. No third-party record lacks a
declared expression. The existing Windows normal graph has three
flagged packages, all present before this assignment:

- `khronos-egl 6.0.0` declares `MIT/Apache-2.0`.
- `rustc-hash 1.1.0` declares `Apache-2.0/MIT`.
- `unicode-ident 1.0.27` declares
  `(MIT OR Apache-2.0) AND Unicode-3.0`. Unicode-3.0 remains required
  on either branch. It is a normal dependency via naga as well as
  appearing in the Rust macro ecosystem.

The 010B.2 review below resolves those flagged packages. The baseline
inventory retains the other nine legacy declarations even though they
were inactive in that Windows sandbox configuration. A permitted
alternative in e.g. an LLVM-exception or LGPL OR expression can be
selected without accepting that exception or LGPL alternative.
[Preserved 010B.1 inventory](../evidence/010b2/010b1-inventory.csv) ·
[Unicode license text](https://www.unicode.org/license.txt)

## Approved PNG resolution

The engine optionally depends on exact `png = 0.18.1`, with default
features disabled, via `asset-png`. The sandbox only forwards this
feature. Windows enables no PNG crate feature. Cargo added the
following nine lock records without removing or changing any prior
third-party version or checksum:

| Package | Version | Declared license | Windows normal |
| --- | --- | --- | --- |
| adler2 | 2.0.1 | 0BSD OR MIT OR Apache-2.0 | Yes |
| crc32fast | 1.5.6 | MIT OR Apache-2.0 | Yes |
| fdeflate | 0.3.7 | MIT OR Apache-2.0 | Yes |
| flate2 | 1.1.11 | MIT OR Apache-2.0 | Yes |
| miniz_oxide | 0.8.9 | MIT OR Zlib OR Apache-2.0 | Yes |
| miniz_oxide | 0.9.1 | MIT OR Zlib OR Apache-2.0 | Yes |
| png | 0.18.1 | MIT OR Apache-2.0 | Yes |
| simd-adler32 | 0.3.10 | MIT | Yes |
| zlib-rs | 0.6.9 | Zlib | No |

PNG requests miniz_oxide 0.8 directly. The resolved flate2 requests
0.9 on its default Rust backend. Cargo includes zlib-rs in workspace
resolution, and the Windows target-specific tree confirms it is
inactive. flate2's runtime-detection weak feature edge can forward
features to zlib-rs when that dependency is active. The PNG
`zlib-rs` feature is disabled. Existing bitflags and cfg-if are reused.
All nine new cached archive SHA-256 hashes match Cargo.lock. The
active dependency set built on rustc 1.100.1 on Windows. Declared
Rust versions, selected review alternatives and packaged notice
filenames are recorded in the inventory.

[PNG package metadata](https://docs.rs/crate/png/0.18.1) ·
[PNG features](https://docs.rs/crate/png/0.18.1/features)

## Approved audio resolution and local Kira patch

`audio` enables exact Kira 0.12.6 with `cpal` only. CPAL resolves to
0.18.2. `audio-files` also enables exact Symphonia 0.6.1 with `wav`,
`pcm`, `ogg` and `vorbis` only. Both direct dependencies disable their
default features. The sandbox forwards these features. Audio does not
enable PNG. The resulting graph adds 32 lock records to the 010B.1
baseline without changing any existing third-party version or checksum.
The production workspace substitutes one reviewed path source for the
registry Kira record, preserving all versions, dependency edges and active
features from the approved candidate. [Kira 0.12.6 package](https://docs.rs/crate/kira/0.12.6) ·
[Symphonia 0.6.1 package](https://docs.rs/crate/symphonia/0.6.1)

The local `third_party/kira-0.12.6` directory is modified third-party
source. It comes from registry package SHA-256
`92df3bfdb0c2f061c5899695d1c1c8616b427005970f4b7fb129f587435b4644`,
upstream revision `b0325713c2cf090f980b46246505509f838d48f5`. The
approved 010B.2 lifecycle patch (`5d176a3a1b44cf4902bed2102f1f5c68f8e8ea55c3d66cf8421fc1a6998744ea`)
changes native shutdown, resource collection and diagnostics. The
approved 010C.1 incremental health patch (`e56df008a936b042af545c1345beb59433c83b8bb204bedaa8b7c8f002c14445`)
adds nonblocking worker observations. The combined production patch
against the original package has SHA-256
`7cdb959c65251c6947a6393dce99c53b36a755a025092f3e393a60d1dcd3d0d3`
and changes nine Rust files. The vendor directory includes the MIT and Apache-2.0
notices from that revision. The inventory selects MIT for review.
Preserve upstream copyright, permission and disclaimer text and identify
the local modifications in release records. Archive the exact shipped
variant with its notices, source package, patch and lockfile. An upstream
replacement requires separate approval and equivalence verification.
[Lifecycle patch](../experiments/audio/kira-lifecycle/kira-0.12.6-lifecycle.patch) ·
[Incremental health patch](../experiments/audio/kira-health/kira-0.12.6-health-candidate.patch) ·
[Combined production patch](../experiments/audio/kira-health/kira-0.12.6-production.patch) ·
[Modified-file inventory and hashes](../evidence/010c1/stage-b/combined.txt) ·
[Lifecycle evidence](../evidence/010b2/lifecycle/handoff.md)

The audio adoption checkpoint recorded 299 lock records.
The Windows sandbox with PNG and audio files resolves 109 normal packages
with proc macros excluded and 126 across the normal/build tree. The
corresponding normal tree with optional PNG and audio disabled has 80.
At that checkpoint the resolved status counts were 269 permitted alternatives,
16 exact-version reviews, four first-party packages, one modified
third-party source and nine scoped exceptions.

### Exact legacy and Unicode review

The reviewed MIT terms and applicable notices cover the versions below.
The declaration strings remain visible in the inventory. For packages
missing packaged terms, the review records license text from the exact
upstream revision or version, including `plain`'s 0.2.3 release. Preserve
the selected MIT copyright, permission and disclaimer notices. This is
a package-specific review of terms, with no general slash-syntax rule.
[Source revisions, archive hashes and notice evidence](../evidence/010b2/package-license-review.csv)

| Declaration | Exact packages reviewed |
| --- | --- |
| `MIT/Apache-2.0` | `bitflags` 1.3.2, `coreaudio-rs` 0.14.2, `downcast-rs` 1.2.1, `foreign-types` 0.5.0, `foreign-types-macros` 0.2.4, `foreign-types-shared` 0.3.1, `khronos-egl` 6.0.0, `plain` 0.2.3, `scoped-tls` 1.0.1, `send_wrapper` 0.6.0, `version_check` 0.9.5 |
| `Apache-2.0/MIT` | `alsa` 0.11.0 and `rustc-hash` 1.1.0 |
| `Unlicense/MIT` | `same-file` 1.0.6 and `walkdir` 2.5.0 |

For `unicode-ident` 1.0.27, select `MIT AND Unicode-3.0`. Preserve the
packaged MIT and Unicode permission and copyright notices in copies or
associated documentation and observe the Unicode name-use condition.
The Unicode term remains required if a future release picks Apache-2.0.
[Unicode-3.0 terms](https://www.unicode.org/license.txt)

### Scoped MPL-2.0 source availability

The owner approved these eight Symphonia 0.6.1 packages under MPL-2.0.
`symphonia`, `symphonia-codec-pcm`, `symphonia-codec-vorbis`,
`symphonia-common`, `symphonia-core`, `symphonia-format-ogg`,
`symphonia-format-riff` and `symphonia-metadata`. The owner separately
approved `triple_buffer` 9.0.1 for Kira 0.12.6 under the same principles.
Every covered package is unmodified. The patched Kira files retain their
upstream licensing. This approval is limited to the listed versions.

Exact checksum-matched `.crate` source packages and license files are
preserved with their upstream revisions in `evidence/010b2/mpl-source/`
and `evidence/010b2/license-files/`. For a release that contains covered
executable code, publish or supply the exact corresponding covered source
in a companion bundle. Identify its location and how recipients can obtain
it in release notices. Include the applicable MPL license, copyright and
attribution notices and preserve source notices. If covered files are
later modified, preserve the modifications and distribute their covered
source under the applicable terms. Keep independently authored Gamorama5000
and gameplay files under owner-controlled licensing. Check the final target,
features, shipped executable and notices against the actual release contents.
[Source manifest with checksums and revisions](../evidence/010b2/mpl-covered-source.csv) ·
[Mozilla MPL 2.0 text, sections 3.1–3.4](https://www.mozilla.org/en-US/MPL/2.0/)

### Reproduction

Run from the workspace with Python 3.12+ and cached workspace packages,
including target-specific packages needed by unfiltered metadata. Restore
the local 010B.2 evidence archives from the project evidence backup if
needed. [Evidence backup and verification](EVIDENCE.md)

```powershell
python -B experiments/audio/kira-health/combine.py
python -B tools/audit_dependencies.py target/dependency-audit --inventory target/DEPENDENCY_INVENTORY.csv
```

The script preserves 010B.1's historical checks against the retained
revision and current PNG-only feature tree. It validates both sets of
archive hashes, package-specific licensing, the original audio graph,
the adopted path source and optional feature boundaries. It replays
the two approved patches in order and applies the combined patch to a
separate copy of the same archive. It compares both trees to production
while preserving exact patch hashes outside the temporary checkouts.
A future approved graph change may require a scoped inventory update.

## 011D.2A.2 text dependencies

The [current inventory](DEPENDENCY_INVENTORY.csv) lists 305 records.
The additions enable only the optional engine `text` feature. Select
MIT for Font Types 0.11.3, Read Fonts 0.39.2, Skrifa 0.42.1,
Swash 0.2.10, Yazi 0.2.1 and Zeno 0.3.3, and preserve their applicable
copyright and license files. The existing pins and the text-disabled
Windows graph are unchanged. The inventory's Windows mode columns
still describe the sandbox. The audit also emits engine-only Windows
trees with and without `text`, and a six-package text inventory.

Swash 0.2.10, upstream revision
`7773843df0d63cd468db61a29c152b5e7a99d4ab`, embeds character property
tables derived from Unicode 13.0.0. The owner approved a production
exception for these exact tables and package identity. The Swash
software notice and Unicode data terms both apply. Retain the
applicable notices in copies or associated documentation and observe
the copyright holder's name-use restrictions. This exception does
not extend to other versions, packages or the general permitted list.

Unicode-DFS-2016 is the release-era reference for the UCD data.
Unicode License v3 is the current reference to preserve with the Swash
software notice, in line with the reviewed Unicode guidance. The
embedded data version is identified in the package. The precise
historical generator inputs and file-by-file applicable notices could
not be reconstructed in 011D.2A.1. Keep both Unicode texts and the
provenance record with release notices that cover this package.
[Production notices](licenses/swash-0.2.10/) ·
[Isolated provenance and historical uncertainty](../evidence/011d2a1/license-checkpoint.md) ·
[Production approval](../evidence/011d2a2/owner-approval.md)

The exact Noto Sans Regular asset uses its original SIL OFL-1.1 terms
and paired copyright notice. It is separately approved and does not
change the software dependency license policy.
[Font fixture and notice](TEXT_CORE.md#font-admission)

### Grapheme segmentation for retained text editing

The owner approved the existing locked unicode-segmentation 1.13.3 as a direct optional engine dependency. The engine's `text` feature enables it with default features disabled. On Windows, Winit may independently select the same package even when engine text is disabled. The STUDIO-002 feature graphs record both paths. The package declares MIT OR Apache-2.0. The inventory selects MIT. Retain the packaged copyright and permission notice with the distribution. Both upstream license alternatives are retained for review. [Packaged notices](licenses/unicode-segmentation-1.13.3/)

### STUDIO-004 Windows dialogs

The owner approved only the Windows dialog use of the existing windows-sys 0.52.0 dependency, enabling Win32_System_Com and Win32_UI_Controls_Dialogs directly. Cargo.lock and the package identity are unchanged. The inventory's permitted option remains MIT. Retain the package copyright and license text for distribution. No Rust dialog wrapper or new binary is bundled. Windows supplies Comdlg32, Shell32 and Ole32. See [safety and ownership](STUDIO_004.md#windows-dialog-safety).

The historical inventory predates some native input features. Use the current evidence/studio-004/windows-default.txt and windows-text.txt for the resolved Windows normal graphs of this review. COM already appears through feature unification in the older graph. The inventory alone is insufficient to enumerate the current feature flags.
