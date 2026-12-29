# RustSec advisory audit of `Cargo.lock`

The manually triggered [CI workflow](../.github/workflows/ci.yml) runs
**cargo-audit 0.23.0** against the committed `Cargo.lock`. The audit job verifies
the official release binary against a pinned SHA-256 digest.

- There are no `--ignore ADVISORY-ID` flags, no `-D warnings` override and no
  `.cargo/audit.toml` warning ignore list.
- **Vulnerability advisories fail the job.** Warnings appear in full in the log.
- Reviewed unmaintained-package warnings are recorded below with their
  dependency ownership and remediation tracking.

## Baseline (cargo-audit 0.23.0, 2026-12-16)

```sh
cargo-audit audit --file Cargo.lock
```

The audit reported **0 known vulnerability advisories**, **16 unmaintained-package
warnings** across 13 RustSec advisory IDs, all reporting
`No fixed upgrade is available!`. No advisory is silenced by configuration.
Several entries are duplicate advisory IDs for multiple versions of the same
crate in the lockfile (`rustybuzz`, `ttf-parser`).

| # | Crate / version | RustSec ID | Warning | Dependency path in aero | Remediation tracking |
| --- | --- | --- | --- | --- | --- |
| 1 | `async-std 1.13.2` | RUSTSEC-2025-0052 | unmaintained: has been discontinued | `gpui` -> `gpui_http_client` -> `zed-async-tar` | Track upstream `gpui`/`zed-async-tar` migration away from `async-std`; no fixed release exists. Recheck on each `gpui` update and manual audit. |
| 2 | `chrono 0.4.46` | RUSTSEC-2026-0543 | unmaintained | Aero reading feeds and `gpui-component` | Track upstream `gpui-component` update or replacement of `chrono`; no fixed release exists. Recheck on each `gpui-component`/`gpui` update. |
| 3 | `instant 0.1.13` | RUSTSEC-2024-0384 | unmaintained | `gpui_util` -> `futures-lite 1` -> `fastrand 1` | Track upstream `gpui`/`futures-lite` move off `instant`; no fixed release exists. Recheck on each `gpui` update. |
| 4 | `paste 1.0.15` | RUSTSEC-2024-0436 | unmaintained (proc-macro, build-time) | `gpui-component`; `metal`/`core-video`/`gpui_media` on macOS | Track upstream crates replacing `paste`; no fixed release exists. Recheck on each `gpui`/`gpui-component` update. |
| 5 | `pin-utils 0.1.1` | RUSTSEC-2026-0441 | unmaintained | `async-std` -> `zed-async-tar` -> `gpui_http_client` -> `gpui` | Shares remediation with `async-std` tracking above; no fixed release exists. |
| 6 | `proc-macro-error2 2.0.1` | RUSTSEC-2026-0173 | unmaintained (proc-macro, build-time) | `stacksafe-macro` -> `stacksafe` -> `gpui` | Track upstream `gpui`/`stacksafe` update; no fixed release exists. Recheck on each `gpui` update. |
| 7 | `rustls-pemfile 2.2.0` | RUSTSEC-2025-0134 | unmaintained | `zed-reqwest` -> `gpui_http_client` -> `gpui` | Track upstream `gpui`/`zed-reqwest` migration off `rustls-pemfile`; no fixed release exists. |
| 8 | `rustybuzz 0.14.1` | RUSTSEC-2026-0206 | unmaintained | `cosmic-text` -> `gpui` | Track upstream `gpui`/`cosmic-text` text-layout update; no fixed release exists. |
| 9 | `rustybuzz 0.20.1` | RUSTSEC-2026-0206 | unmaintained | `usvg`/`resvg` -> `gpui` | Same advisory as row 8 via the SVG rendering path; track upstream `gpui` update. |
| 10 | `ttf-parser 0.20.0` | RUSTSEC-2026-0192 | unmaintained | `fontdb 0.16` -> `cosmic-text` -> `gpui` | Track upstream `gpui` font stack update; no fixed release exists. |
| 11 | `ttf-parser 0.21.1` | RUSTSEC-2026-0192 | unmaintained | `cosmic-text`/`rustybuzz 0.14` -> `gpui` | Same advisory as row 10; track upstream `gpui` font stack update. |
| 12 | `ttf-parser 0.25.1` | RUSTSEC-2026-0192 | unmaintained | direct `aero` dependency and `fontdb 0.23`/`usvg` -> `gpui` | Reviewed direct use; track replacement or advisory reassessment and remove/downgrade when upstream font crates migrate. Do not change dependencies without a lockfile review. |
| 13 | `unsafe-libyaml 0.2.11` | RUSTSEC-2024-0449 | unmaintained | `serde_yaml 0.9.34+deprecated` -> `rust-i18n` -> `gpui-component` | Track upstream `gpui-component` migration away from `serde_yaml`/`rust-i18n`; no fixed release exists. |
| 14 | `zbus_names 4.3.5` | RUSTSEC-2026-0371 | unmaintained | `zbus 5.19` -> `ashpd`/`oo7` -> `gpui` (Linux portal/file dialogs) | Track upstream `gpui`/`ashpd`/`zbus` update; no fixed release exists. |
| 15 | `zvariant 5.15.1` | RUSTSEC-2026-0370 | unmaintained | `zbus_macros`/`zbus` -> `ashpd`/`oo7` -> `gpui` | Track upstream `gpui`/`zbus` update; no fixed release exists. |
| 16 | `zvariant_derive 5.15.1` | RUSTSEC-2026-0372 | unmaintained | `zvariant` -> `zbus_macros`/`zbus` -> `gpui` | Same remediation as row 15; no fixed release exists. |

## Review policy

Review new advisories, yanked crates and maintenance warnings individually.
Document any temporary exception with the advisory ID, crate version, reason
and removal condition. Keep the scope narrow. The baseline above uses no
exceptions. Refresh it when dependencies change or a new audit is run.
