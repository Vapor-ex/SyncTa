# Code signing policy

Free code signing provided by [SignPath.io](https://about.signpath.io/), certificate by [SignPath Foundation](https://signpath.org/).

*Status: application submitted. Until it is approved, releases are not signed by a public certificate authority (see [Verify your download](#verify-a-download) below).*

## What is signed

Only files built from this repository's source code:

| File | What it is |
|---|---|
| `SyncTa.exe` | The Windows tray app |
| `syncta_shell.dll` | The Windows 11 right-click menu handler |

Third-party components are not signed separately: they are compiled into these files from the Rust crates listed in [`Cargo.lock`](Cargo.lock), all under open-source licenses.

## How releases are built and signed

1. A maintainer pushes a version tag (`v*`) on `main`. `main` is protected: changes land only through pull requests that pass CI (format, Clippy, tests, `cargo audit`, an end-to-end test over HTTPS).
2. The [Release workflow](.github/workflows/release.yml) builds the files on a GitHub-hosted runner from that tagged commit, with `--locked` dependencies.
3. The workflow submits the unsigned files to SignPath. Signing requests come only from that workflow on this repository (origin verification); files built anywhere else are not signed.
4. An approver reviews and approves each signing request before the signed files are published.
5. The release carries the signed files, `SHA256SUMS.txt` and a [build provenance attestation](https://docs.github.com/actions/security-for-github-actions/using-artifact-attestations) for each file.

## Team roles

| Role | Who |
|---|---|
| Committers and reviewers | [Vapor-ex](https://github.com/Vapor-ex) |
| Approvers | [Vapor-ex](https://github.com/Vapor-ex) |

All team members use multi-factor authentication for GitHub and SignPath.

## Privacy policy

This program will not transfer any information to other networked systems unless specifically requested by the user or the person installing or operating it.

SyncTa only exchanges data with the Apple devices you pair with it, directly over your local network, when you run one of its shortcuts or choose *CopyTa to iPhone / Mac*. It has no cloud service, no accounts, no analytics and no automatic update checks. Details: [docs/technical.md](docs/technical.md#security-model).

## Verify a download

Every release lists SHA-256 hashes in `SHA256SUMS.txt`, and each file carries a GitHub build attestation:

```
gh attestation verify SyncTa.exe -R Vapor-ex/SyncTa
```

Report security issues privately through [GitHub security advisories](https://github.com/Vapor-ex/SyncTa/security/advisories/new).
