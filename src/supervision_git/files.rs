//! Resolve each path component from an open directory. Do not follow
//! symlinks, copy hard links, or overwrite a file created during restore.
use anyhow::{Result, anyhow, bail, ensure};
use cap_fs_ext::{DirExt, FollowSymlinks, MetadataExt, OpenOptionsFollowExt};
use cap_std::fs::{Dir, Metadata, OpenOptions, Permissions};
use std::{
    collections::BTreeMap,
    ffi::OsStr,
    io::{ErrorKind, Read, Write},
    path::{Component, Path, PathBuf},
};
use uuid::Uuid;

const MAX_FILE: usize = 4 * 1024 * 1024;
const MAX_DATA: usize = 64 * 1024 * 1024;
const MAX_ENTRIES: usize = 20_000;

#[derive(Copy, Clone, Eq, PartialEq)]
pub(super) struct Identity(u64, u64);

fn identity(meta: &Metadata) -> Identity {
    Identity(meta.dev(), meta.ino())
}

#[derive(PartialEq, Eq)]
pub(super) struct Image {
    pub bytes: Vec<u8>,
    pub permissions: Permissions,
    id: Identity,
    modified: cap_std::time::SystemTime,
}

impl Image {
    pub fn same_contents(&self, other: &Image) -> bool {
        self.bytes == other.bytes && self.permissions == other.permissions
    }
}

pub(super) struct Tree {
    pub root: Identity,
    // Keep an explicit marker for excluded files. A path that changes type
    // or grows past the file limit must never appear to be added or deleted.
    pub files: BTreeMap<PathBuf, Option<Image>>,
    pub skipped: usize,
    count: usize,
    bytes: usize,
}

fn directory(path: &Path) -> Result<Dir> {
    ensure!(path.is_absolute(), "An absolute workspace is required.");
    let mut parts = path.components().peekable();
    let mut drive = PathBuf::new();
    while let Some(c @ (Component::Prefix(_) | Component::RootDir)) = parts.peek() {
        drive.push(c);
        parts.next();
    }
    let mut dir = Dir::open_ambient_dir(drive, cap_std::ambient_authority())?;
    for part in parts {
        let Component::Normal(name) = part else {
            bail!("Invalid workspace path.")
        };
        dir = dir.open_dir_nofollow(name)?;
    }
    Ok(dir)
}

fn read(dir: &Dir, name: &OsStr) -> Result<Option<Image>> {
    let metadata = dir.symlink_metadata(name)?;
    if !metadata.is_file() || metadata.len() > MAX_FILE as u64 {
        return Ok(None);
    }
    let mut options = OpenOptions::new();
    options.read(true).follow(FollowSymlinks::No);
    #[cfg(unix)]
    {
        use cap_std::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NONBLOCK | libc::O_NOCTTY);
    }
    let mut file = dir.open_with(name, &options)?;
    let meta = file.metadata()?;
    if !meta.is_file() || meta.nlink() != 1 || meta.len() > MAX_FILE as u64 {
        return Ok(None);
    }
    #[cfg(unix)]
    {
        use cap_std::fs::PermissionsExt;
        if meta.permissions().mode() & 0o7000 != 0 {
            return Ok(None);
        }
    }
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    (&mut file)
        .take((MAX_FILE + 1) as u64)
        .read_to_end(&mut bytes)?;
    let fresh = file.metadata()?;
    ensure!(
        bytes.len() as u64 == meta.len()
            && fresh.len() == meta.len()
            && fresh.modified()? == meta.modified()?
            && fresh.nlink() == 1,
        "A file changed during capture."
    );
    Ok(Some(Image {
        bytes,
        permissions: meta.permissions(),
        id: identity(&meta),
        modified: meta.modified()?,
    }))
}

fn excluded(name: &OsStr) -> bool {
    let name = name.to_string_lossy().to_ascii_lowercase();
    matches!(
        name.as_str(),
        ".git"
            | ".hg"
            | ".svn"
            | ".direnv"
            | ".venv"
            | "__pycache__"
            | "node_modules"
            | "target"
            | "dist"
            | "looseleaf data"
            | "aero data"
            | ".env"
            | ".ssh"
            | ".netrc"
            | ".npmrc"
    ) || name.starts_with(".env.")
        || name.starts_with(".looseleaf-restore-")
        || name.starts_with(".aero-restore-")
}

impl Tree {
    pub fn capture(path: &Path) -> Result<Self> {
        let dir = directory(path)
            .map_err(|_| anyhow!("Cannot open the workspace without following links."))?;
        let mut tree = Self {
            root: identity(&dir.dir_metadata()?),
            files: BTreeMap::new(),
            skipped: 0,
            count: 0,
            bytes: 0,
        };
        tree.visit(&dir, Path::new(""), 0)?;
        Ok(tree)
    }

    fn visit(&mut self, dir: &Dir, parent: &Path, depth: usize) -> Result<()> {
        ensure!(depth <= 80, "Checkpoint exceeds 80 directory levels.");
        for item in dir.entries()? {
            let entry = item?;
            self.count += 1;
            ensure!(
                self.count <= MAX_ENTRIES,
                "Checkpoint exceeds 20,000 entries."
            );
            let name = entry.file_name();
            if excluded(&name) {
                self.skipped += 1;
                continue;
            }
            let path = parent.join(&name);
            if entry.file_type()?.is_dir() {
                self.visit(&dir.open_dir_nofollow(&name)?, &path, depth + 1)?;
            } else {
                let version = read(dir, &name)?;
                if let Some(image) = &version {
                    self.bytes += image.bytes.len();
                    ensure!(self.bytes <= MAX_DATA, "Checkpoint exceeds 64 MiB.");
                } else {
                    self.skipped += 1;
                }
                self.files.insert(path, version);
            }
        }
        Ok(())
    }
}

fn stage(parent: &Dir, name: &str, image: &Image) -> Result<()> {
    let mut options = OpenOptions::new();
    options
        .create_new(true)
        .write(true)
        .follow(FollowSymlinks::No);
    #[cfg(unix)]
    {
        use cap_std::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = parent.open_with(name, &options)?;
    let result = file
        .write_all(&image.bytes)
        .and_then(|()| file.set_permissions(image.permissions.clone()))
        .and_then(|()| file.sync_all());
    if let Err(err) = result {
        let _ = parent.remove_file(name);
        return Err(err.into());
    }
    Ok(())
}

pub(super) fn restore(root: &Path, expected_root: Identity, change: &super::Change) -> Result<()> {
    let mut dir = directory(root)?;
    ensure!(
        identity(&dir.dir_metadata()?) == expected_root,
        "Workspace was replaced."
    );
    let mut parts = change.path.components();
    let Some(Component::Normal(leaf)) = parts.next_back() else {
        bail!("Invalid path.")
    };
    for part in parts {
        let Component::Normal(name) = part else {
            bail!("Invalid directory.")
        };
        dir = dir
            .open_dir_nofollow(name)
            .map_err(|_| anyhow!("Parent folder changed or is missing."))?;
    }
    if let Some(after) = &change.after {
        ensure!(
            read(&dir, leaf).ok().flatten().as_ref() == Some(after),
            "File changed since the build. Your later edits were kept."
        );
    } else {
        ensure!(
            matches!(dir.symlink_metadata(leaf), Err(err) if err.kind() == ErrorKind::NotFound),
            "Path is no longer absent. Your later edits were kept."
        );
    }
    let staged = format!(".looseleaf-restore-{}", Uuid::new_v4());
    if let Some(before) = &change.before {
        stage(&dir, &staged, before)?;
    }
    let result = replace(&dir, leaf, &staged, change);
    if change.before.is_some() {
        let _ = dir.remove_file(&staged);
    }
    result
}

fn replace(dir: &Dir, leaf: &OsStr, staged: &str, change: &super::Change) -> Result<()> {
    let backup = format!(".looseleaf-restore-{}", Uuid::new_v4());
    let publish = || -> Result<()> {
        if change.before.is_some() {
            // Atomic no-clobber publication, including a previously deleted file.
            dir.hard_link(staged, dir, leaf)?;
        }
        Ok(())
    };
    let Some(after) = &change.after else {
        return publish();
    };
    dir.rename(leaf, dir, &backup)?;
    // Validate what actually moved, not just what was at the path when
    // the user pressed Restore. Never unlink a competing writer's file.
    let unchanged = read(dir, OsStr::new(&backup)).ok().flatten().as_ref() == Some(after);
    if !unchanged || publish().is_err() {
        if dir.hard_link(&backup, dir, leaf).is_err() {
            bail!("Restore interrupted. The moved entry was kept beside the file as {backup}.");
        }
        dir.remove_file(&backup)?;
        bail!("Could not safely replace this file. The original was kept.");
    }
    if dir.remove_file(&backup).is_err() {
        bail!("Restored, but a copy of the build version remains beside it as {backup}.");
    }
    Ok(())
}
