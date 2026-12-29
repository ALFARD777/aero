use crate::locale::tr;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use image::{ImageFormat, ImageReader, Limits};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    fs::File,
    io::{self, Cursor, Read},
    path::{Path, PathBuf},
    sync::Arc,
};
use url::Url;

const TEXT_LIMIT: u64 = 160 * 1024;
const IMAGE_LIMIT: u64 = 5 * 1024 * 1024;
const TURN_LIMIT: u64 = 8 * 1024 * 1024;
const TEXT_BUDGET: usize = 16 * 1024;
const PREVIEW_INPUT_LIMIT: u64 = 20 * 1024 * 1024;
const PREVIEW_SIZE: (u32, u32) = (128, 96);

#[derive(Clone)]
pub struct Attachment {
    path: PathBuf,
    pub name: String,
    uri: String,
    size: u64,
    mime: Option<&'static str>,
    snapshot: Snapshot,
    pub preview: Option<Arc<str>>,
    pub mode: AttachmentMode,
    pub inline_at: Option<usize>,
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum AttachmentMode {
    #[default]
    Auto,
    Link,
    Lines {
        first: usize,
        last: usize,
    },
}

#[derive(Clone)]
enum Snapshot {
    Text(Arc<str>),
    Image(Arc<[u8]>),
    Directory(Arc<str>),
    Link,
}

impl Attachment {
    pub fn open(path: &Path) -> io::Result<Self> {
        let path = dunce::canonicalize(path)?;
        let metadata = path.metadata()?;
        let directory = metadata.is_dir();
        if !metadata.is_file() && !directory {
            return Err(io::Error::other(tr(
                "Можно прикрепить только файлы и папки",
                "Select a file or folder to attach",
            )));
        }
        let uri = if directory {
            Url::from_directory_path(&path)
        } else {
            Url::from_file_path(&path)
        }
        .map_err(|()| {
            io::Error::other(tr(
                "Путь вложения недоступен",
                "The attachment path is unavailable",
            ))
        })?;
        let name = path
            .file_name()
            .unwrap_or(path.as_os_str())
            .to_string_lossy()
            .into_owned();
        let mime = if directory {
            None
        } else {
            match path
                .extension()
                .and_then(|extension| extension.to_str())
                .map(str::to_ascii_lowercase)
                .as_deref()
            {
                Some("png") => Some("image/png"),
                Some("jpg" | "jpeg") => Some("image/jpeg"),
                Some("gif") => Some("image/gif"),
                Some("webp") => Some("image/webp"),
                Some("pdf") => Some("application/pdf"),
                _ => None,
            }
        };
        let size = metadata.len();
        let image = mime.is_some_and(|mime| mime.starts_with("image/"));
        let limit = if image { IMAGE_LIMIT } else { TEXT_LIMIT };
        let snapshot = if directory {
            Snapshot::Directory(directory_preview(&path)?.into())
        } else if size <= limit && mime != Some("application/pdf") {
            let mut bytes = Vec::new();
            File::open(&path)?.take(limit + 1).read_to_end(&mut bytes)?;
            if bytes.len() as u64 > limit {
                Snapshot::Link
            } else if image {
                Snapshot::Image(bytes.into())
            } else if let Ok(text) = std::str::from_utf8(&bytes)
                && !text.contains('\0')
            {
                Snapshot::Text(text.trim_start_matches('\u{feff}').into())
            } else {
                Snapshot::Link
            }
        } else {
            Snapshot::Link
        };
        let preview = match &snapshot {
            Snapshot::Image(bytes) => make_preview(bytes),
            Snapshot::Link if image && size <= PREVIEW_INPUT_LIMIT => {
                let mut bytes = Vec::new();
                File::open(&path)
                    .and_then(|file| file.take(PREVIEW_INPUT_LIMIT + 1).read_to_end(&mut bytes))
                    .ok()
                    .filter(|&len| len as u64 <= PREVIEW_INPUT_LIMIT)
                    .and_then(|_| make_preview(&bytes))
            }
            _ => None,
        }
        .map(Arc::from);
        Ok(Self {
            path,
            name,
            uri: uri.into(),
            size,
            mime,
            snapshot,
            preview,
            mode: AttachmentMode::Auto,
            inline_at: None,
        })
    }

    pub fn same_file(&self, other: &Self) -> bool {
        self.path == other.path
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn is_directory(&self) -> bool {
        matches!(&self.snapshot, Snapshot::Directory(_))
    }

    pub fn preview_text(&self) -> Option<String> {
        let text = match (&self.snapshot, self.mode) {
            (Snapshot::Directory(listing), _) => listing,
            (Snapshot::Text(text), AttachmentMode::Auto) => text,
            (Snapshot::Text(_), AttachmentMode::Lines { first, last }) => self.excerpt(first, last)?,
            _ => return None,
        };
        let mut chars = text.split_inclusive('\n').take(8).flat_map(str::chars);
        let mut preview: String = chars.by_ref().take(500).collect();
        if preview.len() < text.len() {
            preview.truncate(preview.trim_end().len());
            preview.push_str("\n…");
        }
        Some(preview)
    }

    pub fn line_count(&self) -> usize {
        match &self.snapshot {
            Snapshot::Text(text) => text.split_inclusive('\n').count(),
            _ => 0,
        }
    }

    fn excerpt(&self, first: usize, last: usize) -> Option<&str> {
        let Snapshot::Text(text) = &self.snapshot else {
            return None;
        };
        if first == 0 || last < first {
            return None;
        }
        let mut lines = text.split_inclusive('\n');
        let start: usize = lines.by_ref().take(first - 1).map(str::len).sum();
        let mut end = start;
        for _ in first..=last {
            end += lines.next()?.len();
        }
        Some(&text[start..end])
    }

    fn block(
        &self,
        images: bool,
        embedded: bool,
        remaining: &mut u64,
        text_left: &mut usize,
    ) -> Value {
        match self.mode {
            AttachmentMode::Link => return self.link(),
            AttachmentMode::Lines { first, last } => {
                if let Some(text) = self.excerpt(first, last) {
                    return json!({"type":"text", "text":format!("Attached file {}, lines {first}–{last}:\n{text}", self.name)});
                }
                return self.link();
            }
            AttachmentMode::Auto => {}
        }
        match &self.snapshot {
            Snapshot::Image(bytes) if images && bytes.len() as u64 <= *remaining => {
                *remaining -= bytes.len() as u64;
                return json!({"type":"image", "mimeType":self.mime, "data":STANDARD.encode(bytes)});
            }
            Snapshot::Text(text) if text.len() <= *text_left && text.len() as u64 <= *remaining => {
                *text_left -= text.len();
                *remaining -= text.len() as u64;
                return if embedded {
                    json!({"type":"resource", "resource":{"uri":self.uri, "mimeType":"text/plain", "text":text.as_ref()}})
                } else {
                    json!({"type":"text", "text":format!("Attached file {}:\n{text}", self.name)})
                };
            }
            _ => {}
        }
        self.link()
    }

    fn link(&self) -> Value {
        let mut link = json!({"type":"resource_link", "name":self.name, "uri":self.uri});
        if self.is_directory() {
            link["description"] = json!("Local directory");
        } else {
            link["size"] = json!(self.size);
        }
        if let Some(mime) = self.mime {
            link["mimeType"] = json!(mime);
        }
        link
    }
}

fn directory_preview(path: &Path) -> io::Result<String> {
    let mut entries = path.read_dir()?;
    let mut names = Vec::new();
    for entry in entries.by_ref().take(7) {
        let entry = entry?;
        let name = entry.file_name();
        let suffix = if entry.file_type()?.is_dir() { "/" } else { "" };
        names.push(format!("{}{suffix}", name.to_string_lossy()));
    }
    names.sort();
    if entries.next().transpose()?.is_some() {
        names.push("…".to_owned());
    }
    Ok(names.join("\n"))
}

pub(crate) fn make_preview(bytes: &[u8]) -> Option<String> {
    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    if !matches!(
        reader.format(),
        Some(ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::Gif | ImageFormat::WebP)
    ) {
        return None;
    }
    let mut limits = Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(64 * 1024 * 1024);
    reader.limits(limits);
    let image = reader
        .decode()
        .ok()?
        .thumbnail(PREVIEW_SIZE.0, PREVIEW_SIZE.1)
        .into_rgba8();
    let mut png = Cursor::new(Vec::new());
    image.write_to(&mut png, ImageFormat::Png).ok()?;
    Some(STANDARD.encode(png.into_inner()))
}

pub fn decode_preview(encoded: &str) -> Option<image::RgbaImage> {
    if encoded.len() > 96 * 1024 {
        return None;
    }
    let bytes = STANDARD.decode(encoded).ok()?;
    let mut reader = ImageReader::with_format(Cursor::new(bytes), ImageFormat::Png);
    let mut limits = Limits::default();
    limits.max_image_width = Some(PREVIEW_SIZE.0);
    limits.max_image_height = Some(PREVIEW_SIZE.1);
    limits.max_alloc = Some(512 * 1024);
    reader.limits(limits);
    Some(reader.decode().ok()?.into_rgba8())
}

/// Saves an image from the system clipboard as a PNG and returns its path.
pub fn clipboard_image() -> Result<Option<PathBuf>, Box<dyn std::error::Error>> {
    let image = match arboard::Clipboard::new()?.get_image() {
        Ok(image) => image,
        Err(arboard::Error::ContentNotAvailable) => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    let dir = std::env::temp_dir().join("aero-clipboard");
    std::fs::create_dir_all(&dir)?;
    let mut file = tempfile::Builder::new()
        .prefix("image-")
        .suffix(".png")
        .tempfile_in(dir)?;
    let mut encoder = png::Encoder::new(
        io::BufWriter::new(file.as_file_mut()),
        image.width.try_into()?,
        image.height.try_into()?,
    );
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header()?;
    writer.write_image_data(&image.bytes)?;
    writer.finish()?;
    Ok(Some(file.into_temp_path().keep()?))
}

#[derive(Clone, Default)]
pub struct Prompt {
    pub text: String,
    pub files: Vec<Attachment>,
}

impl Prompt {
    pub fn is_empty(&self) -> bool {
        self.text.trim().is_empty() && self.files.is_empty()
    }

    pub fn trim(&mut self) {
        let mut start = self.text.len() - self.text.trim_start().len();
        let mut end = self.text.trim_end().len();
        for offset in self.files.iter().filter_map(|file| file.inline_at) {
            if self.text.is_char_boundary(offset) {
                start = start.min(offset);
                end = end.max(offset);
            }
        }
        end = end.max(start);
        for file in &mut self.files {
            if let Some(offset) = &mut file.inline_at {
                *offset = offset.saturating_sub(start).min(end - start);
            }
        }
        self.text = self.text[start..end].to_owned();
    }

    pub fn validate_attachments(&self) -> Result<(), String> {
        self.excerpt_bytes().map(|_| ())
    }

    fn excerpt_bytes(&self) -> Result<usize, String> {
        let mut bytes = 0;
        for file in &self.files {
            if let AttachmentMode::Lines { first, last } = file.mode {
                let text = file.excerpt(first, last).ok_or_else(|| {
                    format!(
                        "{}: {}",
                        file.name,
                        tr(
                            "выберите существующие строки.",
                            "select an existing line range."
                        )
                    )
                })?;
                bytes += text.len();
                if bytes > TEXT_BUDGET {
                    return Err(tr(
                        "Выбранные строки превышают 16 КиБ. Сократите диапазон или отправьте ссылку.",
                        "Selected lines exceed 16 KiB. Shorten the range or send a link.",
                    ).into());
                }
            }
        }
        Ok(bytes)
    }

    pub fn blocks(&self, images: bool, embedded: bool) -> Result<Vec<Value>, String> {
        let mut blocks = Vec::new();
        let mut remaining = TURN_LIMIT;
        let mut text_left = TEXT_BUDGET - self.excerpt_bytes()?;
        let mut start = 0;
        for (offset, file) in inline_files(&self.text, &self.files, |file| file.inline_at) {
            if start < offset {
                blocks.push(json!({"type":"text","text":&self.text[start..offset]}));
            }
            blocks.push(file.block(images, embedded, &mut remaining, &mut text_left));
            start = offset;
        }
        if start < self.text.len() {
            blocks.push(json!({"type":"text","text":&self.text[start..]}));
        }
        Ok(blocks)
    }
}

pub fn inline_files<'a, T>(
    text: &str,
    files: &'a [T],
    offset: impl Fn(&T) -> Option<usize>,
) -> Vec<(usize, &'a T)> {
    let mut inline: Vec<_> = files
        .iter()
        .map(|file| {
            let offset = offset(file).filter(|&offset| text.is_char_boundary(offset));
            (offset.unwrap_or(text.len()), file)
        })
        .collect();
    inline.sort_by_key(|&(offset, _)| offset);
    inline
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn image_blocks_keep_their_position_and_whitespace_between_them() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("page.png");
        image::RgbaImage::new(1, 1).save(&path).unwrap();
        let mut left = Attachment::open(&path).unwrap();
        left.inline_at = Some(2);
        let mut right = left.clone();
        right.inline_at = Some("  до ".len());
        let mut prompt = Prompt {
            text: "  до после \n".into(),
            files: vec![right, left],
        };
        prompt.trim();
        let blocks = prompt.blocks(true, false).unwrap();
        assert_eq!(blocks[0]["type"], "image");
        assert_eq!(blocks[1], json!({"type": "text", "text": "до "}));
        assert_eq!(blocks[2]["type"], "image");
        assert_eq!(blocks[3], json!({"type": "text", "text": "после"}));
        let links = prompt.blocks(false, false).unwrap();
        assert_eq!(links[0]["type"], "resource_link");
        assert_eq!(links[2]["type"], "resource_link");
    }

    #[test]
    fn image_preview_survives_history_without_replacing_the_original() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("landscape.png");
        image::RgbaImage::from_pixel(600, 300, image::Rgba([4, 10, 250, 255]))
            .save(&path)
            .unwrap();
        let file = Attachment::open(&path).unwrap();
        let item = crate::model::MessageFile::from(&file);
        let serialized = serde_json::to_string(&item).unwrap();
        let restored: crate::model::MessageFile = serde_json::from_str(&serialized).unwrap();
        let preview = decode_preview(restored.preview().unwrap()).unwrap();

        assert_eq!(restored.name(), "landscape.png");
        assert_eq!(preview.dimensions(), (128, 64));
        assert_eq!(preview.get_pixel(0, 0).0, [4, 10, 250, 255]);
        let prompt = Prompt {
            files: vec![file],
            ..Default::default()
        };
        assert_eq!(
            prompt.blocks(true, false).unwrap()[0]["data"],
            STANDARD.encode(std::fs::read(path).unwrap())
        );
        assert_eq!(
            prompt.blocks(false, false).unwrap()[0]["type"],
            "resource_link"
        );
    }

    #[test]
    fn legacy_attachment_names_and_invalid_previews_fall_back_to_file_labels() {
        let old: crate::model::MessageFile = serde_json::from_str("\"old.png\"").unwrap();
        assert_eq!(old.name(), "old.png");
        assert!(old.preview().is_none());
        assert!(decode_preview("not a preview").is_none());
        assert!(make_preview(b"not an image").is_none());
    }

    #[test]
    fn text_and_local_links_work_without_optional_capabilities() {
        let dir = tempfile::tempdir().unwrap();
        let note = dir.path().join("note.txt");
        let pdf = dir.path().join("résumé #1.pdf");
        std::fs::write(&note, "\u{feff}Краткий текст").unwrap();
        std::fs::write(&pdf, "%PDF-1.4").unwrap();
        let prompt = Prompt {
            text: String::new(),
            files: [&note, &pdf]
                .into_iter()
                .map(|path| Attachment::open(path).unwrap())
                .collect(),
        };
        assert!(!prompt.is_empty());
        let blocks = prompt.blocks(false, false).unwrap();
        assert_eq!(blocks[0]["text"], "Attached file note.txt:\nКраткий текст");
        assert_eq!(blocks[1]["type"], "resource_link");
        assert_eq!(blocks[1]["mimeType"], "application/pdf");
        assert!(
            blocks[1]["uri"]
                .as_str()
                .unwrap()
                .ends_with("r%C3%A9sum%C3%A9%20%231.pdf")
        );
    }

    #[test]
    fn folders_and_line_ranges_send_in_text_order() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("project #1.png");
        std::fs::create_dir(&folder).unwrap();
        std::fs::create_dir(folder.join("nested")).unwrap();
        let note = folder.join("note.txt");
        std::fs::write(&note, "hidden\nselected\n").unwrap();
        let mut folder = Attachment::open(&folder).unwrap();
        folder.inline_at = Some(2);
        assert_eq!(folder.preview_text().as_deref(), Some("nested/\nnote.txt"));
        let mut note = Attachment::open(&note).unwrap();
        note.inline_at = Some(4);
        note.mode = AttachmentMode::Lines { first: 2, last: 2 };
        assert_eq!(note.preview_text().as_deref(), Some("selected\n"));
        let prompt = Prompt {
            text: "До и после".into(),
            files: vec![note, folder],
        };
        let blocks = prompt.blocks(true, true).unwrap();
        assert_eq!(blocks[0]["text"], "Д");
        assert_eq!(blocks[1]["type"], "resource_link");
        assert!(
            blocks[1]["uri"]
                .as_str()
                .unwrap()
                .ends_with("project%20%231.png/")
        );
        assert!(blocks[1].get("size").is_none());
        assert!(blocks[1].get("mimeType").is_none());
        assert_eq!(blocks[2]["text"], "о");
        assert_eq!(
            blocks[3]["text"],
            "Attached file note.txt, lines 2–2:\nselected\n"
        );
        assert_eq!(blocks[4]["text"], " и после");
    }

    #[test]
    fn text_budget_prioritizes_selected_lines_and_respects_link_only() {
        let dir = tempfile::tempdir().unwrap();
        let open = |name, text: &str| {
            let path = dir.path().join(name);
            std::fs::write(&path, text).unwrap();
            Attachment::open(&path).unwrap()
        };
        let automatic = open("auto.txt", &"a".repeat(TEXT_BUDGET));
        let mut excerpt = open("subset.txt", "secret\r\nнужная строка\r\n最後");
        excerpt.mode = AttachmentMode::Lines { first: 2, last: 3 };
        let mut link = open("reference.txt", "not sent");
        link.mode = AttachmentMode::Link;
        let mut prompt = Prompt {
            files: vec![automatic, excerpt, link],
            ..Default::default()
        };
        let blocks = prompt.blocks(false, true).unwrap();
        assert_eq!(blocks[0]["type"], "resource_link");
        assert_eq!(
            blocks[1]["text"],
            "Attached file subset.txt, lines 2–3:\nнужная строка\r\n最後"
        );
        assert_eq!(blocks[2]["type"], "resource_link");

        prompt.files[0].mode = AttachmentMode::Lines { first: 1, last: 1 };
        assert!(prompt.blocks(false, true).is_err());
        prompt.files.remove(0);
        prompt.files[0].mode = AttachmentMode::Lines { first: 2, last: 4 };
        assert!(prompt.validate_attachments().is_err());
    }
}
