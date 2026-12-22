# Connect your AI app

Nuchdesk works with any AI app that can start a **local (stdio) MCP server on Windows**. Every app needs the same two things: a name (`nuchdesk`) and the path to `nuchdesk.exe`. No arguments, no key, no port.

The examples use `C:\Tools\Nuchdesk\nuchdesk.exe`. **Replace it with your own path.** `nuchdesk.exe --print-config` prints it for you.

| App | How |
|---|---|
| [Claude Desktop](#claude-desktop), [Claude Code](#claude-code), [Codex](#codex), [Cursor](#cursor), [VS Code](#vs-code-with-github-copilot), [Gemini CLI](#gemini-cli), Antigravity, [Windsurf](#windsurf), [Hermes Agent](#hermes-agent) | One click in **Connectors** (by hand below) |
| [OpenClaw](#openclaw) | One command |
| [Anything else](#any-other-app) | Usually the same JSON |

An app appears under **Connectors** only if Nuchdesk finds its settings on this PC. After any setup, one-click or by hand, it is listed under **Has connected to Nuchdesk** once it starts.

> The steps below follow each app's own documentation (December 2026). Apps change; if a step no longer fits, please [tell us](https://github.com/NurlChl/nuchdesk/issues/new/choose).

**Editing a JSON file?** Write every `\` in the path as `\\`. If the file already has an `mcpServers` part, add only the `"nuchdesk": { ... }` entry inside it and keep the others.

## Claude Desktop

Open Nuchdesk, press **Connect** next to Claude Desktop, then quit Claude completely (also from the tray) and open it again.

By hand: **Settings → Developer → Edit Config**, then add:

```json
{
  "mcpServers": {
    "nuchdesk": { "command": "C:\\Tools\\Nuchdesk\\nuchdesk.exe" }
  }
}
```

## Claude Code

Press **Connect** in Nuchdesk, or run this and start a new session:

```powershell
claude mcp add --scope user nuchdesk -- "C:\Tools\Nuchdesk\nuchdesk.exe"
```

## Codex

This is how a ChatGPT plan can use Nuchdesk. Press **Connect** in Nuchdesk, or add this to `%USERPROFILE%\.codex\config.toml`, then restart Codex:

```toml
[mcp_servers.nuchdesk]
command = 'C:\Tools\Nuchdesk\nuchdesk.exe'
```

## Cursor

1. Open `%USERPROFILE%\.cursor\mcp.json` (create it if it does not exist).
2. Add:

   ```json
   {
     "mcpServers": {
       "nuchdesk": {
         "type": "stdio",
         "command": "C:\\Tools\\Nuchdesk\\nuchdesk.exe"
       }
     }
   }
   ```
3. Restart Cursor and check that `nuchdesk` is on under **Customize**.

Cursor's cloud agents run elsewhere and cannot reach your PC. [Cursor's guide](https://cursor.com/docs/mcp)

## VS Code with GitHub Copilot

1. Press <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>P</kbd> and run **MCP: Add Server**.
2. Choose a local command (stdio), enter the path to `nuchdesk.exe`, and name it `nuchdesk`.
3. Choose **Copilot Global** so it works in every project.

Or put this in `%USERPROFILE%\.copilot\mcp-config.json`:

```json
{
  "mcpServers": {
    "nuchdesk": {
      "type": "stdio",
      "command": "C:\\Tools\\Nuchdesk\\nuchdesk.exe"
    }
  }
}
```

[VS Code's guide](https://code.visualstudio.com/docs/agents/reference/mcp-configuration)

## Gemini CLI

```powershell
gemini mcp add --scope user nuchdesk "C:\Tools\Nuchdesk\nuchdesk.exe"
```

Start `gemini` again and type `/mcp` to see it. [Gemini CLI's guide](https://github.com/google-gemini/gemini-cli/blob/main/docs/tools/mcp-server.md)

## Hermes Agent

Hermes must run on Windows itself, not on a server or in WSL.

```powershell
hermes mcp add nuchdesk --command "C:\Tools\Nuchdesk\nuchdesk.exe"
```

It connects, lists the tools and lets you choose which ones to allow. Then start a new session, or type `/reload mcp` in a running one. To check it later:

```powershell
hermes mcp test nuchdesk
```

[Hermes' guide](https://hermes-agent.nousresearch.com/docs/user-guide/features/mcp)

## OpenClaw

The OpenClaw Gateway must run on the Windows PC you want to control, in your own signed-in session. A Gateway on a server or in Docker cannot see your screen.

```powershell
openclaw mcp add nuchdesk --command "C:\Tools\Nuchdesk\nuchdesk.exe" --approval prompt
openclaw mcp doctor nuchdesk --probe
```

If the Gateway is already running, add `--no-probe` to the first line. Then start a new chat. [OpenClaw's guide](https://docs.openclaw.ai/cli/mcp)

> **Hermes and OpenClaw can be reached from chat apps.** Anyone who can message your agent could then use your PC. Limit who may talk to it, and keep approvals on.

## Windsurf

In Cascade's MCP menu choose **Open MCP config file**, add the same JSON as for [Claude Desktop](#claude-desktop), save, and restart Windsurf. [Windsurf's guide](https://docs.windsurf.com/plugins/cascade/mcp)

## Any other app

Look for "MCP servers" in its settings and choose a **local**, **stdio** or **command** server:

| Field | Value |
|---|---|
| Name | `nuchdesk` |
| Command | `C:\Tools\Nuchdesk\nuchdesk.exe` |
| Arguments, environment | leave empty |

If it wants JSON, the block under [Claude Desktop](#claude-desktop) usually works.

Apps that only accept a web address (a *remote* MCP server), such as chat apps in the browser, cannot start a program on your PC and do not work with Nuchdesk.

## Check that it works

Start a new chat and ask:

> *Use nuchdesk to list my open windows.*

If nothing happens:

- **The AI does not know the tool.** Quit the app completely and open it again; most apps read this setting only when they start.
- **"Command not found" or the server fails to start.** Check the path. In JSON, every `\` must be `\\`.
- **You moved `nuchdesk.exe`.** Press **Update** in the Nuchdesk app, or change the path by hand.
- **It says it is stopped.** Press **Resume** in Nuchdesk.
