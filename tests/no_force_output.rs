//! Real CLI regression tests for no-clobber output. All entries are temporary.
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Barrier;
use std::time::{SystemTime, UNIX_EPOCH};

struct TempDir(PathBuf);
impl TempDir {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let stamp = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let path = std::env::temp_dir().join(format!(
            "textify-no-clobber-{}-{stamp}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn file(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn run(input: &Path, output: &Path, force: bool) -> Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_textify"));
    cmd.arg("--quiet").arg("--output").arg(output);
    if force {
        cmd.arg("--force");
    }
    cmd.arg(input).output().unwrap()
}

fn assert_no_clobber(result: Output) {
    assert_eq!(result.status.code(), Some(1), "{result:?}");
    assert!(
        String::from_utf8_lossy(&result.stderr).contains("already exists"),
        "{result:?}"
    );
}

#[test]
fn existing_output_is_preserved_and_explicit_force_still_works() {
    let dir = TempDir::new();
    let input = dir.file("input.txt");
    let output = dir.file("output.txt");
    fs::write(&input, b" new   content ").unwrap();
    assert!(run(&input, &output, false).status.success());
    assert_eq!(fs::read(&output).unwrap(), b"new content\n");

    fs::write(&output, b"sentinel").unwrap();
    assert_no_clobber(run(&input, &output, false));
    assert_eq!(fs::read(&output).unwrap(), b"sentinel");

    assert!(run(&input, &output, true).status.success());
    assert_eq!(fs::read(&output).unwrap(), b"new content\n");
    assert_eq!(fs::read(&input).unwrap(), b" new   content ");
}

#[cfg(unix)]
#[test]
fn dangling_output_symlink_does_not_create_its_target() {
    let dir = TempDir::new();
    let input = dir.file("input.txt");
    let target = dir.file("absent-target.txt");
    let link = dir.file("output.txt");
    fs::write(&input, b"new").unwrap();
    std::os::unix::fs::symlink(&target, &link).unwrap();
    let result = run(&input, &link, false);
    assert!(!target.exists(), "the absent target was created: {result:?}");
    assert!(fs::symlink_metadata(&link).unwrap().file_type().is_symlink());
    assert_eq!(fs::read_link(&link).unwrap(), target);
    assert_no_clobber(result);
}

#[cfg(unix)]
#[test]
fn existing_output_symlink_does_not_modify_its_target() {
    let dir = TempDir::new();
    let input = dir.file("input.txt");
    let target = dir.file("target.txt");
    let link = dir.file("output.txt");
    fs::write(&input, b"new").unwrap();
    fs::write(&target, b"sentinel").unwrap();
    std::os::unix::fs::symlink(&target, &link).unwrap();
    assert_no_clobber(run(&input, &link, false));
    assert_eq!(fs::read(&target).unwrap(), b"sentinel");
    assert_eq!(fs::read_link(&link).unwrap(), target);
}

#[test]
fn competing_no_force_writers_preserve_the_winners_output() {
    let dir = TempDir::new();
    let left = dir.file("left.txt");
    let right = dir.file("right.txt");
    fs::write(&left, b"left").unwrap();
    fs::write(&right, b"right").unwrap();

    for round in 0..8 {
        let output = dir.file(&format!("race-{round}.txt"));
        let barrier = Barrier::new(2);
        let (a, b) = std::thread::scope(|s| {
            let a = s.spawn(|| {
                barrier.wait();
                run(&left, &output, false)
            });
            let b = s.spawn(|| {
                barrier.wait();
                run(&right, &output, false)
            });
            (a.join().unwrap(), b.join().unwrap())
        });

        assert_ne!(a.status.success(), b.status.success(), "{a:?} {b:?}");
        let (expected, refusal) = if a.status.success() {
            (&b"left\n"[..], b)
        } else {
            (&b"right\n"[..], a)
        };
        assert_no_clobber(refusal);
        assert_eq!(fs::read(&output).unwrap(), expected);
    }
    assert_eq!(fs::read(&left).unwrap(), b"left");
    assert_eq!(fs::read(&right).unwrap(), b"right");
}
