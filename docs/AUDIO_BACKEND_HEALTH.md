# Proposed desktop audio health reporting

The laboratory is complete. Device health after successful initialization remains an open part of milestone 010. This proposal requires separate approval. The exact reviewed Kira 0.12.6 patch, CPAL 0.18.2 and the dependency graph remain the production baseline. [Patch and licensing provenance](DEPENDENCY_LICENSING.md#approved-audio-resolution-and-local-kira-patch)

## Findings from the approved source

| Question | What the current API establishes |
| --- | --- |
| Worker termination during ordinary updates | The Kira controller has a private completion receiver. The public diagnostic API cannot read or cache its outcome. Public `shutdown` sends a stop request, so probing it would terminate a healthy session. |
| Worker panic | The worker catches unwinding, releases its owned state and sends a typed exit outcome. Only a shutdown call can currently confirm `WorkerPanicked`, and it verifies the renderer witness first. |
| Stream running versus idle | `Idle` owns the renderer and `Running` owns a CPAL stream in the worker's private state. The CPAL `StreamTrait` provides play, pause and stream operations, with no Kira-accessible liveness query. Diagnostic and CPU sample queues reflect past observations. |
| Device restart | The worker handles CPAL `DeviceNotAvailable` and `StreamInvalidated` and may rebuild. It can remain idle when a replacement is unavailable or panic during an attempted restart. The same kind of original CPAL message can accompany different outcomes. No public event or state confirms restart success. |

The records are from vendored Kira and checksum-locked CPAL source. CPAL `src/error.rs` specifies invalidation and device unavailability. `src/host/wasapi/stream.rs` reports them for its Windows stream. A missing message can also mean that the backend has emitted none or that a bounded ring dropped one. Observed advancing playback positions establish that a voice was processed over that interval. They do not establish future liveness or physical output. [Kira desktop API](../third_party/kira-0.12.6/src/backend/cpal/desktop.rs) · [Kira worker implementation](../third_party/kira-0.12.6/src/backend/cpal/desktop/stream_manager.rs)

## Narrow proposal for external approval

Add one nonblocking native `CpalBackend::health(&mut self) -> StreamHealth` observation. A first proposed result is `Starting`, `Running`, `Idle`, `Restarting`, `Terminal(WorkerExit)`, or `Unconfirmed`. If necessary, expose release confirmation separately from terminal worker status. `Running` would mean a stream started successfully. It would still carry no promise about current speakers. `Idle` would mean an owned renderer with no active stream. `Restarting` would identify a replacement attempt and distinguish it from completed start. `Terminal` would require observing the worker's structured exit, with normal and panicked outcomes separate. `Unconfirmed` would cover a missing completion report.

Publish only a small state snapshot from the worker, using release/acquire or an equivalently bounded mechanism. Use the controller's completion receiver and a single cached outcome for both health and shutdown, so the first observer cannot consume the other's knowledge. Keep the existing renderer witness and the two ownership checks independent. Health must never send stop, block on the worker, take ownership of the renderer or start a replacement. CPAL callbacks need no new locks or unbounded reporting.

During confirmed inactive or terminal intervals, stop new native engine admissions and preserve existing sample accounting. Recoverable restart messages alone should not trigger terminal teardown or replays. After a terminal exit and renderer release are both confirmed, the engine can release backend ownership and invalidate old voices while retaining live assets for an explicitly chosen replacement. `Pending` and `Unconfirmed` must retain the native permit, child tracks and protective sample owners under the current shutdown contract.

First test a controlled worker with normal exit, panic, channel disconnection, an idle stream, stalled renderer destruction and successful/failed restart signals. Probe health repeatedly before and after shutdown, check that running-state polling never issues stop, and check that cached outcomes are shared without losing release confirmation. Add admission and retained-byte tests on the engine side. Then run a bounded Windows native disconnect/restart check. Preserve the current policy of separate approval and source provenance before any implementation.
