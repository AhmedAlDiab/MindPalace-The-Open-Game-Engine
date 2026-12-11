# Security policy

## Supported versions

MindPalace is pre-1.0. Only the latest `main` commit and the newest published
`0.1.x` release receive security fixes; older snapshots are not patched.

## Reporting a vulnerability

Please do **not** open a public issue. Use GitHub's private vulnerability
reporting on this repository (Security → Report a vulnerability) or contact the
maintainer through the address on the GitHub profile. Include:

- the affected component: the `mp` CLI, a crate, the JNI bridge, the checked-in
  Android Gradle shell, or the published docs;
- a minimal reproduction — a scene or `mindpalace.toml` plus the exact command;
- the impact you observed;
- the version and commit you tested (`mp --version`, `git rev-parse HEAD`).

You can expect an acknowledgement within 5 business days and a status update
within 10. Once a fix ships we credit reporters who ask to be named.

## Scope

In scope:

- memory-safety, logic and determinism bugs in the Rust crates and the `mp` CLI;
- path handling that lets a project read or write outside its own tree or the
  app sandbox, including `ASSET_OUTSIDE_PROJECT` bypasses;
- JNI bridge or Android shell issues that let game code call platform services
  it did not declare in `mindpalace.toml`;
- supply-chain issues in the checked-in Gradle files or CI workflow.

Out of scope: findings that need a modified device or OS, denial of service by
feeding deliberately huge local assets, and scanner output without a proof of
concept.

## Secrets and signing material

Never attach a keystore, `keystore.properties`, `local.properties`, a Play
Console key or an upload certificate to an issue. `mp` never reads keystore
passwords — Gradle does — and a release build refuses to fall back to the debug
key unless `--allow-debug-signing` is passed explicitly.
