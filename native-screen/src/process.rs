use std::{
    env, io,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
};
#[cfg(windows)]
use std::{
    os::windows::{
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
        process::CommandExt,
    },
    ptr::null,
};
#[cfg(windows)]
use windows_sys::Win32::System::JobObjects::*;

static RESOLVER: std::sync::OnceLock<fn() -> Option<PathBuf>> = std::sync::OnceLock::new();

/// Desktop builds supply a resolver restricted to the verified component.
pub fn set_binary_resolver(resolver: fn() -> Option<PathBuf>) {
    let _ = RESOLVER.set(resolver);
}

/// Resolve a specific executable rather than inheriting the Windows current-directory search order.
pub fn binary() -> Option<PathBuf> {
    if let Some(resolve) = RESOLVER.get() {
        return resolve();
    }
    if let Some(p) = env::var_os("FOURDM_FFMPEG")
        .or_else(|| env::var_os("ECHO_FFMPEG"))
        .map(PathBuf::from)
    {
        return (p.is_absolute() && p.is_file()).then_some(p);
    }
    #[cfg(windows)]
    if let Some(dir) = env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_owned))
    {
        for path in ["ffmpeg/bin/ffmpeg.exe", "ffmpeg.exe"] {
            let executable = dir.join(path);
            if executable.is_file() {
                return Some(executable);
            }
        }
    }
    env::split_paths(&env::var_os("PATH")?)
        .filter(|dir| dir.is_absolute())
        .map(|dir| {
            dir.join(if cfg!(windows) {
                "ffmpeg.exe"
            } else {
                "ffmpeg"
            })
        })
        .find(|path| path.is_file())
}

pub fn command(exe: &Path) -> Command {
    let mut cmd = Command::new(exe);
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    cmd.stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::piped())
        .args([
            "-loglevel",
            "error",
            "-nostdin",
            "-hide_banner",
            "-max_alloc",
            "150000000",
        ]);
    cmd
}

/// Killing the parent also closes the only job handle, so a crash cannot leave
/// an abandoned screen capture process running behind the client.
pub struct Process {
    pub child: Child,
    #[cfg(windows)]
    _job: OwnedHandle,
}
impl Process {
    /// A raw BGRA frame is 3.5–32 MiB. Keep the decoder writing while the
    /// reader wakes up instead of synchronizing on every small pipe buffer.
    pub fn decoder(mut cmd: Command) -> io::Result<(Self, impl io::Read + Send + 'static)> {
        #[cfg(windows)]
        {
            use windows_sys::Win32::System::Pipes::CreatePipe;
            let (mut read, mut write) = (std::ptr::null_mut(), std::ptr::null_mut());
            // SAFETY: CreatePipe initializes both handles on success. Each
            // handle is moved into exactly one owner. Command duplicates the
            // writer for the child and drops our copy on return.
            unsafe {
                if CreatePipe(&mut read, &mut write, null(), 1024 * 1024) == 0 {
                    return Err(io::Error::last_os_error());
                }
                let output = std::fs::File::from_raw_handle(read);
                cmd.stdout(OwnedHandle::from_raw_handle(write));
                Ok((Self::start(&mut cmd)?, output))
            }
        }
        #[cfg(unix)]
        {
            let mut worker = Self::start(&mut cmd)?;
            let output = worker.child.stdout.take().unwrap();
            Ok((worker, output))
        }
    }

    pub fn start(cmd: &mut Command) -> io::Result<Self> {
        #[cfg(unix)]
        return Ok(Self {
            child: cmd.spawn()?,
        });
        #[cfg(windows)]
        // SAFETY: this unnamed job is exclusively owned by this Process. Both
        // Win32 calls borrow live handles and the stack-allocated limit struct.
        unsafe {
            let raw = CreateJobObjectW(null(), null());
            if raw.is_null() {
                return Err(io::Error::last_os_error());
            }
            let job = OwnedHandle::from_raw_handle(raw);
            let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            if SetInformationJobObject(
                raw,
                JobObjectExtendedLimitInformation,
                (&raw const info).cast(),
                std::mem::size_of_val(&info) as u32,
            ) == 0
            {
                return Err(io::Error::last_os_error());
            }
            let mut child = cmd.spawn()?;
            if AssignProcessToJobObject(raw, child.as_raw_handle()) == 0 {
                let error = io::Error::last_os_error();
                let _ = child.kill();
                let _ = child.wait();
                return Err(error);
            }
            Ok(Self { child, _job: job })
        }
    }
}
impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.child.kill();
        #[cfg(unix)]
        let _ = self.child.wait();
        // No blocking wait on the audio/RTC loop. Windows releases the process
        // object once its last handle is dropped.
    }
}
