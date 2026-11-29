# Gamorama5000 development instructions

## Scope and approvals

- Implement each approved assignment autonomously and keep the work within its scope.
- Obtain the project owner's approval before making significant architectural changes or adding external dependencies.
- Obtain explicit permission before creating a Git commit or pushing changes.

## Rust implementation

- Prefer readable, idiomatic Rust. Avoid premature optimization and unnecessary abstraction.
- Explain important Rust concepts when introducing them.
- Use safe Rust unless the project owner explicitly approves using `unsafe`.
- Write automated tests for meaningful engine functionality.
- After implementation, run formatting, compilation checks, Clippy, and relevant tests.

## Architectural documentation

- Keep architectural documentation consistent with the implementation.
- Record significant approved architectural decisions and their rationale in `docs/DECISIONS.md`.
- Clearly distinguish approved decisions from future proposals.

## Assignment continuity and interruption recovery

- Use `target/` for disposable builds and temporary execution artifacts.
- Preserve durable assignment and research evidence under
  `evidence/<assignment-id>/`, including raw measurements, assembly,
  recovery records, validation logs and archived reviews.
- Keep production code, investigation source, reproducible scripts and
  important research conclusions version-controlled in their usual locations.
  Raw archives are ignored and must not be force-added.
  See [research evidence](docs/EVIDENCE.md).

For substantial assignments, maintain an incremental progress record in `REVIEW.md` throughout implementation rather than creating it only at the end.

Record:

- Completed objectives.
- Current implementation state.
- Experimental configurations and results.
- Completed and outstanding verification.
- Known problems.
- Remaining tasks and the next intended action.

Update this record after each significant implementation or experimental milestone.

If interrupted, the next session must be able to reconstruct the assignment state from this record, the working tree and existing measurement artifacts.

Do not mark an incomplete assignment as complete. Do not commit changes without project-owner approval.
