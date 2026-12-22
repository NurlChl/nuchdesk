//! Shell, files, registry and processes. Off unless `enable_system = true`:
//! text on screen or on a web page could talk the AI into running commands.

use rmcp::schemars::{self, JsonSchema};
use serde::Deserialize;
use std::io::Read;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

pub const MAX_OUTPUT: usize = 8000;
const DEFAULT_TIMEOUT_MS: u64 = 30_000;
const READ_LIMIT: u64 = 1024 * 1024;

#[derive(Deserialize, JsonSchema, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum SysOp {
    /// Run a PowerShell command (cmd).
    Ps,
    /// Read a text file (path).
    Read,
    /// Write a text file (path, text).
    Write,
    /// List a folder (path).
    List,
    /// Read a registry value (key like HKCU\Software\X, name).
    Regget,
    /// Set a registry value (key, name, data; "dword:N" for a number).
    Regset,
    /// List processes: pid, exe, memory (filter optional).
    Procs,
    /// End a process (pid).
    Kill,
}

#[derive(Deserialize, JsonSchema, Debug)]
pub struct SystemArgs {
    pub op: SysOp,
    pub cmd: Option<String>,
    pub path: Option<String>,
    pub text: Option<String>,
    pub key: Option<String>,
    pub name: Option<String>,
    pub data: Option<String>,
    pub pid: Option<u32>,
    pub filter: Option<String>,
    /// For ps (default 30000).
    pub timeout_ms: Option<u64>,
}

/// Cut at a character boundary and say how much was dropped.
pub fn truncate_output(s: &str, max: usize) -> String {
    let total = s.chars().count();
    if total <= max {
        return s.to_string();
    }
    let kept: String = s.chars().take(max).collect();
    format!("{kept}\n… {} chars truncated", total - max)
}

fn need<'a>(v: &'a Option<String>, what: &str, op: SysOp) -> anyhow::Result<&'a str> {
    v.as_deref().ok_or_else(|| anyhow::anyhow!("{} needs {what}", format!("{op:?}").to_lowercase()))
}

pub fn run(args: SystemArgs) -> anyhow::Result<String> {
    match args.op {
        SysOp::Ps => ps(need(&args.cmd, "cmd", args.op)?, args.timeout_ms.unwrap_or(DEFAULT_TIMEOUT_MS)),
        SysOp::Read => {
            let path = need(&args.path, "path", args.op)?;
            let mut bytes = Vec::new();
            std::fs::File::open(path)?.take(READ_LIMIT).read_to_end(&mut bytes)?;
            Ok(truncate_output(&String::from_utf8_lossy(&bytes), MAX_OUTPUT))
        }
        SysOp::Write => {
            let path = need(&args.path, "path", args.op)?;
            let text = need(&args.text, "text", args.op)?;
            std::fs::write(path, text)?;
            Ok(format!("ok, wrote {} bytes", text.len()))
        }
        SysOp::List => {
            let path = need(&args.path, "path", args.op)?;
            let mut lines = Vec::new();
            for e in std::fs::read_dir(path)?.flatten() {
                let name = e.file_name().to_string_lossy().to_string();
                match e.metadata() {
                    Ok(m) if m.is_dir() => lines.push(format!("{name}/")),
                    Ok(m) => lines.push(format!("{name}  {}", m.len())),
                    Err(_) => lines.push(name),
                }
            }
            lines.sort_by_key(|l| l.to_lowercase());
            Ok(truncate_output(&lines.join("\n"), MAX_OUTPUT))
        }
        SysOp::Regget => reg::get(need(&args.key, "key", args.op)?, args.name.as_deref().unwrap_or("")),
        SysOp::Regset => reg::set(
            need(&args.key, "key", args.op)?,
            args.name.as_deref().unwrap_or(""),
            need(&args.data, "data", args.op)?,
        ),
        SysOp::Procs => procs::list(args.filter.as_deref()),
        SysOp::Kill => procs::kill(args.pid.ok_or_else(|| anyhow::anyhow!("kill needs pid"))?),
    }
}

fn ps(cmd: &str, timeout_ms: u64) -> anyhow::Result<String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let script = format!("[Console]::OutputEncoding = [Text.Encoding]::UTF8; {cmd}");
    let mut child = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()?;
    let pipe = |mut r: Box<dyn Read + Send>| {
        std::thread::spawn(move || {
            let mut v = Vec::new();
            let _ = r.read_to_end(&mut v);
            String::from_utf8_lossy(&v).into_owned()
        })
    };
    let out = pipe(Box::new(child.stdout.take().unwrap()));
    let err = pipe(Box::new(child.stderr.take().unwrap()));
    let start = Instant::now();
    let status = loop {
        if let Some(s) = child.try_wait()? {
            break s;
        }
        if start.elapsed() >= Duration::from_millis(timeout_ms) {
            let _ = child.kill();
            let _ = child.wait();
            return Ok(format!("timed out after {timeout_ms} ms; the command was stopped"));
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    let (out, err) = (out.join().unwrap_or_default(), err.join().unwrap_or_default());
    let mut text = out.trim_end().to_string();
    if !err.trim().is_empty() {
        text.push_str("\n[stderr]\n");
        text.push_str(err.trim_end());
    }
    if !status.success() {
        text.push_str(&format!("\n[exit {}]", status.code().unwrap_or(-1)));
    }
    Ok(truncate_output(text.trim_start(), MAX_OUTPUT))
}

mod reg {
    use windows::Win32::Foundation::ERROR_SUCCESS;
    use windows::Win32::System::Registry::*;
    use windows::core::HSTRING;

    fn split(key: &str) -> anyhow::Result<(HKEY, &str)> {
        let (root, sub) = key.split_once('\\').unwrap_or((key, ""));
        let root = match root.to_ascii_uppercase().as_str() {
            "HKCU" | "HKEY_CURRENT_USER" => HKEY_CURRENT_USER,
            "HKLM" | "HKEY_LOCAL_MACHINE" => HKEY_LOCAL_MACHINE,
            _ => anyhow::bail!("key must start with HKCU\\ or HKLM\\"),
        };
        Ok((root, sub))
    }

    pub fn get(key: &str, name: &str) -> anyhow::Result<String> {
        let (root, sub) = split(key)?;
        let (sub, name) = (HSTRING::from(sub), HSTRING::from(name));
        let flags = RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ | RRF_RT_REG_DWORD;
        let mut kind = REG_VALUE_TYPE::default();
        let mut size = 0u32;
        unsafe {
            let r = RegGetValueW(root, &sub, &name, flags, Some(&mut kind), None, Some(&mut size));
            anyhow::ensure!(r == ERROR_SUCCESS, "no such registry value ({})", r.0);
            let mut buf = vec![0u8; size as usize];
            let r = RegGetValueW(root, &sub, &name, flags, Some(&mut kind), Some(buf.as_mut_ptr() as *mut _), Some(&mut size));
            anyhow::ensure!(r == ERROR_SUCCESS, "could not read the registry value ({})", r.0);
            if kind == REG_DWORD {
                return Ok(format!("dword:{}", u32::from_le_bytes(buf[..4].try_into()?)));
            }
            let wide: Vec<u16> = buf[..size as usize].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
            Ok(String::from_utf16_lossy(&wide).trim_end_matches('\0').to_string())
        }
    }

    pub fn set(key: &str, name: &str, data: &str) -> anyhow::Result<String> {
        let (root, sub) = split(key)?;
        let (sub_h, name_h) = (HSTRING::from(sub), HSTRING::from(name));
        let r = unsafe {
            if let Some(n) = data.strip_prefix("dword:") {
                let v: u32 = n.trim().parse()?;
                RegSetKeyValueW(root, &sub_h, &name_h, REG_DWORD.0, Some(&v as *const u32 as *const _), 4)
            } else {
                let wide: Vec<u16> = data.encode_utf16().chain([0]).collect();
                RegSetKeyValueW(root, &sub_h, &name_h, REG_SZ.0, Some(wide.as_ptr() as *const _), (wide.len() * 2) as u32)
            }
        };
        anyhow::ensure!(r == ERROR_SUCCESS, "could not set the registry value ({}; HKLM needs administrator)", r.0);
        Ok("ok".into())
    }
}

mod procs {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Diagnostics::ToolHelp::*;
    use windows::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
    use windows::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE, TerminateProcess};

    fn mem_mb(pid: u32) -> Option<u64> {
        unsafe {
            let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
            let mut c = PROCESS_MEMORY_COUNTERS { cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32, ..Default::default() };
            let ok = K32GetProcessMemoryInfo(h, &mut c, c.cb).as_bool();
            let _ = CloseHandle(h);
            ok.then_some(c.WorkingSetSize as u64 / (1024 * 1024))
        }
    }

    pub fn list(filter: Option<&str>) -> anyhow::Result<String> {
        let f = filter.map(|s| s.to_lowercase());
        let mut rows = Vec::new();
        unsafe {
            let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0)?;
            let mut e = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
            let mut more = Process32FirstW(snap, &mut e).is_ok();
            while more {
                let n = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(e.szExeFile.len());
                let exe = String::from_utf16_lossy(&e.szExeFile[..n]);
                if f.as_ref().is_none_or(|f| exe.to_lowercase().contains(f)) {
                    rows.push((e.th32ProcessID, exe, mem_mb(e.th32ProcessID)));
                }
                more = Process32NextW(snap, &mut e).is_ok();
            }
            let _ = CloseHandle(snap);
        }
        rows.sort_by(|a, b| b.2.cmp(&a.2));
        let lines: Vec<String> = rows
            .iter()
            .take(200)
            .map(|(pid, exe, mb)| format!("{pid} {exe} {}", mb.map_or("?".into(), |m| format!("{m}MB"))))
            .collect();
        let more = rows.len().saturating_sub(200);
        Ok(if more > 0 { format!("{}\n… {more} more (use filter)", lines.join("\n")) } else { lines.join("\n") })
    }

    pub fn kill(pid: u32) -> anyhow::Result<String> {
        anyhow::ensure!(pid != std::process::id(), "refusing to end Nuchdesk itself");
        unsafe {
            let h = OpenProcess(PROCESS_TERMINATE, false, pid)?;
            let r = TerminateProcess(h, 1);
            let _ = CloseHandle(h);
            r?;
        }
        Ok(format!("ended {pid}"))
    }
}
