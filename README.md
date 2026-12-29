# Aero

**A Windows desktop client for Codex, GitHub Copilot, Claude Code, and Cursor.** Chat with or without a project folder, attach files, and review Git changes alongside the conversation. Aero connects to agents through the [Agent Client Protocol (ACP)](https://agentclientprotocol.com/) and keeps chat history on your device.

[![Latest release](https://img.shields.io/github/v/release/ALFARD777/aero)](https://github.com/ALFARD777/aero/releases/latest)
[![Windows build](https://github.com/ALFARD777/aero/actions/workflows/windows.yml/badge.svg)](https://github.com/ALFARD777/aero/actions/workflows/windows.yml)
[![MIT license](https://img.shields.io/badge/license-MIT-blue)](LICENSE)

**[Download for Windows x64](https://github.com/ALFARD777/aero/releases/latest)** · [User guide](docs/guide.md) · [Report an issue](https://github.com/ALFARD777/aero/issues/new)

![Aero showing the project and chat list, a conversation, and the message composer](docs/screenshots/workspace.png)

<details>
<summary>Git changes alongside the conversation</summary>

![Aero showing the Git diff for notes.md](docs/screenshots/git-panel.png)

</details>

## Features

- **Agents.** Built-in profiles for Codex, GitHub Copilot, Claude Code, and Cursor. The first chat in a new project inherits your most recently used agent, model, and session settings. Existing chats keep their own settings. Add any agent that supports ACP v1 over stdio in **Settings → Agents**.
- **Chats.** Search conversations, archive chats, and keep a separate draft and message queue in each chat. Use the dots beside the conversation to jump to sent messages. Aero can compact long conversations automatically or through **Context → Compact context** without removing messages from the chat history.
- **Dictation.** Click the microphone in an empty message box to dictate in English or Russian. [TinyASR](https://github.com/dkaraush/tinyasr) runs locally after a one-time model download (about 34 MiB). Review and edit the text before sending.
- **Attachments.** Use the **+** button, drag files into the composer, paste screenshots, or send only the relevant lines of a text file.
- **Git.** Review a file's diff, stage or unstage it, or confirm discarding unstaged edits. The panel refreshes automatically and requires Git in `PATH`.
- **Workspace.** Preview code, Markdown, HTML text and images beside the chat. Type `@` to attach a project file or open the integrated terminal to run commands yourself.
- **Tools.** Connect local or remote [MCP servers](https://modelcontextprotocol.io/) in Settings. If the agent supports ACP child sessions, Aero shows subagent activity in a separate panel.
- **Skills.** Import a `SKILL.md` file from disk or a public GitHub repository in **Settings → Skills**. All agents share the same library.
- **Interface.** Four themes, adjustable typography, zoom and accent color, an optional custom title bar, English and Russian languages, and Windows notifications when agents finish.

## Quick start on Windows

1. Download `Aero-*-windows-x64-setup.exe` from the [latest release](https://github.com/ALFARD777/aero/releases/latest) for Windows 10 or 11 x64. The installer adds Aero to the Start menu and does not require administrator rights. To run without installing, extract `Aero-*-windows-x64-portable.zip` and open `aero.exe`. Both builds are unsigned, so Windows SmartScreen may show a warning.
2. On first launch, [import from Zed](docs/guide.md#importing-from-zed) or start without importing. You can import later in **Settings → Import** (`Ctrl+,` then `Ctrl+6`).
3. Open a migrated chat, start a chat without a project (`Ctrl+Shift+N`), or open a project folder (`Ctrl+O`). Choose a built-in agent. Aero installs missing CLI tools on the first connection.
4. [Sign in if prompted](docs/guide.md#agent-profiles-and-sign-in), then send a message. Model access and quotas depend on your provider account.

In **Chats**, use the folder-plus button beside Search to group projects. Choose a name, color and icon, then select projects or drag them into the folder. These folders only organize the sidebar; files stay where they are.

The open-folder icon next to **New chat** opens the project menu, including recently closed projects. To hide a project without deleting its chats, right-click its name and choose **Close project**. Reopening it restores its chats and folder.

Installed and portable builds automatically update from stable GitHub releases. Updates take effect the next time you open Aero. To turn off update checks, open **Settings → Updates** (`Ctrl+,` then `Ctrl+5`).

| Shortcut | Action |
| --- | --- |
| `Ctrl+O` | Open a project folder |
| `Ctrl+N` | Start a chat in the selected project, or without a project if none is selected |
| `Ctrl+Shift+N` | Start a chat without a project, using your home directory |
| `Ctrl+F` | Search chat titles and messages |
| `Ctrl+Shift+F` | Find a message in the current chat |
| `Ctrl+K` | Open commands and switch chats |
| `Ctrl+Shift+E` | Toggle project files |
| `` Ctrl+` `` | Toggle the terminal |
| `Ctrl+G` | Open chat history, including archived chats |
| `Ctrl+B` | Toggle the compact sidebar |
| `Ctrl+Shift+G` | Toggle the Git panel |
| `Enter` / `Shift+Enter` | Send a message / insert a new line |

See the user guide for [agent profiles and sign-in](docs/guide.md#agent-profiles-and-sign-in), [MCP and OAuth](docs/guide.md#connecting-mcp-servers), and [chat history and context](docs/guide.md#chat-history-and-controls).

## Build from source

On 64-bit Windows, install [Rustup](https://rustup.rs/) and 64-bit MinGW-w64, such as [WinLibs](https://github.com/brechtsanders/winlibs_mingw/releases). Add the MinGW-w64 `bin` directory to `PATH` so PowerShell can find `gcc`, `as`, `dlltool`, and `windres`.

Run these commands from the repository root:

```powershell
rustup toolchain install stable-x86_64-pc-windows-gnu
cargo +stable-x86_64-pc-windows-gnu build --locked --release
.\target\release\aero.exe
```

Use `cargo +stable-x86_64-pc-windows-gnu run` for development and `cargo +stable-x86_64-pc-windows-gnu test --locked` to run the tests. The ACP integration tests require Node.js.

### Build the installer

After building the release executable, compile `installer\Aero.iss` with [Inno Setup](https://jrsoftware.org/isinfo.php) 6.3 or later. For a standard Inno Setup installation, run this from the repository root:

```powershell
& "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe" .\installer\Aero.iss
```

The installer, `Aero-*-windows-x64-setup.exe`, appears in `target\installer`. Uninstalling Aero from Windows Settings does not remove local chat history or settings.

For automatic updates, publish a stable GitHub release tagged `v<version>` matching `Cargo.toml`. Attach `Aero-<version>-windows-x64-portable.zip` with the release `aero.exe` at the archive root. Include the [licenses](#license) and provide the corresponding source for the build. Aero requires the SHA-256 digest GitHub publishes for the asset.

## Local data

On Windows, Aero uses `%LOCALAPPDATA%\Aero\data` by default. It stores chat history and drafts in `workspace.json` and MCP configuration in `mcp.json`. To use another directory, set `AERO_DATA_DIR` before starting Aero. Do not share these files: they may contain conversations, local paths, and connection settings you entered manually.

Aero keeps chat history locally but sends messages and attachments to the selected agent. Review your provider's policy before working with private code, and connect only agents and MCP servers you trust.

Aero stores skills in the `skills` subdirectory of its data directory. Import the whole folder if a skill uses templates, scripts, or other bundled files. For GitHub imports, you can link to the repository, the folder, or `SKILL.md`; Git must be in `PATH`. Aero sends the skill list with the next message, and the agent reads skill files according to its own permissions. Importing a skill does not run its scripts.

## License

Aero's own source is available under the [MIT License](LICENSE). Windows builds link [TinyASR](https://github.com/dkaraush/tinyasr), licensed under the [GNU GPL version 3 or later](assets/LICENSE-TinyASR.txt). Distribution of the combined executable must comply with the GPL, including providing the license and corresponding source. Dictation downloads the [TinyASR speech model](https://github.com/dkaraush/tinyasr/tree/fe093cb214523821999dc66caca0a5ba0d87c07e/models) (GPL-3.0-or-later) and [Silero VAD](https://github.com/snakers4/silero-vad) (MIT) on first use.

The bundled [Inter](assets/fonts/OFL-Inter.txt) and [JetBrains Mono](assets/fonts/OFL-JetBrainsMono.txt) fonts use the SIL Open Font License.
Interface icons are from [Lucide](https://lucide.dev), distributed under the [ISC and MIT licenses](assets/fonts/LICENSE-Lucide.txt).
