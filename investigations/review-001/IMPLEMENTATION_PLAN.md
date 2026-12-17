# REVIEW-001 implementation plan for approval

The changes below are proposed for a later assignment. Run focused regressions using the current Studio and engine surfaces. Any new engine public API or significant architecture change needs separate owner approval.

| Order | Candidate unit | Reason |
|---|---|---|
| 1 | G5K-001 managed close | Potential loss of the whole unsaved session |
| 2 | G5K-002 and G5K-003 draft transactions | Shared gesture, draft, history and save behavior |
| 3 | G5K-005 Save As consent | Narrow overwrite window with reproducible file consequences |
| 4 | G5K-004 clearance feedback and G5K-007 contributor checks | Small follow-ups with independent acceptance tests |

Share exit-save regression cases between units 1 and 3. Pair the Studio validation command from unit 4 with every Studio change. Keep the code decisions for close, drafts and Save As individually reviewable.

## 1 · G5K-001 — managed close

**Boundary.** Studio callback and file-action state. Retain ordered close handling when the event survives. At the end of dispatch reconcile a currently pending, undeferred close that still needs a decision. Use the same handler for both paths and consult live request state to ignore stale copies. Preserve close identity, playback behavior, explicit exit, and native input cleanup. Review how preference persistence is triggered when no close event remains. Leave engine queue limits and default close semantics intact.

**Regression.** Feed a close followed by 0, 255 and 256 critical events to a callback-level fixture. The queue unit tests can verify the threshold separately. The new Studio case must run the production decision logic. Include a repeated close during an active prompt and verify input order around a dirtying action. Exercise current modal cancellation behavior and normal clean close.

**Acceptance.** An unhandled dirty request causes one prompt and no implicit exit in all three cases. Clean close exits in that callback. Cancel preserves document, draft and history and clears the request. Repeated close does not reset the active action. Failed Save blocks exit and retains state. Successful Save and explicit Discard each cause one exit on their normal paths.

## 2 · G5K-002 and G5K-003 — Studio draft transactions

**Boundary.** Keep document, pending object draft and active preview distinct in `sandbox/src/studio`. On cancelled, rejected or unchanged gestures, restore the complete prior draft when the session still targets the same document revision and primary. A stale session must never restore fields into another object or document. For a successful gesture, the proposed behavior is to preserve earlier draft fields outside the gesture and use committed values for fields the gesture changed. If conflicts cannot be resolved reliably from field ownership, block the conflicting gesture before touching the draft and explain how to Apply or Cancel. Keep geometry validation atomic across the selection.

**Angle policy.** With an existing object draft, Numeric Angle Enter stages the primary's absolute angle alongside its other staged fields, consistent with the other object property editors. Document this scope and display the staged angle after focus moves. With a clean selection, preserve the existing numerical rotation session and its group pivot. Escape in the text field continues to revert only unsubmitted text. Cancel edit and Apply operate on the pending group of inspector properties.

**Regression.** Stage angle, position, width and name independently and in combination. Exercise Escape, no-op, blocked release, capture-loss routing, and replacement or selection invalidation. Assert exact previous draft, authoritative objects, selection, dirty state and history after each ineffective exit. Exercise a successful gesture with a pending unrelated name or material and a pre-existing geometry conflict. Stage Sensor then enter 12 degrees and test Cancel edit, Apply, Undo, direct Save, and failed Save. Retain coverage for one clean object, multiple objects with a clear pivot, out-of-range or malformed text, and rotation rejected by a blocker.

**Acceptance.** Noncommitting gestures add zero history and preserve every pending value. Save and reopen retain accepted staged fields. A meaningful clean gesture commits once. With a pending Sensor edit, Numeric Angle Enter leaves the committed document and history unchanged. Apply commits both with one history entry, one Undo restores both committed values, and Cancel edit publishes neither. Failed Save preserves draft and history. Clean grouped rotation moves all intended members around the original primary pivot in one history entry.

## 3 · G5K-005 — Save As consent

**Boundary.** Give Studio ownership of replacement confirmation for both Save As routes. Prefer a selection-only native picker for this caller with existing callers retaining their dialog behavior. First evaluate the existing native wrapper for an additive, localized option. Preserve the manual confirmation path, selected path identity and deferred Exit or Open actions. Keep create-only hard-link publication until the application obtains affirmative consent for the specific destination, and handle an already-exists publication conflict as an overwrite decision. Keep other I/O errors distinct. Preserve same-directory staging, cancellation, sharing-denial behavior and the existing current-file Save path. The plan covers a race on first creation and explicit path-level consent. File identity locks and continuous external-change detection are outside this scope.

**Regression.** Simulate a picker returning a new path, then create the destination before the post-picker decision and after the ordinary existence check. Use isolated sentinel bytes, a staged draft and a pending exit. Add cases for already-present paths, cancel at both dialogs, invalid scene, permissions or sharing failure, and reuse of a confirmed path. Exercise real native picker cancellation and confirmation with disposable fixtures once the seam passes.

**Acceptance.** Both create races preserve the competitor's exact bytes until explicit authorization. Cancel or failure leaves file association, history and draft intact. A new filename uses create-only publication. An existing name prompts exactly once. Successful authorized replacement publishes a complete file, commits the draft once, and resumes the deferred action only after success. A path change cannot reuse consent for the old destination.

## 4 · G5K-004 and G5K-007 — feedback and check discovery

**G5K-004.** Translate the structured clearance-check budget failure to an editor-specific explanation at the existing rejection boundary. Mention retrying with fewer objects where that is geometrically safe. Preserve the existing engine limit, candidate ordering and transactional error handling. Test the clear 4,096-object fixture. The 244- and mixed 245-object cases must succeed with one undoable entry. The 245-solid case must fail with zero history and a message that identifies the editing limit and a practical retry. Include a blocked group to verify the existing collider-specific feedback.

**G5K-007.** Keep the baseline commands. Add `cargo test --locked --offline -p gamorama5000-sandbox --features text studio::` or an equivalent locked command near them, with the cache prerequisite when using offline mode. Mention the optional workspace all-feature command and the separate native and ignored checks. Verify that a contributor following the Studio command runs storage, manipulation, inspector and Play/Stop cases and sees the ignored count. Keep audio and other optional checks feature-scoped when validating changes to those subsystems.

## Deferred · G5K-006

Before presentation release acceptance, add a small desktop run on the release candidate using a known marker, recorded frame and metrics generation, and a physical click. Check one fractional scale and an actual mixed-DPI monitor move if available. Include camera movement, resize or minimize/restore, and recovery after fresh motion and presentation. Verify the marker and overlay pixel positions within an explicitly chosen one-physical-pixel bound. Compute the expected world point from the sampled pixel center and the event's own mapping. Require stale observations to clear and fresh ones to resolve to the expected point. Keep the 96 DPI historical evidence, the pointer tests and GPU lifetime test as complementary controls.

For any approved implementation, record before/after regressions, format, compile, run strict Clippy and the applicable default and feature-enabled tests. Record the actual commands and counts in the implementation assignment's evidence.
