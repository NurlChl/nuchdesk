# Security

Nuchdesk can see your screen and use your mouse and keyboard on behalf of an AI, so security reports are very welcome.

## Report a problem

Please do **not** open a public issue. Use **[Report a vulnerability](https://github.com/NurlChl/nuchdesk/security/advisories/new)** (Security tab), which only the maintainer can see. Say which version you use, what happens, and how to repeat it. This is a small project, so please allow a few days for a first answer.

Only the latest release gets security fixes.

## What Nuchdesk protects against

- Password fields are never read, and are never stored in skills. This depends on Windows marking the field as a password field.
- Apps in `deny_apps` cannot be read or controlled, and are blacked out in screenshots.
- The emergency stop, and your own mouse and keyboard, always win over the AI.
- `web` refuses addresses that resolve to your own computer or a private network.
- `system` (commands, files, registry) does not exist for the AI until you turn it on.
- The app and its servers talk over a named pipe that is checked to belong to your Windows user. Nothing listens on the network.

## What it cannot protect against

- **Prompt injection.** Text on a web page, in an email or in a document may try to give the AI instructions. Nuchdesk cannot tell them apart from normal text. Keep your AI app's approval prompts on for anything that matters, watch it while it works, and block the apps it has no business in.
- **What your AI provider does with what it sees.** Everything the AI reads is sent to that provider.
- **Other programs running as you.** They can already do whatever Nuchdesk can.
- **Skill files.** They are plain JSON, and text you type while recording is stored in them. Only use skills from people you trust, and read them first.

What is stored and sent is in [PRIVACY.md](PRIVACY.md).

## Check a download

Releases are built by GitHub from the tagged source, not on someone's laptop. To verify a file:

```powershell
gh attestation verify nuchdesk.exe --repo NurlChl/nuchdesk
```

Or compare `Get-FileHash nuchdesk.exe` with `SHA256SUMS.txt` on the release page.
