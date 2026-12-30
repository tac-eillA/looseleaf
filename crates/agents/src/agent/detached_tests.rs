//! Real detached descendants for the Unix process-tree and pipe tests.
use std::{env, fs, io::Read, path::PathBuf, process::Command, thread, time::Duration};
use tempfile::TempDir;

const ROOT: &str = "LOOSELEAF_TEST_DETACHED_DIR";

pub(super) struct Detached {
    dir: TempDir,
}

impl Detached {
    pub(super) fn new() -> Self {
        Self {
            dir: tempfile::tempdir().unwrap(),
        }
    }

    pub(super) fn command(&self, leader: &str, stdin: bool) -> Command {
        // Preserve stdin before the asynchronous shell command gets /dev/null.
        // fd 4 holds the real stdout while libtest writes to /dev/null. The
        // intermediate shell exits to exercise reparenting as well as setsid.
        let mut command = Command::new("/bin/sh");
        let script = format!(
            r#"
            exec 3<&0
            ("$1" --ignored --exact agent::detached_tests::pipe_holder <&3 4>&1 >/dev/null &)
            n=0
            until [ -f "$LOOSELEAF_TEST_DETACHED_DIR/ready" ]; do
                n=$((n + 1))
                [ "$n" -le 200 ] || exit 91
                sleep 0.01
            done
            {leader}
        "#
        );
        command
            .arg("-c")
            .arg(script)
            .arg("sh")
            .arg(env::current_exe().unwrap())
            .env(ROOT, self.dir.path())
            .env("LOOSELEAF_TEST_PIPE_STDIN", if stdin { "1" } else { "0" });
        command
    }

    pub(super) fn assert_ready(&self) {
        assert_eq!(
            fs::read(self.dir.path().join("ready"))
                .expect("detached helper did not acquire the pipes"),
            b"ready"
        );
    }

    #[cfg(target_os = "linux")]
    pub(super) fn assert_killed(&self) {
        self.assert_ready();
        thread::sleep(Duration::from_millis(850));
        assert!(
            !self.dir.path().join("survived").exists(),
            "detached descendant survived cleanup"
        );
    }
}

#[test]
#[ignore = "child process for Unix detached-pipe tests"]
fn pipe_holder() {
    let root = PathBuf::from(env::var_os(ROOT).expect("helper directory"));
    // SAFETY: only the test subprocess changes session. fstat initializes the
    // supplied stat buffer on success and does not take ownership of the fd.
    assert_ne!(
        unsafe { libc::setsid() },
        -1,
        "{}",
        std::io::Error::last_os_error()
    );
    let check_pipe = |fd| {
        let mut stat = std::mem::MaybeUninit::<libc::stat>::uninit();
        assert_eq!(unsafe { libc::fstat(fd, stat.as_mut_ptr()) }, 0);
        assert_eq!(
            unsafe { stat.assume_init() }.st_mode & libc::S_IFMT,
            libc::S_IFIFO
        );
    };
    check_pipe(4);
    check_pipe(2);
    if env::var("LOOSELEAF_TEST_PIPE_STDIN").unwrap() == "1" {
        check_pipe(0);
        let mut byte = [0];
        std::io::stdin().read_exact(&mut byte).unwrap();
        assert_eq!(byte, [b'x']);
    }
    fs::write(root.join("ready"), b"ready").unwrap();
    thread::sleep(Duration::from_millis(650));
    if root.exists() {
        fs::write(root.join("survived"), b"alive").unwrap();
    }
    thread::sleep(Duration::from_secs(2));
}

#[test]
fn unmanaged_detached_helper_survives_leader_exit() {
    let fixture = Detached::new();
    let mut leader = fixture
        .command("exit 0", false)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    assert!(leader.wait().unwrap().success());
    fixture.assert_ready();
    let deadline = std::time::Instant::now() + Duration::from_secs(3);
    while !fixture.dir.path().join("survived").exists() {
        assert!(
            std::time::Instant::now() < deadline,
            "unmanaged descendant failed to write its marker"
        );
        thread::sleep(Duration::from_millis(10));
    }
}
