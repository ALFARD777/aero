# Aero user guide

[Back to the README](../README.md)

## Settings

Press `Ctrl+,` to open Settings. Use `Ctrl+1` for **Appearance**, `Ctrl+2` for **Agents**, `Ctrl+3` for **Skills**, `Ctrl+4` for **MCP**, `Ctrl+5` for **Updates**, and `Ctrl+6` for **Import**. In a narrow window the sections move above the page. `Esc` dismisses an open menu or deletion prompt first, then returns to your chats.

In **Appearance**, choose a theme by its preview. Select a color swatch or open the hex value to pick a custom color or paste `#RRGGBB`. Aero adjusts the displayed accent for contrast without changing the color you entered. The sample reply updates as you change the font, size, and paragraph spacing. Language, title bar, and zoom controls are below the preview. Changes apply immediately.

Use `Ctrl++` and `Ctrl+-` in Settings to change zoom in 10% steps, or `Ctrl+0` to restore 100%. Agent profiles and MCP servers have explicit Save buttons; `Ctrl+Enter` also saves a completed form.

In **Skills → Add skill**, choose a folder, a `SKILL.md` file, or a public GitHub link. Choose the whole folder to include templates and scripts. All agents share this library. Once you have six or more skills, use the search field to filter them by name or description.

In **Updates**, clear **Automatically check for and install updates** to stop automatic checks and downloads. By default, Windows x64 release builds check [GitHub Releases](https://github.com/ALFARD777/aero/releases/latest) at startup and every six hours. Updates take effect the next time you open Aero.

Both installed and portable copies verify the portable archive's SHA-256 against GitHub and replace only `aero.exe`, keeping the previous version as `aero.exe.aero-previous`. If an update fails, check **Updates** for details and make sure the folder containing `aero.exe` is writable.

## Importing from Zed

On first launch, choose what to transfer, then select **Import**. **Skip** or `Esc` leaves Zed untouched and opens Aero without importing. You can return to **Settings → Import** at any time. On Windows, Aero looks for data under `%LOCALAPPDATA%\Zed` and settings under `%APPDATA%\Zed`. Select a path to change it. For a custom Zed data directory, choose the folder containing `threads`, `conversations` or `extensions`.

- **Chats and projects.** Aero reads Zed’s native `threads\threads.db`, sidebar drafts and older `conversations\*.zed.json` files. It keeps messages, titles, supported attachments, drafts, reported token counts and available project and archive information. Draft links stay as text rather than reading files from your computer. Missing folders fall back to **No project**. Look under **History** (`Ctrl+G`) for archived chats. Native Zed chats start a new agent session with [local context](#context-and-quota) when continued.
- **External chats.** If Zed only stores a reference to a supported ACP agent’s chat, Aero requests its messages when you first open it. This requires the original agent to support history and still have access to that conversation. For custom profiles, select **Agent profiles and MCP servers** as well. Sign in to the provider separately if prompted.
- **Extensions and settings.** Aero copies installed extension folders, including their assets. It cannot run Zed plugins. The preferences option applies compatible theme, text size and default model settings. Select both extensions and preferences to use the light or dark appearance and accent color from a supported extension theme. Editor-specific files such as keymaps, tasks, themes and snippets are stored as copies, not activated.
- **Skills and connections.** Opt in to import skill bundles (including `%USERPROFILE%\.agents\skills` for the standard installation), custom agent profiles and MCP servers. Only import commands you trust: local servers can start when an agent connects. Configure connections that need environment variables, headers or sign-in manually. Aero does not import the Zed credential store.

The result lists what was added and any items that could not be transferred. Repeating the import skips existing chats and bundles rather than replacing your edits. **Open copies folder** opens the `zed` subfolder of [Aero's data directory](../README.md#local-data). It holds separate copies of the original chat payloads (including full-size attachments), extension packages and editor files. Deleting a chat in Aero does not delete these copies or change Zed. Treat the copies as private.

## Agent profiles and sign-in

Open a project folder or start a chat without a project (`Ctrl+Shift+N`). On Windows, Aero installs missing tools when it first connects to the selected built-in agent. Codex, GitHub Copilot, and Claude Code reuse Node.js with npm from `PATH` when available; otherwise Aero installs a private copy under its data directory. `npx` downloads the agent packages on first use. If a download fails, check your connection and retry in the chat. Custom ACP profiles still require you to install their tools yourself.

| Profile | Package or launch command | CLI sign-in |
| --- | --- | --- |
| Codex | `@agentclientprotocol/codex-acp` | `codex login` |
| GitHub Copilot | `@github/copilot --acp` | `copilot login` |
| Claude Code | `@agentclientprotocol/claude-agent-acp` | `claude auth login` |
| Cursor | `cursor-agent acp` | `cursor-agent login` |

For Cursor on Windows, Aero reuses the native CLI if it is already installed. Otherwise it runs Cursor's official Windows installer, which installs the CLI for the current user and adds it to the user's `PATH`. The Cursor editor alone does not provide the CLI. No Aero restart is needed. When Aero asks you to sign in, select **Cursor Login** or run `cursor-agent login` in a new terminal, then select **Check sign-in**. Aero does not show Cursor subscription quota or support Cursor-specific plan approval and multiple-choice prompts.

If Cursor asks you to trust a workspace, select **Open Cursor trust prompt** in the chat. Aero opens Cursor CLI in the folder shown. Confirm only if you trust that folder, then return to Aero and select **Connect**.

Sign-in and model access depend on the provider. If Copilot asks you to sign in, select **Log in with Copilot CLI** to open `copilot login`. Finish signing in, then select **Check sign-in** in the chat. Aero reconnects Copilot and sends the waiting message. For other agents, sign in through their CLI in a terminal, then select **Check sign-in**.

To add a custom profile, open **Settings → Agents → Add profile**. Enter an executable name in `PATH` or use the folder button to choose the executable. Put each argument in a separate field. Profile edits do not affect existing chats. The agent must support ACP v1 over stdio. Aero passes the working directory to `session/new` and `session/load`: the project folder, or your home directory for chats without a project. This does not change the agent's permissions.

## Connecting MCP servers

Open **Settings → MCP → Add server**. Choose a local program, remote HTTP, or legacy SSE, enter the required values, and select **Save server**. Arguments, environment variables, and request headers are under advanced settings. To edit or remove a server, select **Edit** beside it.

On Windows, enable **Sign in with browser (OAuth)** for an HTTPS MCP server that requires OAuth. Save the server, then select **Sign in with browser** in the list. Aero discovers the provider using MCP metadata and uses OAuth with PKCE S256. If the provider does not support automatic registration, enter the client ID of a public application that allows redirects to `http://127.0.0.1:<port>/oauth/callback` on any local port. You can also specify scopes if the provider requires them. Do not add an `Authorization` header manually.

For OAuth HTTPS requests, Aero uses root certificates from the Windows certificate store. Windows DPAPI protects OAuth tokens, which Aero stores separately from `mcp.json`. When connecting to a chat, Aero refreshes an expiring access token if the provider supplied a refresh token. It sends only the current bearer token to the agent. If you need to sign in or Aero cannot refresh the token, the chat opens without that MCP server and explains why. **Sign out** removes local tokens but does not revoke access at the provider or update already connected chats. Launch settings and manually added headers are still stored in plain text. Do not put secrets in them.

Aero stores `mcp.json` beside `workspace.json`, under `%LOCALAPPDATA%\Aero\data` unless you set `AERO_DATA_DIR`. The path appears under **Configuration file**. After editing the file by hand, select **Reload list** above the server list. If Aero cannot read the file, it reports the error and does not overwrite it. Example:

```json
{
  "mcpServers": [
    {
      "name": "local-tools",
      "command": "C:\\Tools\\mcp-server.exe",
      "args": ["--stdio"]
    },
    {
      "name": "remote-tools",
      "type": "http",
      "url": "https://example.com/mcp"
    }
  ]
}
```

Replace the examples with your own servers. Aero rereads the file when it connects to a chat and sends the configured servers to the agent when creating or restoring an ACP session. Changes do not affect already connected chats; restart Aero to apply them to all chats. The file is optional, and Aero does not read MCP configuration files from open projects.

Local stdio servers require an absolute path to the executable. HTTP and legacy SSE (`"type": "sse"`) work only with agents that explicitly advertise support for the corresponding ACP transport. If the chosen agent does not support a configured transport, or if the file is invalid, Aero reports a connection error rather than proceeding with a partial list.

Local servers can take `env` values and remote servers can take `headers`. Both fields use arrays of `{"name": "...", "value": "..."}` objects. The settings apply across projects and go to the selected agent. Connect only servers and agents you trust. Values in the file are stored in plain text, so do not add secrets or share a file that contains sensitive information.

### Figma through GitHub Copilot

On Windows, **Settings → MCP → Connect Figma** installs the `figma@awesome-copilot` plugin for the **GitHub Copilot** profile and opens a Copilot window. Run `/mcp auth figma` in that window, approve access in your browser, then restart Aero. You do not need Figma Desktop or a duplicate server entry in `mcp.json`.

## Chat history and controls

### Workspace and agent activity

- Press `Ctrl+K` to search commands and chats. Use the arrow keys and `Enter` to select a result. `Ctrl+Shift+F` finds messages in the current chat.
- Right-click a folder, project, chat, or expandable tool title to open its menu, or focus it and press `Shift+F10`. Use `Up` and `Down` to move between available actions, `Enter` to choose one, and `Esc` to return without making a change.
- Open project files with `Ctrl+Shift+E`. Preview Markdown, code, images or the text of an HTML file without running its scripts. Type `@` in the composer to find and attach a file.
- Press `` Ctrl+` `` to open a shell in the project folder. Hiding the terminal keeps the session running. End it before starting a shell in another project.
- Press `Ctrl+Shift+G` to review Git changes. Use `Up` and `Down` in the file list to move through expanded groups. In narrow panels, select a file to see its diff and use **Back to files** to return.
- Right-click a file or press `Shift+F10` to copy its path, stage or unstage it, or confirm **Discard** to undo unstaged edits. If the diff has changed, review it again before applying the action.
- The preview hides routine Git headers. Use **Show diff header** to reveal them. **Copy full diff** includes the header even when it’s hidden. For a truncated diff, **Copy partial diff** copies only the available fragment.
- While an agent works, the chat shows its current activity and elapsed time. Token and cost details depend on the provider.

- Relative file links in agent replies resolve from the project folder, or your home directory in a chat without a project. Aero opens local files in the default application and web links in your browser.
- Type directly on the start screen, or choose a suggested prompt to edit it before sending. Open a folder before sending to carry the text into a new chat there. After your first message, the message box moves below the conversation.
- Aero restores the main window's position, size, and [appearance settings](#settings) on restart.
- Aero does not display agent reasoning blocks in the chat.
- When an agent delegates work and its adapter supports ACP child sessions (for example, recent versions of Codex ACP and Claude Agent ACP), Aero opens the **Subagents** panel on the right. Select a row to see the subagent's messages, status, and permission requests. You can stop a subagent if the adapter supports it. Toggle the panel with the header button. After a restart, subagent history returns if the adapter supplies it when restoring the session.
- In the chat list, a spinner means the agent is working. A yellow exclamation mark means the agent needs sign-in or permission. A dot marks an unread reply and appears only if neither of the other indicators is present. Opening the chat in the active Aero window marks it as read.
- On Windows, **Background process running** appears above the composer if a new process from the agent's process group, such as `npm run dev`, keeps running after the reply. The notice disappears when the processes exit or the agent disconnects. You can still send messages while it is visible.
- When the last agent or subagent finishes successfully and no requests are queued, Windows shows an **All agents have finished** notification from Aero and plays a distinct sound, even if the Aero window is active.
- In-app notifications show what happened and which chat it relates to. Use the action on a notification to open another chat, or close it with **×**. Notifications stay visible while you hover over them or focus one of their buttons.
- The flame button beside Send stays in its selected state when you switch chats or restart Aero. It takes effect immediately in the current chat and on the next request in other chats. When offered, Aero automatically selects a one-time permission. It cancels the request if only permanent permission is available. The agent still controls its sandbox and sign-in settings.

### Sending messages and attachments

- When the message box is empty, click the microphone on the start screen or in a chat. The first time, wait for **Start speaking…** while Aero downloads and verifies about 34 MiB of model files from GitHub. Speak in English or Russian. The timer, audio level and live text show what Aero is hearing.
- Click the checkmark or press `Enter` to put the recognized text in the message box. Edit it, then send as usual. Switching to another app also stops recording and keeps the text. **×**, `Esc` or switching chats cancels dictation. An attachment counts as content, so you can still send a file without typing.
- Aero uses the default Windows microphone. If it is unavailable, check **Settings → System → Sound → Input** and allow desktop apps to access the microphone in Windows privacy settings. TinyASR runs locally, without saving or uploading audio. Models are cached in `tinyasr` under Aero's data directory. The text stays in your draft until you send it.
- `Ctrl+O` opens a folder, `Ctrl+N` starts a chat, and `Ctrl+F` searches titles and messages. Select a dot beside the conversation to jump to a sent message, or select the arrow below the last dot to go to the end. Hover over a dot to see a text preview or attachment name. In long chats the dot list scrolls separately.
- `Enter` sends a message; `Shift+Enter` inserts a new line. Messages submitted while the agent is replying appear above the composer and are sent in order. You can edit, cancel, or send an individual queued message immediately. Editing it leaves the draft alone. If the message reaches the front of the queue, Aero waits for you to save or cancel the edit. **Send now** interrupts the current reply and sends the selected message first; if the connection is still starting, that message goes next. Stop interrupts only the current request. After a connection failure, you can resume the queue manually. The queue is not saved when Aero closes.
- Aero connects in the background when you first open a chat after startup or switch agents. You can send the first message immediately; Aero delivers it once the session is ready. Select the model name beside the composer to open the model list with the search field focused. Use arrow keys to move, `Enter` to select, and `Esc` to close. The gear icon opens other session settings without requiring you to expand sections. If the connection fails, use **Connect** to retry. Type `/` to see the agent's commands.
- Aero saves a separate draft with attachments for each chat. After a send failure, you can restore the last message to the composer.
- Use **+** or drag files or folders into the composer. Inline attachments are inserted at the cursor and can be removed like text. Other files appear separately below the text. Paste images from the clipboard or add them through the file picker or drag and drop. Hover over an attachment in a draft or sent message to see an image preview, the start of a text file, or the contents of a folder. Image thumbnails are saved with sent messages.
- Aero sends up to 16 KiB of text attachment content per message. Files outside that budget are sent as links. Right-click a draft attachment or place the caret next to it and press `Shift+F10` to send only a link or select a line range from a supported text file. Use `Tab` to move between the line numbers. Selected lines take priority over automatically included text. Sending images and binary files depends on the agent's capabilities. Folders are sent as local directory links, not archives; the agent needs access to the directory to read the files.

### Organizing projects

- In **Chats**, select the folder-plus button next to Search, or choose **New folder for projects** in `Ctrl+K`. Name the folder, pick an icon and a color, and check the projects to include. A project belongs to one folder at a time. Standalone chats stay separate.
- Drag a project by its name onto a folder or **No folder**. You can also right-click the project and choose a destination, including **Move to new folder**. These actions don't move files or change the agent's working directory.
- Click a folder to collapse or expand it. The number beside its name counts open projects. A collapsed folder still shows when a chat needs attention. Use the **…** menu to edit the name, appearance or project list, open a project directly in the folder, or move the folder up or down.
- **Close project** keeps the project's chats and folder assignment for when you reopen it. **Delete folder** returns projects to the main list without deleting any projects, files or chats.

### Organizing chats

- **Chats** groups active chats by project, with pinned chats first and the most recently updated chats at the top of each group. Pin a chat from its context menu. To try a different prompt without losing the original conversation, hover over a sent message and edit it in a new branch. Reattach any files before sending.

- The first chat in a new project uses the most recently used agent. A new chat in the same project keeps the previous chat's model if the agent still supports it. This also applies when starting a new chat with a summary.
- Aero removes a new empty chat when you switch away from it. Creating a new chat also removes previous empty chats in that project. Chats with drafts, attachments, or conversation history are kept.
- To archive a chat, hover over it and select the archive icon, choose **Archive chat** from the context menu, or press `Shift+Backspace` while the row is focused. Archiving hides the chat but keeps its conversation, session, and draft. If the agent is still connecting in the background, archiving cancels that connection. Aero reconnects when you restore the chat. You cannot archive a chat while a message is waiting to be sent or the agent is working. To undo an archive, choose **Restore chat** in the notification.
- Press `Ctrl+B` to switch between the fixed-width sidebar and a narrow toolbar. Select **History** or press `Ctrl+G` to see chats from all open projects and standalone chats in one list, newest first, grouped by date. Choose **Archive** to see only archived chats. Select an archived chat to restore and open it.
- The sidebar search (`Ctrl+F`) matches chat titles, project and folder names, messages, and attachment names, even inside collapsed folders. In large histories, results appear as Aero searches. Switch to **History → All chats** to search active and archived chats together.
- Select the chat title to rename or archive the chat or copy its context. Groups of three or more consecutive completed tool calls collapse into a single row. Expand it to inspect individual actions.
- An expanded project with no active chats shows **No active chats**. The **No project** group is hidden from the normal list when it has no active chats. Archived chats are still available in history.
- Aero shows a temporary title from the first message, then asks a lightweight model from the same agent for a short title. It sends the start of the first message, or the first attachment's name if there is no text, in a separate session. It does not send attachment contents. If a lightweight model is unavailable or title generation fails, the temporary title stays. Use the chat's context menu to rename or delete it.
- When you reopen a project, Aero restores its last selected chat.

### Context and quota

- If `session/load` restores a session, Aero does not resend the history. Otherwise, Aero adds up to 16 KiB of context to the first message in the new session: the latest complete turns and, if the full history does not fit, a local summary. The full conversation remains visible.
- **Context → New chat with a summary** starts a fresh session in the same project, carrying over only a local summary based on the prompts, the latest reply, unfinished plan items, and known files. The summary appears in the new chat without a separate model request.
- **Context → Compact context** starts a new agent session within the same chat. Aero sends a local summary and the latest complete turn if it fits, rather than the full history. The conversation, draft, and settings remain intact, and no separate model request is needed. Before sending the next message, Aero compacts automatically at 80% context usage. If the agent does not report its context window size, Aero compacts after about 64 KiB of text since the previous compaction.
- To copy the full transcript, including attachment names and any summary from a previous chat, right-click the chat in the sidebar or history and select **Copy context**. Attachment contents and internal events are not copied.
- The quota indicator next to **Context** shows what remains on the selected provider account. Select it to see available limits, refresh them, or visit the provider's page. Aero checks Codex and GitHub Copilot through their CLIs. For Claude Code, it sends `/usage` in a separate ACP session if the adapter supports it. For Copilot, the indicator shows remaining AI credits, premium requests, or the free-plan chat allowance. Unlimited completions or chat do not replace the displayed quota. The link opens [GitHub Copilot settings](https://github.com/settings/copilot/features). `Quota: —` means quota data is unavailable; Aero does not substitute context-window tokens.
- The **Context** menu shows context-window usage (`usage_update`) separately from token consumption. The token total includes only turns where the agent supplies `usage.totalTokens`, an optional ACP extension. Aero also tracks text sent since the counter became available, excluding images, links, and internal agent requests.
- Aero saves chat history and drafts in the background and finishes any pending saves before closing. On Windows, it stores them in `%LOCALAPPDATA%\Aero\data\workspace.json`. Set `AERO_DATA_DIR` to use another directory.
