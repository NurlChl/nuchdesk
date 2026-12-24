#![windows_subsystem = "windows"]

use nuchdesk::config;
use nuchdesk::server::Nuchdesk;
use rmcp::ServiceExt;
use nuchdesk::launch::Launch;
use std::sync::Arc;

const HELP: &str = "Nuchdesk: lets an AI app (Claude, Codex, ...) see and use your Windows desktop over MCP.

Usage:
  nuchdesk                  your AI app starts it: MCP server on stdin/stdout
                            you double-click it: the Nuchdesk app opens
  nuchdesk --app            open the app
  nuchdesk --app --tray     start the app in the tray only (used by Start with Windows)
  nuchdesk --mcp            run as an MCP server even without a pipe
  nuchdesk --print-config   show how to add Nuchdesk to Claude Code, Claude Desktop and Codex
  nuchdesk --config <file>  use this config file instead of %APPDATA%\\Nuchdesk\\config.toml
  nuchdesk --run <skill> [name=value ...]
                            replay a saved skill without an AI
  nuchdesk --install [folder]
                            add to the Start menu and desktop; --uninstall removes it
  nuchdesk --help           this text

While the AI works: Ctrl+Alt+Shift+P pauses, Ctrl+Alt+Shift+Backspace stops.";

fn print_config() {
    #[cfg(windows)]
    let exe = nuchdesk::platform::windows::package::command_path();
    #[cfg(not(windows))]
    let exe = std::env::current_exe();
    let exe = exe.map(|p| p.display().to_string()).unwrap_or_default();
    let json_exe = exe.replace('\\', "\\\\");
    println!(
        "Claude Code:\n  claude mcp add nuchdesk -- \"{exe}\"\n\n\
Claude Desktop (%APPDATA%\\Claude\\claude_desktop_config.json):\n  \
\"mcpServers\": {{ \"nuchdesk\": {{ \"command\": \"{json_exe}\" }} }}\n\n\
Codex (~/.codex/config.toml):\n  [mcp_servers.nuchdesk]\n  command = '{exe}'"
    );
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let choice = match nuchdesk::launch::choose(&args, nuchdesk::launch::stdin_is_pipe()) {
        Ok(c) => c,
        Err(e) => {
            nuchdesk::launch::attach_parent_console();
            eprintln!("{e}");
            std::process::exit(2);
        }
    };
    let config_path = choice.config;
    match choice.launch {
        Launch::Help => {
            nuchdesk::launch::attach_parent_console();
            println!("{HELP}");
            return Ok(());
        }
        Launch::PrintConfig => {
            nuchdesk::launch::attach_parent_console();
            print_config();
            return Ok(());
        }
        Launch::App => return nuchdesk::app::run(config_path, choice.tray),
        #[cfg(windows)]
        Launch::Install | Launch::Uninstall if nuchdesk::platform::windows::package::is_store() => {
            nuchdesk::launch::attach_parent_console();
            anyhow::bail!("this copy is from the Microsoft Store; Windows installs and removes it");
        }
        #[cfg(windows)]
        Launch::Install => {
            nuchdesk::launch::attach_parent_console();
            println!("installed: {}", nuchdesk::platform::windows::install::install(choice.dir.as_deref())?.display());
            return Ok(());
        }
        #[cfg(windows)]
        Launch::Uninstall => {
            nuchdesk::launch::attach_parent_console();
            nuchdesk::platform::windows::install::uninstall()?;
            println!("uninstalled");
            return Ok(());
        }
        #[cfg(not(windows))]
        Launch::Install | Launch::Uninstall => anyhow::bail!("Windows only"),
        Launch::Mcp | Launch::Run => {}
    }
    let cfg = config::load(config_path.as_deref())?;
    #[cfg(windows)]
    nuchdesk::platform::windows::guard::LOCK_INPUT.store(cfg.lock_input, std::sync::atomic::Ordering::Relaxed);
    #[cfg(windows)]
    nuchdesk::platform::windows::overlay::ALWAYS_HIDDEN.store(!cfg.popup, std::sync::atomic::Ordering::Relaxed);

    #[cfg(windows)]
    let desk = {
        nuchdesk::platform::windows::set_dpi_awareness();
        Arc::new(nuchdesk::platform::windows::WinDesktop::new()?)
    };

    let ctl = nuchdesk::core::control::Control::new();
    let log = nuchdesk::core::log::ActionLog::open(cfg.log);
    let mut server = Nuchdesk::new(desk, cfg, ctl.clone(), log);
    server.watch_settings(config_path.clone().or_else(config::default_path));
    #[cfg(windows)]
    {
        use nuchdesk::hub::{link::HubLink, pipe::hub_pipe_name, proto::ToApp};
        let link = HubLink::spawn(hub_pipe_name(), ctl.clone(), server.client());
        let l2 = link.clone();
        server.action_log().set_tap(Box::new(move |tool, summary| {
            l2.send(ToApp::Action {
                ts: chrono::Local::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, false),
                tool: tool.into(),
                summary: summary.into(),
            })
        }));
        nuchdesk::platform::windows::guard::spawn(ctl.clone(), true, Some(link));
    }
    if choice.launch == Launch::Run {
        nuchdesk::launch::attach_parent_console();
        *server.client().lock().unwrap() = "nuchdesk-skill".into();
        // Give the app a moment to take over the popup and Stop.
        std::thread::sleep(std::time::Duration::from_millis(300));
        let r = server.run_saved(&choice.skill, choice.args);
        std::thread::sleep(std::time::Duration::from_millis(100));
        if let Err(e) = r {
            eprintln!("{e:#}");
            std::process::exit(1);
        }
        return Ok(());
    }
    let service = server.serve(rmcp::transport::stdio()).await?;
    service.waiting().await?;
    Ok(())
}
