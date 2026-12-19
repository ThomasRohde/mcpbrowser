//! An adapter can be a shell shim which spawns an agent, an app server and
//! stdio bridges. Each launch owns a separate process tree. Nothing here
//! searches for (or terminates) processes by name.
use std::io;
use std::sync::{Arc, Mutex};
use tokio::io::AsyncReadExt;
use tokio::process::{Child, ChildStderr, Command};

#[cfg(windows)]
pub(super) use win::{AcpProcess, spawn};
#[cfg(windows)]
pub(super) type Job = std::os::windows::io::OwnedHandle;
#[cfg(not(windows))]
pub(super) type Job = ();

#[cfg(not(windows))]
pub(super) fn spawn(cmd: &mut Command) -> io::Result<(Child, Job)> {
    cmd.kill_on_drop(true).spawn().map(|child| (child, ()))
}

/// Drain diagnostics concurrently, even while the child is reading a long
/// prompt. A missing newline or a descendant holding a pipe must never block
/// shutdown or lead to an unbounded allocation.
pub(super) struct Diagnostics {
    tail: Arc<Mutex<Vec<u8>>>,
    reader: tokio::task::JoinHandle<()>,
}

impl Diagnostics {
    pub fn drain(stderr: Option<ChildStderr>) -> Self {
        let tail = Arc::new(Mutex::new(Vec::new()));
        let buf = tail.clone();
        let reader = tokio::spawn(async move {
            const LIMIT: usize = 8192;
            let Some(mut stderr) = stderr else { return };
            let mut chunk = [0; 4096];
            while let Ok(n) = stderr.read(&mut chunk).await {
                if n == 0 {
                    break;
                }
                let mut tail = buf.lock().unwrap();
                let overflow = (tail.len() + n).saturating_sub(LIMIT);
                tail.drain(..overflow);
                tail.extend_from_slice(&chunk[..n]);
            }
        });
        Self { tail, reader }
    }

    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.tail.lock().unwrap())
            .trim()
            .to_owned()
    }
}

impl Drop for Diagnostics {
    fn drop(&mut self) {
        self.reader.abort();
    }
}

#[cfg(windows)]
mod win {
    use super::*;
    use agent_client_protocol::{AcpAgentConfig, ByteStreams};
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use std::process::Stdio;
    use tokio::process::{ChildStdin, ChildStdout};
    use tokio_util::compat::{Compat, TokioAsyncReadCompatExt, TokioAsyncWriteCompatExt};
    use windows::Win32::{
        Foundation::HANDLE,
        System::{
            Diagnostics::ToolHelp::{
                CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First,
                Thread32Next,
            },
            JobObjects::{
                AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
                JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
                SetInformationJobObject,
            },
            Threading::{
                CREATE_NO_WINDOW, CREATE_SUSPENDED, GetProcessIdOfThread, OpenThread, ResumeThread,
                THREAD_QUERY_LIMITED_INFORMATION, THREAD_SUSPEND_RESUME,
            },
        },
    };

    type Transport = ByteStreams<Compat<ChildStdin>, Compat<ChildStdout>>;

    /// The ACP SDK's default Windows launcher only owns its direct child.
    /// Keep its protocol implementation, but supply our own job-bound pipes.
    pub(crate) struct AcpProcess {
        child: Child,
        _job: Job,
        diagnostics: Diagnostics,
    }

    impl AcpProcess {
        pub fn start(config: &AcpAgentConfig) -> io::Result<(Self, Transport)> {
            let mut command = Command::new(config.command());
            command
                .args(config.arguments())
                .envs(config.environment())
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());
            let (mut child, job) = spawn(&mut command)?;
            let diagnostics = Diagnostics::drain(child.stderr.take());
            let agent = ByteStreams::new(
                child.stdin.take().expect("piped ACP stdin").compat_write(),
                child.stdout.take().expect("piped ACP stdout").compat(),
            );
            Ok((
                Self {
                    child,
                    _job: job,
                    diagnostics,
                },
                agent,
            ))
        }

        pub async fn exit(&mut self, config: &AcpAgentConfig, endpoint: &str) -> String {
            let status = self
                .child
                .wait()
                .await
                .map(|s| s.to_string())
                .unwrap_or_else(|e| e.to_string());
            // Stderr is untrusted and may echo environment credentials.
            // Don't include it in a stored error for a configured adapter.
            if !config.environment().is_empty() {
                return format!("exited ({status}). Check the adapter configuration.");
            }
            let diagnostic = crate::transport_diagnostic(&self.diagnostics.text(), endpoint);
            format!("exited ({status}). {diagnostic}")
        }
    }

    /// Keep the returned job alongside the child, including across awaits.
    /// It is unnamed and non-inheritable. Closing this handle affects only
    /// this particular spawn and its descendants, including on app exit.
    pub(crate) fn spawn(cmd: &mut Command) -> io::Result<(Child, Job)> {
        // SAFETY: Each successful Win32 handle creation transfers ownership
        // to an OwnedHandle. Process and job handles borrowed by Win32 remain
        // live for the duration of the calls. The provider cannot run before
        // assignment. Any setup error drops the still-suspended child.
        unsafe {
            let job = OwnedHandle::from_raw_handle(CreateJobObjectW(None, None)?.0);
            let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            let handle = HANDLE(job.as_raw_handle());
            SetInformationJobObject(
                handle,
                JobObjectExtendedLimitInformation,
                (&raw const info).cast(),
                std::mem::size_of_val(&info) as u32,
            )?;
            let child = cmd
                .kill_on_drop(true)
                .creation_flags((CREATE_NO_WINDOW | CREATE_SUSPENDED).0)
                .spawn()?;
            let process = child
                .raw_handle()
                .ok_or_else(|| io::Error::other("Missing process handle"))?;
            AssignProcessToJobObject(handle, HANDLE(process))?;
            resume_child(
                child
                    .id()
                    .ok_or_else(|| io::Error::other("Missing process ID"))?,
            )?;
            Ok((child, job))
        }
    }

    /// Stable Rust's Command closes the primary thread handle. Only consider
    /// the thread of the new suspended child and recheck ownership on the
    /// open thread handle before resuming it.
    fn resume_child(pid: u32) -> io::Result<()> {
        // SAFETY: The child handle remains open, pinning its process ID.
        // Snapshot and thread handles have single owners as above.
        unsafe {
            let threads =
                OwnedHandle::from_raw_handle(CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0)?.0);
            let snapshot = HANDLE(threads.as_raw_handle());
            let mut entry = THREADENTRY32 {
                dwSize: size_of::<THREADENTRY32>() as u32,
                ..Default::default()
            };
            Thread32First(snapshot, &mut entry)?;
            loop {
                if entry.th32OwnerProcessID == pid {
                    let thread = OwnedHandle::from_raw_handle(
                        OpenThread(
                            THREAD_SUSPEND_RESUME | THREAD_QUERY_LIMITED_INFORMATION,
                            false,
                            entry.th32ThreadID,
                        )?
                        .0,
                    );
                    let handle = HANDLE(thread.as_raw_handle());
                    if GetProcessIdOfThread(handle) == pid && ResumeThread(handle) == 1 {
                        return Ok(());
                    }
                    return Err(io::Error::other("Could not start the provider thread"));
                }
                entry.dwSize = size_of::<THREADENTRY32>() as u32;
                Thread32Next(snapshot, &mut entry)?;
            }
        }
    }
}
