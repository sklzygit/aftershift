use serde_json::Value;
use std::{env, fs, path::PathBuf, process::Command};
fn check() -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_aftershift"));
    c.args(["check", "--json"]);
    c
}
fn rename() -> Command {
    let mut c = check();
    c.args([
        "--from",
        "file:examples/rename/old.json",
        "--to",
        "file:examples/rename/new.json",
    ]);
    c
}
fn report(c: &mut Command, code: i32) -> Value {
    let out = c.output().unwrap();
    assert_eq!(
        out.status.code(),
        Some(code),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap()
}
#[test]
fn moved_roots_require_proof() {
    let r = report(&mut rename(), 1);
    assert_eq!(r["failed"], 15);
    let r = report(rename().args(["--scenario", "examples/rename"]), 1);
    assert_eq!(r["failed"], 6);
}
#[test]
fn git_revisions_without_checkout() {
    let repo = tempfile::tempdir().unwrap();
    let git = |args: &[&str]| {
        let out = Command::new("git")
            .current_dir(repo.path())
            .args([
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.com",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(args)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    };
    git(&["init"]);
    for name in ["old", "new"] {
        fs::copy(
            format!("examples/rename/{name}.json"),
            repo.path().join("app.json"),
        )
        .unwrap();
        git(&["add", "app.json"]);
        git(&["commit", "-m", name]);
        git(&["tag", name]);
    }
    let mut c = check();
    c.current_dir(repo.path()).args([
        "--config",
        "app.json",
        "--from",
        "old",
        "--to",
        "new",
        "--platform",
        "linux",
    ]);
    let r = report(&mut c, 1);
    assert_eq!(r["failed"], 5);
    assert_eq!(r["from"], "com.example.notes");
    assert_eq!(r["to"], "org.example.notes");
    let mut auto = check();
    auto.current_dir(repo.path())
        .args(["--config", "app.json", "--from", "previous", "--to", "new"]);
    assert_eq!(auto.output().unwrap().status.code(), Some(2));
    for name in ["v1.9.0", "1.10.0", "v2.0.0-beta.1", "v03.0.0", "dev"] {
        git(&["tag", name, "old"]);
    }
    git(&["tag", "v2.0.0", "new"]);
    let auto_report = report(&mut auto, 1);
    assert_eq!(auto_report["baseline"], "refs/tags/1.10.0");
    assert_eq!(auto_report["failed"], 15);
    git(&["tag", "-a", "v1.11.0", "old", "-m", "release"]);
    assert_eq!(report(&mut auto, 1)["baseline"], "refs/tags/v1.11.0");
}
#[test]
fn bad_config_and_unknown_revision() {
    for from in ["nonexistent-revision", "file:examples/rename/checks.json"] {
        let out = check()
            .args(["--from", from, "--to", "file:examples/rename/new.json"])
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(2));
    }
}
#[test]
fn unsupported_custom_roots() {
    let d = tempfile::tempdir().unwrap();
    let path = d.path().join("config.json");
    fs::write(
        &path,
        r#"{"identifier":"org.demo","app":{"appDirectoriesOverride":"$DATA/custom"}}"#,
    )
    .unwrap();
    let out = check()
        .args(["--from", &format!("file:{}", path.display())])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("unsupported"));
}
#[test]
fn different_logical_areas_can_alias() {
    let d = tempfile::tempdir().unwrap();
    for area in ["config", "data"] {
        let dir = d.path().join("files").join(area);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("test"), area).unwrap();
    }
    let run = |os: &str| {
        check()
            .args([
                "--from",
                "file:examples/rename/old.json",
                "--to",
                "file:examples/rename/old.json",
                "--platform",
                os,
                "--scenario",
            ])
            .arg(d.path())
            .output()
            .unwrap()
            .status
            .code()
    };
    assert_eq!(run("linux"), Some(0));
    assert_eq!(run("windows"), Some(2));
    assert_eq!(run("macos"), Some(2));
}
#[test]
fn reject_escape_and_stale_assertions() {
    let d = tempfile::tempdir().unwrap();
    fs::create_dir_all(d.path().join("files/data")).unwrap();
    fs::write(d.path().join("files/data/a"), "hello").unwrap();
    for rules in [
        r#"{"data/a":{"target":"data/../x"}}"#,
        r#"{"data/b":{}}"#,
        r#"{"data/a":{"jsno":{}}}"#,
    ] {
        fs::write(d.path().join("checks.json"), rules).unwrap();
        let out = rename().arg("--scenario").arg(d.path()).output().unwrap();
        assert_eq!(out.status.code(), Some(2));
    }
}

#[test]
fn migration_helper() {
    let Ok(mode) = env::var("TEST_AFTERSHIFT_MODE") else {
        return;
    };
    let dir = |key: &str| PathBuf::from(env::var_os(key).unwrap());
    let config = dir("AFTERSHIFT_NEW_CONFIG");
    let data = dir("AFTERSHIFT_NEW_DATA");
    let home = dir("AFTERSHIFT_HOME");
    assert!(config.starts_with(&home));
    assert_eq!(
        config == data,
        env::var("AFTERSHIFT_PLATFORM").unwrap() != "linux"
    );
    if mode == "fail" {
        std::process::exit(4)
    }
    if mode == "timeout" {
        std::thread::sleep(std::time::Duration::from_secs(10));
        return;
    }
    fs::create_dir_all(&config).unwrap();
    fs::create_dir_all(&data).unwrap();
    if env::var("AFTERSHIFT_PASS").unwrap() == "2" {
        if mode == "corrupt" {
            fs::write(data.join("notes.txt"), "lost").unwrap()
        }
        return;
    }
    fs::copy(
        dir("AFTERSHIFT_OLD_DATA").join("notes.txt"),
        data.join("notes.txt"),
    )
    .unwrap();
    let theme = if mode == "mismatch" { "light" } else { "dark" };
    fs::write(
        config.join("settings.json"),
        serde_json::json!({"theme":theme,"schema":2,"extra":true}).to_string(),
    )
    .unwrap();
}
fn adapter(mode: &str) -> Command {
    let mut c = rename();
    c.env("TEST_AFTERSHIFT_MODE", mode)
        .args(["--scenario", "examples/rename", "--repeat"]);
    if mode == "timeout" {
        c.args(["--timeout", "1", "--platform", "linux"]);
    }
    c.arg("--")
        .arg(env::current_exe().unwrap())
        .args(["--exact", "migration_helper"]);
    c
}
#[test]
fn verify_twice_on_all_layouts() {
    let r = report(&mut adapter("ok"), 0);
    assert_eq!(r["checks"].as_array().unwrap().len(), 18);
    for mode in ["corrupt", "mismatch", "fail"] {
        let r = report(&mut adapter(mode), 1);
        assert_eq!(r["failed"], 3);
    }
}
#[test]
fn stops_stalled_adapter() {
    let r = report(&mut adapter("timeout"), 1);
    assert!(
        r["checks"][0]["message"]
            .as_str()
            .unwrap()
            .contains("timeout")
    );
}
#[cfg(unix)]
#[test]
fn reject_linked_fixture() {
    let d = tempfile::tempdir().unwrap();
    fs::create_dir_all(d.path().join("files/data")).unwrap();
    std::os::unix::fs::symlink("/etc/hosts", d.path().join("files/data/link")).unwrap();
    let out = rename().arg("--scenario").arg(d.path()).output().unwrap();
    assert_eq!(out.status.code(), Some(2));
}
#[test]
fn report_uses_portable_paths() {
    let r = report(rename().args(["--platform", "windows"]), 1);
    assert_eq!(
        r["checks"][0]["message"],
        "AppData/Roaming/com.example.notes -> AppData/Roaming/org.example.notes (migration unverified)"
    );
}

fn electron() -> Command {
    let mut c = check();
    c.args([
        "--framework",
        "electron",
        "--from",
        "file:examples/electron/old.json",
        "--to",
        "file:examples/electron/new.json",
    ]);
    c
}

#[test]
fn electron_profile_defaults_and_names() {
    let r = report(&mut electron(), 1);
    assert_eq!(r["framework"], "electron");
    assert_eq!(r["from"], "Pocket Notes");
    assert_eq!(r["failed"], 3);
    for (row, root) in r["checks"].as_array().unwrap().iter().zip([
        "AppData/Roaming",
        "Library/Application Support",
        ".config",
    ]) {
        assert_eq!(
            row["message"],
            format!("{root}/Pocket Notes -> {root}/Pocket Notebook (migration unverified)")
        );
    }
    let d = tempfile::tempdir().unwrap();
    let file = d.path().join("package.json");
    fs::write(&file, r#"{"name":"notes"}"#).unwrap();
    let mut cmd = check();
    cmd.current_dir(d.path())
        .args(["--framework", "electron", "--from", "file:package.json"]);
    assert_eq!(report(&mut cmd, 0)["to"], "notes");
    for invalid in ["../bad", "bad/name", "C:bad", "..", ""] {
        fs::write(&file, serde_json::json!({"name":invalid}).to_string()).unwrap();
        assert_eq!(cmd.output().unwrap().status.code(), Some(2));
    }
    assert_eq!(
        electron()
            .args(["--scenario", "examples/rename"])
            .output()
            .unwrap()
            .status
            .code(),
        Some(2)
    );
}

#[test]
fn checkpoint_helper() {
    if env::var_os("AFTERSHIFT_TEST_RECOVERY").is_none() {
        return;
    }
    let data = PathBuf::from(env::var_os("AFTERSHIFT_NEW_DATA").unwrap());
    let src = PathBuf::from(env::var_os("AFTERSHIFT_OLD_DATA").unwrap());
    fs::create_dir_all(&data).unwrap();
    let prefs = data.join("preferences.json");
    if prefs.is_file() && env::var("AFTERSHIFT_TEST_RECOVERY").unwrap() == "broken" {
        return;
    }
    fs::copy(src.join("preferences.json"), prefs).unwrap();
    if env::var("AFTERSHIFT_INTERRUPT").as_deref() == Ok("preferences") {
        fs::write(env::var_os("AFTERSHIFT_READY").unwrap(), "ready").unwrap();
        std::thread::sleep(std::time::Duration::from_secs(20));
        panic!("parent did not interrupt adapter")
    }
    fs::copy(src.join("notes.txt"), data.join("notes.txt")).unwrap();
}

#[test]
fn interruption_catches_a_failure_only_on_restart() {
    let run = |mode: &str, point: &str, code: i32| {
        let mut c = electron();
        c.env("AFTERSHIFT_TEST_RECOVERY", mode)
            .args([
                "--platform",
                "linux",
                "--scenario",
                "examples/electron",
                "--repeat",
                "--interrupt",
                point,
                "--",
            ])
            .arg(env::current_exe().unwrap())
            .args(["--exact", "checkpoint_helper"]);
        report(&mut c, code)
    };
    let r = run("broken", "preferences", 1);
    assert_eq!(r["failed"], 1);
    let failed = r["checks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["passed"] == false)
        .unwrap();
    assert_eq!(failed["subject"], "data/notes.txt");
    assert_eq!(failed["step"], "recover preferences / pass 1");
    assert_eq!(
        run("fixed", "preferences", 0)["checks"]
            .as_array()
            .unwrap()
            .len(),
        13
    );
    let r = run("fixed", "unreachable", 1);
    assert_eq!(r["checks"][6]["step"], "interrupt");
    assert_eq!(r["checks"][6]["passed"], false);
}
