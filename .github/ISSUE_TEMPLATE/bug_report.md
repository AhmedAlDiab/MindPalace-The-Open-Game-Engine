---
name: Bug report
about: Report a reproducible problem in the engine, CLI, or Android build
title: "[Bug]: "
labels: ""
assignees: ""
---

## Summary

A one-sentence description of the problem.

## Reproduction

1. Exact `mp` command(s), flags, and exit code.
2. Minimal scene, project, or input files needed to reproduce (redact anything private).
3. Steps to reproduce consistently.

## Expected and actual behavior

What you expected to happen, and what happened instead.

## Environment

- MindPalace commit hash and `mp --version`:
- Host OS, Rust version, and GPU or software renderer (if rendering):
- Android OS version and ABI (if building Android):

## Reports and logs

Paste the bounded `--json` output and any `hint` text. Remove secrets, signing
keys, `keystore.properties`, `local.properties`, access tokens, and private logs
before posting.

## Security

Do not report security vulnerabilities in public issues. Follow the private
process in `SECURITY.md` instead.
