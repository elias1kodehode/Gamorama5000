# Kira 0.12.6 lifecycle correction experiment

This is an isolated candidate for external review. Gamorama5000's
approved registry dependency graph and production audio API remain
unchanged during the experiment.

## Why a patch

The packaged Kira 0.12.6 code returns finished sound objects through
an existing bounded ring. The application controller drains that ring
on resource insertion. Thus the sound's public state can be Stopped
and a track can report zero occupied slots while still retaining
sample references. Idle collection needs a way to consume the existing
ring independently of playback.

Desktop CpalBackend drop requests that the stream manager stop. The
upstream worker periodically checks that request. It does not report
when the stream or callback-held renderer has been destroyed.
A fixed delay gives no teardown guarantee during device operations.
The packaged public interfaces and upstream documentation reviewed
on 2026-12-02 did not expose a compatible released solution for both
contracts. An unrelated playback request and an engine-side delay
would reproduce those two lifecycle gaps.
[Kira 0.12.6](https://docs.rs/crate/kira/0.12.6) ·
[Desktop CPAL interface](https://docs.rs/kira/latest/kira/backend/cpal/struct.CpalBackend.html)

## Changes and ownership

- `backend/resources.rs` exposes an internal drain bounded by the
  number of returns visible at call entry. Destruction occurs at the
  caller, using the original ring.
- `track/main/handle.rs` and `track/sub/handle.rs` expose
  `collect_finished_sounds(&mut self) -> usize` for the main and ordinary
  child tracks. Sounds that finish during collection can be reclaimed
  by a subsequent call. Existing insertion, occupancy and capacity
  behavior is preserved. A spatial track API is outside this patch.
- `backend/cpal/desktop/stream_manager.rs` uses capacity-one standard
  library startup, stop and completion signals between the application
  and stream manager. The existing periodic device check can be
  interrupted by the stop signal. None of these signals runs in the
  real-time callback. Startup reports a disconnected worker rather
  than waiting forever when it exits without a result. A blocked OS
  startup operation can still block initialization.
- `backend/cpal/desktop/renderer_with_cpu_usage.rs` adds a lifetime
  witness declared after the actual renderer. Its last strong reference
  disappears only after the renderer has dropped. The application
  sees only a `Weak` reference.
- `backend/cpal/desktop.rs`, `backend/cpal.rs` and
  `backend/cpal/error.rs` expose the desktop shutdown status and
  startup worker errors. Ordinary Drop remains a nonblocking stop
  request. Shutdown before worker startup releases the selected device
  configuration and is idempotent.

A finished sound leaves the callback arena and enters the existing
return ring. Its arena slot can be reused at that point, while the ring
still owns the sound object. The application drain destroys returned
objects and releases their sample references. Active, paused, pending
and looping voices retain their references until their actual removal
or manager teardown. When several voices share an allocation, a
collection count alone cannot prove per-asset ownership. The later
engine implementation must check the protective allocation's actual
reference state before uncharging retired bytes.

For shutdown, the stop request wakes the stream manager. It exits its
loop, destroys its stream and teardown state, then sends the completion
report. CPAL 0.18.2 WASAPI stream Drop terminates and joins its audio
thread when called from this worker. Kira's existing renderer-return
channel returns the callback-owned renderer. The independent witness
covers any still-owned renderer. Recovery already in progress stays
within the same worker. The patch keeps the existing endpoint and
recovery policies. A worker panic unwinds its state and reports
`WorkerPanicked` once renderer release is confirmed. Existing panic-hook
diagnostics remain. An absent trustworthy report is `Unconfirmed`.
Other native platform teardown paths were not exercised.

## Application owner contract

The game stops new submissions before its first shutdown request.
Use `shutdown(Duration::ZERO)` from ordinary updates, or an explicit,
short timeout at a teardown boundary. The operation waits at most that
timeout for the report, then checks the renderer witness. It can
return Pending even after receiving a report if the witness is live.

```text
Running + protective samples
    -> request stop -> Closing owns manager, child handles and samples
    -> Pending or Unconfirmed -> keep Closing, poll, reject replacement
    -> Complete or WorkerPanicked -> drop child handles and manager
    -> observe owner-only sample references -> release protective samples
```

Pending is retryable and repeated confirmed requests are idempotent.
Child handles and the manager can still own application-side queue
endpoints after native shutdown, so release them before the
protective sample owner. A single app-owned Closing state is
charged against its existing resource budgets until confirmed. No
second manager is admitted while Closing exists. A failed startup
returns no public manager and has no submitted sounds to retire.
If the driver remains stuck, the game can continue silently while
retaining this state. A host application must retain or transfer
ownership and poll later. A stand-alone executable ending the entire
process can retain the bounded Closing state through process exit,
when the OS reclaims it. This path does not report confirmed shutdown
or promise callbacks complete before process termination. The probe's
Closing owner demonstrates timeout and collection. Production ownership
integration is a separate assignment.

## Provenance and licensing

The source for this candidate is the exact Kira 0.12.6 crates.io
archive with SHA-256
`92df3bfdb0c2f061c5899695d1c1c8616b427005970f4b7fb129f587435b4644`
and upstream revision `b0325713c2cf090f980b46246505509f838d48f5`.
The upstream MIT and Apache-2.0 texts are preserved here from that
revision. The upstream MIT notice attributes Andrew Minnich (2021).
The eight modified files are identified in the source patch. The
registry and original package are untouched. The probe and
reproduction script are separate from upstream code. A shipped patched
Kira would be identified as modified third-party Kira in the inventory.
The existing scoped MPL approvals, notices and exact archived sources
remain applicable to triple_buffer and the Symphonia family.
[Kira MIT license at the recorded revision](https://raw.githubusercontent.com/tesselode/kira/b0325713c2cf090f980b46246505509f838d48f5/LICENSE-MIT) ·
[Kira Apache-2.0 license at the recorded revision](https://raw.githubusercontent.com/tesselode/kira/b0325713c2cf090f980b46246505509f838d48f5/LICENSE-APACHE)

The isolated workspace uses a repository-relative Cargo patch for its
copied package. It retains all 299 package identities, dependency
edges and active features. Only the Kira source identifier changes
from the checksum-backed registry package to a local path. Production
does not apply this override. If adopted after review, keep the exact
original version, frozen patch and notices with a relative path to
the reviewed source. Replace it with a separately reviewed upstream
release when that release offers both contracts and passes the same
probe. No automatic build-time patcher is required.

## Reproduce on Windows

From the repository root, with the approved registry graph and
preserved evidence. Choose a fresh output directory under target.

```powershell
& evidence/010b2/audio-feasibility.exe
& evidence/010b2/audio-feasibility.exe native
python -B experiments/audio/kira-lifecycle/prepare.py --output target/kira-lifecycle-repro
$manifest = 'target/kira-lifecycle-repro/workspace/Cargo.toml'
cargo check --offline --locked --manifest-path $manifest --target-dir target -p gamorama5000-engine --features audio-files
cargo clippy --offline --locked --manifest-path $manifest --target-dir target -p gamorama5000-engine --features audio --example kira_lifecycle -- -D warnings
cargo build --offline --locked --manifest-path $manifest --target-dir target --release -p gamorama5000-engine --features audio --example kira_lifecycle
& target/release/examples/kira_lifecycle.exe mock
& target/release/examples/kira_lifecycle.exe native
```

The mock uses 48 kHz and 128-frame blocks. The native run uses the
default endpoint with a quiet original PCM loop. The intentional
destructor panic is a test of the report and the executable should
still exit successfully. There is no captured output or listening
observation. Kira's MockBackend discards its rendered frames. The
later output-behavior tests would need a separate headless frame
capture fixture.
