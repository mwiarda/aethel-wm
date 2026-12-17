# Task: Establish baseline commit and repository hygiene

Type: task
Status: resolved
Blocked by: none

## Question

Prepare a clean baseline for the rewrite without changing architecture:

- Add `/target` to `.gitignore` and settle tracking policy for `.scratch/` (local tracker files) and `test.txt` (leftover build log — remove).
- Pin dependency versions in `Cargo.toml` to the versions resolved in `Cargo.lock` (no `"*"`), and remove clearly unused direct dependencies where safe without breaking the current build.
- Commit the existing scaffolding as a baseline so the rewrite has a reference diff, recording the commit hash and whether the build/clippy currently succeeds.
- Do not begin the architectural rewrite, streaming work, or DRM/GBM changes here; note any build failures found for later tickets.

## Answer

Baseline commit recorded at `05e586d` (`chore: record baseline scaffolding and architecture map`) after adding `/target` to `.gitignore`, removing leftover `test.txt`, and tracking `.scratch/`, docs, and source. Dependency pins were initially pinned in the baseline and finalized in the rewrite; the baseline's first `calloop` pin was corrected to `0.14.4` to match Smithay 0.7. The rewrite removes the old GBM/glow/direct deps and wildcard versions; default `cargo tree` contains no tokio/streaming/GBM/DRM crates.
