# M5.5 hardening: privacy and repository review

Date: 2026-12-16. Scope: every tracked file and every untracked file that is not ignored (4,526 files), the Git configuration and history metadata, `.gitignore`, and the internal Markdown links. Ignored directories (`target/`, `third_party/`, `work/`) are local only and are not part of the repository or the release archive.

## Findings

| # | Finding | Severity | Action |
|---|---|---|---|
| P-1 | **1,425 evidence files record this machine's absolute repository path**, and with it the home directory and the account name inside it. All are under `m0/`–`m5.5/results/`, plus `m0/env/env.json`. 1,126 of them are already in the Git history (commits M0–M4); the rest are new, uncommitted M5 and M5.5 results. They are benchmark logs, raw hyperfine and timing JSON, and reproducer paths. (R-75 counted 1,381; the difference is M5.5 results added since.) | Must be decided before the repository is made public | **Originals unchanged.** `release/sanitize_evidence.py` writes sanitized copies of all 3,807 evidence files to `work/sanitized-evidence/` (ignored, local), with a manifest giving each original's and copy's SHA-256. 1,425 copies changed; none still names the home directory; no JSON file was made unparseable (285 originals were already not JSON: partial or failed-run logs). |
| P-2 | 12 files in `m5.5/results/bench/official/` record session scratch paths under `/private/tmp/…`. | Same as P-1 | The sanitized copies replace them with `<tmp>`. |
| P-3 | `m0/env/env.json` records the battery's IOKit id (`InternalBattery-0 (id=…)`). This is a per-boot registry id, not a serial number, but it is machine-specific. | Low | The sanitized copy replaces it with `<id>`. |
| P-4 | A stray 747-byte timing JSON named `-` is in the repository root, committed in M3 (`29e5467`). It came from `--timings -`, which created a file named `-`. It records only a test name and timings. | Cosmetic | **Cause fixed:** `--timings -` now writes to standard output, as `--emit-oir -` does. The file itself is left in place: removing a committed file is your call. |
| P-5 | Git history: every commit's author is the owner's real name with a GitHub `noreply` address. The private e-mail address appears nowhere in the tree or the history. `Cargo.toml` and one progress note name the GitHub account (the repository's own URL). | Informational | None. The repository URL is meant to be public; whether commits should carry the real name is your call. |
| P-6 | No credentials found: no GitHub, AWS, Google, Slack or OpenAI-style tokens, private keys, `.env` files, or passwords. The only "secret" match is an Odin constant named `secret` in a test program. The `origin` URL carries no credentials. | — | None |
| P-7 | No host name, computer name, serial number, hardware UUID or provisioning data in any file. The user name appears only inside the home path (P-1). | — | None |
| P-8 | No binaries, object files, archives or downloaded toolchains are tracked or untracked-unignored. `third_party/` (toolchains, upstream, corpora) and `work/` (recovery archives, scratch) are ignored. The largest file is a 3.9 MB results JSON; the tree is 27 MB in all. | — | None |
| P-9 | `.gitignore` already covered build output, toolchains, scratch, recovery archives, environment files, private agent configuration, editors and macOS metadata. | — | Added `*.dSYM/` (debug-symbol bundles). |
| P-10 | 4 broken internal links (of 55 Markdown files): `docs/release/{KNOWN-LIMITATIONS,RELEASE-NOTES}.md` linked `SECURITY.md` and `CONTRIBUTING.md` as siblings, which they are only in the release archive. | Low | Fixed: the repository links point at `../../`; `release/build.sh` rewrites them when staging, so they work in both places. 0 broken links remain. The archive's copy of `README.md` still links into the repository (`docs/`, `m*/report/`); those links work on the repository's web page, not in the unpacked archive. |

## The release archive

`release/build.sh` already refuses to stage a tree that contains a home or temporary path, the user name or `.claude`, and checks the executable for `third_party`, `odin-release` and `target/release`. The archive contains no evidence files. It was rebuilt and rescanned after the hardening changes (see the hardening report).

## Decisions left to you (not taken)

1. Before the repository becomes public: keep the evidence as recorded; or replace it with the sanitized copies. Committed evidence (1,126 files) would also need the Git history rewritten; history is not rewritten without your approval.
2. Whether to remove the stray `-` file (P-4).
3. Whether commits should keep the author's real name (P-5).

Reproduce: `python3 -I release/sanitize_evidence.py [OUT]`. The scan commands are in the hardening report.
