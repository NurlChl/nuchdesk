# Privacy policy

_Nuchdesk for Windows. Last changed: 24 December 2026._

Nuchdesk lets an AI app that you choose see and use your computer. Its maker runs no server, and collects, receives and sells nothing about you. There is no account, no telemetry and no advertising.

## What Nuchdesk reads

While a connected AI app asks for it, Nuchdesk reads the text of windows, web pages open in your browser, the clipboard, and pictures of the screen. That can include personal information, if it is on your screen. Password fields are not read when Windows marks them as such, and apps you block are not read or shown in screenshots.

## Who receives it

**The AI app you connected**, on your own PC. That app normally sends it on to its AI provider, such as Anthropic or OpenAI, whose own privacy policy then applies. You choose which apps to connect, and can disconnect them in their settings.

Nuchdesk itself goes online only for these:

- a web address that the AI asks it to open with the `web` tool: that website sees an ordinary visit;
- the copy from GitHub asks GitHub whether a newer version is out, which you can turn off. The Microsoft Store copy does not.

If you turn on the `system` tool, the AI can run commands, and those can do whatever you could.

## What is kept on your PC

| What | Where |
|---|---|
| Settings | `%APPDATA%\Nuchdesk` |
| Log of actions, with the length of typed text but not the text; you can turn it off | `%LOCALAPPDATA%\Nuchdesk` |
| What worked in each app, without typed text; **Memory → Forget** removes it, and you can turn it off | the `skills` folder, see below |
| Skills you record or save, including text typed while recording, and screen pictures if you asked for them | the `skills` folder beside `nuchdesk.exe`, or `%APPDATA%\Nuchdesk\skills` (always, for the Microsoft Store copy) |

These stay until you delete them, also after Nuchdesk is removed. Delete the folders above to erase everything.

## Questions

[Open an issue](https://github.com/NurlChl/nuchdesk/issues/new/choose), or [write privately](https://github.com/NurlChl/nuchdesk/security/advisories/new). Changes to this policy appear in this file, with their history.
