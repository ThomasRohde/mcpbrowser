//! Session writes can arrive in bursts (tab switch, redirect, title change).
//! Keep a single pending snapshot, publish atomically in order and drain on
//! shutdown. Windows may temporarily deny replacement of an open JSON file.
use super::{BrowserApp, Context, PathBuf, SavedSession, mpsc};
use std::io;
use std::sync::{Arc, Mutex, mpsc as queue};
use std::thread;
use std::time::Duration;

#[derive(Default)]
struct Pending(Mutex<Option<SavedSession>>);
impl Pending {
    fn take(&self) -> Option<SavedSession> {
        self.0.lock().unwrap().take()
    }
    fn put(&self, value: SavedSession) {
        self.0.lock().unwrap().replace(value);
    }
}

struct Worker {
    pending: Arc<Pending>,
    wake: queue::SyncSender<()>,
    thread: thread::JoinHandle<()>,
}
impl Worker {
    fn start(
        mut write: impl FnMut(&SavedSession) -> io::Result<()> + Send + 'static,
        status: mpsc::UnboundedSender<bool>,
    ) -> io::Result<Self> {
        let (wake, rx) = queue::sync_channel(1);
        let pending = Arc::new(Pending::default());
        let next = pending.clone();
        let thread = thread::Builder::new()
            .name("ternlet-session".into())
            .spawn(move || {
                let mut last = None;
                let mut failed = false;
                while rx.recv().is_ok() {
                    let Some(mut value) = next.take() else {
                        continue;
                    };
                    if !failed && last.as_ref() == Some(&value) {
                        continue;
                    }
                    let mut result = write(&value);
                    for delay in [12, 35, 100, 250, 450] {
                        // Antivirus, backup clients and readers without delete
                        // sharing can temporarily hold the previous destination.
                        if !matches!(&result,Err(e) if matches!(e.raw_os_error(),Some(5|32|33))) {
                            break;
                        }
                        thread::sleep(Duration::from_millis(delay));
                        if let Some(newer) = next.take() {
                            value = newer;
                        }
                        result = write(&value);
                    }
                    if let Err(error) = &result {
                        tracing::warn!(%error,"Could not save tab session");
                    } else {
                        last = Some(value);
                    }
                    if failed != result.is_err() {
                        failed = !failed;
                        let _ = status.send(failed);
                    }
                }
            })?;
        Ok(Self {
            pending,
            wake,
            thread,
        })
    }
    fn save(&self, value: SavedSession) {
        self.pending.put(value);
        // A full channel already guarantees a wake for the latest snapshot.
        let _ = self.wake.try_send(());
    }
    fn finish(self) {
        drop(self.wake);
        if self.thread.join().is_err() {
            tracing::warn!("Session writer stopped unexpectedly");
        }
    }
}

pub(in crate::browser) struct SessionWriter {
    worker: Option<Worker>,
    path: PathBuf,
    pub failed: bool,
    status: mpsc::UnboundedSender<bool>,
}
impl SessionWriter {
    pub fn new(path: PathBuf, cx: &mut Context<BrowserApp>) -> Self {
        let (status, mut rx) = mpsc::unbounded_channel();
        let file = path.clone();
        let worker = Worker::start(move |s| s.save(&file), status.clone())
            .map_err(|error| tracing::warn!(%error,"Falling back to synchronous session saves"))
            .ok();
        cx.spawn(async move |this, cx| {
            while let Some(failed) = rx.recv().await {
                if this
                    .update(cx, |app, cx| {
                        app.session.failed = failed;
                        cx.notify();
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        Self {
            worker,
            path,
            failed: false,
            status,
        }
    }
    pub fn save(&self, session: SavedSession) {
        if let Some(worker) = &self.worker {
            worker.save(session);
        } else {
            let _ = self.status.send(session.save(&self.path).is_err());
        }
    }
    pub fn finish(&mut self) {
        if let Some(worker) = self.worker.take() {
            worker.finish();
        }
    }
}
impl Drop for SessionWriter {
    fn drop(&mut self) {
        self.finish();
    }
}

#[cfg(test)]
mod tests {
    use super::{SavedSession, Worker, io, mpsc, queue};
    #[test]
    fn sharing_violation_retries_the_latest_snapshot_and_drains_on_shutdown() {
        let (status, mut events) = mpsc::unbounded_channel();
        let (tx, rx) = queue::channel();
        let (allow, ready) = queue::channel();
        let worker = Worker::start(
            move |s| {
                tx.send(s.active_index).unwrap();
                if s.active_index == 1 {
                    ready.recv().unwrap();
                    return Err(io::Error::from_raw_os_error(5));
                }
                Ok(())
            },
            status,
        )
        .unwrap();
        let save = |i| {
            worker.save(SavedSession {
                active_index: i,
                ..Default::default()
            })
        };
        save(1);
        assert_eq!(rx.recv().unwrap(), 1);
        for i in 2..=50 {
            save(i);
        }
        allow.send(()).unwrap();
        worker.finish();
        assert_eq!(rx.into_iter().collect::<Vec<_>>(), [50]);
        assert!(events.try_recv().is_err());
    }
    #[test]
    fn reports_an_unrecoverable_failure_then_clears_the_warning_after_success() {
        let (status, mut events) = mpsc::unbounded_channel();
        let worker = Worker::start(
            |s| {
                if s.active_index == 0 {
                    Err(io::Error::other("disk full"))
                } else {
                    Ok(())
                }
            },
            status,
        )
        .unwrap();
        worker.save(SavedSession::default());
        assert_eq!(events.blocking_recv(), Some(true));
        worker.save(SavedSession {
            active_index: 1,
            ..Default::default()
        });
        worker.finish();
        assert_eq!(events.blocking_recv(), Some(false));
    }
}
