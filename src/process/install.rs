use super::{AgentProcess, resolve};
use crate::{
    locale::tr,
    model::{Agent, CURSOR_PROGRAM, Store, presets},
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use std::{
    env, fs,
    io::{self, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::Mutex,
    thread,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Cli {
    Node,
    Cursor,
}

impl Cli {
    fn for_agent(agent: &Agent) -> Option<Self> {
        presets()
            .into_iter()
            .find(|preset| {
                preset.id == agent.id
                    && preset.program == agent.program
                    && preset.args == agent.args
            })
            .map(|preset| {
                if preset.program == CURSOR_PROGRAM {
                    Self::Cursor
                } else {
                    Self::Node
                }
            })
    }

    fn name(self) -> &'static str {
        match self {
            Self::Node => "Node.js",
            Self::Cursor => "Cursor CLI",
        }
    }

    fn available(self) -> io::Result<()> {
        match self {
            Self::Node => npm_paths().map(drop),
            Self::Cursor => resolve(CURSOR_PROGRAM).map(drop),
        }
    }
}

pub(crate) fn ensure_cli(agent: &Agent, installing: impl FnOnce(&'static str)) -> io::Result<()> {
    static INSTALL: Mutex<()> = Mutex::new(());
    let Some(cli) = Cli::for_agent(agent) else {
        return Ok(());
    };
    match cli.available() {
        Ok(()) => return Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    installing(cli.name());
    let _guard = INSTALL.lock().map_err(|_| {
        io::Error::other(tr(
            "Установщик недоступен.",
            "The installer is unavailable.",
        ))
    })?;
    let result = match cli.available() {
        Ok(()) => return Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => match cli {
            Cli::Node => install_node(),
            Cli::Cursor => install_cursor(),
        }
        .and_then(|()| cli.available()),
        Err(error) => Err(error),
    };
    result.map_err(|error| {
        io::Error::other(format!(
            "{} {}: {error}",
            tr("Не удалось установить", "Could not install"),
            cli.name()
        ))
    })
}

fn node_dir() -> io::Result<PathBuf> {
    std::path::absolute(Store::data_dir()?.join("cli").join("node"))
}

fn npm_in(dir: &Path) -> Option<(PathBuf, PathBuf)> {
    let node = dir.join("node.exe");
    let npx = dir.join(r"node_modules\npm\bin\npx-cli.js");
    (node.is_file() && npx.is_file()).then_some((node, npx))
}

pub(super) fn npm_paths() -> io::Result<(PathBuf, PathBuf)> {
    if let Some(paths) = env::var_os("PATH")
        && let Some(pair) = env::split_paths(&paths)
            .filter(|dir| dir.is_absolute())
            .find_map(|dir| npm_in(&dir))
    {
        return Ok(pair);
    }
    npm_in(&node_dir()?).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::NotFound,
            tr(
                "Node.js с npm не найден.",
                "Node.js with npm was not found.",
            ),
        )
    })
}

fn install_node() -> io::Result<()> {
    let target = node_dir()?;
    let parent = target.parent().unwrap();
    fs::create_dir_all(parent)?;
    let staging = tempfile::tempdir_in(parent)?;
    run_script(staging.path(), include_str!("install-node.ps1"))?;
    let prepared = staging.path().join("node");
    if npm_in(&prepared).is_none() {
        return Err(io::Error::other(tr(
            "В архиве Node.js отсутствует Node.js или npm.",
            "The Node.js archive is missing Node.js or npm.",
        )));
    }
    match fs::rename(prepared, &target) {
        Err(_) if npm_in(&target).is_some() => Ok(()),
        result => result,
    }
}

fn install_cursor() -> io::Result<()> {
    let staging = tempfile::tempdir()?;
    run_script(
        staging.path(),
        r#"$ErrorActionPreference = 'Stop'
            [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
            $installer = Invoke-RestMethod -UseBasicParsing -Uri 'https://cursor.com/install?win32=true' -TimeoutSec 60
            & ([ScriptBlock]::Create($installer))"#,
    )
}

#[cfg(target_arch = "x86_64")]
pub(crate) fn unpack_update(dir: &Path, version: &semver::Version) -> io::Result<()> {
    let script = include_str!("unpack-update.ps1");
    run_script(dir, &format!("$version = '{version}'\n{script}"))
}

fn run_script(dir: &Path, script: &str) -> io::Result<()> {
    let root = env::var_os("SystemRoot")
        .map(PathBuf::from)
        .filter(|dir| dir.is_absolute())
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "SystemRoot"))?;
    let mut command = Command::new(root.join(r"System32\WindowsPowerShell\v1.0\powershell.exe"));
    let mut log = tempfile::tempfile()?;
    let script = format!(
        "[Console]::OutputEncoding = [Text.Encoding]::UTF8\n\
         $ProgressPreference = 'SilentlyContinue'\n\
         try {{\n{script}\n}} catch {{ [Console]::Error.WriteLine($_.ToString()); exit 1 }}"
    );
    let script = STANDARD.encode(
        script
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect::<Vec<_>>(),
    );
    command
        .args([
            "-NoLogo",
            "-NoProfile",
            "-NonInteractive",
            "-EncodedCommand",
            &script,
        ])
        .current_dir(dir)
        .stdin(Stdio::null())
        .stdout(log.try_clone()?)
        .stderr(log.try_clone()?);
    let mut process = AgentProcess::spawn(command, None)?;
    let deadline = Instant::now() + Duration::from_secs(300);
    loop {
        if let Some(status) = process.child.try_wait()? {
            if status.success() {
                return Ok(());
            }
            let len = log.metadata()?.len();
            log.seek(SeekFrom::Start(len.saturating_sub(2048)))?;
            let mut tail = Vec::new();
            log.take(2048).read_to_end(&mut tail)?;
            return Err(io::Error::other(format!(
                "{status}\n{}",
                String::from_utf8_lossy(&tail).trim()
            )));
        }
        if Instant::now() >= deadline {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                tr("Время установки истекло.", "The installation timed out."),
            ));
        }
        thread::sleep(Duration::from_millis(100));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn installs_only_for_unmodified_builtin_profiles() {
        let [codex, copilot, claude, mut cursor] = presets();
        for agent in [codex, copilot, claude] {
            assert_eq!(Cli::for_agent(&agent), Some(Cli::Node));
        }
        assert_eq!(Cli::for_agent(&cursor), Some(Cli::Cursor));
        cursor.args.push("--other".into());
        assert_eq!(Cli::for_agent(&cursor), None);
        let mut custom = presets()[0].clone();
        custom.id = "custom".into();
        assert_eq!(Cli::for_agent(&custom), None);
    }

    #[test]
    fn node_needs_the_npx_entry_point_in_the_same_installation() {
        let dir = tempfile::tempdir().unwrap();
        let node = dir.path().join("node.exe");
        let npx = dir.path().join(r"node_modules\npm\bin\npx-cli.js");
        fs::write(&node, []).unwrap();
        assert!(npm_in(dir.path()).is_none());
        fs::create_dir_all(npx.parent().unwrap()).unwrap();
        fs::write(&npx, []).unwrap();
        assert_eq!(npm_in(dir.path()), Some((node, npx)));
    }

    #[test]
    fn installer_reports_a_terminating_powershell_error() {
        let dir = tempfile::tempdir().unwrap();
        let error = run_script(dir.path(), r#"throw "Installation failed""#).unwrap_err();
        assert!(error.to_string().contains("Installation failed"), "{error}");
    }
}
