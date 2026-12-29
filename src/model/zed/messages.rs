use super::{ReadResult, Report, write_copy};
use crate::{
    locale::tr,
    model::{Chat, Item, MessageFile, ReportedUsage, Role, Tool, ToolContent},
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use image::ImageFormat;
use serde_json::Value;
use std::{collections::HashMap, path::Path, sync::Arc};

fn role(value: &Value) -> ReadResult<Role> {
    match value.as_str().map(str::to_ascii_lowercase).as_deref() {
        Some("user") => Ok(Role::User),
        Some("assistant" | "agent") => Ok(Role::Agent),
        Some("system" | "tool") => Ok(Role::Notice),
        _ => Err(tr("Неизвестная роль в чате.", "Unknown chat role.").into()),
    }
}

fn parts(value: &Value) -> &[Value] {
    match value {
        Value::Null => &[],
        Value::Array(values) => values,
        _ => std::slice::from_ref(value),
    }
}

fn text(value: &Value) -> Option<&str> {
    value
        .as_str()
        .or_else(|| value["Text"].as_str())
        .or_else(|| value["text"].as_str())
}

pub(super) fn draft(chat: &mut Chat, prompt: &Value, archive: &Path, report: &mut Report) {
    let draft = &mut chat.draft;
    for (index, part) in parts(prompt).iter().enumerate() {
        if let Some(content) = text(part) {
            draft.text.push_str(content);
        } else if part["type"] == "resource_link"
            && let Some(uri) = part["uri"].as_str()
        {
            // A link is not permission to read or attach a file from this machine.
            draft.text.push_str(uri);
        } else {
            let path = archive.join("drafts").join(format!("{}-{index}", chat.id));
            let save = || -> ReadResult<_> {
                let (bytes, extension) = if let Some(content) = part["resource"]["text"].as_str() {
                    (content.as_bytes().to_vec(), "txt")
                } else if part["type"] == "image"
                    && let Some(data) = part["data"].as_str()
                {
                    let bytes = STANDARD.decode(data)?;
                    let ext = match image::guess_format(&bytes)? {
                        ImageFormat::Png => "png",
                        ImageFormat::Jpeg => "jpg",
                        ImageFormat::WebP => "webp",
                        ImageFormat::Gif => "gif",
                        _ => {
                            return Err(
                                tr("Неподдерживаемое изображение.", "Unsupported image.").into()
                            );
                        }
                    };
                    (bytes, ext)
                } else {
                    return Err(tr(
                        "Неизвестное вложение черновика.",
                        "Unknown draft attachment.",
                    )
                    .into());
                };
                let file = path.with_extension(extension);
                write_copy(&file, &bytes)?;
                Ok(file)
            };
            match save() {
                Ok(file) => {
                    draft
                        .inline_attachments
                        .push((file.clone(), draft.text.len()));
                    draft.files.push(file);
                }
                Err(error) => report.error(&path, error),
            }
        }
    }
}

fn usage(data: &Value) -> Option<ReportedUsage> {
    let turns = match &data["request_token_usage"] {
        Value::Object(requests) => requests.len(),
        Value::Array(requests) => requests.len(),
        _ => return None,
    };
    let total = &data["cumulative_token_usage"];
    let tokens = [
        "input_tokens",
        "output_tokens",
        "cache_read_input_tokens",
        "cache_creation_input_tokens",
    ]
    .iter()
    .filter_map(|key| total[*key].as_u64())
    .fold(0, u64::saturating_add);
    (tokens > 0 && turns > 0).then_some(ReportedUsage {
        turns: turns as u64,
        tokens,
    })
}

fn context(chat: &mut Chat, data: &Value, buffer: &str, messages: &[Value]) -> ReadResult<()> {
    // Assistant contexts use UTF-8 byte offsets into a single shared buffer.
    let invalid = tr(
        "Повреждены границы сообщений.",
        "Invalid message boundaries.",
    );
    let offset = |message: &Value| {
        message["start"]
            .as_u64()
            .and_then(|n| usize::try_from(n).ok())
            .ok_or(invalid)
    };
    for (index, message) in messages.iter().enumerate() {
        let start = offset(message)?;
        let end = messages
            .get(index + 1)
            .map(offset)
            .transpose()?
            .unwrap_or(buffer.len());
        let body = buffer.get(start..end).ok_or(invalid)?;
        let body = body.strip_suffix('\n').unwrap_or(body);
        if body.is_empty() {
            continue;
        }
        let old_id = message["id"].to_string();
        let metadata = message
            .get("metadata")
            .unwrap_or(&data["message_metadata"][&old_id]);
        chat.items_mut().push(Item::Text {
            role: role(&metadata["role"])?,
            text: body.into(),
            files: Vec::new(),
        });
    }
    Ok(())
}

fn mention(value: &Value, at: usize) -> MessageFile {
    let uri = &value["uri"];
    let details = uri
        .as_object()
        .and_then(|map| map.values().next())
        .unwrap_or(uri);
    let name = details["abs_path"]
        .as_str()
        .or_else(|| details["name"].as_str())
        .or_else(|| value["name"].as_str())
        .or_else(|| uri.as_str())
        .or_else(|| uri.as_object()?.keys().next().map(String::as_str))
        .unwrap_or(tr("Контекст Zed", "Zed context"));
    MessageFile::Inline {
        name: name.into(),
        directory: uri.get("Directory").is_some(),
        inline_at: Some(at),
        preview: None,
        preview_text: value["content"]
            .as_str()
            .or_else(|| value["text"].as_str())
            .map(|s| s.chars().take(500).collect()),
    }
}

fn tool(items: &mut Vec<Item>, indices: &mut HashMap<String, usize>, call: &Value) {
    let id = call["id"].as_str().unwrap_or_default().to_owned();
    let mut content = Vec::new();
    if let Some(input) = call["raw_input"].as_str().filter(|s| !s.is_empty()) {
        content.push(ToolContent::Text(input.into()));
    } else if let Some(input) = call.get("input") {
        content.push(ToolContent::Text(input.to_string()));
    }
    indices.insert(id.clone(), items.len());
    items.push(Item::Tool(Arc::new(Tool {
        id,
        title: call["name"]
            .as_str()
            .unwrap_or(tr("Инструмент", "Tool"))
            .into(),
        status: "cancelled".into(),
        content,
    })));
}

fn result(items: &mut Vec<Item>, indices: &HashMap<String, usize>, id: &str, value: &Value) {
    let title = value["tool_name"]
        .as_str()
        .unwrap_or(tr("Инструмент", "Tool"));
    let index = indices.get(id).copied().unwrap_or_else(|| {
        items.push(Item::Tool(Arc::new(Tool {
            id: id.into(),
            title: title.into(),
            ..Default::default()
        })));
        items.len() - 1
    });
    let Item::Tool(tool) = &mut items[index] else {
        return;
    };
    let tool = Arc::make_mut(tool);
    tool.status = if value["is_error"] == true {
        "failed"
    } else {
        "completed"
    }
    .into();
    for part in parts(&value["content"]) {
        if let Some(text) = text(part) {
            tool.content.push(ToolContent::Text(text.to_owned()));
        } else if part.get("Image").is_some() {
            tool.content
                .push(ToolContent::Text(tr("Изображение", "Image").into()));
        }
    }
    if value["content"].is_null() && !value["output"].is_null() {
        tool.content
            .push(ToolContent::Text(value["output"].to_string()));
    }
}

fn flush(items: &mut Vec<Item>, role: Role, body: &mut String, files: &mut Vec<MessageFile>) {
    if !body.is_empty() || !files.is_empty() {
        items.push(Item::Text {
            role,
            text: std::mem::take(body),
            files: std::mem::take(files),
        });
    }
}

pub(super) fn read(chat: &mut Chat, data: &Value) -> ReadResult<()> {
    let messages = data["messages"]
        .as_array()
        .ok_or_else(|| tr("В чате нет списка сообщений.", "Chat has no message list."))?;
    chat.reported_usage = usage(data);
    if let Some(buffer) = data["text"].as_str() {
        return context(chat, data, buffer, messages);
    }
    let items = chat.items_mut();
    let mut indices = HashMap::new();
    for message in messages {
        let (role, message) = if let Some(user) = message.get("User") {
            (Role::User, user)
        } else if let Some(agent) = message.get("Agent") {
            (Role::Agent, agent)
        } else if message == "Resume" {
            continue;
        } else if let Some(info) = message.get("Compaction") {
            if let Some(summary) = info["Summary"].as_str() {
                items.push(Item::Text {
                    role: Role::Notice,
                    text: summary.into(),
                    files: Vec::new(),
                });
            }
            continue;
        } else {
            (role(&message["role"])?, message)
        };
        let mut body = String::new();
        let mut files = Vec::new();
        let content = message
            .get("content")
            .or_else(|| message.get("segments"))
            .unwrap_or(&message["text"]);
        for part in parts(content) {
            if part["type"] == "thinking" || part.get("Thinking").is_some() {
                continue;
            }
            if let Some(call) = part.get("ToolUse") {
                flush(items, role, &mut body, &mut files);
                tool(items, &mut indices, call);
            } else if let Some(value) = part.get("Mention") {
                files.push(mention(value, body.len()));
            } else if let Some(source) = part["Image"]["source"]
                .as_str()
                .or_else(|| part["data"].as_str().filter(|_| part["type"] == "image"))
            {
                files.push(MessageFile::image(source, body.len()));
            } else if let Some(text) = text(part) {
                body.push_str(text);
            }
        }
        if body.is_empty()
            && files.is_empty()
            && let Some(context) = message["context"].as_str()
        {
            body.push_str(context);
        }
        flush(items, role, &mut body, &mut files);
        for call in parts(&message["tool_uses"]) {
            tool(items, &mut indices, call);
        }
        match &message["tool_results"] {
            Value::Object(results) => {
                for (key, value) in results {
                    result(items, &indices, key, value);
                }
            }
            Value::Array(results) => {
                for value in results {
                    let id = value["tool_use_id"].as_str().unwrap_or_default();
                    result(items, &indices, id, value);
                }
            }
            _ => {}
        }
    }
    Ok(())
}
