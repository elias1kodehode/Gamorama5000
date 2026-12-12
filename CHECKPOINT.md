# Native input and lifecycle checkpoint

- The required branch was clean at owner commit `e36c70c`. The previous checkpoint and review are preserved under `evidence/native-input-lifecycle/prior-assignment`.
- Fresh baseline release executables, hashes, build and workspace tests are isolated under `target/native-input-lifecycle/baseline` and `evidence/native-input-lifecycle/baseline`.
- Winit 0.30.13 owns the UI thread and event loop. The original runner tracks only held state and press/release transitions, ignores repeat and text, and accepts close immediately. The renderer already gates drawing on native client availability and resizes only at presentation. Physics tick scheduling is application-owned.
- The portable input reducer and interactive runner compile on all feature targets. They retain ordered updates, bounded overflow, repeat, native text/IME, focus resets, wheel units, signed client positions, window metrics and a persistent cancellable close request. Legacy callback signatures and immediate close behavior remain.
- The existing platform library automatically captures the mouse during button drags on Windows, but does not expose precise capture loss, the native wheel message position or clipboard APIs. AGENTS.md requires explicit owner approval before unsafe Rust or direct dependencies. Approval for a narrow Windows-only bridge using already-locked bindings is pending.
- Next add focused input tests and the native laboratory, then complete the Windows bridge if approved, run release traces and previous regressions, and seal the review package.

## Verified checkpoint awaiting Windows extension approval

- The portable implementation, lab and presentation-only rotor grid update are ready for review. All 14 Cargo gates passed, including 647 all-feature tests and doctests. The pinned reference replay files, both 182-configuration matrices and parallel solver/combined digests match. Headless and strict Clippy checks passed.
- Genuine release captures cover wheel directions and fractions, keyboard repeat/modifiers, Norwegian letters, grouped UTF-16 surrogate pairs, drag release outside the client, key release on focus loss, resize/minimize/restore, paused input and deferred/cancelled/accepted close. Four input screenshots and one solver viewport screenshot are bound to the release executable. High-frequency wheel testing verified the queue limit and explicit loss diagnostics. Alternating existing native rendering runs and the synthetic reducer timings are archived.
- Native SendInput with separate VK_PACKET surrogate halves dropped supplementary text on the winit path. The grouped native message fixture passed. Exact message coordinates, independent activation, external capture theft, separate UTF-16 packet decoding, and native clipboard require the approval-gated bridge. A consent request is pending under AGENTS.md. No direct dependency or unsafe Rust has been added.
- The rolling `native-input-lifecycle-review.zip` contains the verified work, known limitations, raw logs and reproduction commands. The assignment remains incomplete. Upon approval, implement the narrow Windows message and clipboard bridge, add tests for split surrogate decoding, capture theft and an isolated clipboard round trip, and repeat verification before completing the assignment.

## Windows extension authorized

- The owner approved direct Windows-only use of the locked bindings and isolated unsafe Rust for clipboard, wheel coordinates, capture, activation, and split UTF-16. The branch and verified intermediate tree match the checkpoint.
- Keep winit responsible for physical keys, IME, mouse buttons and window scheduling. The native subclass will enrich wheel events, report capture and activation, and decode ordinary UTF-16 units. It will forward the existing window procedure and remove its registration on the owning thread. Clipboard tests will use fixture-only clipboard data.

## Windows bridge implementation recovered

- The bridge and native lab controls are implemented on `feature/physics-materials-and-impulses` at base `e36c70c530d1da8e19588844f395083261aa35e5`. The only lockfile change registers the engine's direct Windows-only use of the already locked `windows-sys` 0.52.0. See `docs/NATIVE_INPUT_LIFECYCLE.md` for the safety and thread ownership boundary.
- Initial release evidence shows exact wheel coordinates, split and grouped UTF-16, malformed recovery, separate activation, native capture cancellation and graceful shutdown. The Windows tests verified capture theft and repeated subclass teardown, including destruction with a live Rust wrapper. The initial bridge evidence and portable checkpoint are preserved separately.
- The release clipboard fixture builds. Windows returned access denied when creating a private window station. The owner will confirm when the interactive clipboard is ready. Until then, keep the guarded live round trip pending. The ready-to-run fallback is `python -B sandbox/tools/verify_private_clipboard.py --interactive empty`.
- Final release captures, validation gates and measurements are being refreshed against the recovered source. Next regenerate the evidence report and consolidated archive, and only record clipboard success after the native fixture passes.

## Windows release validation

- All 15 Cargo gates passed, including strict Clippy, 651 all-feature tests and doctests, 17 focused release input tests and 4 focused Windows release tests. Locked baseline binaries were reused and validated against their saved hashes. The physics replay laboratories, both 182-configuration CCD matrices and parallel solver and combined-mode digests matched.
- Final native release traces and five primary screenshots are in `evidence/native-input-lifecycle/native/`. The additional `focus-validation/` run observed the native capture loss and synthetic button release when minimizing during a drag. It also verified that a pending high surrogate was discarded before restored text entry. The rotor screenshot shows all 256 arrangements.
- The native stress test delivered all 128 paced wheel events. The burst retained 224 of 1,024 and diagnosed 800 drops. The paused physics tick stayed fixed through the stress phases. Reducer measurements and six alternating presentation runs are in `comparison.md` and the adjacent raw evidence.
- The only pending automated native check is the live clipboard round trip. Private window station creation failed with access denied. After the owner confirms the clipboard has been cleared, run `python -B sandbox/tools/verify_private_clipboard.py --interactive empty`, regenerate `benchmark/verify_native_input.py report`, update these checkpoint and review records, and reseal the consolidated ZIP. Physical devices, mixed-DPI monitors and installed IME interaction are covered by the owner checklist.

## Clipboard verification complete

- The owner explicitly authorized a fixture-only replacement on the interactive Windows clipboard. `python -B sandbox/tools/verify_private_clipboard.py --interactive replace` passed in native release. No unrelated data was read, logged, or preserved.
- Verified the Norwegian, supplementary Unicode, CRLF and Japanese round trip, empty text, invalid text, unsupported format, contention, and survival after the writer window was destroyed. The fixture cleared its own data and verified the empty clipboard under lock.
- The initial verifier stopped at the generation check after closing the write. The test now checks native clipboard ownership under lock before adopting the post-close generation. Later reads, writes and cleanup still require an exact generation match. A competing fixture writer verified that a stale guard refuses all three operations. Production code and the completed validation results were reused.
- The evidence summary and consolidated archive are complete. Physical hardware, mixed-DPI displays and installed IME candidate interaction remain documented owner smoke tests.
