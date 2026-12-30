use super::*;
use std::{fs, process::Command};

fn workspace() -> tempfile::TempDir {
    tempfile::tempdir_in(crate::disk::canonicalize(std::env::temp_dir()).unwrap()).unwrap()
}

fn git(root: &Path, args: &[&str]) {
    let binary = crate::agent::host::resolve_cli("LOOSELEAF_GIT_CLI", "git").unwrap();
    let mut cmd = Command::new(binary);
    cmd.env_clear().current_dir(root);
    for key in ["PATH", "SystemRoot", "WINDIR", "TEMP", "TMP"] {
        if let Some(value) = std::env::var_os(key) {
            cmd.env(key, value);
        }
    }
    let output = cmd
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env(
            "GIT_CONFIG_GLOBAL",
            if cfg!(windows) { "NUL" } else { "/dev/null" },
        )
        .args([
            "-c",
            "user.name=Fixture",
            "-c",
            "user.email=fixture@example.invalid",
            "-c",
            "core.autocrlf=false",
            "-c",
            "core.hooksPath=",
            "-c",
            "commit.gpgSign=false",
        ])
        .args(args)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{args:?} · {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

fn repository(root: &Path) {
    git(root, &["init", "-b", "main"]);
    fs::write(root.join("file.txt"), "committed\n").unwrap();
    git(root, &["add", "file.txt"]);
    git(root, &["commit", "-m", "initial fixture"]);
    git(root, &["branch", "spare"]);
}

#[test]
fn dirty_preimage_survives_selective_restore_and_git_index_is_untouched() {
    let tmp = workspace();
    let root = tmp.path();
    repository(root);
    let file = root.join("file.txt");
    fs::write(&file, "staged\n").unwrap();
    git(root, &["add", "file.txt"]);
    fs::write(&file, "my edit\n").unwrap();
    let index = fs::read(root.join(".git/index")).unwrap();
    let history = History::default();
    history
        .around_build(root, || {
            fs::write(&file, "built\n")?;
            fs::write(root.join("new"), "other")?;
            Ok(())
        })
        .unwrap();
    let repo = Repository::inspect(root).unwrap();
    assert!(repo.status.contains("MM file.txt"));
    assert!(repo.status.contains("?? new"));
    assert!(repo.branches.contains("* main") && repo.branches.contains("spare"));
    assert!(repo.commits.contains("initial fixture"));
    assert!(repo.staged.contains("-committed") && repo.staged.contains("+staged"));
    assert!(repo.unstaged.contains("-staged") && repo.unstaged.contains("+built"));
    let review = &history.reviews(root)[0];
    assert_eq!(review.changes.len(), 2);
    assert_eq!(
        review.changes[0].preview(),
        "From line 1\n- my edit\n+ built\n"
    );
    history.restore(root, review.id, 0).unwrap();
    assert_eq!(fs::read_to_string(&file).unwrap(), "my edit\n");
    assert_eq!(fs::read_to_string(root.join("new")).unwrap(), "other");
    assert_eq!(fs::read(root.join(".git/index")).unwrap(), index);
    assert!(history.restore(root, review.id, 0).is_err());
}

#[test]
fn plain_workspace_add_delete_and_failure_are_reviewable() {
    let tmp = workspace();
    let root = tmp.path();
    fs::write(root.join("deleted"), [0, 1, 2]).unwrap();
    let history = History::default();
    assert!(
        history
            .around_build(root, || {
                fs::remove_file(root.join("deleted"))?;
                fs::write(root.join("added"), "new")?;
                anyhow::bail!("simulated provider error")
            })
            .is_err()
    );
    let review = &history.reviews(root)[0];
    assert_eq!(review.changes[0].kind(), "Added");
    assert_eq!(review.changes[1].kind(), "Deleted");
    assert!(review.changes[1].preview().contains("Binary"));
    history.restore(root, review.id, 0).unwrap();
    assert!(!root.join("added").exists());
    history.restore(root, review.id, 1).unwrap();
    assert_eq!(fs::read(root.join("deleted")).unwrap(), [0, 1, 2]);
}

#[test]
fn stale_restore_never_overwrites_later_edits_or_another_workspace() {
    let tmp = workspace();
    let root = tmp.path();
    let other = workspace();
    let history = History::default();
    fs::write(root.join("edit"), "before").unwrap();
    fs::write(root.join("lost"), "before").unwrap();
    history
        .around_build(root, || {
            fs::write(root.join("edit"), "build")?;
            fs::remove_file(root.join("lost"))?;
            fs::write(root.join("new"), "build")?;
            Ok(())
        })
        .unwrap();
    let review = &history.reviews(root)[0];
    assert_eq!(review.changes.len(), 3);
    assert!(history.restore(other.path(), review.id, 0).is_err());
    for (i, change) in review.changes.iter().enumerate() {
        let path = root.join(change.path());
        fs::write(&path, "later").unwrap();
        assert!(history.restore(root, review.id, i).is_err());
        assert_eq!(fs::read_to_string(path).unwrap(), "later");
    }
}

#[test]
fn git_state_guards_restore_before_and_after_build() {
    let tmp = workspace();
    let root = tmp.path();
    repository(root);
    let history = History::default();
    history
        .around_build(root, || {
            fs::write(root.join("new"), "first")?;
            Ok(())
        })
        .unwrap();
    let review = &history.reviews(root)[0];
    git(root, &["switch", "spare"]);
    assert!(history.restore(root, review.id, 0).is_err());
    git(root, &["switch", "main"]);
    git(root, &["add", "new"]);
    assert!(history.restore(root, review.id, 0).is_err());
    history
        .around_build(root, || {
            fs::write(root.join("new"), "second")?;
            git(root, &["add", "new"]);
            Ok(())
        })
        .unwrap();
    let review = &history.reviews(root)[0];
    assert!(review.warning.is_some());
    assert!(history.restore(root, review.id, 0).is_err());
    assert_eq!(fs::read_to_string(root.join("new")).unwrap(), "second");
}

#[test]
fn skipped_files_and_changing_file_types_never_become_additions() {
    let tmp = workspace();
    let root = tmp.path();
    let history = History::default();
    fs::File::create(root.join("big"))
        .unwrap()
        .set_len(4 * 1024 * 1024 + 1)
        .unwrap();
    history
        .around_build(root, || {
            fs::create_dir(root.join("target"))?;
            fs::write(root.join("target/fixture"), "generated")?;
            for name in ["Looseleaf Data", "Aero Data"] {
                fs::create_dir(root.join(name))?;
                fs::write(root.join(name).join("input.txt"), "private")?;
            }
            fs::write(root.join(".env.test"), "fixture")?;
            fs::write(root.join("big"), "short now")?;
            Ok(())
        })
        .unwrap();
    let review = &history.reviews(root)[0];
    assert!(review.skipped >= 2);
    assert!(review.changes.is_empty());
}

#[test]
fn bounded_review_history_and_overlapping_writes() {
    let tmp = workspace();
    let root = tmp.path();
    let history = History::default();
    for n in 0..5 {
        history
            .around_build(root, || {
                assert!(
                    history
                        .around_build(root, || panic!("nested dispatch"))
                        .is_err()
                );
                if let Some(review) = history.reviews(root).first() {
                    assert!(history.restore(root, review.id, 0).is_err());
                }
                fs::write(root.join("a"), n.to_string())?;
                Ok(())
            })
            .unwrap();
    }
    assert_eq!(history.reviews(root).len(), 3);
    let missing = root.join("missing");
    assert!(
        history
            .around_build(&missing, || panic!("unsafe dispatch"))
            .is_err()
    );
}

#[cfg(unix)]
#[test]
fn parent_symlink_swap_and_hardlink_after_build_are_refused() {
    let tmp = workspace();
    let root = tmp.path();
    let other = workspace();
    let history = History::default();
    fs::create_dir(root.join("dir")).unwrap();
    history
        .around_build(root, || {
            fs::write(root.join("dir/inside"), "first")?;
            fs::write(root.join("file"), "second")?;
            Ok(())
        })
        .unwrap();
    let review = &history.reviews(root)[0];
    fs::rename(root.join("dir"), root.join("moved")).unwrap();
    std::os::unix::fs::symlink(other.path(), root.join("dir")).unwrap();
    fs::write(other.path().join("inside"), "first").unwrap();
    fs::hard_link(root.join("file"), root.join("link")).unwrap();
    assert!(history.restore(root, review.id, 0).is_err());
    assert!(history.restore(root, review.id, 1).is_err());
    assert!(other.path().join("inside").exists() && root.join("file").exists());
}

#[cfg(unix)]
#[test]
fn inspection_does_not_execute_filters_or_external_diff() {
    let tmp = workspace();
    let root = tmp.path();
    repository(root);
    git(root, &["config", "filter.bad.clean", "touch UNEXPECTED"]);
    git(root, &["config", "diff.external", "touch UNEXPECTED"]);
    git(root, &["config", "core.fsmonitor", "touch UNEXPECTED"]);
    fs::write(root.join(".gitattributes"), "*.txt filter=bad\n").unwrap();
    fs::write(root.join("file.txt"), "changed").unwrap();
    let repo = Repository::inspect(root).unwrap();
    assert!(repo.unstaged.contains("+changed"));
    assert!(!root.join("UNEXPECTED").exists());
}

#[test]
fn git_views_are_scoped_to_the_open_folder() {
    let tmp = workspace();
    let root = tmp.path();
    repository(root);
    let sub = root.join("project");
    fs::create_dir(&sub).unwrap();
    fs::write(sub.join("inside"), "inside\n").unwrap();
    git(root, &["add", "project"]);
    git(root, &["commit", "-m", "nested fixture"]);
    fs::write(root.join("file.txt"), "outside\n").unwrap();
    fs::write(sub.join("inside"), "local change\n").unwrap();
    let view = Repository::inspect(&sub).unwrap();
    assert!(view.status.contains("inside") && !view.status.contains("file.txt"));
    assert!(view.unstaged.contains("+local change") && !view.unstaged.contains("outside"));
    assert!(view.commits.contains("nested fixture") && !view.commits.contains("initial fixture"));
}

#[test]
fn failed_post_scan_preserves_a_read_only_preimage() {
    let tmp = workspace();
    let root = tmp.path().join("root");
    fs::create_dir(&root).unwrap();
    fs::write(root.join("file"), "original text").unwrap();
    let history = History::default();
    history
        .around_build(&root, || {
            fs::rename(&root, tmp.path().join("moved"))?;
            Ok(())
        })
        .unwrap();
    let review = &history.reviews(&root)[0];
    assert!(review.warning.is_some());
    assert!(review.changes[0].preview().contains("original text"));
    assert!(history.restore(&root, review.id, 0).is_err());
}

#[cfg(unix)]
#[test]
fn restores_modes_and_refuses_permission_changes_after_build() {
    use std::os::unix::fs::PermissionsExt;
    let tmp = workspace();
    let root = tmp.path();
    let file = root.join("script");
    fs::write(&file, "do something").unwrap();
    let mode = |m| fs::set_permissions(&file, fs::Permissions::from_mode(m));
    mode(0o750).unwrap();
    let history = History::default();
    history
        .around_build(root, || {
            mode(0o600)?;
            Ok(())
        })
        .unwrap();
    let review = &history.reviews(root)[0];
    assert_eq!(review.changes.len(), 1);
    mode(0o640).unwrap();
    assert!(history.restore(root, review.id, 0).is_err());
    mode(0o600).unwrap();
    history.restore(root, review.id, 0).unwrap();
    assert_eq!(
        fs::metadata(&file).unwrap().permissions().mode() & 0o777,
        0o750
    );
}
