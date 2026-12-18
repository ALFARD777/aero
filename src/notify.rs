#[cfg(unix)]
use std::process::{Command, Stdio};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Standard,
    AllDone,
}

pub fn show(title: &str, body: &str, kind: Kind) {
    let (title, body) = (title.to_owned(), body.to_owned());
    std::thread::spawn(move || {
        if let Err(error) = send(&title, &body, kind) {
            eprintln!("Aero notification failed: {error}");
        }
    });
}

#[cfg(windows)]
mod windows_toast;
#[cfg(windows)]
use windows_toast::send;

#[cfg(target_os = "macos")]
fn send(title: &str, body: &str, _: Kind) -> std::io::Result<()> {
    let status = Command::new("osascript")
        .args([
            "-e",
            "on run argv\ndisplay notification (item 2 of argv) with title (item 1 of argv)\nend run",
            title,
            body,
        ])
        .stdout(Stdio::null())
        .status()?;
    status
        .success()
        .then_some(())
        .ok_or_else(|| std::io::Error::other(format!("osascript exited with {status}")))
}

#[cfg(all(unix, not(target_os = "macos")))]
fn send(title: &str, body: &str, _: Kind) -> std::io::Result<()> {
    let status = Command::new("notify-send")
        .args(["--app-name=Aero", "--", title, body])
        .stdout(Stdio::null())
        .status()?;
    status
        .success()
        .then_some(())
        .ok_or_else(|| std::io::Error::other(format!("notify-send exited with {status}")))
}
