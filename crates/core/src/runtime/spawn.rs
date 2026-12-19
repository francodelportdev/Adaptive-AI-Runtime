// Guarantee: llama-server never outlives the app, even if the app crashes or is
// force-killed. On Linux the child gets PR_SET_PDEATHSIG=SIGKILL, which fires when the
// thread that spawned it exits, so every child is spawned from one dedicated thread that
// lives as long as the manager (never a tokio worker, which the runtime may retire). On
// Windows the child joins a Job Object with KILL_ON_JOB_CLOSE, which the OS closes when
// the app process dies. Other platforms only get kill-on-drop and explicit stops.

use std::io;
use std::process::Command as StdCommand;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use tokio::process::{Child, Command};
use tokio::sync::oneshot;

pub struct ManagedChild {
    pub child: Child,
    #[cfg(windows)]
    _job: windows_job::Job,
}

// Linux refuses to run a file that is open for writing ("Text file busy"). Right after a
// file is written, a child forked at that moment by another thread may still hold it open
// until its own exec closes the copy, so the error clears within milliseconds
pub const BUSY_RETRIES: u32 = 10;
pub const BUSY_DELAY: Duration = Duration::from_millis(20);

pub fn is_busy(error: &io::Error) -> bool {
    error.kind() == io::ErrorKind::ExecutableFileBusy
}

type Request = (StdCommand, oneshot::Sender<io::Result<ManagedChild>>);

#[derive(Clone)]
pub struct Spawner {
    requests: mpsc::Sender<Request>,
}

impl Spawner {
    pub fn new(runtime: tokio::runtime::Handle) -> io::Result<Self> {
        let (requests, incoming) = mpsc::channel::<Request>();
        thread::Builder::new()
            .name("llama-server-spawner".into())
            .spawn(move || {
                // tokio needs a runtime context to register the child for reaping
                let _guard = runtime.enter();
                for (command, reply) in incoming {
                    let _ = reply.send(spawn_here(command));
                }
            })?;
        Ok(Self { requests })
    }

    pub async fn spawn(&self, command: StdCommand) -> io::Result<ManagedChild> {
        let (reply, response) = oneshot::channel();
        self.requests
            .send((command, reply))
            .map_err(|_| io::Error::other("spawner thread stopped"))?;
        response
            .await
            .map_err(|_| io::Error::other("spawner thread stopped"))?
    }
}

fn spawn_here(command: StdCommand) -> io::Result<ManagedChild> {
    #[cfg(target_os = "linux")]
    let command = set_parent_death_signal(command);

    let mut command = Command::from(command);
    command.kill_on_drop(true);
    let mut attempt = 0;
    let child = loop {
        match command.spawn() {
            Err(error) if is_busy(&error) && attempt < BUSY_RETRIES => {
                attempt += 1;
                thread::sleep(BUSY_DELAY);
            }
            result => break result?,
        }
    };

    #[cfg(windows)]
    {
        let job = windows_job::Job::kill_on_close()?;
        job.assign(&child)?;
        Ok(ManagedChild { child, _job: job })
    }
    #[cfg(not(windows))]
    Ok(ManagedChild { child })
}

#[cfg(target_os = "linux")]
fn set_parent_death_signal(mut command: StdCommand) -> StdCommand {
    use std::os::unix::process::CommandExt;

    let parent = std::process::id();
    // SAFETY: only async-signal-safe libc calls run between fork and exec
    unsafe {
        command.pre_exec(move || {
            if libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL as libc::c_ulong) == -1 {
                return Err(io::Error::last_os_error());
            }
            // The parent may have died before prctl took effect
            if u32::try_from(libc::getppid()).ok() != Some(parent) {
                return Err(io::Error::from_raw_os_error(libc::ESRCH));
            }
            Ok(())
        });
    }
    command
}

#[cfg(windows)]
mod windows_job {
    use std::io;
    use std::mem::{size_of, zeroed};
    use std::ptr::null;

    use tokio::process::Child;
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
        SetInformationJobObject,
    };

    pub struct Job(HANDLE);

    // SAFETY: a job handle is a kernel object handle, usable from any thread
    unsafe impl Send for Job {}
    unsafe impl Sync for Job {}

    impl Job {
        pub fn kill_on_close() -> io::Result<Self> {
            // SAFETY: plain Win32 calls; the handle is owned by Job and closed on drop
            unsafe {
                let handle = CreateJobObjectW(null(), null());
                if handle.is_null() {
                    return Err(io::Error::last_os_error());
                }
                let job = Self(handle);
                let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = zeroed();
                info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
                let ok = SetInformationJobObject(
                    job.0,
                    JobObjectExtendedLimitInformation,
                    (&info as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                    size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
                );
                if ok == 0 {
                    return Err(io::Error::last_os_error());
                }
                Ok(job)
            }
        }

        pub fn assign(&self, child: &Child) -> io::Result<()> {
            let process = child
                .raw_handle()
                .ok_or_else(|| io::Error::other("child has already exited"))?;
            // SAFETY: both handles are valid for the duration of the call
            if unsafe { AssignProcessToJobObject(self.0, process as HANDLE) } == 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        }
    }

    impl Drop for Job {
        fn drop(&mut self) {
            // SAFETY: the handle was created by CreateJobObjectW and is closed once
            unsafe {
                CloseHandle(self.0);
            }
        }
    }
}
