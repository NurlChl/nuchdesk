# Contributing

Bug reports, ideas, translations and code are all welcome. For anything larger than a small fix, please open an issue first so we can agree on the approach before you spend time on it.

## Build

You need Windows 11 (10 should work, but is untested), [Rust](https://rustup.rs) 1.96 or newer with the MSVC toolchain, and the Visual Studio C++ Build Tools.

```powershell
cargo build
cargo test
```

## Live tests

Some tests move the real mouse and type. They are skipped unless you ask for them, they use only a small test window that ships with the project, and touching the mouse while they run makes them fail:

```powershell
cargo build --examples
cargo test --test live -- --ignored --test-threads=1
cargo test --test app_live -- --ignored --test-threads=1
```

Run them if you changed input, screen reading, the popup or the runner. Never write a test that opens or reads someone's own apps, settings, skills or log.

## Where things are

| Folder | What is in it |
|---|---|
| `src/core` | Logic without Windows: steps, finding by name, diffs, skills, policy. Most tests are here. |
| `src/platform/windows` | Screen reading, capture, OCR, mouse and keyboard, overlay |
| `src/server.rs` | The MCP tools |
| `src/hub` | How the app and the servers talk |
| `src/app`, `ui` | The desktop app ([Slint](https://slint.dev)) |
| `src/connect` | Registering with AI apps |
| `lang` | Translations |
| `packaging` | The Microsoft Store package |

## Ground rules

- **Tokens are a cost.** `tools_list_is_small` fails when the tool descriptions grow too long. Make answers short, not chatty.
- **Speed counts.** Wait for something to happen, not for a fixed time.
- **Safety is not optional.** Changes must keep the emergency stop, blocked apps and password handling working.
- Add a test for what you fix or add, and a line to `CHANGELOG.md` if users will notice it.
- Be kind. Criticize code, not people; harassment gets you removed.

By contributing you agree that your work is released under the [MIT license](LICENSE).

## Releases (maintainer)

Set the version in `Cargo.toml` and `CHANGELOG.md`, run `cargo build` so `Cargo.lock` follows, commit, then push a tag such as `v0.1.0`. GitHub tests, builds, signs the build record and publishes the release. The Microsoft Store copy is sent in by hand: see [docs/store.md](docs/store.md).
