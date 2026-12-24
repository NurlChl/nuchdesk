# Publishing in the Microsoft Store

For the maintainer. The Store signs the package, so people who install from there get no "unknown publisher" warning. The `.exe` on GitHub stays unsigned.

## Once

1. Register at [storedeveloper.microsoft.com](https://storedeveloper.microsoft.com). It is free from there. An individual account asks for an identity document and a selfie; it is meant for work outside a business. Choose a company account if Nuchdesk is part of your business.
2. In [Partner Center](https://partner.microsoft.com/dashboard), create an **MSIX or PWA app** and reserve the name **Nuchdesk**.
3. Open **Product management → Product identity** and copy the three values into [`packaging/store.toml`](../packaging/store.toml). Commit it.

## Every version

1. Release as usual. The Release run on GitHub then has a `store-package` artifact with the `.msix`. Or build it here, with the Windows SDK installed:

   ```powershell
   cargo build --release --locked --bin nuchdesk
   python scripts/make_msix.py target/release/nuchdesk.exe dist-store
   ```
2. Upload the `.msix` under **Packages** and submit.

The Store does not accept versions that start with 0, so the package counts one higher: 0.3.0 becomes 1.3.0.0, and 1.0.0 becomes 2.0.0.0.

## What to fill in the first time

- **Category:** Productivity (or Developer tools)
- **Privacy policy:** `https://github.com/NurlChl/nuchdesk/blob/main/PRIVACY.md`
- **Website:** `https://github.com/NurlChl/nuchdesk`
- **Support:** `https://github.com/NurlChl/nuchdesk/issues`
- **Personal information:** yes, the app accesses it (it reads the screen for the AI app you connect)
- **Screenshots:** at least one, for example `docs/images/app.png`

### Restricted capabilities

`runFullTrust`

> Nuchdesk is a Win32 desktop app. It reads windows through UI Automation and sends mouse and keyboard input on the user's request, which needs full trust.

`unvirtualizedResources`

> When the user presses Connect, Nuchdesk adds itself to the settings file of an AI app the user has installed, such as %APPDATA%\Claude\claude_desktop_config.json or %USERPROFILE%\.codex\config.toml. With write virtualization, changes under AppData would go to a private copy that the other app never reads, and Connect would not work. Each file is backed up first, and only the "nuchdesk" entry is changed. Nuchdesk's optional "system" tool, off by default, also edits files and registry values the user asks for, which must be the real ones.

### Notes for certification

> Nuchdesk is a local MCP server with a desktop window. To test it without any AI account, open it from Start and look through the pages. To test it with an AI app: install Claude Desktop, open Nuchdesk > Connectors, press Connect next to Claude Desktop, quit and reopen Claude Desktop, then ask "Open Calculator and work out 15% of 2,340".
>
> While an AI works, an orange border and a small popup are shown, and the user's mouse and keyboard are ignored so they cannot disturb it. Ctrl+Alt+Shift+P pauses and gives them back; Ctrl+Alt+Shift+Backspace stops everything. The lock can be turned off in Settings. Risky actions ask the user first.

### Description (English)

> Requires an AI app that supports local MCP servers, such as Claude Desktop, Claude Code, Codex, Cursor or VS Code with GitHub Copilot. Its own plan and limits apply.
>
> Nuchdesk gives the AI app you already use eyes and hands on your Windows PC. Ask it to fill in a spreadsheet, explain an error on your screen, or repeat yesterday's report, and it works in the apps you have open.
>
> - Connect your AI app with one click. No account and no API key for Nuchdesk itself.
> - It reads windows as short text instead of large screenshots, which saves tokens.
> - Repeated tasks become skills that run again in one step, or every day without an AI.
> - It asks before risky actions, you can block apps, and one shortcut stops everything.
>
> What the AI reads on your screen is sent to your AI provider. Nuchdesk itself collects nothing. Free and open source (MIT).

### Description (Bahasa Indonesia)

> Membutuhkan aplikasi AI yang mendukung server MCP lokal, seperti Claude Desktop, Claude Code, Codex, Cursor, atau VS Code dengan GitHub Copilot. Paket langganan dan batas pemakaian aplikasi tersebut tetap berlaku.
>
> Nuchdesk memberi mata dan tangan di PC Windows Anda kepada aplikasi AI yang sudah Anda pakai. Minta AI mengisi spreadsheet, menjelaskan error di layar, atau mengulang laporan kemarin, dan AI mengerjakannya di aplikasi yang sedang terbuka.
>
> - Hubungkan aplikasi AI dengan satu klik. Nuchdesk sendiri tidak perlu akun atau API key.
> - Jendela dibaca sebagai teks singkat, bukan screenshot besar, sehingga hemat token.
> - Tugas yang berulang menjadi skill yang bisa dijalankan lagi dalam satu langkah, atau setiap hari tanpa AI.
> - Nuchdesk bertanya sebelum tindakan berisiko, aplikasi tertentu bisa diblokir, dan satu pintasan menghentikan semuanya.
>
> Yang dibaca AI di layar Anda dikirim ke penyedia AI Anda. Nuchdesk sendiri tidak mengumpulkan data apa pun. Gratis dan open source (MIT).

## Trying the package before you submit

`python scripts/make_msix.py target/release/nuchdesk.exe dist-store --test` makes a package with a made-up identity. Windows installs an unsigned package only unpacked and in Developer Mode (**Settings → System → For developers**):

```powershell
& "C:\Program Files (x86)\Windows Kits\10\bin\10.0.26100.0\x64\makeappx.exe" unpack /p dist-store\nuchdesk-0.3.0-test.msix /d dist-store\test /o
Add-AppxPackage -Register dist-store\test\AppxManifest.xml
```

Check that **Connect** writes to the real settings of an AI app, that the AI app starts Nuchdesk, that notifications appear, and that **Start with Windows** opens it in the tray. Then remove it with `Get-AppxPackage NuchdeskTest | Remove-AppxPackage`.
