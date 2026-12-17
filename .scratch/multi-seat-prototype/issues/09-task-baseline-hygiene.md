# Task: Establish baseline commit and repository hygiene

Type: task
Status: open
Blocked by: none

## Question

Prepare a clean baseline for the rewrite without changing architecture:

- Add `/target` to `.gitignore` and settle tracking policy for `.scratch/` (local tracker files) and `test.txt` (leftover build log — remove).
- Pin dependency versions in `Cargo.toml` to the versions resolved in `Cargo.lock` (no `"*"`), and remove clearly unused direct dependencies where safe without breaking the current build.
- Commit the existing scaffolding as a baseline so the rewrite has a reference diff, recording the commit hash and whether the build/clippy currently succeeds.
- Do not begin the architectural rewrite, streaming work, or DRM/GBM changes here; note any build failures found for later tickets.
