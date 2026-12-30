//! An installer opt-in is attached to the actual executable inode. A normal
//! cargo build, symlink, packaged binary or a copied folder is insufficient.
use super::{API, CURRENT, Metadata, Version, client};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{self, Read, Seek, Write};
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use xattr::FileExt;

const FLAG: &str = "user.looseleaf.desktop-updates";
const CHANNEL: &[u8] = b"github-stable-v1";
const MAX_SIZE: u64 = 256 * 1024 * 1024;
const NOTICES: &[u8] = include_bytes!("../../packaging/THIRD_PARTY_NOTICES.txt");

#[derive(Deserialize)]
pub(super) struct Asset {
    id: u64,
    name: String,
    state: String,
    size: u64,
    digest: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Package {
    id: u64,
    pub(super) size: u64,
    pub(super) digest: String,
}

fn machine() -> Option<u16> {
    if !cfg!(target_env = "gnu") {
        return None;
    }
    match std::env::consts::ARCH {
        "x86_64" => Some(62),
        "aarch64" => Some(183),
        _ => None,
    }
}

pub(super) fn package(data: &Metadata, version: &Version) -> Option<Package> {
    machine()?;
    if !data.immutable || *version <= Version::parse(CURRENT).ok()? {
        return None;
    }
    let unique = |name: &str| {
        let mut candidates = data.assets.iter().filter(|a| a.name == name);
        let asset = candidates.next()?;
        (candidates.next().is_none() && asset.state == "uploaded" && asset.id > 0).then_some(asset)
    };
    // Binary-only updates are offered only if the bundled notices still
    // apply. A change to the notices requires a full desktop installation.
    let notices = unique("THIRD_PARTY_NOTICES.txt")?;
    if notices.size != NOTICES.len() as u64
        || notices.digest.as_ref()? != &format!("sha256:{:x}", Sha256::digest(NOTICES))
    {
        return None;
    }
    let arch = std::env::consts::ARCH;
    let asset = unique(&format!("looseleaf-{version}-linux-{arch}-gnu"))?;
    let digest = asset.digest.as_ref()?.strip_prefix("sha256:")?;
    if !(64..=MAX_SIZE).contains(&asset.size)
        || digest.len() != 64
        || !digest.bytes().all(|c| c.is_ascii_hexdigit())
        || asset.id == notices.id
    {
        return None;
    }
    Some(Package {
        id: asset.id,
        size: asset.size,
        digest: digest.to_ascii_lowercase(),
    })
}

fn check(ok: bool) -> io::Result<()> {
    if ok {
        Ok(())
    } else {
        Err(io::Error::other("Update validation failed"))
    }
}

fn desktop(home: &Path, running: &fs::Metadata, uid: u32) -> io::Result<PathBuf> {
    let directory = home.join(".local/bin");
    let target = directory.join("looseleaf");
    check(home.is_absolute() && directory.canonicalize()? == directory)?;
    for path in [home, &home.join(".local"), &directory] {
        let meta = path.symlink_metadata()?;
        check(meta.is_dir() && meta.uid() == uid && meta.mode() & 0o022 == 0)?;
    }
    let meta = target.symlink_metadata()?;
    check(
        meta.is_file()
            && meta.uid() == uid
            && meta.nlink() == 1
            && meta.mode() & 0o6122 == 0o100
            && meta.ino() == running.ino()
            && meta.dev() == running.dev()
            && xattr::get(&target, FLAG)?.as_deref() == Some(CHANNEL),
    )?;
    Ok(target)
}

pub(super) fn installation() -> io::Result<PathBuf> {
    // SAFETY: geteuid has no arguments or preconditions and only reads the process UID.
    let uid = unsafe { libc::geteuid() };
    check(uid != 0)?;
    let home = dirs::home_dir().ok_or_else(|| io::Error::other("Missing home directory"))?;
    desktop(&home, &fs::metadata("/proc/self/exe")?, uid)
}

fn allowed_redirect(location: &str) -> bool {
    url::Url::parse(location).is_ok_and(|url| {
        url.scheme() == "https"
            && url.port().is_none()
            && url.username().is_empty()
            && url.password().is_none()
            && url.fragment().is_none()
            && url.host_str() == Some("release-assets.githubusercontent.com")
    })
}

pub(super) fn download(package: &Package) -> Result<Verified, &'static str> {
    installation().map_err(|_| "The installed app has changed. Check again.")?;
    let failure = "Could not download the release from GitHub.";
    let agent = client(180);
    // Construct the URL from the numeric asset ID. Never follow arbitrary
    // browser_download_url fields, scripts, or links embedded in release notes.
    let mut response = agent
        .get(format!("{API}/assets/{}", package.id))
        .header("Accept", "application/octet-stream")
        .call()
        .map_err(|_| failure)?;
    if response.status() == 302 {
        let location = response
            .headers()
            .get("location")
            .and_then(|v| v.to_str().ok())
            .filter(|url| allowed_redirect(url))
            .ok_or(failure)?;
        response = agent.get(location).call().map_err(|_| failure)?;
    }
    if response.status() != 200 {
        return Err(failure);
    }
    stage(response.into_body().into_reader(), package)
        .map_err(|_| "Download incomplete or verification failed. The installation is unchanged.")
}

fn verified_copy(
    mut source: impl Read,
    mut destination: impl Write,
    package: &Package,
) -> io::Result<()> {
    let mut buffer = [0; 64 * 1024];
    source.read_exact(&mut buffer[..64])?;
    check(
        &buffer[..7] == b"\x7fELF\x02\x01\x01"
            && matches!(u16::from_le_bytes([buffer[16], buffer[17]]), 2 | 3)
            && Some(u16::from_le_bytes([buffer[18], buffer[19]])) == machine(),
    )?;
    let mut hash = Sha256::new();
    hash.update(&buffer[..64]);
    destination.write_all(&buffer[..64])?;
    let mut remaining = package.size - 64;
    loop {
        let n = source.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        check(n as u64 <= remaining)?;
        remaining -= n as u64;
        hash.update(&buffer[..n]);
        destination.write_all(&buffer[..n])?;
    }
    check(remaining == 0 && format!("{:x}", hash.finalize()) == package.digest)
}

pub struct Verified {
    file: File,
    package: Package,
}

fn stage(source: impl Read, package: &Package) -> io::Result<Verified> {
    // Anonymous and non-executable until the user separately confirms.
    let mut file = tempfile::tempfile()?;
    verified_copy(source, &mut file, package)?;
    Ok(Verified {
        file,
        package: package.clone(),
    })
}

static PENDING: Mutex<Option<Verified>> = Mutex::new(None);

// An unrelated fork can inherit the open file description until exec.
// Release the lock explicitly on every exit, including verification errors.
struct DirectoryLock(File);

impl Drop for DirectoryLock {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

impl Verified {
    pub fn schedule(self) {
        *PENDING.lock().unwrap() = Some(self);
    }

    fn install(mut self, destination: impl Fn() -> io::Result<PathBuf>) -> io::Result<()> {
        let target = destination()?;
        let directory = target.parent().unwrap();
        let lock = File::open(directory)?;
        lock.try_lock().map_err(io::Error::from)?;
        let _guard = DirectoryLock(lock);
        let mut temp = tempfile::NamedTempFile::new_in(directory)?;
        self.file.rewind()?;
        verified_copy(self.file, &mut temp, &self.package)?;
        temp.as_file().set_xattr(FLAG, CHANNEL)?;
        temp.as_file()
            .set_permissions(fs::Permissions::from_mode(0o755))?;
        temp.as_file().sync_all()?;
        // Re-check the running inode, trust marker and parent ownership under
        // the directory lock. Never use a target saved when the check ran.
        check(destination()? == target)?;
        temp.persist(target).map_err(|e| e.error)?;
        Ok(())
    }
}

pub fn cancel_install() {
    PENDING.lock().unwrap().take();
}

pub fn install_on_exit() -> io::Result<()> {
    if let Some(verified) = PENDING.lock().unwrap().take() {
        verified.install(installation)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};
    use std::os::unix::fs::symlink;

    fn artifact() -> (Vec<u8>, Package) {
        let mut bytes = vec![0; 73_456];
        bytes[..7].copy_from_slice(b"\x7fELF\x02\x01\x01");
        bytes[16] = 3;
        bytes[18..20].copy_from_slice(&machine().unwrap().to_le_bytes());
        let package = Package {
            id: 42,
            size: bytes.len() as u64,
            digest: format!("{:x}", Sha256::digest(&bytes)),
        };
        (bytes, package)
    }

    #[test]
    fn requires_immutable_matching_assets_and_rejects_ambiguous_or_unverified_files() {
        if machine().is_none() {
            return;
        }
        let version = Version::new(88, 0, 1);
        let (_, expected) = artifact();
        let data = json!({
            "tag_name": "v88.0.1", "draft":false, "prerelease":false, "immutable": true,
            "assets":[
                {"name":"THIRD_PARTY_NOTICES.txt", "size":NOTICES.len(), "id":1, "state":"uploaded",
                 "digest": format!("sha256:{:x}", Sha256::digest(NOTICES))},
                {"name":format!("looseleaf-{version}-linux-{}-gnu", std::env::consts::ARCH),
                 "id":42, "state":"uploaded", "size":expected.size, "digest":format!("sha256:{}", expected.digest)}
            ]
        });
        let eligible = |value| package(&serde_json::from_value(value).unwrap(), &version);
        assert_eq!(eligible(data.clone()), Some(expected));
        for (pointer, replacement) in [
            ("/immutable", json!(false)),
            ("/assets/1/id", json!(0)),
            ("/assets/0/digest", Value::Null),
            ("/assets/1/digest", json!("sha256:00")),
            ("/assets/1/state", json!("new")),
            ("/assets/1/size", json!(MAX_SIZE + 1)),
            ("/assets/1/name", json!("looseleaf")),
            ("/assets/0/size", json!(0)),
        ] {
            let mut invalid = data.clone();
            *invalid.pointer_mut(pointer).unwrap() = replacement;
            assert!(eligible(invalid).is_none());
        }
        let mut dup = data.clone();
        dup["assets"]
            .as_array_mut()
            .unwrap()
            .push(data["assets"][1].clone());
        assert!(eligible(dup).is_none());
        assert!(
            package(
                &serde_json::from_value(data).unwrap(),
                &Version::parse(CURRENT).unwrap()
            )
            .is_none()
        );
    }

    #[test]
    fn only_the_github_asset_cdn_can_receive_a_redirect() {
        assert!(allowed_redirect(
            "https://release-assets.githubusercontent.com/asset?signature=example"
        ));
        for url in [
            "http://release-assets.githubusercontent.com/asset",
            "https://release-assets.githubusercontent.com.evil.invalid/",
            "https://release-assets.githubusercontent.com@127.0.0.1/",
            "https://user@release-assets.githubusercontent.com/",
            "https://release-assets.githubusercontent.com:444/",
            "file:///tmp/untrusted",
        ] {
            assert!(!allowed_redirect(url));
        }
    }

    #[test]
    fn staging_rejects_wrong_bytes_wrong_machine_and_partial_or_extra_data() {
        if machine().is_none() {
            return;
        }
        let (bytes, package) = artifact();
        assert!(stage(&bytes[..], &package).is_ok());
        assert!(stage(&bytes[..bytes.len() - 1], &package).is_err());
        let mut extra = bytes.clone();
        extra.push(5);
        assert!(stage(&extra[..], &package).is_err());
        let mut tampered = bytes;
        tampered[256] ^= 1;
        assert!(stage(&tampered[..], &package).is_err());

        // Each header must independently fail with the correct size and digest.
        for (offset, field) in [
            (0, "magic"),
            (4, "class"),
            (5, "endianness"),
            (6, "version"),
            (16, "type"),
            (18, "machine"),
        ] {
            let (mut bytes, mut package) = artifact();
            bytes[offset] = 0;
            package.digest = format!("{:x}", Sha256::digest(&bytes));
            assert!(
                stage(&bytes[..], &package).is_err(),
                "accepted wrong ELF {field}"
            );
        }
    }

    fn fixture() -> (tempfile::TempDir, PathBuf, fs::Metadata) {
        let home = tempfile::tempdir().unwrap();
        let target = home.path().join(".local/bin/looseleaf");
        fs::create_dir_all(target.parent().unwrap()).unwrap();
        fs::write(&target, "original").unwrap();
        fs::set_permissions(&target, fs::Permissions::from_mode(0o755)).unwrap();
        let meta = target.metadata().unwrap();
        (home, target, meta)
    }

    #[test]
    fn desktop_requires_opt_in_exact_inode_owner_and_protected_paths() {
        let (home, target, meta) = fixture();
        let check = || desktop(home.path(), &meta, meta.uid());
        assert!(check().is_err());
        xattr::set(&target, FLAG, CHANNEL).unwrap();
        assert!(check().is_ok());
        assert!(desktop(home.path(), &meta, meta.uid() + 1).is_err());
        let sibling = home.path().join("unrelated");
        fs::hard_link(&target, &sibling).unwrap();
        assert!(check().is_err());
        fs::remove_file(&sibling).unwrap();
        fs::set_permissions(&target, fs::Permissions::from_mode(0o775)).unwrap();
        assert!(check().is_err());
        fs::set_permissions(&target, fs::Permissions::from_mode(0o755)).unwrap();
        fs::rename(&target, &sibling).unwrap();
        symlink(&sibling, &target).unwrap();
        assert!(check().is_err());
        fs::remove_file(&target).unwrap();
        fs::copy(&sibling, &target).unwrap();
        xattr::set(&target, FLAG, CHANNEL).unwrap();
        assert!(check().is_err());
    }

    #[test]
    fn cancellation_and_tampered_or_superseded_downloads_do_not_replace_files() {
        if machine().is_none() {
            return;
        }
        let (home, target, meta) = fixture();
        xattr::set(&target, FLAG, CHANNEL).unwrap();
        let check = || desktop(home.path(), &meta, meta.uid());
        let (bytes, package) = artifact();
        stage(&bytes[..], &package).unwrap().schedule();
        assert!(PENDING.lock().unwrap().is_some());
        cancel_install();
        assert!(PENDING.lock().unwrap().is_none());
        let mut verified = stage(&bytes[..], &package).unwrap();
        verified.file.write_all(b"extra").unwrap();
        assert!(verified.install(check).is_err());
        assert_eq!(fs::read(&target).unwrap(), b"original");
        let calls = std::cell::Cell::new(0);
        assert!(
            stage(&bytes[..], &package)
                .unwrap()
                .install(|| {
                    if calls.replace(1) == 1 {
                        fs::rename(&target, home.path().join("existing")).unwrap();
                        fs::write(&target, "replacement").unwrap();
                    }
                    check()
                })
                .is_err()
        );
        assert_eq!(fs::read(&target).unwrap(), b"replacement");
        assert_eq!(fs::read(home.path().join("existing")).unwrap(), b"original");
        assert_eq!(fs::read_dir(target.parent().unwrap()).unwrap().count(), 1);
    }

    #[test]
    fn verified_copy_replaces_only_the_opted_in_executable_and_keeps_the_marker() {
        if machine().is_none() {
            return;
        }
        let (home, target, meta) = fixture();
        xattr::set(&target, FLAG, CHANNEL).unwrap();
        let keep = target.with_file_name("keep");
        fs::write(&keep, "unrelated").unwrap();
        let (bytes, package) = artifact();
        let verified = stage(&bytes[..], &package).unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"original");
        verified
            .install(|| desktop(home.path(), &meta, meta.uid()))
            .unwrap();
        assert_eq!(fs::read(&target).unwrap(), bytes);
        assert_eq!(fs::read(&keep).unwrap(), b"unrelated");
        let updated = target.metadata().unwrap();
        assert!(desktop(home.path(), &updated, meta.uid()).is_ok());
        assert_ne!(updated.ino(), meta.ino());
        assert_eq!(updated.mode() & 0o777, 0o755);
    }
}
