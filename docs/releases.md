# Releases and desktop updates

Open **Settings → Aero updates** to read the notes bundled with this build.
**Check for updates** requests the latest stable release from
`api.github.com/repos/tac-eillA/aero/releases/latest`. Aero sends an
uncredentialed HTTPS request with the app version in the user agent. It
doesn't send the workspace, model choices, device identifiers or app logs.
No check runs at startup. The release notes are plain text, limited to
12,000 characters. Aero doesn't open links or execute release instructions.

On a supported install, review the version, size, changelog and SHA-256.
**Download and verify** saves the candidate to an anonymous temporary file.
You can **Discard download** or separately select **Install on quit**.
**Cancel installation** is available until you quit. Close other running
copies first. Quit normally and open Aero again to use the new version.
Only the executable changes. Aero never runs a downloaded installer,
requests elevated access or automatically restarts. A failed download,
cancelled install or abnormal exit does not schedule another attempt.

## Eligible installations

For a user-managed desktop copy on GNU/Linux x86-64 or AArch64, install a
release from a separate binary with the optional flag. Use the default
prefix and binary directory. The filesystem must support user extended
attributes, and the installer needs `setfattr` from the Linux attr tools.

```sh
AERO_DESKTOP_UPDATES=1 scripts/install-desktop.sh target/release/aero
```

The installer marks that copy with the `user.aero.desktop-updates`
attribute. A normal reinstall from a separate binary removes the opt-in.
The updater requires a non-root user, the exact running file at
`~/.local/bin/aero`, a single link and no setuid or setgid bits. The file
and directories from your home through `.local/bin` must be user-owned and
protected from group and other writes. Symlinked paths are unsupported.

Use your original installation method for macOS bundles, Windows portable
builds, system packages, custom paths, Nix-store binaries or ordinary Cargo
builds. These can still check releases and read changelogs. Keep your local
installer if you depend on special drivers or build options. An ELF
architecture check cannot guarantee that every runtime library is available.
Use a full reinstall if the new release changes third-party notices or
requires new supporting files.

## Release preparation

1. Bump the package version and lockfile. Update
   [the embedded changes](../packaging/changes.txt) and confirm the
   [third-party notices](../packaging/THIRD_PARTY_NOTICES.txt).
2. Complete [verification](verification.md), including native tests on each
   shipping platform. Build each supported Linux variant for the matching
   GNU target on a distribution with the supported baseline libraries.
   Do not distribute executables that depend on a private Nix store.
3. Prepare a stable release with a tag matching the package version, such
   as `v1.2.3`, and include the user-facing changelog in the body. Add
   `THIRD_PARTY_NOTICES.txt` and the raw executable for each supported target,
   named `aero-1.2.3-linux-x86_64-gnu` or `aero-1.2.3-linux-aarch64-gnu`.
   Use the actual version in the names. Do not compress these assets.
4. Use GitHub immutable releases. Verify each uploaded asset’s SHA-256
   against the local digest before publishing. Releases missing the
   immutable flag or required asset metadata support discovery only.

The trust anchor is the fixed GitHub repository and its HTTPS API. The app
uses GitHub’s immutable-release metadata and asset digests. There is no
separate publisher signing key. A compromised publisher account could
publish a new release. Protect publishing permissions accordingly.

Aero rejects prereleases, drafts, downgrades and ambiguous assets. The
metadata response is limited to 512 KiB. Downloads use a numeric GitHub
asset ID, with at most one HTTPS redirect to the GitHub release asset CDN.
Aero verifies the expected byte count (up to 256 MiB), SHA-256, ELF header
and architecture on download and again at quit. Under an advisory directory
lock, it rechecks the running inode and opt-in before atomically renaming
the verified temporary copy into place. The existing executable stays in
place while Aero is running so sandbox workers can start safely.

## Offline checks

```sh
cargo test --locked --lib updates::
sh scripts/check-linux-packaging.sh target/release/aero
```

These tests use synthetic release responses, inert bytes and disposable
directories. The packaging test exercises opt-in and reinstall when
`setfattr` and `getfattr` are present. A live release check, CDN transfer,
launch of a published binary and platform compatibility still need separate
verification before distribution.
