use super::{Import, ReadResult, Source, agent_for, entries, messages, regular, write_copy};
use crate::{
    acp,
    locale::tr,
    model::{Agent, Chat, Item, Role, presets},
};
use rusqlite::{Connection, OpenFlags, OptionalExtension, Row, Statement, types::FromSql};
use serde_json::Value;
use std::{
    collections::HashMap,
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
    time::SystemTime,
};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};
use uuid::Uuid;

#[derive(Default)]
struct Metadata {
    title: Option<String>,
    updated: Option<i64>,
    paths: Vec<PathBuf>,
    archived: Option<bool>,
    pinned: Option<bool>,
    remote: bool,
}

fn timestamp(value: &str) -> Option<i64> {
    OffsetDateTime::parse(value, &Rfc3339)
        .ok()
        .map(|time| time.unix_timestamp())
}

fn local_folder(path: &Path) -> Option<PathBuf> {
    if !path.is_absolute() {
        return None;
    }
    #[cfg(windows)]
    if !matches!(path.components().next(), Some(std::path::Component::Prefix(prefix))
        if matches!(prefix.kind(), std::path::Prefix::Disk(_) | std::path::Prefix::VerbatimDisk(_)))
    {
        return None;
    }
    dunce::canonicalize(path).ok().filter(|path| path.is_dir())
}

fn open(path: &Path) -> ReadResult<Connection> {
    regular(path)?;
    let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    db.pragma_update(None, "trusted_schema", false)?;
    Ok(db)
}

// Older Zed releases created these tables before the optional columns existed.
fn column<T: FromSql>(row: &Row<'_>, name: &str) -> rusqlite::Result<Option<T>> {
    match row.get(name) {
        Err(rusqlite::Error::InvalidColumnName(_)) => Ok(None),
        result => result,
    }
}

impl Metadata {
    fn from_row(row: &Row<'_>) -> rusqlite::Result<Self> {
        let folders: Option<String> = column(row, "folder_paths")?;
        let mut paths = folders
            .as_deref()
            .unwrap_or_default()
            .lines()
            .map(PathBuf::from)
            .collect::<Vec<_>>();
        if let Some(order) = column::<String>(row, "folder_paths_order")?
            && let Some(first) = order
                .split(',')
                .next()
                .and_then(|i| i.parse::<usize>().ok())
            && first < paths.len()
        {
            paths.swap(0, first);
        }
        Ok(Self {
            title: column::<String>(row, "title_override")?
                .filter(|s| !s.is_empty())
                .or(column(row, "title")?)
                .or(column(row, "summary")?),
            updated: column::<String>(row, "updated_at")?
                .as_deref()
                .and_then(timestamp),
            paths,
            archived: column(row, "archived")?,
            pinned: column(row, "pinned")?,
            remote: column::<String>(row, "remote_connection")?.is_some(),
        })
    }
}

fn decode(bytes: &[u8], compressed: bool) -> ReadResult<Value> {
    const LIMIT: u64 = 256 * 1024 * 1024;
    if !compressed {
        return Ok(serde_json::from_slice(bytes)?);
    }
    let mut decoder = zstd::stream::read::Decoder::new(bytes)?;
    decoder.window_log_max(28)?;
    let mut data = Vec::new();
    decoder.take(LIMIT + 1).read_to_end(&mut data)?;
    if data.len() as u64 > LIMIT {
        return Err(tr("Чат превышает 256 МиБ.", "Chat exceeds 256 MiB.").into());
    }
    Ok(serde_json::from_slice(&data)?)
}

// Zed thread IDs are opaque strings, not filenames or Aero session IDs.
fn chat_id(kind: &str, id: &str) -> Uuid {
    Uuid::new_v5(
        &Uuid::NAMESPACE_URL,
        format!("zed://{kind}/{id}").as_bytes(),
    )
}

impl Import {
    pub(super) fn read_history(&mut self, source: &Source, archive: &Path) {
        let mut sidebar = HashMap::new();
        let db = source.data.join("db");
        match entries(&db) {
            Ok(mut channels) => {
                channels.sort_by_key(|path| !path.ends_with("0-stable"));
                for channel in channels {
                    if !channel
                        .file_name()
                        .is_some_and(|name| name.to_string_lossy().starts_with("0-"))
                    {
                        continue;
                    }
                    let path = channel.join("db.sqlite");
                    if let Err(error) = self.read_sidebar(&path, &mut sidebar, archive) {
                        self.report.error(&path, error);
                    }
                }
            }
            Err(error) => self.report.error(&db, error),
        }

        let threads = source.data.join("threads");
        for path in [threads.join("threads.db"), source.data.join("threads.db")] {
            if let Err(error) = self.read_threads(&path, &sidebar, archive) {
                self.report.error(&path, error);
            }
        }
        self.read_files(&threads, archive);
        self.read_files(&source.data.join("conversations"), archive);
        if source.config != source.data {
            self.read_files(&source.config.join("conversations"), archive);
        }
    }

    fn read_sidebar(
        &mut self,
        path: &Path,
        sidebar: &mut HashMap<String, Metadata>,
        archive: &Path,
    ) -> ReadResult<()> {
        if regular(path)?.is_none() {
            return Ok(());
        }
        let db = open(path)?;
        if db.table_exists(None, "workspaces")? {
            let mut statement = db.prepare("SELECT * FROM workspaces")?;
            let mut rows = statement.query([])?;
            while let Some(row) = rows.next()? {
                if column::<i64>(row, "remote_connection_id")?.is_some()
                    || column::<i64>(row, "ssh_connection_id")?.is_some()
                {
                    continue;
                }
                if let Some(paths) = column::<String>(row, "paths")? {
                    self.recent
                        .extend(paths.lines().filter_map(|s| local_folder(Path::new(s))));
                }
            }
        }
        if !db.table_exists(None, "sidebar_threads")? {
            return Ok(());
        }
        let mut drafts = db
            .table_exists(None, "scoped_kv_store")?
            .then(|| {
                db.prepare(
                    "SELECT value FROM scoped_kv_store
                     WHERE namespace = 'agent_draft_prompts' AND key = ?1",
                )
            })
            .transpose()?;
        let mut statement = db.prepare("SELECT * FROM sidebar_threads")?;
        let rows = statement.query_map([], |row| {
            let session = column::<String>(row, "session_id")?.filter(|id| !id.is_empty());
            let draft = if session.is_none() {
                column::<Vec<u8>>(row, "thread_id")?
            } else {
                None
            };
            let agent = column::<String>(row, "agent_id")?.unwrap_or_default();
            Ok((session, draft, agent, Metadata::from_row(row)?))
        })?;
        for row in rows {
            let (session, draft, provider, meta) = match row {
                Ok(row) => row,
                Err(error) => {
                    self.report.error(path, error);
                    continue;
                }
            };
            let provider = provider.to_ascii_lowercase();
            let agent = agent_for(&provider).or_else(|| self.profiles.get(&provider).cloned());
            let Some(id) = session else {
                if let (Some(id), Some(query)) = (draft, &mut drafts)
                    && let Err(error) = self.sidebar_draft(query, &id, meta, agent, archive)
                {
                    self.report.error(path, error);
                }
                continue;
            };
            if matches!(provider.as_str(), "" | "zed" | "zed agent") {
                sidebar.entry(id).or_insert(meta);
                continue;
            }
            // External agents own the transcript. Only request it when the user opens the chat.
            let Some(agent) = agent.filter(|_| !meta.remote) else {
                self.report.issues.push(format!(
                    "{}: {provider} · {}",
                    tr("Недоступная сессия агента", "Unavailable agent session"),
                    meta.title.as_deref().unwrap_or(&id)
                ));
                continue;
            };
            let mut chat = Chat::new(agent);
            chat.id = chat_id(&chat.agent.id, &id);
            if !self.ids.insert(chat.id) {
                self.report.existing += 1;
                continue;
            }
            chat.session = Some(id);
            chat.import_history = true;
            self.add_chat(chat, meta);
        }
        Ok(())
    }

    fn sidebar_draft(
        &mut self,
        query: &mut Statement<'_>,
        id: &[u8],
        meta: Metadata,
        agent: Option<Agent>,
        archive: &Path,
    ) -> ReadResult<()> {
        // Before the first send Zed keys the prompt by the sidebar UUID, not a session ID.
        let id = Uuid::from_slice(id)?.to_string();
        let key = chat_id("draft", &id);
        if self.ids.contains(&key) {
            self.report.existing += 1;
            return Ok(());
        }
        let Some(raw) = query
            .query_row([&id], |row| row.get::<_, String>(0))
            .optional()?
        else {
            return Ok(());
        };
        let prompt: Value = serde_json::from_str(&raw)?;
        let mut chat = Chat::new(agent.unwrap_or_else(|| presets()[0].clone()));
        chat.id = key;
        messages::draft(&mut chat, &prompt, archive, &mut self.report);
        if !chat.draft.text.trim().is_empty() || !chat.draft.files.is_empty() {
            self.copy_thread(archive, key, raw.as_bytes(), false);
            self.ids.insert(key);
            self.add_chat(chat, meta);
        }
        Ok(())
    }

    fn read_threads(
        &mut self,
        path: &Path,
        sidebar: &HashMap<String, Metadata>,
        archive: &Path,
    ) -> ReadResult<()> {
        if regular(path)?.is_none() {
            return Ok(());
        }
        let db = open(path)?;
        let mut statement = db.prepare("SELECT * FROM threads")?;
        let mut rows = statement.query([])?;
        while let Some(row) = rows.next()? {
            let mut read = || -> ReadResult<()> {
                let id: String = row.get("id")?;
                let key = chat_id("thread", &id);
                if self.ids.contains(&key) {
                    self.report.existing += 1;
                    return Ok(());
                }
                let mut meta = Metadata::from_row(row)?;
                if let Some(side) = sidebar.get(&id) {
                    if !side.paths.is_empty() {
                        meta.paths.clone_from(&side.paths);
                    }
                    meta.title = side.title.clone().filter(|s| !s.is_empty()).or(meta.title);
                    meta.archived = side.archived.or(meta.archived);
                    meta.pinned = side.pinned.or(meta.pinned);
                    meta.remote = side.remote;
                }
                let bytes = row.get_ref("data")?.as_bytes()?;
                let compressed = match column::<String>(row, "data_type")?.as_deref() {
                    Some("zstd") => true,
                    Some("json") | None => false,
                    Some(_) => {
                        return Err(tr("Неизвестный формат чата.", "Unknown chat format.").into());
                    }
                };
                self.copy_thread(archive, key, bytes, compressed);
                self.thread(key, meta, &decode(bytes, compressed)?, archive)
            };
            if let Err(error) = read() {
                self.report.error(
                    path,
                    format!(
                        "{}: {error}",
                        row.get::<_, String>("id").unwrap_or_default()
                    ),
                );
            }
        }
        Ok(())
    }

    fn read_files(&mut self, directory: &Path, archive: &Path) {
        let paths = match entries(directory) {
            Ok(paths) => paths,
            Err(error) => return self.report.error(directory, error),
        };
        for path in paths {
            let ext = path.extension().and_then(|s| s.to_str());
            if !matches!(ext, Some("json" | "zst" | "zstd")) {
                continue;
            }
            let mut read = || -> ReadResult<()> {
                let file =
                    regular(&path)?.ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))?;
                let bytes = fs::read(&path)?;
                let compressed = ext != Some("json");
                let data = decode(&bytes, compressed)?;
                let name = path.file_name().unwrap().to_string_lossy();
                let kind = if data["text"].is_string() {
                    "conversation"
                } else {
                    "thread"
                };
                let key = chat_id(
                    kind,
                    data["id"]
                        .as_str()
                        .filter(|id| !id.is_empty())
                        .unwrap_or(&name),
                );
                if self.ids.contains(&key) {
                    self.report.existing += 1;
                    return Ok(());
                }
                let updated = data["updated_at"].as_str().and_then(timestamp).or_else(|| {
                    file.modified()
                        .ok()?
                        .duration_since(SystemTime::UNIX_EPOCH)
                        .ok()
                        .map(|d| d.as_secs() as i64)
                });
                let meta = Metadata {
                    updated,
                    ..Default::default()
                };
                self.copy_thread(archive, key, &bytes, compressed);
                self.thread(key, meta, &data, archive)
            };
            if let Err(error) = read() {
                self.report.error(&path, error);
            }
        }
    }

    fn copy_thread(&mut self, archive: &Path, key: Uuid, bytes: &[u8], compressed: bool) {
        // Keep the original, including full-resolution images and Zed-only metadata.
        let ext = if compressed { "json.zst" } else { "json" };
        let copy = archive.join("threads").join(format!("{key}.{ext}"));
        if let Err(error) = write_copy(&copy, bytes) {
            self.report.error(&copy, error);
        }
    }

    fn thread(
        &mut self,
        key: Uuid,
        mut meta: Metadata,
        data: &Value,
        archive: &Path,
    ) -> ReadResult<()> {
        let model = &data["model"];
        let agent = model["provider"].as_str().and_then(agent_for);
        let model_id = agent.as_ref().and_then(|_| model["model"].as_str());
        let mut chat = Chat::new(agent.unwrap_or_else(|| presets()[0].clone()));
        chat.id = key;
        chat.config.model = model_id.map(str::to_owned);
        messages::read(&mut chat, data)?;
        messages::draft(&mut chat, &data["draft_prompt"], archive, &mut self.report);
        if meta.paths.is_empty() {
            meta.paths.extend(
                data["initial_project_snapshot"]["worktree_snapshots"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|tree| tree["worktree_path"].as_str().map(PathBuf::from)),
            );
        }
        meta.title = meta.title.filter(|s| !s.trim().is_empty()).or_else(|| {
            data["title"]
                .as_str()
                .or(data["summary"].as_str())
                .map(str::to_owned)
        });
        meta.updated = meta
            .updated
            .or_else(|| data["updated_at"].as_str().and_then(timestamp));
        meta.pinned = meta.pinned.or(data["pinned"].as_bool());
        meta.archived = meta.archived.or(data["archived"].as_bool());
        self.ids.insert(key);
        self.add_chat(chat, meta);
        Ok(())
    }

    fn add_chat(&mut self, mut chat: Chat, meta: Metadata) {
        chat.title = meta
            .title
            .filter(|s| !s.trim().is_empty())
            .or_else(|| {
                chat.items.iter().find_map(|item| match item {
                    Item::Text {
                        role: Role::User,
                        text,
                        ..
                    } if !text.trim().is_empty() => {
                        Some(acp::short_title(text.trim().lines().next()?))
                    }
                    _ => None,
                })
            })
            .or_else(|| chat.draft.text.trim().lines().next().map(acp::short_title))
            .unwrap_or_else(|| tr("Чат из Zed", "Zed chat").into());
        chat.archived = meta.archived.unwrap_or(false);
        chat.pinned = meta.pinned.unwrap_or(false);
        chat.updated = meta.updated.unwrap_or(0);
        let folder = if meta.remote {
            None
        } else {
            meta.paths.iter().find_map(|path| local_folder(path))
        };
        if folder.is_none()
            && let Some(path) = meta.paths.first()
        {
            chat.items_mut().insert(
                0,
                Item::Text {
                    role: Role::Notice,
                    text: format!(
                        "{} {}",
                        tr("Проект в Zed:", "Project in Zed:"),
                        path.display()
                    ),
                    files: Vec::new(),
                },
            );
        }
        self.chats.push((folder, chat));
    }
}
