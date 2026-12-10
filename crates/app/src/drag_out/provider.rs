//! The bridge between the native drag thread and the app: waits for the
//! plan, serves its files and remembers what went wrong.

use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use nimbo_platform::{ContentReader, DragItem, DragProvider};
use nimbo_transfer::ContentSource;
use tokio::runtime::Handle;

use super::plan::{PlanError, Planned};
use super::reader::{ExportReader, StreamReader};
use crate::drive_model::LoadError;

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

enum State {
    Pending,
    Ready(Arc<Planned>),
    Failed(PlanError),
}

/// Where the plan of a drag is delivered. The native drag thread waits on it
/// while the services runtime lists folders.
pub struct PlanSlot {
    state: Mutex<State>,
    ready: Condvar,
    cancelled: AtomicBool,
}

impl PlanSlot {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            state: Mutex::new(State::Pending),
            ready: Condvar::new(),
            cancelled: AtomicBool::new(false),
        })
    }

    /// Delivers the result of planning.
    pub fn finish(&self, result: Result<Planned, PlanError>) {
        *lock(&self.state) = match result {
            Ok(planned) => State::Ready(Arc::new(planned)),
            Err(error) => State::Failed(error),
        };
        self.ready.notify_all();
    }

    /// Stops planning (the drag never left the window) and releases waiters.
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Relaxed);
        let mut state = lock(&self.state);
        if matches!(*state, State::Pending) {
            *state = State::Failed(PlanError::Cancelled);
        }
        self.ready.notify_all();
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Relaxed)
    }

    /// Blocks until the plan is delivered, up to `timeout`.
    fn wait(&self, timeout: Duration) -> Result<Arc<Planned>, PlanError> {
        let state = lock(&self.state);
        let (state, _) = self
            .ready
            .wait_timeout_while(state, timeout, |state| matches!(state, State::Pending))
            .unwrap_or_else(PoisonError::into_inner);
        match &*state {
            State::Ready(planned) => Ok(Arc::clone(planned)),
            State::Failed(error) => Err(error.clone()),
            State::Pending => Err(PlanError::TimedOut),
        }
    }

    /// The plan, if it is ready.
    pub fn planned(&self) -> Option<Arc<Planned>> {
        match &*lock(&self.state) {
            State::Ready(planned) => Some(Arc::clone(planned)),
            _ => None,
        }
    }
}

/// What went wrong during a drag, shown once it ends.
#[derive(Debug, Default)]
pub struct Report {
    plan: Mutex<Option<PlanError>>,
    read: Mutex<Option<LoadError>>,
}

impl Report {
    pub fn plan_failed(&self, error: PlanError) {
        lock(&self.plan).get_or_insert(error);
    }

    pub fn read_failed(&self, error: LoadError) {
        lock(&self.read).get_or_insert(error);
    }

    pub fn plan_error(&self) -> Option<PlanError> {
        lock(&self.plan).clone()
    }

    pub fn read_error(&self) -> Option<LoadError> {
        lock(&self.read).clone()
    }
}

/// The files of a drag, served from Drive to the native drag thread.
pub struct DriveDrag {
    slot: Arc<PlanSlot>,
    source: ContentSource,
    runtime: Handle,
    report: Arc<Report>,
    timeout: Duration,
}

impl DriveDrag {
    pub fn new(
        slot: Arc<PlanSlot>,
        source: ContentSource,
        runtime: Handle,
        report: Arc<Report>,
        timeout: Duration,
    ) -> Self {
        Self {
            slot,
            source,
            runtime,
            report,
            timeout,
        }
    }

    fn planned(&self) -> io::Result<Arc<Planned>> {
        self.slot.wait(self.timeout).map_err(|error| {
            self.report.plan_failed(error.clone());
            io::Error::other(error.to_string())
        })
    }
}

impl DragProvider for DriveDrag {
    fn items(&self) -> io::Result<Vec<DragItem>> {
        Ok(self.planned()?.items.clone())
    }

    fn open(&self, index: usize) -> io::Result<Box<dyn ContentReader>> {
        let planned = self.planned()?;
        let (Some(item), Some(Some(remote))) =
            (planned.items.get(index), planned.remotes.get(index))
        else {
            return Err(io::Error::from(io::ErrorKind::NotFound));
        };
        let (runtime, source, report) = (
            self.runtime.clone(),
            self.source.clone(),
            Arc::clone(&self.report),
        );
        let id = remote.id.clone();
        Ok(match item.kind {
            nimbo_platform::ItemKind::File { size: Some(size) } => {
                Box::new(StreamReader::new(runtime, source, id, size, report))
            }
            _ => Box::new(ExportReader::new(
                runtime,
                source,
                id,
                remote.mime_type.clone(),
                report,
            )),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waiting_returns_the_delivered_plan() {
        let slot = PlanSlot::new();
        let waiter = {
            let slot = Arc::clone(&slot);
            std::thread::spawn(move || slot.wait(Duration::from_secs(5)))
        };
        slot.finish(Ok(Planned::default()));
        assert!(waiter.join().unwrap().is_ok());
        assert!(slot.planned().is_some());
    }

    #[test]
    fn waiting_times_out_while_planning_runs() {
        let slot = PlanSlot::new();
        assert_eq!(
            slot.wait(Duration::from_millis(10)).unwrap_err(),
            PlanError::TimedOut
        );
    }

    #[test]
    fn cancelling_releases_waiters_with_an_error() {
        let slot = PlanSlot::new();
        slot.cancel();
        assert!(slot.is_cancelled());
        assert_eq!(
            slot.wait(Duration::from_secs(5)).unwrap_err(),
            PlanError::Cancelled
        );
    }

    #[test]
    fn a_report_keeps_the_first_failure_of_each_kind() {
        let report = Report::default();
        report.plan_failed(PlanError::TimedOut);
        report.plan_failed(PlanError::Cancelled);
        report.read_failed(LoadError::Network);
        report.read_failed(LoadError::Other("later".to_owned()));
        assert_eq!(report.plan_error(), Some(PlanError::TimedOut));
        assert_eq!(report.read_error(), Some(LoadError::Network));
    }
}
