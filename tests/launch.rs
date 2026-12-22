use nuchdesk::launch::{choose, Launch};
use std::path::PathBuf;

fn a(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| s.to_string()).collect()
}

#[test]
fn no_args_piped_is_mcp() {
    assert_eq!(choose(&[], true).unwrap().launch, Launch::Mcp);
}

#[test]
fn no_args_console_is_app() {
    assert_eq!(choose(&[], false).unwrap().launch, Launch::App);
}

#[test]
fn flags_force_mode() {
    assert_eq!(choose(&a(&["--app"]), true).unwrap().launch, Launch::App);
    assert_eq!(choose(&a(&["--mcp"]), false).unwrap().launch, Launch::Mcp);
}

#[test]
fn config_kept() {
    let c = choose(&a(&["--config", "x.toml"]), true).unwrap();
    assert_eq!(c.config, Some(PathBuf::from("x.toml")));
    assert_eq!(c.launch, Launch::Mcp);
}

#[test]
fn help_and_print_config() {
    assert_eq!(choose(&a(&["-h"]), true).unwrap().launch, Launch::Help);
    assert_eq!(choose(&a(&["--print-config"]), false).unwrap().launch, Launch::PrintConfig);
}

#[test]
fn unknown_arg_errors() {
    let e = choose(&a(&["--nope"]), true).unwrap_err().to_string();
    assert!(e.contains("--help"), "{e}");
}

#[test]
fn tray_flag_starts_hidden() {
    let c = choose(&["--app".into(), "--tray".into()], false).unwrap();
    assert!(matches!(c.launch, Launch::App) && c.tray);
    assert!(!choose(&[], false).unwrap().tray);
}

#[test]
fn run_takes_a_skill_and_values() {
    let args: Vec<String> = ["--run", "laporan harian", "nama=Budi=1", "kota="].map(String::from).to_vec();
    let c = choose(&args, true).unwrap();
    assert_eq!((c.launch, c.skill.as_str()), (Launch::Run, "laporan harian"));
    assert_eq!(c.args["nama"], "Budi=1");
    assert_eq!(c.args["kota"], "");
    assert!(choose(&["--run".to_string()], true).is_err());
    assert!(choose(&["x=1".to_string()], true).is_err());
}
