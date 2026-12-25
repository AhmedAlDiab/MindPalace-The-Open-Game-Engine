# Security policy

## Supported versions

MindPalace is pre-1.0. Only the latest `main` commit and the newest published
`0.1.x` release receive security fixes; older snapshots are not patched.

## Reporting a vulnerability

Please do **not** open a public issue. Use GitHub's private vulnerability
reporting on this repository (Security → Report a vulnerability) or contact the
maintainer (@AhmedAlDiab) through the address on the GitHub profile. Include:

- the affected component: the `mp` CLI, a crate, the JNI bridge, the checked-in
  Android Gradle shell, or the published docs;
- a minimal reproduction — a scene or `mindpalace.toml` plus the exact command;
- the impact you observed;
- the version and commit you tested (`mp --version`, `git rev-parse HEAD`).

You can expect an acknowledgement within 5 business days and a status update
within 10. Once a fix ships we credit reporters who ask to be named.

## Script sandbox

The opt-in `mp_script` Luau sandbox is the runtime security boundary for game
scripts. It enforces a default per-VM memory ceiling (`16 MiB`), an instruction
watchdog per invocation (default `1,000,000` interrupt callbacks), stripped
unsafe or nondeterministic globals (`io`, `debug`, `loadfile`, `dofile`,
`math.random`, `math.randomseed`, `os.clock`, `os.time`, `os.date`), and
`require` confined to the project script root. Only the documented `mp.*`
bridge is exposed, and base builds without the `scripting` feature compile the
Luau runtime out. A sandbox escape, host file read, or undeclared platform
access through the bridge is in scope.

## Host-only asset parsing

Host-side asset parsers and bakers (glTF/GLB mesh baking, Spine JSON flattening,
font and atlas baking, PNG diffing, and scene or shot spec parsing) run in the
trusted host `mp` process. They apply bounded input caps (for example mesh
vertex/index caps, Spine animation-frame and charset limits) and project-root
path containment, but they are **not a sandbox for untrusted host files**. Treat
third-party assets as trusted input; malformed or malicious host asset files are
out of scope unless they cross an in-scope boundary above.

## Scope

In scope:

- memory-safety, logic and determinism bugs in the Rust crates and the `mp` CLI;
- path handling that lets a project read or write outside its own tree or the
  app sandbox, including `ASSET_OUTSIDE_PROJECT` bypasses;
- JNI bridge or Android shell issues that let game code call platform services
  it did not declare in `mindpalace.toml`;
- Luau sandbox escapes or script bridge access outside the documented `mp.*`
  API;
- supply-chain issues in the checked-in Gradle files or CI workflow.

Out of scope: findings that need a modified device or OS, denial of service by
feeding deliberately huge local assets, malicious files fed to host-only asset
parsers (see above), and scanner output without a proof of concept.

Community conduct reports are separate from security disclosures; see
[CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md).

## Secrets and signing material

Never attach a keystore, `keystore.properties`, `local.properties`, a Play
Console key or an upload certificate to an issue. `mp` never reads keystore
passwords — Gradle does — and a release build refuses to fall back to the debug
key unless `--allow-debug-signing` is passed explicitly.
