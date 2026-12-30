//! Open each component through its parent descriptor. Neither the watched
//! files nor the SQLite snapshot may resolve aliases outside the reviewed data folder.

use std::{
    fs::File,
    io::{Read, Write},
    path::{Component, Path, PathBuf},
};

use anyhow::{Result, anyhow, bail, ensure};
use cap_fs_ext::{DirExt, FollowSymlinks, MetadataExt, OpenOptionsFollowExt};
use cap_std::fs::{Dir, OpenOptions};
use rusqlite::{Connection, MAIN_DB, config::DbConfig, limits::Limit, types::ValueRef};
use serde_json::{Value, json};

use super::MAX_BYTES;

pub(crate) fn validate_path(path: &str) -> Result<()> {
    ensure!(
        (1..=240).contains(&path.len()),
        "Use a short, relative path in the data folder."
    );
    for part in path.split('/') {
        let stem = part
            .split('.')
            .next()
            .unwrap_or("")
            .trim()
            .to_ascii_uppercase();
        ensure!(
            !stem.is_empty()
                && !part.ends_with(['.', ' '])
                && !part.starts_with(' ')
                && part
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b" ._-".contains(&b))
                && !matches!(stem.as_str(), "CON" | "AUX" | "PRN" | "NUL")
                && !((stem.starts_with("COM") || stem.starts_with("LPT"))
                    && stem.len() == 4
                    && stem.as_bytes()[3].is_ascii_digit()),
            "Use plain filenames in the data folder, without hidden files or traversal."
        );
    }
    Ok(())
}

pub(crate) fn data_dir(root: &Path) -> Result<Dir> {
    ensure!(root.is_absolute(), "Select an absolute workspace path.");
    let mut drive = PathBuf::new();
    let mut parts = root.components().peekable();
    while let Some(part @ (Component::Prefix(_) | Component::RootDir)) = parts.peek() {
        drive.push(part);
        parts.next();
    }
    let mut dir = Dir::open_ambient_dir(drive, cap_std::ambient_authority())?;
    for part in parts {
        let Component::Normal(name) = part else {
            bail!("Invalid workspace path.");
        };
        dir = dir.open_dir_nofollow(name)?;
    }
    Ok(dir)
}

pub(crate) fn file_target<'a>(root: &Path, path: &'a str) -> Result<(Dir, &'a str)> {
    validate_path(path)?;
    let mut dir = data_dir(root)?;
    let mut parts = path.split('/');
    let name = parts.next_back().unwrap();
    for part in parts {
        dir = dir.open_dir_nofollow(part)?;
    }
    Ok((dir, name))
}

pub(crate) fn open_input(root: &Path, path: &str) -> Result<File> {
    let (dir, name) = file_target(root, path)?;
    ensure!(
        dir.symlink_metadata(name)?.is_file(),
        "Expected a regular file."
    );
    let mut options = OpenOptions::new();
    options.read(true).follow(FollowSymlinks::No);
    #[cfg(unix)]
    {
        use cap_std::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NONBLOCK | libc::O_NOCTTY);
    }
    let file = dir.open_with(name, &options)?;
    let meta = file.metadata()?;
    ensure!(
        meta.is_file() && meta.nlink() == 1,
        "Expected a regular file without links."
    );
    Ok(file.into_std())
}

pub(super) fn read(root: &Path, path: &str) -> Result<Value> {
    let mut text = String::new();
    open_input(root, path)?
        .take((MAX_BYTES + 1) as u64)
        .read_to_string(&mut text)?;
    ensure!(text.len() <= MAX_BYTES, "File too large.");
    Ok(Value::String(text))
}

pub(super) fn create(root: &Path, path: &str, bytes: &[u8]) -> Result<Value> {
    ensure!(bytes.len() <= MAX_BYTES, "File too large.");
    let (dir, name) = file_target(root, path)?;
    let mut options = OpenOptions::new();
    options
        .write(true)
        .create_new(true)
        .follow(FollowSymlinks::No);
    #[cfg(unix)]
    {
        use cap_std::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = dir.open_with(name, &options)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    Ok(json!({"bytes": bytes.len()}))
}

// SQLite never receives a path (including any sidecar files) or SQL from
// the workflow. Read only a small standalone snapshot of an ordinary table.
pub(super) fn sqlite(root: &Path, path: &str, table: &str) -> Result<Value> {
    let input = open_input(root, path)?;
    let len = input.metadata()?.len();
    ensure!(
        (100..=8 * 1024 * 1024).contains(&len),
        "Invalid SQLite snapshot size."
    );
    let mut db = Connection::open_in_memory()?;
    db.deserialize_read_exact(MAIN_DB, input, len as usize, true)?;
    db.set_db_config(DbConfig::SQLITE_DBCONFIG_DEFENSIVE, true)?;
    db.set_db_config(DbConfig::SQLITE_DBCONFIG_ENABLE_VIEW, false)?;
    db.set_db_config(DbConfig::SQLITE_DBCONFIG_ENABLE_TRIGGER, false)?;
    db.set_db_config(DbConfig::SQLITE_DBCONFIG_TRUSTED_SCHEMA, false)?;
    db.set_limit(Limit::SQLITE_LIMIT_LENGTH, MAX_BYTES as i32)?;
    db.set_limit(Limit::SQLITE_LIMIT_COLUMN, 64)?;
    db.set_limit(Limit::SQLITE_LIMIT_ATTACHED, 0)?;
    db.set_limit(Limit::SQLITE_LIMIT_EXPR_DEPTH, 32)?;
    db.set_limit(Limit::SQLITE_LIMIT_VDBE_OP, 10_000)?;
    db.execute_batch("PRAGMA temp_store=memory; PRAGMA query_only=ON;")?;
    let mut steps = 0;
    db.progress_handler(
        1_000,
        Some(move || {
            steps += 1;
            steps > 500
        }),
    )?;
    // The built-in pragma distinguishes virtual tables, views and shadows.
    let mut tables = db.prepare("PRAGMA main.table_list")?;
    let mut rows = tables.query([])?;
    let mut found = false;
    while let Some(row) = rows.next()? {
        if row.get_ref(1)?.as_str()? == table && row.get_ref(2)?.as_str()? == "table" {
            found = true;
            break;
        }
    }
    ensure!(found, "Choose an ordinary SQLite table.");
    let mut stmt = db.prepare(&format!("SELECT * FROM main.\"{table}\" LIMIT 100"))?;
    let names: Vec<_> = stmt.column_names().map(str::to_owned).collect();
    let mut rows = stmt.query([])?;
    let mut result = Vec::new();
    let mut remaining = MAX_BYTES;
    while let Some(row) = rows.next()? {
        let mut fields = serde_json::Map::new();
        for (i, name) in names.iter().enumerate() {
            let val = match row.get_ref(i)? {
                ValueRef::Null => Value::Null,
                ValueRef::Integer(n) => Value::from(n),
                ValueRef::Real(n) if n.is_finite() => Value::from(n),
                ValueRef::Text(text) => Value::from(std::str::from_utf8(text)?),
                _ => bail!("Unsupported SQLite value."),
            };
            remaining = remaining
                .checked_sub(name.len() + val.as_str().map_or(1, str::len))
                .ok_or_else(|| anyhow!("Result too large."))?;
            fields.insert(name.clone(), val);
        }
        result.push(Value::Object(fields));
    }
    Ok(Value::Array(result))
}
