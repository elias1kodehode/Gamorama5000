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
