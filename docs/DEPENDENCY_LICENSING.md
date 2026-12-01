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

## Initial inventory

[DEPENDENCY_INVENTORY.csv](DEPENDENCY_INVENTORY.csv) covers the 267
locked packages and the sandbox release target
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

Review the legacy expressions against the packaged terms and decide
whether to explicitly accept Unicode-3.0 before distribution. The
inventory retains the other nine legacy declarations even though they
are inactive in this Windows sandbox configuration. A permitted
alternative in e.g. an LLVM-exception or LGPL OR expression can be
selected without accepting that exception or LGPL alternative.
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

Reproduce from the workspace with Python 3.11+ and cached workspace
packages, including target-specific packages needed by unfiltered
metadata.

```powershell
python -B tools/audit_dependencies.py target/dependency-audit --inventory target/DEPENDENCY_INVENTORY.csv
```

The script validates the lock delta, optional feature behavior,
checksums and SPDX cases. This inventory records the 010B.1
resolution and may need a new baseline argument and scoped check
update after a future approved dependency change.
