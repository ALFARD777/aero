use super::{chrome::*, markdown};
use crate::locale::tr;
use eframe::egui::{self, Context, Ui};
use std::{
    io::Read,
    path::{Path, PathBuf},
    sync::mpsc,
    thread,
};

#[derive(Default)]
pub(super) struct Files {
    pub open: bool,
    root: Option<PathBuf>,
    index: Option<mpsc::Receiver<Result<Vec<PathBuf>, String>>>,
    paths: Vec<PathBuf>,
    indexed: bool,
    filter: String,
    error: Option<String>,
    selected: Option<PathBuf>,
    preview: Option<Preview>,
    source: bool,
    cache: egui_commonmark::CommonMarkCache,
}

enum Preview {
    Text {
        raw: String,
        html: Option<String>,
        markdown: bool,
    },
    Image(egui::TextureHandle),
}

fn scan(root: &Path) -> Result<Vec<PathBuf>, String> {
    let mut files = vec![];
    for entry in ignore::WalkBuilder::new(root)
        .parents(false)
        .require_git(false)
        .filter_entry(|e| {
            !matches!(
                e.file_name().to_str(),
                Some("target" | "node_modules" | "dist" | "build")
            )
        })
        .build()
    {
        let entry = entry.map_err(|e| e.to_string())?;
        if entry.file_type().is_some_and(|t| t.is_file()) {
            files.push(
                entry
                    .path()
                    .strip_prefix(root)
                    .map_err(|e| e.to_string())?
                    .to_owned(),
            );
            if files.len() == 30_000 {
                break;
            }
        }
    }
    files.sort();
    Ok(files)
}

fn load(ctx: &Context, path: &Path) -> Result<Preview, String> {
    let mut bytes = vec![];
    std::fs::File::open(path)
        .map_err(|e| e.to_string())?
        .take(8_388_609)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() > 8_388_608 {
        return Err(tr("Предпросмотр до 8 МиБ", "Preview limit: 8 MiB").into());
    }
    let ext = path
        .extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_lowercase();
    if matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "gif" | "webp") {
        let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
            .with_guessed_format()
            .map_err(|e| e.to_string())?;
        let mut limits = image::Limits::default();
        limits.max_alloc = Some(96 << 20);
        limits.max_image_width = Some(8192);
        limits.max_image_height = Some(8192);
        reader.limits(limits);
        let image = reader
            .decode()
            .map_err(|e| e.to_string())?
            .thumbnail(1600, 1600)
            .into_rgba8();
        let pixels = egui::ColorImage::from_rgba_unmultiplied(
            [image.width() as usize, image.height() as usize],
            &image,
        );
        return Ok(Preview::Image(ctx.load_texture(
            "artifact",
            pixels,
            Default::default(),
        )));
    }
    if bytes.len() > 512 * 1024 || bytes.contains(&0) {
        return Err(tr(
            "Нужен текстовый файл до 512 КиБ",
            "Expected a text file up to 512 KiB",
        )
        .into());
    }
    let raw = String::from_utf8(bytes).map_err(|e| e.to_string())?;
    let html = if matches!(ext.as_str(), "html" | "htm") {
        Some(html2text::from_read(raw.as_bytes(), 72).map_err(|e| e.to_string())?)
    } else {
        None
    };
    Ok(Preview::Text {
        raw,
        html,
        markdown: matches!(ext.as_str(), "md" | "markdown"),
    })
}

impl Files {
    pub fn workspace(&mut self, root: Option<&Path>) {
        if self.root.as_deref() != root {
            *self = Self {
                root: root.map(Path::to_owned),
                open: self.open,
                ..Default::default()
            };
        }
    }

    fn update(&mut self, ctx: &Context) {
        let Some(root) = &self.root else { return };
        if !self.indexed && self.index.is_none() {
            let (send, recv) = mpsc::channel();
            let folder = root.clone();
            let repaint = ctx.clone();
            thread::spawn(move || {
                let _ = send.send(scan(&folder));
                repaint.request_repaint();
            });
            self.index = Some(recv);
        }
        if let Some(receiver) = &self.index {
            let result = match receiver.try_recv() {
                Ok(result) => result,
                Err(mpsc::TryRecvError::Empty) => return,
                Err(mpsc::TryRecvError::Disconnected) => {
                    Err(tr("Сканирование прервано", "Scan interrupted").into())
                }
            };
            self.index = None;
            self.indexed = true;
            match result {
                Ok(paths) => self.paths = paths,
                Err(error) => self.error = Some(error),
            }
        }
    }

    pub fn mentions(&mut self, ui: &mut Ui, query: &str) -> Option<PathBuf> {
        self.update(ui.ctx());
        let Some(root) = &self.root else {
            ui.label(tr(
                "Откройте проект для поиска файлов",
                "Open a project to search files",
            ));
            return None;
        };
        if self.index.is_some() {
            ui.spinner();
        }
        if let Some(error) = &self.error {
            ui.colored_label(red_color(), error);
        }
        let mut selected = None;
        let query = query.to_lowercase();
        egui::ScrollArea::vertical()
            .id_salt("mentions")
            .max_height(112.0)
            .show(ui, |ui| {
                let mut count = 0;
                for path in self
                    .paths
                    .iter()
                    .filter(|p| p.to_string_lossy().to_lowercase().contains(&query))
                    .take(12)
                {
                    count += 1;
                    if ui
                        .add(
                            egui::Button::new(path.display().to_string())
                                .truncate()
                                .frame_when_inactive(false),
                        )
                        .clicked()
                    {
                        selected = Some(root.join(path));
                    }
                }
                if count == 0 && self.indexed {
                    ui.label(tr("Нет совпадений", "No matches"));
                }
            });
        selected
    }

    pub fn panel(&mut self, ctx: &Context) {
        if !self.open {
            return;
        }
        self.update(ctx);
        let width = ctx.available_rect().width();
        if width >= 680.0 {
            egui::SidePanel::right("artifacts")
                .default_width(370.0)
                .width_range(270.0..=width - 360.0)
                .show(ctx, |ui| self.show(ui));
        } else {
            egui::Window::new(tr("Файлы проекта", "Project files"))
                .id("artifact-window".into())
                .default_size([360.0, 370.0])
                .show(ctx, |ui| self.show(ui));
        }
    }

    fn show(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            if icon(ui, Icon::Close, tr("Закрыть", "Close"), 30.0).clicked() {
                self.open = false;
            }
            if icon(ui, Icon::Refresh, tr("Обновить", "Refresh"), 30.0).clicked() {
                self.indexed = false;
                self.error = None;
                self.preview = None;
                ui.ctx().request_repaint();
            }
            ui.label(semibold(tr("Файлы проекта", "Project files")));
        });
        let Some(root) = &self.root else {
            ui.label(tr("Откройте папку проекта", "Open a project folder"));
            return;
        };
        ui.add(
            text_field(&mut self.filter)
                .hint_text(tr("Имя файла", "File name"))
                .desired_width(f32::INFINITY),
        );
        if self.index.is_some() {
            ui.spinner();
        }
        let filter = self.filter.to_lowercase();
        let paths: Vec<_> = self
            .paths
            .iter()
            .filter(|p| filter.is_empty() || p.to_string_lossy().to_lowercase().contains(&filter))
            .collect();
        let height = if self.selected.is_some() {
            ui.available_height() * 0.28
        } else {
            ui.available_height() * 0.85
        };
        egui::ScrollArea::vertical()
            .max_height(height)
            .id_salt("project-files")
            .show_rows(ui, 26.0, paths.len(), |ui, rows| {
                for &path in &paths[rows] {
                    let button = egui::Button::new(path.display().to_string())
                        .truncate()
                        .selected(self.selected.as_ref() == Some(path))
                        .frame_when_inactive(false);
                    if ui.add_sized([ui.available_width(), 26.0], button).clicked() {
                        self.selected = Some(path.clone());
                        self.preview = None;
                        self.error = None;
                        self.source = false;
                    }
                }
            });
        if let Some(error) = &self.error {
            ui.colored_label(red_color(), error);
        }
        let Some(path) = &self.selected else { return };
        if self.preview.is_none() && self.error.is_none() {
            match load(ui.ctx(), &root.join(path)) {
                Ok(preview) => self.preview = Some(preview),
                Err(error) => {
                    self.error = Some(error);
                    ui.ctx().request_repaint();
                }
            }
        }
        ui.separator();
        ui.add(egui::Label::new(semibold(path.display().to_string())).truncate());
        if let Some(Preview::Text { html, markdown, .. }) = &self.preview
            && (*markdown || html.is_some())
        {
            ui.checkbox(&mut self.source, tr("Исходный код", "Source"));
        }
        egui::ScrollArea::both()
            .id_salt(("preview", path))
            .show(ui, |ui| match &self.preview {
                Some(Preview::Image(image)) => {
                    let scale = (ui.available_width() / image.size_vec2().x).min(1.0);
                    ui.image((image.id(), image.size_vec2() * scale));
                }
                Some(Preview::Text {
                    raw,
                    markdown: true,
                    ..
                }) if !self.source => {
                    markdown::with_project_links(ui, root, |ui| {
                        markdown::show(ui, &mut self.cache, raw)
                    });
                }
                Some(Preview::Text { raw, html, .. }) => {
                    let text = if self.source {
                        raw
                    } else {
                        html.as_ref().unwrap_or(raw)
                    };
                    ui.add(
                        egui::Label::new(egui::RichText::new(text).monospace())
                            .selectable(true)
                            .wrap(),
                    );
                }
                None => {}
            });
    }
}
