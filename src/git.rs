use crate::locale::tr;
use std::{
    io::{self, Read, Write},
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
    thread,
};

const PATCH_LIMIT: usize = 128 * 1024;

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(crate) enum Group {
    Staged,
    Working,
    Untracked,
    Conflict,
}

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub(crate) struct ChangeKey {
    pub group: Group,
    pub path: String,
}

pub(crate) struct Change {
    pub key: ChangeKey,
    pub status: char,
    pub original: Option<String>,
}

pub(crate) struct Patch {
    pub text: String,
    pub truncated: bool,
}

impl Patch {
    pub fn review_blocker(&self, group: Group) -> Option<&'static str> {
        if self.truncated {
            Some(tr(
                "Большой diff показан не полностью. Доступен только просмотр.",
                "This large diff is incomplete and can only be viewed.",
            ))
        } else if group == Group::Conflict {
            Some(tr("Сначала разрешите конфликт в файле.", "Resolve the conflict in the file first."))
        } else if self.text.is_empty() {
            Some(tr("Нет строк для сравнения.", "No lines to compare."))
        } else if self.text.contains("\nBinary files ") {
            Some(tr("Двоичный файл. Доступен только просмотр.", "Binary file. Preview only."))
        } else if !self.text.starts_with("diff --git ") || self.text.contains('\u{fffd}') {
            Some(tr("Этот diff нельзя применить в Aero.", "Aero can’t apply this diff."))
        } else {
            None
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Review {
    Stage,
    Unstage,
    Discard,
}

pub(crate) fn stale_review() -> &'static str {
    tr("Файл изменился. Проверьте diff заново.", "File changed. Review the diff again.")
}

pub(crate) fn review(root: &Path, key: &ChangeKey, shown: &str, action: Review) -> Result<(), String> {
    let stale = stale_review();
    let repo = inspect(root, Some(key))?.ok_or(stale)?;
    let (actual, patch) = repo.preview.ok_or(stale)?;
    let patch = patch?;
    if actual != *key || patch.text != shown {
        return Err(stale.into());
    }
    if let Some(reason) = patch.review_blocker(key.group) {
        return Err(reason.into());
    }
    let mut cmd = command(&repo.root);
    cmd.args(["apply", "--whitespace=nowarn"]);
    match (key.group, action) {
        (Group::Working | Group::Untracked, Review::Stage) => cmd.arg("--cached"),
        (Group::Staged, Review::Unstage) => cmd.args(["--cached", "--reverse"]),
        (Group::Working, Review::Discard) => cmd.arg("--reverse"),
        _ => return Err(tr("Недоступная операция Git", "Unsupported Git operation").into()),
    };
    let mut child = cmd.stdin(Stdio::piped()).stderr(Stdio::piped()).stdout(Stdio::null())
        .spawn().map_err(start_error)?;
    let mut input = child.stdin.take().unwrap();
    thread::scope(|scope| {
        let write = scope.spawn(move || input.write_all(shown.as_bytes()));
        let output = child.wait_with_output().map_err(start_error)?;
        if !output.status.success() { return Err(failure(&output)); }
        write.join().unwrap().map_err(|e| e.to_string())
    })
}

pub(crate) struct Repository {
    pub root: PathBuf,
    pub branch: Option<String>,
    pub changes: Vec<Change>,
    pub preview: Option<(ChangeKey, Result<Patch, String>)>,
}

pub(crate) fn inspect(
    cwd: &Path,
    selected: Option<&ChangeKey>,
) -> Result<Option<Repository>, String> {
    let root = output(cwd, &["rev-parse", "--show-toplevel"])?;
    if !root.status.success() {
        let error = String::from_utf8_lossy(&root.stderr);
        if error.starts_with("fatal: not a git repository") {
            return Ok(None);
        }
        return Err(failure(&root));
    }
    let path = std::str::from_utf8(&root.stdout).map_err(invalid_output)?;
    let root = PathBuf::from(path.trim_end_matches('\n').trim_end_matches('\r'));
    let status = output(
        &root,
        &[
            "status",
            "--porcelain=v1",
            "-z",
            "--branch",
            "--untracked-files=all",
            "--renames",
        ],
    )?;
    if !status.status.success() {
        return Err(failure(&status));
    }
    let (branch, changes) = parse_status(&status.stdout)?;
    let preview = selected
        .and_then(|key| changes.iter().find(|change| change.key == *key))
        .or_else(|| changes.first())
        .map(|change| (change.key.clone(), patch(&root, change)));
    Ok(Some(Repository {
        root,
        branch,
        changes,
        preview,
    }))
}

fn command(cwd: &Path) -> Command {
    let mut command = Command::new("git");
    command
        .current_dir(cwd)
        .args([
            "--no-pager",
            "--no-optional-locks",
            "--literal-pathspecs",
            "-c",
            "core.fsmonitor=false",
        ])
        .env("LC_ALL", "C")
        .stdin(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    command
}

fn output(cwd: &Path, args: &[&str]) -> Result<Output, String> {
    command(cwd).args(args).output().map_err(start_error)
}

pub(crate) fn clone_github(
    cwd: &Path,
    url: &str,
    branch: Option<&str>,
    destination: &str,
) -> Result<(), String> {
    let mut command = command(cwd);
    command
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env(
            "GIT_CONFIG_GLOBAL",
            if cfg!(windows) { "NUL" } else { "/dev/null" },
        )
        .env("GIT_TERMINAL_PROMPT", "0")
        .env_remove("GIT_TEMPLATE_DIR")
        .args([
            "-c",
            "http.lowSpeedLimit=1",
            "-c",
            "http.lowSpeedTime=30",
            "-c",
            "core.symlinks=true",
            "clone",
            "--depth=1",
            "--no-tags",
            "--template=",
        ]);
    if let Some(branch) = branch {
        command.args(["--branch", branch]);
    }
    let result = command
        .args(["--", url, destination])
        .output()
        .map_err(start_error)?;
    if result.status.success() {
        Ok(())
    } else {
        Err(failure(&result))
    }
}

fn start_error(error: io::Error) -> String {
    if error.kind() == io::ErrorKind::NotFound {
        tr("Git не найден в PATH.", "Git was not found on PATH.").into()
    } else {
        format!(
            "{} {error}",
            tr("Не удалось запустить Git.", "Could not start Git.")
        )
    }
}

fn failure(output: &Output) -> String {
    let details = String::from_utf8_lossy(&output.stderr);
    format!(
        "{} {} {}",
        tr("Git завершился с ошибкой:", "Git exited with an error:"),
        output.status,
        details.trim()
    )
}

fn invalid_output(error: std::str::Utf8Error) -> String {
    format!(
        "{} {error}",
        tr("Ответ Git не в UTF-8.", "Git output is not UTF-8.")
    )
}

fn parse_status(bytes: &[u8]) -> Result<(Option<String>, Vec<Change>), String> {
    let malformed = || {
        tr(
            "Не удалось прочитать список изменений Git.",
            "Could not read the Git change list.",
        )
        .to_owned()
    };
    let mut records = std::str::from_utf8(bytes)
        .map_err(invalid_output)?
        .strip_suffix('\0')
        .ok_or_else(malformed)?
        .split('\0');
    let branch = records
        .next()
        .and_then(|entry| entry.strip_prefix("## "))
        .ok_or_else(malformed)?;
    let branch = if branch == "HEAD (no branch)" {
        None
    } else {
        let name = branch
            .strip_prefix("No commits yet on ")
            .or_else(|| branch.strip_prefix("Initial commit on "))
            .or_else(|| branch.split_once("...").map(|(name, _)| name))
            .unwrap_or(branch);
        Some(name.to_owned())
    };

    let mut changes = Vec::new();
    while let Some(record) = records.next() {
        let [index, worktree, b' ', ..] = *record.as_bytes() else {
            return Err(malformed());
        };
        let path = &record[3..];
        let rename = |status| matches!(status, b'R' | b'C');
        let original = if rename(index) || rename(worktree) {
            Some(records.next().ok_or_else(malformed)?)
        } else {
            None
        };
        let mut add = |group, status, original: Option<&str>| {
            changes.push(Change {
                key: ChangeKey {
                    group,
                    path: path.into(),
                },
                status: char::from(status),
                original: original.map(str::to_owned),
            });
        };
        match (index, worktree) {
            (b'?', b'?') => add(Group::Untracked, b'?', None),
            (b'!', b'!') => {}
            (b'U', _) | (_, b'U') | (b'A', b'A') | (b'D', b'D') => {
                add(Group::Conflict, b'U', None);
            }
            _ => {
                if index != b' ' {
                    add(Group::Staged, index, original.filter(|_| rename(index)));
                }
                if worktree != b' ' {
                    add(
                        Group::Working,
                        worktree,
                        original.filter(|_| rename(worktree)),
                    );
                }
            }
        }
    }
    changes.sort_by_key(|change| match change.key.group {
        Group::Conflict => 0,
        Group::Staged => 1,
        Group::Working => 2,
        Group::Untracked => 3,
    });
    Ok((branch, changes))
}

fn patch(root: &Path, change: &Change) -> Result<Patch, String> {
    let mut cmd = command(root);
    cmd.args([
        "diff",
        "--no-color",
        "--no-ext-diff",
        "--no-textconv",
        "--no-relative",
        "--src-prefix=a/",
        "--dst-prefix=b/",
    ]);
    match change.key.group {
        Group::Staged => {
            cmd.args(["--cached", "--find-renames", "--", &change.key.path]);
        }
        Group::Working | Group::Conflict => {
            cmd.args(["--find-renames", "--", &change.key.path]);
        }
        Group::Untracked => {
            cmd.args(["--no-index", "--", "/dev/null"]);
            if change.key.path == "-" {
                cmd.arg(Path::new(".").join("-"));
            } else {
                cmd.arg(&change.key.path);
            }
        }
    }
    if let Some(original) = &change.original {
        cmd.arg(original);
    }
    let mut child = cmd
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(start_error)?;
    let stdout = child.stdout.take().unwrap();
    let stderr = child.stderr.take().unwrap();
    let read = |error| {
        format!(
            "{} {error}",
            tr("Не удалось прочитать diff.", "Could not read the diff.")
        )
    };
    let (mut text, output) = thread::scope(|scope| {
        let errors = scope.spawn(|| {
            let mut errors = Vec::new();
            stderr.take(8192).read_to_end(&mut errors).map(|_| errors)
        });
        let mut text = Vec::new();
        let result = stdout.take((PATCH_LIMIT + 1) as u64).read_to_end(&mut text);
        if result.is_err() || text.len() > PATCH_LIMIT {
            let _ = child.kill();
        }
        let status = child.wait();
        let stderr = errors.join().unwrap().map_err(&read)?;
        result.map_err(&read)?;
        Ok::<_, String>((
            text,
            Output {
                status: status.map_err(&read)?,
                stdout: Vec::new(),
                stderr,
            },
        ))
    })?;
    let truncated = text.len() > PATCH_LIMIT;
    if !truncated
        && !(output.status.success()
            || change.key.group == Group::Untracked
                && output.status.code() == Some(1)
                && (!text.is_empty() || output.stderr.is_empty()))
    {
        return Err(failure(&output));
    }
    if truncated {
        let end = text[..PATCH_LIMIT]
            .iter()
            .rposition(|&b| b == b'\n')
            .unwrap_or(PATCH_LIMIT);
        text.truncate(end);
    }
    Ok(Patch {
        text: String::from_utf8_lossy(&text).into_owned(),
        truncated,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn git(folder: &Path, args: &[&str]) {
        let output = output(folder, args).unwrap();
        assert!(output.status.success(), "{args:?}: {}", failure(&output));
    }

    fn preview(folder: &Path, group: Group, path: &str) -> Patch {
        let key = ChangeKey {
            group,
            path: path.into(),
        };
        let (actual, patch) = inspect(folder, Some(&key))
            .unwrap()
            .unwrap()
            .preview
            .unwrap();
        assert_eq!(actual, key);
        patch.unwrap()
    }

    #[test]
    fn review_only_applies_the_current_single_file_patch() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        git(root, &["init", "-q"]);
        std::fs::create_dir(root.join("project files")).unwrap();
        let file = root.join("project files").join("notes.txt");
        std::fs::write(&file, "first\n").unwrap();
        let mut key = ChangeKey { group: Group::Untracked, path: "project files/notes.txt".into() };
        let patch = preview(root, key.group, &key.path);
        review(root, &key, &patch.text, Review::Stage).unwrap();
        key.group = Group::Working;
        std::fs::write(&file, "edited\n").unwrap();
        let patch = preview(root, key.group, &key.path);
        std::fs::write(&file, "newer\n").unwrap();
        assert!(review(root, &key, &patch.text, Review::Discard).is_err());
        let patch = preview(root, key.group, &key.path);
        review(root, &key, &patch.text, Review::Discard).unwrap();
        assert_eq!(std::fs::read_to_string(file).unwrap().trim(), "first");
    }

    #[test]
    fn status_keeps_both_versions_of_a_file_and_parses_renames_and_conflicts() {
        let (branch, changes) = parse_status(
            "## main...origin/main [ahead 1]\0MM folder/with space.txt\0R  новое.txt\0old.txt\0AA conflict.txt\0?? new.txt\0".as_bytes(),
        ).unwrap();
        assert_eq!(branch.as_deref(), Some("main"));
        let entries = changes
            .iter()
            .map(|change| {
                (
                    change.key.group,
                    change.key.path.as_str(),
                    change.status,
                    change.original.as_deref(),
                )
            })
            .collect::<Vec<_>>();
        assert_eq!(
            entries,
            [
                (Group::Conflict, "conflict.txt", 'U', None),
                (Group::Staged, "folder/with space.txt", 'M', None),
                (Group::Staged, "новое.txt", 'R', Some("old.txt")),
                (Group::Working, "folder/with space.txt", 'M', None),
                (Group::Untracked, "new.txt", '?', None),
            ]
        );
    }

    #[test]
    fn loads_read_only_diffs_from_a_nested_project() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        assert!(inspect(root, None).unwrap().is_none());
        git(root, &["init", "-b", "review"]);
        git(root, &["config", "core.autocrlf", "false"]);
        let project = root.join("project");
        fs::create_dir(&project).unwrap();
        fs::write(project.join("edit [1].txt"), "original\n").unwrap();
        fs::write(project.join("old.txt"), "renamed content\n").unwrap();
        git(root, &["add", "--", "project"]);
        let repo = inspect(&project, None).unwrap().unwrap();
        assert_eq!(repo.branch.as_deref(), Some("review"));
        assert_eq!(
            dunce::canonicalize(repo.root).unwrap(),
            dunce::canonicalize(root).unwrap()
        );
        assert!(repo.preview.unwrap().1.unwrap().text.contains("+original"));
        git(
            root,
            &[
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.com",
                "-c",
                "commit.gpgsign=false",
                "commit",
                "-m",
                "initial",
            ],
        );

        fs::write(project.join("edit [1].txt"), "in index\n").unwrap();
        git(root, &["add", "--", "project/edit [1].txt"]);
        fs::write(project.join("edit [1].txt"), "in working tree\n").unwrap();
        git(root, &["mv", "project/old.txt", "project/new.txt"]);
        fs::write(project.join("-"), "untracked contents\n").unwrap();
        fs::write(
            project.join("big.txt"),
            "large diff line\n".repeat(PATCH_LIMIT / 8),
        )
        .unwrap();

        let staged = preview(&project, Group::Staged, "project/edit [1].txt");
        assert!(staged.text.contains("-original\n+in index"));
        assert!(!staged.text.contains("working tree"));
        let working = preview(&project, Group::Working, "project/edit [1].txt");
        assert!(working.text.contains("-in index\n+in working tree"));
        let rename = preview(&project, Group::Staged, "project/new.txt");
        assert!(rename.text.contains("rename from project/old.txt"));
        assert!(rename.text.contains("rename to project/new.txt"));
        let untracked = preview(&project, Group::Untracked, "project/-");
        assert!(untracked.text.contains("+untracked contents"));
        let big = preview(&project, Group::Untracked, "project/big.txt");
        assert!(big.truncated);
        assert!(big.text.len() <= PATCH_LIMIT);
        assert_eq!(inspect(&project, None).unwrap().unwrap().changes.len(), 5);
    }
}
