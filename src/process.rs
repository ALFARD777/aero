use crate::locale::tr;
use crate::model::Agent;
use std::{
    env, io,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
};

#[cfg(windows)]
mod install;
#[cfg(windows)]
pub(crate) use install::ensure_cli;
#[cfg(all(windows, target_arch = "x86_64"))]
pub(crate) use install::unpack_update;

pub struct AgentProcess {
    pub child: Child,
    _launch_dir: Option<tempfile::TempDir>,
    #[cfg(windows)]
    job: *mut std::ffi::c_void,
}

impl AgentProcess {
    pub fn launch(agent: &Agent, cwd: &Path) -> io::Result<Self> {
        let npm = agent.program.eq_ignore_ascii_case("npx");
        let launch_dir = npm.then(tempfile::tempdir).transpose()?;
        let mut command = command(&agent.program)?;
        command
            .args(&agent.args)
            .current_dir(launch_dir.as_ref().map(|dir| dir.path()).unwrap_or(cwd))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        Self::spawn(command, launch_dir)
    }

    fn spawn(mut command: Command, launch_dir: Option<tempfile::TempDir>) -> io::Result<Self> {
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            command.process_group(0);
            Ok(Self {
                child: command.spawn()?,
                _launch_dir: launch_dir,
            })
        }
        #[cfg(windows)]
        {
            use std::os::windows::{io::AsRawHandle, process::CommandExt};
            use windows_sys::Win32::{Foundation::CloseHandle, System::JobObjects::*};
            command.creation_flags(0x08000000); // CREATE_NO_WINDOW
            let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            unsafe {
                let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
                if job.is_null() {
                    return Err(io::Error::last_os_error());
                }
                let configured = SetInformationJobObject(
                    job,
                    JobObjectExtendedLimitInformation,
                    (&limits as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                    std::mem::size_of_val(&limits) as u32,
                );
                if configured == 0 {
                    let error = io::Error::last_os_error();
                    CloseHandle(job);
                    return Err(error);
                }
                let mut child = match command.spawn() {
                    Ok(child) => child,
                    Err(error) => {
                        CloseHandle(job);
                        return Err(error);
                    }
                };
                if AssignProcessToJobObject(job, child.as_raw_handle()) == 0 {
                    let error = io::Error::last_os_error();
                    let _ = child.kill();
                    let _ = child.wait();
                    CloseHandle(job);
                    return Err(error);
                }
                Ok(Self {
                    child,
                    job,
                    _launch_dir: launch_dir,
                })
            }
        }
    }

    #[cfg(windows)]
    pub fn process_ids(&self) -> io::Result<Vec<usize>> {
        use std::{mem, ptr};
        use windows_sys::Win32::{
            Foundation::ERROR_MORE_DATA,
            System::JobObjects::{
                JOBOBJECT_BASIC_PROCESS_ID_LIST, JobObjectBasicProcessIdList,
                QueryInformationJobObject,
            },
        };

        let offset = mem::offset_of!(JOBOBJECT_BASIC_PROCESS_ID_LIST, ProcessIdList);
        let header = offset / mem::size_of::<usize>();
        let mut capacity = 16;
        loop {
            let mut buffer = vec![0usize; header + capacity];
            let list = buffer
                .as_mut_ptr()
                .cast::<JOBOBJECT_BASIC_PROCESS_ID_LIST>();
            // The Windows structure ends with a variable-length, pointer-aligned PID array.
            let ok = unsafe {
                QueryInformationJobObject(
                    self.job,
                    JobObjectBasicProcessIdList,
                    list.cast(),
                    mem::size_of_val(buffer.as_slice()) as u32,
                    ptr::null_mut(),
                )
            };
            if ok != 0 {
                let count = unsafe { (*list).NumberOfProcessIdsInList } as usize;
                buffer.truncate(header + count);
                buffer.drain(..header);
                return Ok(buffer);
            }
            let error = io::Error::last_os_error();
            if error.raw_os_error() != Some(ERROR_MORE_DATA as i32) || capacity >= 65_536 {
                return Err(error);
            }
            capacity *= 2;
        }
    }
}

impl Drop for AgentProcess {
    fn drop(&mut self) {
        #[cfg(windows)]
        unsafe {
            windows_sys::Win32::Foundation::CloseHandle(self.job);
        }
        #[cfg(unix)]
        unsafe {
            libc::kill(-(self.child.id() as i32), libc::SIGKILL);
        }
        let _ = self.child.wait();
    }
}

pub(crate) fn command(program: &str) -> io::Result<Command> {
    #[cfg(windows)]
    if program.eq_ignore_ascii_case("npx") {
        let (node, script) = install::npm_paths()?;
        let parent = node.parent().unwrap();
        let path = env::var_os("PATH").unwrap_or_default();
        let path = env::join_paths(std::iter::once(parent.to_owned()).chain(env::split_paths(&path)))
            .map_err(io::Error::other)?;
        let mut command = Command::new(node);
        command.arg(script).env("PATH", path);
        return Ok(command);
    }
    Ok(Command::new(resolve(program)?))
}

#[cfg(windows)]
pub(crate) fn open_login_console(program: &str, args: &[String]) -> io::Result<Child> {
    open_console(program, args, &env::temp_dir())
}

#[cfg(windows)]
pub(crate) fn open_cursor_trust_console(cwd: &Path) -> io::Result<Child> {
    open_console(crate::model::CURSOR_PROGRAM, &[], cwd)
}

#[cfg(windows)]
fn open_console(program: &str, args: &[String], cwd: &Path) -> io::Result<Child> {
    use std::os::windows::process::CommandExt;
    use windows_sys::Win32::System::Threading::CREATE_NEW_CONSOLE;

    command(program)?
        .args(args)
        .current_dir(cwd)
        .creation_flags(CREATE_NEW_CONSOLE)
        .spawn()
}

#[cfg(not(windows))]
pub(crate) fn open_login_console(_program: &str, _args: &[String]) -> io::Result<Child> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        tr(
            "Выполните вход вручную в терминале, затем проверьте вход.",
            "Sign in manually in a terminal, then check sign-in.",
        ),
    ))
}

fn resolve(program: &str) -> io::Result<PathBuf> {
    let path = Path::new(program);
    if path.is_absolute() && path.is_file() {
        return Ok(path.to_owned());
    }
    if path.components().count() == 1
        && let Some(paths) = env::var_os("PATH")
    {
        for dir in env::split_paths(&paths).filter(|dir| dir.is_absolute()) {
            let candidate = dir.join(path);
            if candidate.is_file() {
                return Ok(candidate);
            }
            #[cfg(windows)]
            if candidate.extension().is_none() && candidate.with_extension("exe").is_file() {
                return Ok(candidate.with_extension("exe"));
            }
            #[cfg(windows)]
            if program.eq_ignore_ascii_case(crate::model::CURSOR_PROGRAM) {
                let shim = candidate.with_extension("cmd");
                if shim.is_file() {
                    return Ok(shim);
                }
            }
        }
    }
    #[cfg(windows)]
    if program.eq_ignore_ascii_case(crate::model::CURSOR_PROGRAM)
        && let Some(base) = env::var_os("LOCALAPPDATA")
    {
        let candidate = PathBuf::from(base).join(r"cursor-agent\cursor-agent.cmd");
        if candidate.is_absolute() && candidate.is_file() {
            return Ok(candidate);
        }
    }
    Err(io::Error::new(
        io::ErrorKind::NotFound,
        format!(
            "{} «{program}»",
            tr("Команда не найдена", "Command not found")
        ),
    ))
}
