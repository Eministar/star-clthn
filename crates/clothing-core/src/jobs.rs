//! Background job system: every long running operation (import, validation,
//! later compression and builds) runs as a cancellable job with progress events.

use crate::error::{CoreError, Result};
use serde::Serialize;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum JobStatus {
    Running,
    Completed,
    Failed,
    Cancelled,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JobInfo {
    pub id: u64,
    pub kind: String,
    pub title: String,
    pub status: JobStatus,
    pub phase: String,
    pub done: u64,
    pub total: u64,
    pub error: Option<String>,
    pub result: Option<serde_json::Value>,
    pub started_at: String,
    pub finished_at: Option<String>,
}

pub type EventSink = Arc<dyn Fn(&JobInfo) + Send + Sync>;

struct Entry {
    info: JobInfo,
    cancel: Arc<AtomicBool>,
}

#[derive(Clone)]
pub struct JobManager {
    inner: Arc<Inner>,
}

struct Inner {
    jobs: Mutex<HashMap<u64, Entry>>,
    next: AtomicU64,
    sink: Mutex<Option<EventSink>>,
}

/// Handle passed to job closures.
pub struct JobCtx {
    id: u64,
    cancel: Arc<AtomicBool>,
    mgr: JobManager,
    last_emit: Mutex<Instant>,
}

impl JobCtx {
    pub fn is_cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    pub fn check(&self) -> Result<()> {
        if self.is_cancelled() {
            Err(CoreError::Cancelled)
        } else {
            Ok(())
        }
    }

    /// Report progress. Events are throttled to ~10 per second.
    pub fn progress(&self, phase: &str, done: u64, total: u64) {
        let snapshot = {
            let mut jobs = self.mgr.inner.jobs.lock().unwrap();
            let Some(e) = jobs.get_mut(&self.id) else {
                return;
            };
            let phase_changed = e.info.phase != phase;
            e.info.phase = phase.to_string();
            e.info.done = done;
            e.info.total = total;
            let mut last = self.last_emit.lock().unwrap();
            if !phase_changed && done != total && last.elapsed() < Duration::from_millis(100) {
                return;
            }
            *last = Instant::now();
            e.info.clone()
        };
        self.mgr.emit(&snapshot);
    }

    /// A detached context that is already cancelled (tests).
    pub fn cancelled() -> JobCtx {
        let c = Self::detached();
        c.cancel.store(true, Ordering::Relaxed);
        c
    }

    /// A context outside the job list that can be cancelled through `cancel`.
    pub fn with_cancel(cancel: Arc<AtomicBool>) -> JobCtx {
        JobCtx {
            cancel,
            ..Self::detached()
        }
    }

    /// A no-op context for synchronous use (tests, CLI).
    pub fn detached() -> JobCtx {
        let mgr = JobManager::new();
        JobCtx {
            id: 0,
            cancel: Arc::new(AtomicBool::new(false)),
            mgr,
            last_emit: Mutex::new(Instant::now()),
        }
    }
}

impl Default for JobManager {
    fn default() -> Self {
        Self::new()
    }
}

impl JobManager {
    pub fn new() -> Self {
        Self {
            inner: Arc::new(Inner {
                jobs: Mutex::new(HashMap::new()),
                next: AtomicU64::new(1),
                sink: Mutex::new(None),
            }),
        }
    }

    pub fn set_sink(&self, sink: EventSink) {
        *self.inner.sink.lock().unwrap() = Some(sink);
    }

    fn emit(&self, info: &JobInfo) {
        let sink = self.inner.sink.lock().unwrap().clone();
        if let Some(s) = sink {
            s(info);
        }
    }

    /// Start `f` on a background thread. Returns the job id immediately.
    pub fn spawn<F>(&self, kind: &str, title: &str, f: F) -> u64
    where
        F: FnOnce(&JobCtx) -> Result<serde_json::Value> + Send + 'static,
    {
        let id = self.inner.next.fetch_add(1, Ordering::Relaxed);
        let cancel = Arc::new(AtomicBool::new(false));
        let info = JobInfo {
            id,
            kind: kind.into(),
            title: title.into(),
            status: JobStatus::Running,
            phase: "starting".into(),
            done: 0,
            total: 0,
            error: None,
            result: None,
            started_at: chrono::Utc::now().to_rfc3339(),
            finished_at: None,
        };
        self.inner.jobs.lock().unwrap().insert(
            id,
            Entry {
                info: info.clone(),
                cancel: cancel.clone(),
            },
        );
        self.emit(&info);
        let mgr = self.clone();
        std::thread::Builder::new()
            .name(format!("job-{id}-{kind}"))
            .spawn(move || {
                let ctx = JobCtx {
                    id,
                    cancel,
                    mgr: mgr.clone(),
                    last_emit: Mutex::new(Instant::now()),
                };
                let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(&ctx)));
                let snapshot = {
                    let mut jobs = mgr.inner.jobs.lock().unwrap();
                    let e = jobs.get_mut(&id).expect("job entry");
                    match outcome {
                        Ok(Ok(v)) => {
                            e.info.status = JobStatus::Completed;
                            e.info.result = Some(v);
                        }
                        Ok(Err(CoreError::Cancelled)) => e.info.status = JobStatus::Cancelled,
                        Ok(Err(err)) => {
                            tracing::error!(job = id, %err, "job failed");
                            e.info.status = JobStatus::Failed;
                            e.info.error = Some(err.to_string());
                        }
                        Err(_) => {
                            tracing::error!(job = id, "job panicked");
                            e.info.status = JobStatus::Failed;
                            e.info.error = Some("internal error (panic)".into());
                        }
                    }
                    e.info.finished_at = Some(chrono::Utc::now().to_rfc3339());
                    e.info.clone()
                };
                mgr.emit(&snapshot);
            })
            .expect("spawn job thread");
        id
    }

    pub fn cancel(&self, id: u64) -> bool {
        match self.inner.jobs.lock().unwrap().get(&id) {
            Some(e) if e.info.status == JobStatus::Running => {
                e.cancel.store(true, Ordering::Relaxed);
                true
            }
            _ => false,
        }
    }

    pub fn get(&self, id: u64) -> Option<JobInfo> {
        self.inner
            .jobs
            .lock()
            .unwrap()
            .get(&id)
            .map(|e| e.info.clone())
    }

    pub fn list(&self) -> Vec<JobInfo> {
        let mut v: Vec<_> = self
            .inner
            .jobs
            .lock()
            .unwrap()
            .values()
            .map(|e| e.info.clone())
            .collect();
        v.sort_by_key(|j| std::cmp::Reverse(j.id));
        v
    }

    pub fn any_running(&self, kind: &str) -> bool {
        self.inner
            .jobs
            .lock()
            .unwrap()
            .values()
            .any(|e| e.info.kind == kind && e.info.status == JobStatus::Running)
    }

    /// Block until the job finishes (used by tests and future CLI/MCP callers).
    pub fn wait(&self, id: u64) -> Option<JobInfo> {
        loop {
            let j = self.get(id)?;
            if j.status != JobStatus::Running {
                return Some(j);
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn completes_and_cancels() {
        let m = JobManager::new();
        let id = m.spawn("t", "test", |ctx| {
            ctx.progress("work", 1, 1);
            Ok(serde_json::json!({"ok": true}))
        });
        let j = m.wait(id).unwrap();
        assert_eq!(j.status, JobStatus::Completed);
        assert_eq!(j.result.unwrap()["ok"], true);

        let id = m.spawn("t", "loop", |ctx| loop {
            ctx.check()?;
            std::thread::sleep(Duration::from_millis(5));
        });
        assert!(m.cancel(id));
        assert_eq!(m.wait(id).unwrap().status, JobStatus::Cancelled);

        let id = m.spawn("t", "fail", |_| Err(CoreError::Invalid("x".into())));
        assert_eq!(m.wait(id).unwrap().status, JobStatus::Failed);
    }
}
