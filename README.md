<div align="center">

<img src="assets/nuchdesk.png" width="96" alt="">

# Nuchdesk

**Give the AI app you already use eyes and hands on your Windows PC.**

Fast, light on tokens, no API key. One file.

[![CI](https://github.com/NurlChl/nuchdesk/actions/workflows/ci.yml/badge.svg)](https://github.com/NurlChl/nuchdesk/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/NurlChl/nuchdesk)](https://github.com/NurlChl/nuchdesk/releases/latest)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue)](LICENSE)

**[Download for Windows](https://github.com/NurlChl/nuchdesk/releases/latest/download/nuchdesk.exe)** · [Connect your AI](docs/connect.md) · [How it works](#how-it-works) · [Skills](#skills-the-second-time-is-faster) · [Safety](#safety) · [Questions](#questions)

<img src="docs/images/app.png" width="860" alt="The Nuchdesk app: a sidebar menu and one-click connectors for AI apps">

</div>

Ask Claude, Codex, Cursor or another AI app to do something on your computer, and it does it, in the apps you have open:

> *"In the Excel window, put the total of column B in B20 and save."*
>
> *"What does the error on my screen mean? Fix it if you can."*
>
> *"Do my daily sales report the way we did it yesterday."*

Nuchdesk is an [MCP](https://modelcontextprotocol.io) server with a small desktop app. The thinking comes from the subscription you already pay for, such as Claude Pro or ChatGPT Plus. Nuchdesk calls no AI service itself.

## Why Nuchdesk

- **Text instead of screenshots.** The AI reads a window as a few short lines, and after each action only what changed. In [our comparison](#numbers) that took about 4 times fewer tokens than Windows-MCP.
- **Whole tasks in one call.** Buttons are named by the text on them, so "open, click, type, save" is one request, not five rounds of look and click.
- **It gets faster with use.** It remembers what worked, and a task done twice becomes a [skill](#skills-the-second-time-is-faster) that replays in one call, or every day with no AI at all.
- **You stay in charge.** It asks before deleting or sending, your mouse cannot knock it off course, and one shortcut stops everything.
- **Nothing to set up.** One 12 MB `.exe`, no runtime and no account.

## Install

1. **[Download `nuchdesk.exe`](https://github.com/NurlChl/nuchdesk/releases/latest/download/nuchdesk.exe)** and move it somewhere permanent, such as `C:\Tools\Nuchdesk\`. Your AI app starts it from there, so not in Downloads.
2. **Double-click it** and press **Install**. [Windows shows a warning?](#windows-shows-a-warning) You can change the folder; Nuchdesk is added to the Start menu and the desktop. When a new version is out, the app shows **Update now**.
3. In **Connectors**, press **Connect** next to your AI app, then **restart that app**. Another app? [See below](#works-with-the-ai-app-you-like).
4. **Ask for something**, for example: *"Open Calculator and work out 15% of 2,340."*

**Or install with one line.** Open PowerShell from the Start menu, paste this and press Enter. Run it again to update.

```powershell
irm https://raw.githubusercontent.com/NurlChl/nuchdesk/main/install.ps1 | iex
```

It downloads the latest release, checks it against its checksum and installs it for your user, without administrator rights. [Read the script](install.ps1) first if you like.

### Windows shows a warning?

Nuchdesk is not code-signed yet, so Windows does not know its publisher. Leave your antivirus on: you do not have to turn anything off.

| What you see | What to do |
|---|---|
| The browser holds the download back | In the list of downloads, open the **⋯** menu of the file and choose **Keep** |
| **Windows protected your PC** | Press **More info**, then **Run anyway** |
| There is no **Run anyway** | Right-click the file, **Properties**, tick **Unblock**, **OK**, and open it again |
| **Smart App Control** blocked it | It has no exception for a single app. Please do not turn it off for Nuchdesk; a signed version is planned |
| A **virus or threat** was found | Do not run it. [Check the download](SECURITY.md#check-a-download) and [tell us](https://github.com/NurlChl/nuchdesk/issues/new/choose) the name Windows gives |

### Works with the AI app you like

| App | Connect it |
|---|---|
| **Claude Desktop**, **Claude Code**, **Codex**, **Cursor**, **VS Code** (Copilot), **Gemini CLI**, **Antigravity**, **Windsurf**, **Hermes Agent** | Press **Connect** in the Nuchdesk app |
| **OpenClaw** | `openclaw mcp add nuchdesk --command "C:\Tools\Nuchdesk\nuchdesk.exe"` |
| **Any other app** with local (stdio) MCP servers | The path to `nuchdesk.exe` as the command, no arguments |

**[Step-by-step guide for every app, and what to do if it does not connect →](docs/connect.md)**

<details>
<summary>Build it yourself</summary>

With [Rust](https://rustup.rs) 1.96 or newer (MSVC toolchain): `cargo build --release`. The result is `target\release\nuchdesk.exe`.

</details>

<details>
<summary>Uninstall</summary>

Press **Uninstall** in Settings (it removes the shortcuts), choose **Quit** in the tray, remove `nuchdesk` from your AI apps, then delete `nuchdesk.exe`, the `skills` folder beside it, `%APPDATA%\Nuchdesk` and `%LOCALAPPDATA%\Nuchdesk`.

</details>

## How it works

```mermaid
flowchart LR
    You -- "ask" --> AI["Your AI app<br>(Claude, Codex, Cursor, ...)"]
    AI -- "steps" --> N["Nuchdesk<br>on your PC"]
    N -- "clicks, keys" --> W["Your apps"]
    W -- "text" --> N
    N -- "changes" --> AI
```

A window looks like this to the AI:

```
w3 "Book1 - Excel" EXCEL.EXE s1 0,0 1920x1040 focused
e5 edit "Name Box" ="A1" focused
e6 button "Bold"
```

It answers with steps, and Nuchdesk waits for the screen to settle before it reports back:

```json
{"steps": [{"use": {"win": "Excel"}}, {"click": {"target": "Bold"}}, {"type": {"text": "Total", "enter": true}}]}
```
```
ok 3/3
~ e5 edit "Name Box" ="A2"
```

Text that is drawn as pixels, as in games and canvases, is recognized on your PC with the text recognition built into Windows. Screenshots are the last resort.

<details>
<summary>All nine tools</summary>

| Tool | What it does |
|---|---|
| `look` | List screens and windows, or read one window as text. Can search, or show only changes. |
| `act` | Run steps in order: open, use, click, type, key, scroll, drag, set, select, wait, waitfor. |
| `skill` | Save the steps that just worked under a name; run, show, list or delete saved ones. |
| `shot` | Screenshot of a screen, window, area, or only what just changed. |
| `app` | Open an app; focus, move, minimize, maximize, restore or close a window. |
| `web` | Read the page a browser shows, or fetch a public URL, as plain text. |
| `util` | Clipboard text and Windows notifications. |
| `status` | Idle, working, paused or stopped, and the last step. |
| `system` | PowerShell, text files, registry, processes. **Off unless you turn it on.** |

Together they add about 9,000 characters to a conversation, once.

</details>

## Skills: the second time is faster

A skill is a saved list of steps, such as "open this, click *New*, type `{{customer}}`". It replays in one call, without the AI reading the screen or thinking in between.

| | How |
|---|---|
| **Let it learn** | Just work. Nuchdesk remembers what worked and what appeared when it did, and a task done twice becomes a skill by itself. If a skill breaks because an app changed, the AI finishes the task and saves the better version. |
| **Show it yourself** | In the app: **Skills → Record a task**, do it once, press **Done**. Turn on **Also record the screen** to keep a picture of each step, so you and the AI can see how it should look. |
| **Run it every day** | Give a skill a time. Nuchdesk runs it **without an AI, at zero tokens**, once the PC is unlocked and untouched for 30 seconds. The app must be open or in the tray. Only you can turn this on. |
| **From a script** | `nuchdesk.exe --run "daily report" name=value` |

Every connected AI app shares the same skills. They are plain JSON files in the `skills` folder beside `nuchdesk.exe` (or `%APPDATA%\Nuchdesk\skills` if that folder is read-only). Text you type while recording is stored in them. Password fields are not: they become a blank to fill in on each run. Skills and memory that Nuchdesk makes by itself keep no typed text. A screen recording is pictures, so it shows whatever was on screen; blocked apps are blacked out, and it is deleted with its skill. **Memory → Forget** removes what was learned.

## Safety

An AI with a mouse deserves some rules:

- **Emergency stop: <kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>Shift</kbd>+<kbd>Backspace</kbd>**, from any app. Every AI session stays stopped until you press **Resume**.
- **It asks first.** Before the AI deletes, sends, pays or runs a command, a popup waits for your yes; injected input cannot answer it. Switch to **Auto** on the Home page to let it run without asking. It goes by the names on buttons and by delete keys, so it can miss some: it is a safety net, not a guarantee.
- **No bumping the wheel.** While the AI works, your mouse and keyboard are ignored. <kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>Shift</kbd>+<kbd>P</kbd> pauses and gives them back; the same keys resume. Turn the lock off in Settings, and touching the mouse stops the current steps instead.
- **You can see it working.** An orange border marks the screen, and a small popup shows each step with **Pause** and **Stop**. The popup can be hidden for good; the border stays.
- **Block apps** in Settings, such as your password manager or bank. The AI cannot read or control them, and they are blacked out in screenshots.
- **Password fields are never read.**
- **Commands are off.** The `system` tool does not exist for the AI until you switch it on.
- **Everything is logged** on your PC in `%LOCALAPPDATA%\Nuchdesk\actions.jsonl`: the length of typed text, never the text. You can turn it off.

Two things to know. **What the AI reads is sent to your AI provider**, like anything else you type into that app. And text on a web page or in an email **can try to trick an AI** into doing something, so keep your AI app's approval prompts on for anything that matters. More in [SECURITY.md](SECURITY.md).

## Numbers

Measured on one Windows 11 PC with a 1920×1080 screen. The time your AI spends thinking comes on top.

| | |
|---|---|
| One click, until the screen is still again | 0.17–0.20 s |
| Three clicks by name in one call | 0.46 s |
| The same three clicks as a saved skill | 0.42 s, one short line back |
| Reading drawn text (720×330 pixels) | 0.22 s, then 0.03 s while it stays the same |

The same five steps with Windows-MCP 4.2.11: overview, read a window, type and check, read a folder, read a web page.

| | Nuchdesk | Windows-MCP |
|---|---:|---:|
| Tokens for the five steps | **2,454** | 10,166 |
| Tokens for the tool list, once | **2,668** | 7,783 |
| Tool calls | **5** | 9 |

Token counts are estimates. The method, every step (including the one where Windows-MCP was quicker) and how to run it yourself are in [bench/results.md](bench/results.md).

## Questions

**Does it cost anything?** Nuchdesk is free and open source. You need an AI app that can use local MCP servers; its own plan and limits apply.

**Does it send data anywhere?** Nuchdesk has no telemetry and no account. It answers the AI app that started it. It goes online when the AI uses `web` with a URL, and the app asks GitHub for new versions (you can turn that off in Settings).

**Can I keep using the PC meanwhile?** There is one mouse and one keyboard, so you take turns. Pause with Ctrl+Alt+Shift+P.

**Can the AI see pictures?** When text cannot tell whether something worked, it asks for a small picture along with the action. Turn on **Send pictures to the AI** in Settings to send one every time; that is slower and costs more tokens, so it is off by default.

**Why can't it control some windows?** Windows does not let normal programs control apps that run as administrator. Nuchdesk tells the AI so.

**Mac or Linux?** macOS is planned. Linux is not, for now.

**Can I talk to it?** Not yet in Nuchdesk itself, but see below.

## Roadmap

- [x] Windows: read, act, desktop app
- [x] Skills, recording and daily runs
- [ ] Type or talk to it from the popup
- [ ] macOS

Have an idea? [Open an issue](https://github.com/NurlChl/nuchdesk/issues/new/choose).

## Contributing

Bug reports, translations and code are welcome: start with [CONTRIBUTING.md](CONTRIBUTING.md). Security problems go [here, privately](SECURITY.md).

## License

[MIT](LICENSE). The licenses of the packages inside the `.exe` are in `THIRD-PARTY-LICENSES.txt` on each [release](https://github.com/NurlChl/nuchdesk/releases).

The desktop window is built with Slint, under its Royalty-free License:

[![Made with Slint](https://raw.githubusercontent.com/slint-ui/slint/master/logo/MadeWithSlint-logo-whitebg.png)](https://slint.dev)

<sub>Nuchdesk is an independent project, not affiliated with Anthropic, OpenAI or Microsoft. Product names belong to their owners.</sub>
