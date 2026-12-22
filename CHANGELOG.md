# Changelog

Versions follow [Semantic Versioning](https://semver.org). Before 1.0, a minor version may change tool names or settings.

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
