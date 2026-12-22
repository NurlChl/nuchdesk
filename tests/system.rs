use nuchdesk::tools::system::{SysOp, SystemArgs, run, truncate_output};
use std::time::{Duration, Instant};

fn args(op: SysOp) -> SystemArgs {
    SystemArgs {
        op,
        cmd: None,
        path: None,
        text: None,
        key: None,
        name: None,
        data: None,
        pid: None,
        filter: None,
        timeout_ms: None,
    }
}

#[test]
fn truncates_long_output() {
    let s = "é".repeat(10_000);
    let t = truncate_output(&s, 8000);
    assert!(t.starts_with(&"é".repeat(8000)));
    assert!(t.ends_with("… 2000 chars truncated"), "{}", &t[t.len() - 40..]);
    assert_eq!(truncate_output("short", 8000), "short");
}

#[test]
fn ps_runs_and_captures_stderr() {
    let out = run(SystemArgs { cmd: Some("Write-Output 'halo'; Write-Error 'oops'".into()), ..args(SysOp::Ps) }).unwrap();
    assert!(out.contains("halo"), "{out}");
    assert!(out.contains("oops"), "{out}");
}

#[test]
fn ps_times_out() {
    let t = Instant::now();
    let out = run(SystemArgs { cmd: Some("Start-Sleep 5".into()), timeout_ms: Some(500), ..args(SysOp::Ps) }).unwrap();
    assert!(out.contains("timed out after 500 ms"), "{out}");
    assert!(t.elapsed() < Duration::from_secs(2), "{:?}", t.elapsed());
}

#[test]
fn files_write_read_list() {
    let dir = std::env::temp_dir().join(format!("nuchdesk-sys-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("catatan.txt");
    let p = file.to_string_lossy().to_string();
    run(SystemArgs { path: Some(p.clone()), text: Some("baris 1\nbaris 2 😀".into()), ..args(SysOp::Write) }).unwrap();
    let read = run(SystemArgs { path: Some(p.clone()), ..args(SysOp::Read) }).unwrap();
    assert_eq!(read, "baris 1\nbaris 2 😀");
    let list = run(SystemArgs { path: Some(dir.to_string_lossy().to_string()), ..args(SysOp::List) }).unwrap();
    assert!(list.contains("catatan.txt"), "{list}");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn registry_set_get_in_test_key() {
    let key = format!(r"HKCU\Software\NuchdeskTest{}", std::process::id());
    let set = run(SystemArgs { key: Some(key.clone()), name: Some("Nama".into()), data: Some("nilai".into()), ..args(SysOp::Regset) });
    let get = run(SystemArgs { key: Some(key.clone()), name: Some("Nama".into()), ..args(SysOp::Regget) });
    let dword = run(SystemArgs { key: Some(key.clone()), name: Some("Angka".into()), data: Some("dword:42".into()), ..args(SysOp::Regset) })
        .and_then(|_| run(SystemArgs { key: Some(key.clone()), name: Some("Angka".into()), ..args(SysOp::Regget) }));
    std::process::Command::new("reg").args(["delete", &key, "/f"]).output().unwrap();
    set.unwrap();
    assert_eq!(get.unwrap(), "nilai");
    assert_eq!(dword.unwrap(), "dword:42");
}

#[test]
fn procs_lists_this_process() {
    let out = run(SystemArgs { filter: Some("system".into()), ..args(SysOp::Procs) }).unwrap();
    let me = std::process::id().to_string();
    assert!(out.lines().any(|l| l.starts_with(&format!("{me} "))), "{out}");
}

#[test]
fn kill_refuses_nuchdesk_itself() {
    let e = run(SystemArgs { pid: Some(std::process::id()), ..args(SysOp::Kill) }).unwrap_err().to_string();
    assert!(e.contains("Nuchdesk"), "{e}");
}
