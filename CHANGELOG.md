# Changelog

Versions follow [Semantic Versioning](https://semver.org). Before 1.0, a minor version may change tool names or settings.

## Unreleased

- Install or update with one line in PowerShell.
- Opening another copy of Nuchdesk no longer changes the version shown under **Installed apps**.
- Can be packed for the Microsoft Store. That copy is installed, updated and removed by Windows.

## 0.3.0

- Nuchdesk remembers what worked in each app, and what appeared when it did. The AI is told, and is warned when a repeated task does not end the same way. Typed text is not kept. Turn it off with **Learn from tasks**.
- A task done twice becomes a skill by itself, named `auto ...`.
- **Also record the screen** while recording a task: a picture per step, on your PC. The AI sees one when a run stops midway.
- `act` can attach a small picture to its answer (`shot: true`), instead of a second call. With pictures off, none is sent when memory already confirms the result.
- `wait` ends as soon as the screen has changed and come to rest.
- Slider and progress values are read.
- `shot` with no arguments takes the window in front, not the whole screen.

## 0.2.0

- New window with a sidebar: Home, Connectors, Skills, Routines, Memory and Settings.
- One-click connect for Cursor, VS Code (Copilot), Gemini CLI, Antigravity, Windsurf and Hermes Agent, besides Claude Desktop, Claude Code and Codex. Apps set up by hand are listed once they connect.
- A popup asks before risky actions (delete, send, pay, shell commands). **Auto** mode turns that off.
- Your mouse and keyboard are ignored while the AI works (on by default). Ctrl+Alt+Shift+P pauses and resumes.
- Option to send pictures to the AI with every reading.
- Install from the app into a folder you choose, with Start menu and desktop shortcuts; or `--install [folder]` / `--uninstall`.
- A downloaded `nuchdesk.exe` opens as an installer. The app shows **Update now** when a newer release is out, and checks the download against its checksum.
- Only one status popup, however many AI sessions are at work.
- Faster clicks and typing: Nuchdesk learns how quickly each app reacts.

## 0.1.2

- New logo: two pointers, yours and the AI's, that form an N.

## 0.1.1

- Fixed: Nuchdesk did not start on a PC without the Visual C++ runtime ("VCRUNTIME140.dll was not found"). It is now part of the exe.

## 0.1.0

First public release, for 64-bit Windows.

- MCP server with nine tools: `look`, `act`, `skill`, `shot`, `app`, `web`, `util`, `status`, and `system` (off by default).
- Reads windows as short text, recognizes drawn text on your PC, and reports only what changed after an action.
- Skills: save a task that worked, record one by hand, replay it in one call, or run it daily without an AI.
- Desktop app: connect Claude Desktop, Claude Code and Codex with one click, watch and stop every session, change settings. English and Indonesian, light and dark.
- Works with other local MCP apps too, such as Cursor, VS Code, Gemini CLI, Hermes Agent and OpenClaw: see [the guide](https://github.com/NurlChl/nuchdesk/blob/main/docs/connect.md).
- Emergency stop with Ctrl+Alt+Shift+Backspace, blocked apps, takeover when you touch the mouse or keyboard, and a local action log.
