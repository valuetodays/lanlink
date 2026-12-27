use super::*;
use std::process::Command;
use std::time::{Duration, Instant};

const CHILD: &str = "LANLINK_DESKTOP_LOCK_TEST";

#[test]
fn duplicate_launch_and_owner_crash() {
    if let Some(path) = std::env::var_os(CHILD) {
        let path = PathBuf::from(path);
        if let Some(_owner) = acquire(path.clone()).unwrap() {
            File::create_new(path.join("ready")).unwrap();
            std::thread::sleep(Duration::from_secs(15));
        }
        return;
    }
    let path = std::env::temp_dir().join(format!("lanlink-instance-{}", std::process::id()));
    fs::create_dir(&path).unwrap();
    let child = || {
        let mut cmd = Command::new(std::env::current_exe().unwrap());
        let name = "shell::instance::tests::duplicate_launch_and_owner_crash";
        cmd.args(["--exact", name]).env(CHILD, &path);
        cmd
    };
    let mut owner = child().spawn().unwrap();
    let started = Instant::now();
    while !path.join("ready").exists() {
        assert!(started.elapsed() < Duration::from_secs(5));
        assert!(owner.try_wait().unwrap().is_none());
        std::thread::sleep(Duration::from_millis(10));
    }
    for _ in 0..2 {
        assert!(child().status().unwrap().success());
    }
    assert!(take_restore(&path).unwrap());
    assert!(!take_restore(&path).unwrap());
    owner.kill().unwrap();
    owner.wait().unwrap();
    let next = acquire(path.clone()).unwrap().unwrap();
    assert!(acquire(path.clone()).unwrap().is_none());
    assert!(take_restore(&path).unwrap());
    drop(next);
    fs::remove_dir_all(path).unwrap();
}
