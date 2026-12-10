//! The state of App Lock for every signed-in account, and what moves it:
//! the user (lock now, unlock, settings), the clock (idle) and the system
//! (session lock, sleep, minimize).
//!
//! The model owns no secrets. It asks a [`LockService`] to do the work and
//! mirrors the answers, so the shell can decide what to draw. When no service
//! is installed every account is [`Phase::Disabled`] and the lock features
//! stay out of sight.
//!
//! # Modes
//!
//! * **Convenience** (default): locking only hides the account. Its services
//!   keep running, so sync and transfers continue behind the lock screen.
//! * **Strict**: locking asks the service to drop the key, and the account's
//!   services are closed until the next unlock.
//! * Locking an account that is not on screen, leaving a locked account, and
//!   restarting the app are always strict: nothing syncs for an account the
//!   user is not looking at.
//!
//! # Events
//!
//! [`LockEvent::Changed`] tells the session to reopen or close the services of
//! an account; [`LockEvent::Locked`] tells the shell to forget transient
//! content such as notices; [`LockEvent::Reset`] tells the session to sign the
//! account out after its local data was wiped.

use std::cell::Cell;
use std::collections::HashMap;
use std::future::Future;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use futures::StreamExt as _;
use futures::channel::mpsc;
use gpui_kit::{App, AppContext as _, Context, Entity, EventEmitter, Global, Subscription, Task};
use nimbo_config::LockPrefs;
use nimbo_core::AccountId;
use nimbo_platform::{SessionEvent, SessionWatcher, watch_session};

use super::policy;
use super::service::{
    BiometricKind, LockError, LockResult, LockService, LockStatus, Password, Progress, ProgressSink,
};
use crate::accounts::AccountsModel;
use crate::services::Services;
use crate::state::{Dialog, ShellState};
use crate::state_store::StateStore;
use crate::theme::EnvExt;

/// Where an account stands in the interface.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    /// The service has not answered yet. Nothing of the account is shown.
    Unknown,
    /// App Lock is off.
    Disabled,
    /// The lock screen is up.
    Locked,
    /// App Lock is on and the account is open.
    Unlocked,
}

/// Why the last unlock try did not work, as far as the user needs to know.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Failure {
    WrongPassword,
    RetryLater,
    BiometricCancelled,
    BiometricUnavailable,
    Other,
}

impl Failure {
    fn of(error: &LockError) -> Self {
        match error {
            LockError::WrongPassword { .. } => Self::WrongPassword,
            LockError::RetryLater { .. } => Self::RetryLater,
            LockError::BiometricCancelled => Self::BiometricCancelled,
            LockError::BiometricUnavailable => Self::BiometricUnavailable,
            LockError::Other(_) => Self::Other,
        }
    }
}

/// What the lock screen is doing about the last unlock try.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Attempt {
    Idle,
    /// A password is being checked.
    Checking,
    /// The system's biometric prompt is up.
    Prompting,
    Failed(Failure),
}

impl Attempt {
    /// Whether a check is under way.
    pub fn is_busy(self) -> bool {
        matches!(self, Self::Checking | Self::Prompting)
    }
}

/// A long operation on an account, which keeps its services closed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Work {
    /// Turning the lock on: the cache is being encrypted.
    Enabling,
    /// Turning the lock off: the cache is being decrypted.
    Disabling,
    /// Wiping the local data after a forgotten password.
    Resetting,
}

/// Everything the views need to know about one account.
#[derive(Debug, Clone)]
pub struct Entry {
    pub phase: Phase,
    /// The key is in memory, so the account's services may keep running while
    /// its lock screen is up (convenience mode).
    pub key_held: bool,
    /// Biometric unlock is set up and the machine can use it now.
    pub biometric_available: bool,
    /// Biometric unlock is set up for the account.
    pub biometric_enabled: bool,
    /// Wrong passwords in a row.
    pub failed_attempts: u32,
    /// The earliest moment the password may be tried again.
    pub retry_until: Option<Instant>,
    pub attempt: Attempt,
    pub work: Option<Work>,
    /// Progress of `work`, once the service reports it.
    pub progress: Option<Progress>,
    /// Changes every time the account becomes locked, so the lock screen
    /// starts fresh (empty field, biometric prompt) for each lock.
    pub serial: u64,
    /// Counts wrong passwords, so the shake plays once per mistake.
    pub shakes: u64,
}

impl Entry {
    fn new(phase: Phase) -> Self {
        Self {
            phase,
            key_held: false,
            biometric_available: false,
            biometric_enabled: false,
            failed_attempts: 0,
            retry_until: None,
            attempt: Attempt::Idle,
            work: None,
            progress: None,
            serial: 0,
            shakes: 0,
        }
    }

    /// Time left before the password may be tried again.
    pub fn wait_left(&self, now: Instant) -> Option<Duration> {
        self.retry_until
            .and_then(|until| until.checked_duration_since(now))
            .filter(|left| !left.is_zero())
    }
}

/// What the rest of the app reacts to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LockEvent {
    /// An account's gate or key changed: its services may need to open or close.
    Changed(AccountId),
    /// An account was locked.
    Locked(AccountId),
    /// An account's local data was wiped; it has to sign in again.
    Reset(AccountId),
}

/// The moment of the last input in the window, shared with the element that
/// watches for it. Cheap to update on every mouse move.
#[derive(Debug, Clone)]
pub struct Activity(Rc<Cell<Instant>>);

impl Activity {
    pub fn new() -> Self {
        Self(Rc::new(Cell::new(Instant::now())))
    }

    pub fn touch(&self) {
        self.0.set(Instant::now());
    }

    fn idle_for(&self, now: Instant) -> Duration {
        now.saturating_duration_since(self.0.get())
    }
}

impl Default for Activity {
    fn default() -> Self {
        Self::new()
    }
}

/// Called with the outcome of an operation started from a dialog.
pub type Done = Box<dyn FnOnce(Result<(), Failure>, &mut App)>;

pub struct LockModel {
    service: Option<Arc<dyn LockService>>,
    accounts: Entity<AccountsModel>,
    entries: HashMap<AccountId, Entry>,
    activity: Activity,
    /// The account that was on screen at the last change of the list.
    last_active: Option<AccountId>,
    /// Fires when the soonest idle limit is reached.
    idle_timer: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
    _session_events: Option<(SessionWatcher, Task<()>)>,
}

impl EventEmitter<LockEvent> for LockModel {}

#[derive(Debug)]
struct Handle(Entity<LockModel>);

impl Global for Handle {}

impl LockModel {
    /// Creates the model, registers it for the whole app and starts listening
    /// for session events. `service` is `None` when App Lock is not available.
    pub fn install(
        service: Option<Arc<dyn LockService>>,
        accounts: Entity<AccountsModel>,
        cx: &mut App,
    ) -> Entity<Self> {
        let model = cx.new(|cx| Self::new(service, accounts, cx));
        cx.set_global(Handle(model.clone()));
        model
    }

    /// The app-wide model. [`install`](Self::install) must have run.
    pub fn global(cx: &App) -> Entity<Self> {
        cx.global::<Handle>().0.clone()
    }

    fn new(
        service: Option<Arc<dyn LockService>>,
        accounts: Entity<AccountsModel>,
        cx: &mut Context<Self>,
    ) -> Self {
        let subscription = cx.observe(&accounts, |this, _, cx| this.accounts_changed(cx));
        let session_events = service.is_some().then(|| Self::watch_session(cx)).flatten();
        let mut model = Self {
            service,
            accounts,
            entries: HashMap::new(),
            activity: Activity::new(),
            last_active: None,
            idle_timer: None,
            _subscriptions: vec![subscription],
            _session_events: session_events,
        };
        model.accounts_changed(cx);
        model
    }

    /// Forwards the system's session events to the model, off the platform's
    /// thread.
    fn watch_session(cx: &mut Context<Self>) -> Option<(SessionWatcher, Task<()>)> {
        let (tx, mut rx) = mpsc::unbounded();
        let watcher = match watch_session(move |event| {
            // The receiver is gone when the app is quitting.
            let _ = tx.unbounded_send(event);
        }) {
            Ok(watcher) => watcher,
            Err(error) => {
                tracing::debug!(%error, "session events are not available");
                return None;
            }
        };
        let task = cx.spawn(async move |this, cx| {
            while let Some(event) = rx.next().await {
                if this
                    .update(cx, |this, cx| this.session_event(event, cx))
                    .is_err()
                {
                    break;
                }
            }
        });
        Some((watcher, task))
    }

    /// Whether App Lock can be used at all in this run.
    pub fn available(&self) -> bool {
        self.service.is_some()
    }

    /// The biometric check this machine offers.
    pub fn biometric_kind(&self) -> Option<BiometricKind> {
        self.service.as_ref()?.biometric_kind()
    }

    /// The clock the input probe feeds.
    pub fn activity(&self) -> Activity {
        self.activity.clone()
    }

    pub fn entry(&self, account: &AccountId) -> Option<&Entry> {
        self.entries.get(account)
    }

    pub fn phase(&self, account: &AccountId) -> Phase {
        self.entry(account)
            .map_or(Phase::Unknown, |entry| entry.phase)
    }

    /// Whether the account's content must stay hidden.
    pub fn hides(&self, account: &AccountId) -> bool {
        matches!(self.phase(account), Phase::Unknown | Phase::Locked)
    }

    pub fn is_locked(&self, account: &AccountId) -> bool {
        self.phase(account) == Phase::Locked
    }

    /// Whether the account has App Lock on, locked or not.
    pub fn is_enabled(&self, account: &AccountId) -> bool {
        matches!(self.phase(account), Phase::Locked | Phase::Unlocked)
    }

    /// Whether the account's services (cache, sync, transfers) may be running.
    pub fn allows_services(&self, account: &AccountId) -> bool {
        let Some(entry) = self.entry(account) else {
            return false;
        };
        entry.work.is_none()
            && match entry.phase {
                Phase::Unknown => false,
                Phase::Disabled | Phase::Unlocked => true,
                Phase::Locked => entry.key_held,
            }
    }

    /// Whether any signed-in account has App Lock on.
    pub fn any_enabled(&self) -> bool {
        self.entries.keys().any(|id| self.is_enabled(id))
    }

    /// The settings of `account`: the defaults with its own choices on top.
    pub fn settings(&self, account: &AccountId, cx: &App) -> nimbo_config::Lock {
        let prefs = StateStore::get(cx)
            .lock
            .get(account.as_str())
            .cloned()
            .unwrap_or_default();
        cx.env().config.lock.with_prefs(&prefs)
    }

    /// Changes the choices of `account` and applies them from now on.
    pub fn update_prefs(
        &mut self,
        account: &AccountId,
        change: impl FnOnce(&mut LockPrefs),
        cx: &mut Context<Self>,
    ) {
        let key = account.as_str().to_owned();
        StateStore::update(cx, |state| change(state.lock.entry(key).or_default()));
        self.schedule_idle(cx);
        cx.notify();
    }

    // ---- reacting to the account list ----

    fn accounts_changed(&mut self, cx: &mut Context<Self>) {
        let (ids, active) = {
            let accounts = self.accounts.read(cx);
            let ids: Vec<AccountId> = accounts.accounts().iter().map(|a| a.id.clone()).collect();
            (ids, accounts.active_id().cloned())
        };
        self.entries.retain(|id, _| ids.contains(id));
        for id in ids {
            if self.entries.contains_key(&id) {
                continue;
            }
            if self.service.is_some() {
                self.entries.insert(id.clone(), Entry::new(Phase::Unknown));
                self.load_status(id, cx);
            } else {
                self.entries.insert(id.clone(), Entry::new(Phase::Disabled));
                cx.emit(LockEvent::Changed(id));
            }
        }
        if active != self.last_active {
            if let Some(left) = self.last_active.take() {
                self.release_key(&left, cx);
            }
            self.last_active = active;
        }
        cx.notify();
    }

    /// An account that is locked in convenience mode only keeps its key while
    /// it is on screen; once the user leaves it, the key goes.
    fn release_key(&mut self, account: &AccountId, cx: &mut Context<Self>) {
        let Some(entry) = self.entries.get_mut(account) else {
            return;
        };
        if entry.phase != Phase::Locked || !entry.key_held {
            return;
        }
        entry.key_held = false;
        self.send_lock(account.clone(), true, cx);
    }

    fn load_status(&mut self, account: AccountId, cx: &mut Context<Self>) {
        let Some(service) = self.service.clone() else {
            return;
        };
        let id = account.clone();
        Self::run(
            cx,
            async move { service.status(&id).await },
            move |this, result, cx| {
                let status = result.unwrap_or_else(|error| {
                    // An account whose state cannot be read counts as locked: a
                    // wrong guess in the other direction would expose it.
                    tracing::warn!(%error, "could not read the lock status");
                    LockStatus::Locked {
                        biometric_available: false,
                        retry_after: None,
                        failed_attempts: 0,
                    }
                });
                this.apply_status(&account, status, cx);
            },
        );
    }

    fn apply_status(&mut self, account: &AccountId, status: LockStatus, cx: &mut Context<Self>) {
        let biometric_present = self.biometric_kind().is_some();
        let Some(entry) = self.entries.get_mut(account) else {
            return;
        };
        match status {
            LockStatus::Disabled => entry.phase = Phase::Disabled,
            LockStatus::Locked {
                biometric_available,
                retry_after,
                failed_attempts,
            } => {
                entry.phase = Phase::Locked;
                entry.key_held = false;
                entry.biometric_available = biometric_available && biometric_present;
                entry.biometric_enabled = biometric_available;
                entry.failed_attempts = failed_attempts;
                entry.retry_until = retry_after.map(|wait| Instant::now() + wait);
                entry.serial += 1;
            }
            LockStatus::Unlocked { biometric_enabled } => {
                entry.phase = Phase::Unlocked;
                entry.key_held = true;
                entry.biometric_enabled = biometric_enabled;
            }
        }
        cx.emit(LockEvent::Changed(account.clone()));
        self.schedule_idle(cx);
        cx.notify();
    }

    // ---- locking ----

    /// Locks the account on screen, or opens its security settings when it
    /// has no lock yet, which is where the user can switch it on.
    pub fn lock_now(&mut self, shell: &Entity<ShellState>, cx: &mut Context<Self>) {
        let Some(id) = self.accounts.read(cx).active_id().cloned() else {
            return;
        };
        match self.phase(&id) {
            Phase::Unlocked => {
                self.lock(&id, cx);
            }
            Phase::Disabled if self.available() => {
                shell.update(cx, |shell, cx| {
                    shell.show_dialog(Dialog::Security { account: id }, cx);
                });
            }
            Phase::Unknown | Phase::Disabled | Phase::Locked => {}
        }
    }

    /// Locks every account that has App Lock on and is open.
    pub fn lock_all(&mut self, cx: &mut Context<Self>) {
        let ids: Vec<AccountId> = self.entries.keys().cloned().collect();
        for id in ids {
            self.lock(&id, cx);
        }
    }

    /// Locks `account` if it has App Lock on and is open. Returns whether it
    /// locked.
    pub fn lock(&mut self, account: &AccountId, cx: &mut Context<Self>) -> bool {
        let configured_strict = self.settings(account, cx).strict;
        let on_screen = self.last_active.as_ref() == Some(account);
        let biometric_present = self.biometric_kind().is_some();
        let Some(entry) = self.entries.get_mut(account) else {
            return false;
        };
        if entry.phase != Phase::Unlocked || entry.work.is_some() {
            return false;
        }
        // Only the account on screen has services worth keeping alive.
        let strict = configured_strict || !on_screen;
        entry.phase = Phase::Locked;
        entry.key_held = !strict;
        entry.biometric_available = entry.biometric_enabled && biometric_present;
        entry.attempt = Attempt::Idle;
        entry.retry_until = None;
        entry.serial += 1;
        self.send_lock(account.clone(), strict, cx);
        cx.emit(LockEvent::Locked(account.clone()));
        cx.emit(LockEvent::Changed(account.clone()));
        cx.notify();
        true
    }

    fn send_lock(&mut self, account: AccountId, strict: bool, cx: &mut Context<Self>) {
        let Some(service) = self.service.clone() else {
            return;
        };
        Self::run(
            cx,
            async move { service.lock(&account, strict).await },
            |_, result, _| {
                if let Err(error) = result {
                    tracing::warn!(%error, "the lock backend could not lock the account");
                }
            },
        );
    }

    fn session_event(&mut self, event: SessionEvent, cx: &mut Context<Self>) {
        if matches!(event, SessionEvent::Locked | SessionEvent::Suspending) {
            self.lock_where(cx, |settings| settings.lock_on_os_lock);
        }
    }

    /// The window was minimized (or otherwise stopped being presented).
    pub fn window_hidden(&mut self, cx: &mut Context<Self>) {
        self.lock_where(cx, |settings| settings.lock_on_minimize);
    }

    fn lock_where(&mut self, cx: &mut Context<Self>, wanted: impl Fn(&nimbo_config::Lock) -> bool) {
        let ids: Vec<AccountId> = self
            .entries
            .iter()
            .filter(|(_, entry)| entry.phase == Phase::Unlocked)
            .map(|(id, _)| id.clone())
            .collect();
        for id in ids {
            if wanted(&self.settings(&id, cx)) {
                self.lock(&id, cx);
            }
        }
    }

    // ---- idle ----

    /// (Re)starts the timer for the soonest idle limit among open accounts.
    /// With nothing to time there is no timer.
    fn schedule_idle(&mut self, cx: &mut Context<Self>) {
        let idle_for = self.activity.idle_for(Instant::now());
        let next = self
            .entries
            .iter()
            .filter(|(_, entry)| entry.phase == Phase::Unlocked && entry.work.is_none())
            .map(|(id, _)| self.idle_limit(id, cx).saturating_sub(idle_for))
            .min();
        self.idle_timer = next.map(|wait| {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(wait).await;
                this.update(cx, |this, cx| this.idle_elapsed(cx)).ok();
            })
        });
    }

    fn idle_limit(&self, account: &AccountId, cx: &App) -> Duration {
        policy::idle_limit(self.settings(account, cx).idle_minutes)
    }

    fn idle_elapsed(&mut self, cx: &mut Context<Self>) {
        let idle_for = self.activity.idle_for(Instant::now());
        let due: Vec<AccountId> = self
            .entries
            .iter()
            .filter(|(_, entry)| entry.phase == Phase::Unlocked)
            .map(|(id, _)| id.clone())
            .filter(|id| idle_for >= self.idle_limit(id, cx))
            .collect();
        for id in due {
            self.lock(&id, cx);
        }
        self.schedule_idle(cx);
    }

    // ---- unlocking ----

    pub fn unlock_with_password(
        &mut self,
        account: AccountId,
        password: Password,
        cx: &mut Context<Self>,
    ) {
        let Some(service) = self.service.clone() else {
            return;
        };
        let Some(entry) = self.entries.get_mut(&account) else {
            return;
        };
        if entry.phase != Phase::Locked
            || entry.attempt.is_busy()
            || entry.wait_left(Instant::now()).is_some()
        {
            return;
        }
        entry.attempt = Attempt::Checking;
        cx.notify();
        let id = account.clone();
        Self::run(
            cx,
            async move { service.unlock_with_password(&id, &password).await },
            move |this, result, cx| this.unlock_finished(&account, result, cx),
        );
    }

    pub fn unlock_with_biometric(&mut self, account: AccountId, cx: &mut Context<Self>) {
        let Some(service) = self.service.clone() else {
            return;
        };
        let Some(entry) = self.entries.get_mut(&account) else {
            return;
        };
        if entry.phase != Phase::Locked || !entry.biometric_available || entry.attempt.is_busy() {
            return;
        }
        entry.attempt = Attempt::Prompting;
        cx.notify();
        let id = account.clone();
        Self::run(
            cx,
            async move { service.unlock_with_biometric(&id).await },
            move |this, result, cx| this.unlock_finished(&account, result, cx),
        );
    }

    fn unlock_finished(
        &mut self,
        account: &AccountId,
        result: LockResult<()>,
        cx: &mut Context<Self>,
    ) {
        let wipe_after = self.settings(account, cx).wipe_after_failures;
        let Some(entry) = self.entries.get_mut(account) else {
            return;
        };
        if entry.phase != Phase::Locked {
            return;
        }
        let mut wipe = false;
        match result {
            Ok(()) => {
                entry.phase = Phase::Unlocked;
                entry.key_held = true;
                entry.attempt = Attempt::Idle;
                entry.failed_attempts = 0;
                entry.retry_until = None;
                self.activity.touch();
                cx.emit(LockEvent::Changed(account.clone()));
                self.schedule_idle(cx);
            }
            Err(error) => {
                entry.attempt = Attempt::Failed(Failure::of(&error));
                match error {
                    LockError::WrongPassword {
                        failed_attempts,
                        retry_after,
                    } => {
                        entry.failed_attempts = failed_attempts;
                        entry.retry_until = retry_after.map(|wait| Instant::now() + wait);
                        entry.shakes += 1;
                        wipe = policy::reaches_wipe_limit(failed_attempts, wipe_after);
                    }
                    LockError::RetryLater { retry_after } => {
                        entry.retry_until = Some(Instant::now() + retry_after);
                    }
                    LockError::Other(reason) => {
                        tracing::warn!(%reason, "could not unlock the account");
                    }
                    LockError::BiometricCancelled | LockError::BiometricUnavailable => {}
                }
            }
        }
        cx.notify();
        if wipe {
            self.reset(account.clone(), cx);
        }
    }

    // ---- turning the lock on and off ----

    /// Turns App Lock on for `account`, encrypting its cache.
    pub fn enable(
        &mut self,
        account: AccountId,
        password: Password,
        use_biometric: bool,
        done: Done,
        cx: &mut Context<Self>,
    ) {
        let Some(service) = self.service.clone() else {
            return;
        };
        if !self.begin_work(&account, Work::Enabling, cx) {
            return;
        }
        let (sink, forward) = self.progress_channel(account.clone(), cx);
        let id = account.clone();
        Self::run(
            cx,
            async move { service.enable(&id, &password, use_biometric, sink).await },
            move |this, result, cx| {
                drop(forward);
                this.end_work(&account, cx);
                if result.is_ok() {
                    this.activity.touch();
                    this.set_phase(&account, Phase::Unlocked, use_biometric, cx);
                }
                Self::finish(result, done, cx);
            },
        );
    }

    /// Turns App Lock off for `account` after checking its password.
    pub fn disable(
        &mut self,
        account: AccountId,
        password: Password,
        done: Done,
        cx: &mut Context<Self>,
    ) {
        let Some(service) = self.service.clone() else {
            return;
        };
        if !self.begin_work(&account, Work::Disabling, cx) {
            return;
        }
        let (sink, forward) = self.progress_channel(account.clone(), cx);
        let id = account.clone();
        Self::run(
            cx,
            async move { service.disable(&id, &password, sink).await },
            move |this, result, cx| {
                drop(forward);
                this.end_work(&account, cx);
                if result.is_ok() {
                    this.set_phase(&account, Phase::Disabled, false, cx);
                }
                Self::finish(result, done, cx);
            },
        );
    }

    /// Changes the password of an open account.
    pub fn change_password(
        &mut self,
        account: AccountId,
        current: Password,
        new: Password,
        done: Done,
        cx: &mut Context<Self>,
    ) {
        let Some(service) = self.service.clone() else {
            return;
        };
        Self::run(
            cx,
            async move { service.change_password(&account, &current, &new).await },
            move |_, result, cx| Self::finish(result, done, cx),
        );
    }

    /// Turns biometric unlock on or off for an open account.
    pub fn set_biometric(
        &mut self,
        account: AccountId,
        enabled: bool,
        done: Done,
        cx: &mut Context<Self>,
    ) {
        let Some(service) = self.service.clone() else {
            return;
        };
        let id = account.clone();
        Self::run(
            cx,
            async move { service.set_biometric(&id, enabled).await },
            move |this, result, cx| {
                if result.is_ok()
                    && let Some(entry) = this.entries.get_mut(&account)
                {
                    entry.biometric_enabled = enabled;
                    cx.notify();
                }
                Self::finish(result, done, cx);
            },
        );
    }

    /// The way out of a forgotten password: wipes the account's local data.
    /// The session then signs the account out.
    pub fn reset(&mut self, account: AccountId, cx: &mut Context<Self>) {
        let Some(service) = self.service.clone() else {
            return;
        };
        if !self.begin_work(&account, Work::Resetting, cx) {
            return;
        }
        let id = account.clone();
        Self::run(
            cx,
            async move { service.reset(&id).await },
            move |this, result, cx| {
                this.end_work(&account, cx);
                match result {
                    Ok(()) => {
                        this.set_phase(&account, Phase::Disabled, false, cx);
                        cx.emit(LockEvent::Reset(account));
                    }
                    Err(error) => {
                        tracing::warn!(%error, "could not wipe the local data");
                        if let Some(entry) = this.entries.get_mut(&account) {
                            entry.attempt = Attempt::Failed(Failure::Other);
                        }
                    }
                }
                cx.notify();
            },
        );
    }

    /// Marks `account` as busy, which closes its services. Refused while
    /// another operation runs.
    fn begin_work(&mut self, account: &AccountId, work: Work, cx: &mut Context<Self>) -> bool {
        let Some(entry) = self.entries.get_mut(account) else {
            return false;
        };
        if entry.work.is_some() {
            return false;
        }
        entry.work = Some(work);
        entry.progress = None;
        cx.emit(LockEvent::Changed(account.clone()));
        cx.notify();
        true
    }

    fn end_work(&mut self, account: &AccountId, cx: &mut Context<Self>) {
        if let Some(entry) = self.entries.get_mut(account) {
            entry.work = None;
            entry.progress = None;
        }
        cx.emit(LockEvent::Changed(account.clone()));
        cx.notify();
    }

    fn set_phase(
        &mut self,
        account: &AccountId,
        phase: Phase,
        biometric_enabled: bool,
        cx: &mut Context<Self>,
    ) {
        if let Some(entry) = self.entries.get_mut(account) {
            entry.phase = phase;
            entry.key_held = phase == Phase::Unlocked;
            entry.biometric_enabled = biometric_enabled;
            entry.attempt = Attempt::Idle;
            entry.failed_attempts = 0;
            entry.retry_until = None;
        }
        self.schedule_idle(cx);
        cx.notify();
    }

    /// A sink for the service's progress and the task that carries it to the
    /// model. Dropping the task stops the forwarding.
    fn progress_channel(
        &self,
        account: AccountId,
        cx: &mut Context<Self>,
    ) -> (ProgressSink, Task<()>) {
        let (tx, mut rx) = mpsc::unbounded();
        let sink: ProgressSink = Arc::new(move |progress| {
            // The receiver is gone once the operation is over.
            let _ = tx.unbounded_send(progress);
        });
        let task = cx.spawn(async move |this, cx| {
            while let Some(progress) = rx.next().await {
                let updated = this.update(cx, |this, cx| {
                    if let Some(entry) = this.entries.get_mut(&account) {
                        entry.progress = Some(progress);
                        cx.notify();
                    }
                });
                if updated.is_err() {
                    break;
                }
            }
        });
        (sink, task)
    }

    fn finish(result: LockResult<()>, done: Done, cx: &mut Context<Self>) {
        let outcome = result.map_err(|error| {
            if let LockError::Other(reason) = &error {
                tracing::warn!(%reason, "a lock operation failed");
            }
            Failure::of(&error)
        });
        done(outcome, cx);
    }

    /// Runs `work` on the services runtime and hands its result to `then` on
    /// the UI side.
    fn run<T: Send + 'static>(
        cx: &mut Context<Self>,
        work: impl Future<Output = LockResult<T>> + Send + 'static,
        then: impl FnOnce(&mut Self, LockResult<T>, &mut Context<Self>) + 'static,
    ) {
        let result = cx.global::<Services>().spawn(work);
        cx.spawn(async move |this, cx| {
            let Ok(result) = result.await else { return };
            this.update(cx, |this, cx| then(this, result, cx)).ok();
        })
        .detach();
    }

    /// The progress of `account`'s current operation, 0 to 1.
    pub fn progress_fraction(&self, account: &AccountId) -> f32 {
        self.entry(account)
            .and_then(|entry| entry.progress)
            .map_or(0.0, Progress::fraction)
    }
}
