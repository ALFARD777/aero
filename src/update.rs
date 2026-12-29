use crate::{locale::tr, process};
use eframe::egui::Context;
use semver::Version;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    env, fs, io,
    path::{Path, PathBuf},
    sync::mpsc,
    thread,
    time::{Duration, Instant, SystemTime},
};

const LATEST: &str = "https://api.github.com/repos/ALFARD777/aero/releases/latest";
const DOWNLOAD: &str = "https://github.com/ALFARD777/aero/releases/download";
const INTERVAL: Duration = Duration::from_secs(6 * 60 * 60);
const MAX_ARCHIVE: u64 = 64 * 1024 * 1024;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    size: u64,
    digest: Option<String>,
}

impl Release {
    fn update_for(&self, current: &Version) -> Result<Option<(Version, &Asset)>> {
        if self.draft || self.prerelease {
            return Ok(None);
        }
        let tag = &self.tag_name;
        let version = Version::parse(tag.strip_prefix('v').unwrap_or(tag))?;
        if !version.pre.is_empty() || !version.cmp_precedence(current).is_gt() {
            return Ok(None);
        }
        let name = format!("Aero-{version}-windows-x64-portable.zip");
        let asset = self
            .assets
            .iter()
            .find(|asset| asset.name == name)
            .ok_or(tr(
                "В релизе нет архива Aero для Windows x64.",
                "The release has no Aero archive for Windows x64.",
            ))?;
        let checksum = asset
            .digest
            .as_deref()
            .and_then(|s| s.strip_prefix("sha256:"));
        if !(1..=MAX_ARCHIVE).contains(&asset.size)
            || !checksum.is_some_and(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        {
            return Err(tr(
                "Не удалось проверить размер или SHA-256 архива.",
                "Could not verify the archive size or SHA-256 digest.",
            )
            .into());
        }
        Ok(Some((version, asset)))
    }
}

impl Asset {
    fn verify(&self, bytes: &[u8]) -> Result<()> {
        let digest = format!("sha256:{:x}", Sha256::digest(bytes));
        if self.size != bytes.len() as u64
            || !self
                .digest
                .as_deref()
                .is_some_and(|s| s.eq_ignore_ascii_case(&digest))
        {
            return Err(tr(
                "Размер или SHA-256 архива не совпадает с данными GitHub.",
                "The archive size or SHA-256 digest does not match GitHub.",
            )
            .into());
        }
        Ok(())
    }
}

struct Prepared {
    version: Version,
    target: PathBuf,
    modified: SystemTime,
    staging: tempfile::TempDir,
}

impl Prepared {
    fn install(self) -> Result<Version> {
        if self.target.metadata()?.modified()? != self.modified {
            return Err(tr(
                "Файл Aero уже изменился. Перезапустите приложение.",
                "The Aero executable has changed. Restart the app.",
            )
            .into());
        }
        replace(&self.target, &self.staging.path().join("aero.exe"))?;
        Ok(self.version)
    }
}

fn prepare(ctx: &Context, send: &mpsc::Sender<Event>) -> Result<Option<Prepared>> {
    let target = env::current_exe()?;
    let modified = target.metadata()?.modified()?;
    let client: ureq::Agent = ureq::Agent::config_builder()
        .tls_config(crate::https::tls_config()?)
        .https_only(true)
        .user_agent(concat!("Aero/", env!("CARGO_PKG_VERSION")))
        .timeout_global(Some(Duration::from_secs(120)))
        .build()
        .into();
    let release: Release = client
        .get(LATEST)
        .header("Accept", "application/vnd.github+json")
        .config()
        .max_redirects(0)
        .timeout_global(Some(Duration::from_secs(15)))
        .build()
        .call()?
        .body_mut()
        .with_config()
        .limit(1024 * 1024)
        .read_json()?;
    let current = Version::parse(env!("CARGO_PKG_VERSION"))?;
    let Some((version, asset)) = release.update_for(&current)? else {
        return Ok(None);
    };

    send.send(Event::Progress(Status::Downloading(version.clone())))?;
    ctx.request_repaint();
    let url = format!("{DOWNLOAD}/{}/{}", release.tag_name, asset.name);
    let bytes = client
        .get(url)
        .call()?
        .body_mut()
        .with_config()
        .limit(asset.size)
        .read_to_vec()?;
    send.send(Event::Progress(Status::Preparing))?;
    ctx.request_repaint();
    asset.verify(&bytes)?;
    let parent = target
        .parent()
        .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;
    let staging = tempfile::tempdir_in(parent)?;
    let archive = staging.path().join("release.zip");
    fs::write(&archive, bytes)?;
    process::unpack_update(staging.path(), &version)?;
    fs::remove_file(archive)?;
    Ok(Some(Prepared {
        version,
        target,
        modified,
        staging,
    }))
}

fn replace(target: &Path, staged: &Path) -> io::Result<()> {
    // Windows allows renaming a running image, but not overwriting or deleting it.
    let backup = target.with_extension("exe.aero-previous");
    fs::rename(target, &backup)?;
    if let Err(error) = fs::rename(staged, target) {
        if let Err(restore) = fs::rename(&backup, target) {
            return Err(io::Error::other(format!(
                "{error}. {} {}: {restore}",
                tr(
                    "Не удалось восстановить файл из",
                    "Could not restore the file from"
                ),
                backup.display(),
            )));
        }
        return Err(error);
    }
    Ok(())
}

enum Event {
    Progress(Status),
    Finished(std::result::Result<Option<Prepared>, String>),
}

#[derive(Default)]
pub enum Status {
    #[default]
    Checking,
    Downloading(Version),
    Preparing,
    Current,
    Installed(Version),
    Failed(String),
}

#[derive(Default)]
pub struct Updater {
    pending: Option<mpsc::Receiver<Event>>,
    next_check: Option<Instant>,
    pub status: Status,
}

impl Updater {
    pub fn poll(&mut self, ctx: &Context, enabled: bool) -> Option<&Version> {
        if matches!(self.status, Status::Installed(_)) {
            return None;
        }
        if !enabled {
            // Dropping the receiver also discards any staged update, even if already queued.
            *self = Self::default();
            return None;
        }
        let Some(pending) = &self.pending else {
            if let Some(delay) = self
                .next_check
                .and_then(|at| at.checked_duration_since(Instant::now()))
            {
                ctx.request_repaint_after(delay);
            } else {
                self.start(ctx);
            }
            return None;
        };
        let result = match pending.try_recv() {
            Ok(Event::Progress(status)) => {
                self.status = status;
                ctx.request_repaint();
                return None;
            }
            Ok(Event::Finished(result)) => result,
            Err(mpsc::TryRecvError::Empty) => return None,
            Err(mpsc::TryRecvError::Disconnected) => Err(tr(
                "Проверка обновлений прервалась.",
                "The update check was interrupted.",
            )
            .into()),
        };
        self.pending = None;
        self.status = match result {
            Ok(Some(update)) => match update.install() {
                Ok(version) => Status::Installed(version),
                Err(error) => Status::Failed(error.to_string()),
            },
            Ok(None) => Status::Current,
            Err(error) => Status::Failed(error),
        };
        ctx.request_repaint();
        match &self.status {
            Status::Installed(version) => Some(version),
            _ => None,
        }
    }

    fn start(&mut self, ctx: &Context) {
        let (send, receive) = mpsc::channel();
        let repaint = ctx.clone();
        self.next_check = Some(Instant::now() + INTERVAL);
        match thread::Builder::new().spawn(move || {
            let result = prepare(&repaint, &send).map_err(|error| error.to_string());
            let _ = send.send(Event::Finished(result));
            repaint.request_repaint();
        }) {
            Ok(_) => {
                self.pending = Some(receive);
                self.status = Status::Checking;
            }
            Err(error) => self.status = Status::Failed(error.to_string()),
        }
        ctx.request_repaint();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release() -> Release {
        serde_json::from_value(serde_json::json!({
            "tag_name": "v0.10.0",
            "draft": false,
            "prerelease": false,
            "assets": [
                {"name": "Aero-0.10.0-windows-x64-setup.exe", "size": 10},
                {"name": "Aero-0.10.0-windows-x64-portable.zip", "size": 3,
                 "digest": format!("sha256:{:x}", Sha256::digest(b"zip"))}
            ]
        }))
        .unwrap()
    }

    #[test]
    fn selects_only_newer_stable_versions_and_the_matching_portable_archive() {
        let mut release = release();
        let current = Version::new(0, 9, 0);
        let (version, asset) = release.update_for(&current).unwrap().unwrap();
        assert_eq!(version, Version::new(0, 10, 0));
        asset.verify(b"zip").unwrap();
        assert!(asset.verify(b"bad").is_err());
        assert!(release.update_for(&version).unwrap().is_none());
        assert!(
            release
                .update_for(&Version::new(1, 0, 0))
                .unwrap()
                .is_none()
        );
        release.draft = true;
        assert!(release.update_for(&current).unwrap().is_none());
        release.draft = false;
        release.prerelease = true;
        assert!(release.update_for(&current).unwrap().is_none());
        release.prerelease = false;
        release.tag_name = "v0.11.0-rc.1".into();
        assert!(release.update_for(&current).unwrap().is_none());
        release.tag_name = "v0.11.0".into();
        assert!(release.update_for(&current).is_err());
    }

    #[test]
    fn rejects_missing_integrity_metadata_and_oversized_archives() {
        let mut release = release();
        let current = Version::new(0, 1, 0);
        release.assets[1].size = MAX_ARCHIVE + 1;
        assert!(release.update_for(&current).is_err());
        release.assets[1].size = 3;
        release.assets[1].digest = None;
        assert!(release.update_for(&current).is_err());
    }

    #[test]
    fn disabling_checks_discards_even_a_completed_download() {
        for enabled in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            let target = dir.path().join("aero.exe");
            fs::write(&target, b"old").unwrap();
            let staging = tempfile::tempdir_in(dir.path()).unwrap();
            let path = staging.path().to_owned();
            fs::write(path.join("aero.exe"), b"new").unwrap();
            let (send, receive) = mpsc::channel();
            let mut updater = Updater {
                pending: Some(receive),
                ..Default::default()
            };
            send.send(Event::Finished(Ok(Some(Prepared {
                version: Version::new(0, 2, 0),
                target: target.clone(),
                modified: target.metadata().unwrap().modified().unwrap(),
                staging,
            }))))
            .unwrap();
            let ctx = Context::default();
            assert_eq!(updater.poll(&ctx, enabled).is_some(), enabled);
            let previous = target.with_extension("exe.aero-previous");
            assert_eq!(
                fs::read(target).unwrap(),
                if enabled { b"new" } else { b"old" }
            );
            if enabled {
                assert_eq!(fs::read(previous).unwrap(), b"old");
            } else {
                assert!(!previous.exists());
            }
            assert!(!path.exists());
            assert!(updater.poll(&ctx, enabled).is_none());
            assert!(updater.pending.is_none());
        }
    }

    #[test]
    fn does_not_replace_an_executable_changed_during_download() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("aero.exe");
        fs::write(&target, b"manual upgrade").unwrap();
        let staging = tempfile::tempdir_in(dir.path()).unwrap();
        fs::write(staging.path().join("aero.exe"), b"download").unwrap();
        let update = Prepared {
            version: Version::new(0, 2, 0),
            target: target.clone(),
            modified: SystemTime::UNIX_EPOCH,
            staging,
        };
        assert!(update.install().is_err());
        assert_eq!(fs::read(target).unwrap(), b"manual upgrade");
    }

    #[test]
    fn failed_swap_restores_the_original_executable() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("aero.exe");
        fs::write(&target, b"old").unwrap();
        assert!(replace(&target, &dir.path().join("missing")).is_err());
        assert_eq!(fs::read(target).unwrap(), b"old");
    }
}
