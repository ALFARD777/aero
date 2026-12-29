use super::chrome::{line_color, well_color};
use crate::locale::tr;
use eframe::egui::{self, Align, Frame, Layout, Margin, Stroke, Ui, vec2};
use egui_commonmark::{CommonMarkCache, CommonMarkViewer};
use percent_encoding::percent_decode_str;
use pulldown_cmark::{Alignment, Event, Options, Parser, Tag, TagEnd};
use std::{
    io,
    path::{Component, Path, PathBuf},
};
use url::Url;

const MIN_COLUMN_WIDTH: f32 = 112.0;
const CELL_MARGIN: Margin = Margin::symmetric(10, 7);

pub(super) fn with_project_links(ui: &mut Ui, cwd: &Path, render: impl FnOnce(&mut Ui)) {
    let start = ui.output(|output| output.commands.len());
    render(ui);
    for path in ui.output_mut(|output| take_file_links(&mut output.commands, start, cwd)) {
        let result = match path {
            Ok(path) => open_project_path(&path).map_err(|error| {
                format!(
                    "{}\n{}\n\n{error}",
                    tr("Не удалось открыть файл:", "Could not open file:"),
                    path.display()
                )
            }),
            Err(link) => Err(format!(
                "{}\n{link}",
                tr("Недопустимый локальный путь:", "Invalid local path:")
            )),
        };
        if let Err(message) = result {
            rfd::MessageDialog::new()
                .set_title("Aero")
                .set_level(rfd::MessageLevel::Error)
                .set_description(message)
                .show();
        }
    }
}

fn take_file_links(
    commands: &mut Vec<egui::OutputCommand>,
    start: usize,
    cwd: &Path,
) -> Vec<Result<PathBuf, String>> {
    let mut paths = Vec::new();
    let mut index = 0;
    commands.retain(|command| {
        let in_transcript = index >= start;
        index += 1;
        if in_transcript
            && let egui::OutputCommand::OpenUrl(link) = command
            && let Some(path) = local_link_path(&link.url, cwd)
        {
            paths.push(path);
            return false;
        }
        true
    });
    paths
}

fn local_link_path(link: &str, cwd: &Path) -> Option<Result<PathBuf, String>> {
    let invalid = || link.to_owned();
    let target = link.split(['#', '?']).next().unwrap_or_default();
    if target.is_empty() {
        return None;
    }
    let drive_path =
        |text: &str| matches!(text.as_bytes(), [letter, b':', ..] if letter.is_ascii_alphabetic());
    let target = if cfg!(windows) {
        target
            .strip_prefix('/')
            .filter(|text| drive_path(text))
            .unwrap_or(target)
    } else {
        target
    };
    let path = if target
        .get(..5)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("file:"))
    {
        Url::parse(target)
            .map_err(|_| invalid())
            .and_then(|url| url.to_file_path().map_err(|()| invalid()))
    } else if (cfg!(windows) && drive_path(target))
        || matches!(
            Url::parse(target),
            Err(url::ParseError::RelativeUrlWithoutBase)
        )
    {
        percent_decode_str(target)
            .decode_utf8()
            .map(|path| PathBuf::from(path.as_ref()))
            .map_err(|_| invalid())
    } else {
        return None;
    };
    Some(path.and_then(|path| {
        let path = if path.is_absolute() {
            path
        } else if path.has_root() || matches!(path.components().next(), Some(Component::Prefix(_))) {
            return Err(invalid());
        } else {
            cwd.join(path)
        };
        if path.as_os_str().as_encoded_bytes().contains(&0) {
            return Err(invalid());
        }
        #[cfg(windows)]
        if !matches!(
            path.components().next(),
            Some(Component::Prefix(prefix)) if matches!(prefix.kind(), std::path::Prefix::Disk(_) | std::path::Prefix::VerbatimDisk(_))
        ) || path.components().any(|component| {
            matches!(component, Component::Normal(name) if name.as_encoded_bytes().contains(&b':'))
        }) {
            return Err(invalid());
        }
        Ok(path)
    }))
}

pub(super) fn open_project_path(path: &Path) -> io::Result<()> {
    let path = dunce::canonicalize(path)?;
    let metadata = path.metadata()?;
    if !metadata.is_file() && !metadata.is_dir() {
        return Err(io::Error::from(io::ErrorKind::InvalidInput));
    }
    // Unknown file types may be programs, scripts, or shortcuts.
    if metadata.is_file()
        && !path
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| {
                matches!(
                    ext.to_ascii_lowercase().as_str(),
                    "txt"
                        | "md"
                        | "pdf"
                        | "docx"
                        | "xlsx"
                        | "pptx"
                        | "odt"
                        | "ods"
                        | "csv"
                        | "png"
                        | "jpg"
                        | "jpeg"
                        | "gif"
                        | "webp"
                )
            })
        && rfd::MessageDialog::new()
            .set_title("Aero")
            .set_level(rfd::MessageLevel::Warning)
            .set_buttons(rfd::MessageButtons::OkCancel)
            .set_description(format!(
                "{}\n{}",
                tr(
                    "Открыть файл только если вы ему доверяете:",
                    "Open this file only if you trust it:"
                ),
                path.display()
            ))
            .show()
            != rfd::MessageDialogResult::Ok
    {
        return Ok(());
    }
    open_in_default_app(&path)
}

#[cfg(windows)]
fn open_in_default_app(path: &Path) -> io::Result<()> {
    use std::{os::windows::ffi::OsStrExt, ptr};
    use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};

    let path: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    let result = unsafe {
        ShellExecuteW(
            ptr::null_mut(),
            ptr::null(),
            path.as_ptr(),
            ptr::null(),
            ptr::null(),
            SW_SHOWNORMAL,
        )
    } as isize;
    if result <= 32 {
        return Err(io::Error::other(format!("ShellExecuteW: {result}")));
    }
    Ok(())
}

#[cfg(not(windows))]
fn open_in_default_app(path: &Path) -> io::Result<()> {
    let opener = if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    let status = std::process::Command::new(opener).arg(path).status()?;
    if !status.success() {
        return Err(io::Error::other(format!("{opener}: {status}")));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_relative_links_from_the_chat_workspace() {
        let project = tempfile::tempdir().unwrap();
        let target = project
            .path()
            .join("docs")
            .join("InvoiceBridge TDD v1.0.docx");
        assert_eq!(
            local_link_path("docs/InvoiceBridge%20TDD%20v1.0.docx#L10", project.path()),
            Some(Ok(target.clone()))
        );
        let url = Url::from_file_path(&target).unwrap();
        assert_eq!(
            local_link_path(url.as_str(), project.path()),
            Some(Ok(target))
        );
    }

    #[cfg(windows)]
    #[test]
    fn accepts_windows_paths_but_rejects_drive_relative_and_network_links() {
        let cwd = Path::new(r"C:\project");
        let target = PathBuf::from(r"D:\docs\report.docx");
        for link in [
            r"D:\docs\report.docx",
            "D:/docs/report.docx",
            "/D:/docs/report.docx",
        ] {
            assert_eq!(local_link_path(link, cwd), Some(Ok(target.clone())));
        }
        for link in [
            "D:report.docx",
            "file://server/share/report.docx",
            "docs/a%00.docx",
        ] {
            assert_eq!(local_link_path(link, cwd), Some(Err(link.into())));
        }
    }

    #[test]
    fn only_removes_local_url_commands_emitted_by_the_transcript() {
        let project = tempfile::tempdir().unwrap();
        let open = |url| egui::OutputCommand::OpenUrl(egui::OpenUrl::new_tab(url));
        let mut commands = vec![
            open("outside.md"),
            open("docs/report.docx"),
            open("https://example.com/report"),
            open("mailto:team@example.com"),
            egui::OutputCommand::CopyText("keep".into()),
        ];
        assert_eq!(
            take_file_links(&mut commands, 1, project.path()),
            vec![Ok(project.path().join("docs").join("report.docx"))]
        );
        assert_eq!(
            commands,
            vec![
                open("outside.md"),
                open("https://example.com/report"),
                open("mailto:team@example.com"),
                egui::OutputCommand::CopyText("keep".into()),
            ]
        );
    }
}

pub(super) fn show(ui: &mut Ui, cache: &mut CommonMarkCache, text: &str) {
    let viewer = |ui: &mut Ui, cache: &mut CommonMarkCache, text: &str| {
        CommonMarkViewer::new().show(ui, cache, text);
    };
    if !text.contains('|') {
        viewer(ui, cache, text);
        return;
    }

    let mut events = Parser::new_ext(
        text,
        Options::ENABLE_TABLES
            | Options::ENABLE_FOOTNOTES
            | Options::ENABLE_STRIKETHROUGH
            | Options::ENABLE_TASKLISTS
            | Options::ENABLE_DEFINITION_LIST,
    )
    .into_offset_iter();
    let mut references = String::new();
    let mut depth = 0;
    let mut start = 0;
    let mut index = 0;
    while let Some((event, span)) = events.next() {
        match event {
            Event::Start(Tag::Table(alignments)) if depth == 0 => {
                if index == 0 {
                    for (_, reference) in events.reference_definitions().iter() {
                        references.push_str("\n\n");
                        references.push_str(text[reference.span.clone()].trim());
                    }
                }
                if start < span.start {
                    show_fragment(ui, cache, &text[start..span.start], &references);
                }
                let mut rows = Vec::new();
                let mut row = Vec::new();
                for (event, range) in events.by_ref() {
                    match event {
                        Event::Start(Tag::TableCell) => row.push(text[range].trim()),
                        Event::End(TagEnd::TableHead | TagEnd::TableRow) => {
                            rows.push(std::mem::take(&mut row));
                        }
                        Event::End(TagEnd::Table) => break,
                        _ => {}
                    }
                }
                ui.push_id(("markdown-table", index), |ui| {
                    table(ui, cache, &rows, &alignments, &references);
                });
                index += 1;
                start = span.end;
            }
            Event::Start(_) => depth += 1,
            Event::End(_) => depth -= 1,
            _ => {}
        }
    }
    if index == 0 {
        viewer(ui, cache, text);
    } else {
        show_fragment(ui, cache, &text[start..], &references);
    }
}

fn show_fragment(ui: &mut Ui, cache: &mut CommonMarkCache, text: &str, references: &str) {
    if text.trim().is_empty() {
        return;
    }
    if references.is_empty() || !text.contains('[') {
        CommonMarkViewer::new().show(ui, cache, text);
    } else {
        CommonMarkViewer::new().show(ui, cache, &format!("{text}{references}"));
    }
}

fn table(
    ui: &mut Ui,
    cache: &mut CommonMarkCache,
    rows: &[Vec<&str>],
    alignments: &[Alignment],
    references: &str,
) {
    let column_width =
        ((ui.available_width() - 2.0) / alignments.len() as f32).max(MIN_COLUMN_WIDTH);
    egui::ScrollArea::horizontal()
        .auto_shrink([false, true])
        .show(ui, |ui| {
            Frame::new()
                .stroke(Stroke::new(1.0_f32, line_color()))
                .corner_radius(6)
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    for (index, row) in rows.iter().enumerate() {
                        Frame::new()
                            .fill(if index == 0 {
                                well_color().lerp_to_gamma(line_color(), 0.5)
                            } else if index % 2 == 0 {
                                well_color()
                            } else {
                                egui::Color32::TRANSPARENT
                            })
                            .show(ui, |ui| {
                                ui.horizontal_top(|ui| {
                                    ui.spacing_mut().item_spacing.x = 0.0;
                                    if index == 0 {
                                        let mut font = egui::TextStyle::Body.resolve(ui.style());
                                        font.family = egui::FontFamily::Name("semibold".into());
                                        ui.style_mut()
                                            .text_styles
                                            .insert(egui::TextStyle::Body, font);
                                    }

                                    for (&alignment, cell) in alignments.iter().zip(row) {
                                        ui.allocate_ui(vec2(column_width, 0.0), |ui| {
                                            ui.set_width(column_width);
                                            Frame::new().inner_margin(CELL_MARGIN).show(ui, |ui| {
                                                let width = ui.available_width();
                                                let align = match alignment {
                                                    Alignment::Center => Align::Center,
                                                    Alignment::Right => Align::Max,
                                                    _ => Align::Min,
                                                };
                                                ui.with_layout(Layout::top_down(align), |ui| {
                                                    if cell.contains([
                                                        '[', '*', '_', '`', '~', '\\', '<', '&',
                                                    ]) {
                                                        show_fragment(ui, cache, cell, references);
                                                    } else {
                                                        ui.set_min_width(width);
                                                        ui.add(
                                                            egui::Label::new(*cell)
                                                                .wrap()
                                                                .selectable(true),
                                                        );
                                                    }
                                                });
                                            });
                                        });
                                    }
                                });
                            });
                    }
                });
        });
}
