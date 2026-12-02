# Native audio availability and terminal handling

010C.1 adopts the reviewed Kira desktop health extension and the corresponding production admission and teardown policy. `AudioStatus::Native` records that a native session initialized. Use the engine-owned `AudioSystem::native_health()` snapshot for observed availability and teardown. The getter returns `None` for disabled audio and preserves the last native snapshot after teardown. `AudioSystem::poll()` refreshes it and performs maintenance. A new playback attempt refreshes native health before submission. [Audio API](AUDIO.md) · [Audio laboratory](AUDIO_LAB.md) · [Prior proposal](../evidence/010c1/stage-b/previous-health-proposal.md)

## Observed states

| `NativeAudioState` | Meaning |
| --- | --- |
| `Starting` | Backend is prepared or starting a stream. Engine native startup is synchronous and can block in the OS. |
| `Running` | Kira successfully installed a stream. This describes a worker observation. |
| `Restarting` | Kira has started its existing endpoint replacement attempt. |
| `Idle` | Kira retains its renderer without an installed stream, for example when no replacement was available. |
| `Stopping` | Worker cleanup is in progress after exit or unwinding. |
| `Stopped` | Kira delivered a typed normal worker completion. |
| `WorkerPanicked` | Kira delivered a typed panicked worker completion. |
| `Unconfirmed` | Completion channel disconnected without a trustworthy report. |
| `Inactive` | The backend has no installed worker to observe. Ordinary successfully initialized engine sessions start with an installed worker. |

`renderer_released` separately exposes `Some(false)` for a live installed witness, `Some(true)` for an expired witness, or `None` when the installed-worker witness is unavailable. `teardown` reports a separate attempt and is `None` before one is made. `Pending` and `Unconfirmed` remain non-releasing. Only `Complete` and `WorkerPanicked` returned by Kira shutdown confirm both completion and release. A `WorkerPanicked` phase alone is worker evidence and can coexist with a still-live renderer.

The worker publishes phases through a release/acquire atomic byte. Kira uses a nonblocking completion receive on the app side and shares the cached typed result with explicit shutdown. Publication, completion and renderer ownership are separate observations, so a snapshot can be stale immediately. `Running` cannot establish physical output, connectivity, timing guarantees, or future processing. Error diagnostics describe reported events. They cannot classify terminal failure or prove health by their absence. [Approved health delta](../experiments/audio/kira-health/kira-0.12.6-health-candidate.patch) · [Stage A findings](../evidence/010c1/stage-a-review.md)

## Playback and recovery policy

Native admission requires a fresh `Running` observation, an unexpired initialized renderer witness, and no teardown attempt. Every other observed state rejects a new native submission with `AudioError::Unavailable` for a valid request. Existing parameter, handle and capacity checks still apply. Disabled output rejects submissions. An intentional silent positional one-shot still validates its sound handle and returns `Ok(None)`, as it never needs a backend submission.

A backend transition can occur between the observation and enqueue. Success acknowledges admission. There is no engine retry or replay queue. During a temporary unavailable observation the current owner retains its backend, voices, assets, retired charges and mix settings. Kira's existing restart transfers the same renderer to a new stream when that succeeds. Previously admitted voices, and commands still queued to that renderer, may continue after the restart. While idle, they can stop advancing. Kira has no periodic idle rediscovery, so reconnection alone may leave the session idle. The engine adds no device migration, rediscovery, or replacement policy.

## Terminal ownership and explicit shutdown

- `poll()` sees typed terminal or unconfirmed completion and requests shutdown with zero timeout. During an unavailable observation, it leaves attached backend records and retired charges intact. Playback attempts also observe availability and reject immediately. Automatic teardown and diagnostic draining occur in `poll()`.
- Pending or unconfirmed shutdown retains both child tracks, the manager, the native permit, voice records and protective samples. An expired witness cannot substitute for a missing worker outcome. Dropping the `AudioSystem` transfers those owners to the existing bounded abandoned slot. If no confirmation can ever arrive, that one slot can keep other native initialization unavailable until process exit.
- Confirmation permits dropping the mixer. The two child handles are destroyed before the manager, then the permit is released. Voice generations are retired next, and engine sample owners release eligible retired PCM. Live sounds and requested mixes remain usable for asset/catalog operations. No same-system backend replacement API is provided. A separately constructed owner may acquire the permit after confirmed cleanup and gets distinct handles.
- Explicit full `shutdown` still closes the system and discards its catalog after confirmed backend teardown. If terminal cleanup already ran, full shutdown returns the preserved confirmed outcome and releases the remaining live owners. While full shutdown is pending the system reports `Closing`. `Closed` means the explicit full close was confirmed.

Pending terminal teardown retains one native session and the ordinary decoded-audio and voice budgets. It does not allocate a retry queue. `poll()` drains up to 16 new native errors at a time. The last drained error and last backend dropped counter survive detachment. Error messages still in Kira's bounded queue after the final drain can be discarded with the manager. An error retained for diagnostics does not itself explain worker failure. [Production ownership source](../crates/engine/src/audio/health.rs)

## Verification and owner procedure

The production Windows checks observed both real voices advancing while health was polled, 32 updates during controlled stalled renderer destruction, and typed panic confirmation after the gate released. Both voice records were invalidated, retired samples released and live music PCM and requested settings preserved. The separate prior gated test still protected abandoned samples and blocked replacement until release. Controlled fixtures covered restart/idle and unconfirmed completion independently. Native disconnection and restart of physical hardware remain unverified. [Production native test log](../evidence/010c1/stage-b/native-terminal.txt)

For an optional physical check, use a quiet, dedicated removable endpoint already suitable for the test. Start the strict lab, press L and M, and use F3 to capture health, positions and resource counts. If safe, disconnect only that endpoint, attempt a new one-shot and record availability, diagnostic transitions, and whether an existing voice advanced. Reconnect the same endpoint and record what happens. Close normally, retain the log, and note the actual endpoint and changes. A transient phase can go unobserved between polls. A stubborn `Idle` or an unconfirmed result is a meaningful observation. The [bounded low-level watch](../experiments/audio/kira-health/README.md) is also available. Neither procedure needs disabling unrelated devices or standing OS policy changes.
