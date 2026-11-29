//! Cancellation scopes: the part of a task that `Task.timeout` or
//! `Task.deadline` bounds (`docs/specification/time-and-outcomes.md`,
//! "Timeouts and deadlines").
//!
//! A scope runs in its task, not in a child task. Each task keeps a stack of
//! the scopes it is inside, innermost last, and every child task records the
//! innermost scope it was started in.
//!
//! When a scope's deadline timer fires, the scope is *fired*:
//! - every live child started in it or in a scope nested in it is cancelled;
//! - if the task is parked on an operation that can be withdrawn (a sleep, a
//!   task result, a channel send or receive, a process receive), the operation
//!   is withdrawn as if it had never been issued, and the task resumes with a
//!   cancellation that is *delivered* for the outermost fired scope;
//! - otherwise the cancellation waits for the task's next cancellation point,
//!   a request in [`is_cancellation_point`], which is answered with the
//!   cancellation instead of being served. A channel operation whose value
//!   already linearized is still collected first, so no value is lost.
//!
//! The task unwinds to the scope boundary, which issues `REQUEST_SCOPE_EXIT`.
//! The reply says whether this scope's cancellation was the one delivered; only
//! then does the boundary convert the cancellation into `Timeout.TimedOut`.
//! Task cancellation, an enclosing scope's cancellation, and process shutdown
//! are never delivered for an inner scope, so they pass through it unchanged.
//!
//! A cancelled scope exit also aborts the exclusive channel capabilities the
//! task gained inside the scope: the operation's values are discarded, and
//! without mutation they were the only way to reach them.
//!
//! `Resource.scoped` (`std/resource.chimi`) puts a resource entry on the same
//! stack: `REQUEST_RESOURCE_ENTER` before acquire, which pushes it *masked*;
//! `REQUEST_RESOURCE_USE` after acquire succeeds, which unmasks it;
//! `REQUEST_RESOURCE_RELEASE` before release, which masks it again; and
//! `REQUEST_RESOURCE_EXIT` after release. Only scopes above the innermost
//! masked entry are deliverable, so a scope that fires during a release waits
//! until it returns, and a timeout written inside it still works. An acquire
//! is masked too, except while it waits: a cancellation can end the wait,
//! when nothing is acquired yet, but not land after the wait ends, when the
//! acquire may hold what it waited for. One held off that way is delivered
//! when use begins, and release then runs. Children started while
//! masked are tagged with the masked entry, so a firing outer scope leaves
//! them alone.
//!
//! Cancelling a task that holds a resource (`Task.cancel`, its parent ending,
//! a child's defect) fires a *root* scope beneath every other entry instead of
//! tearing the fiber down: the cancellation is delivered like a timeout's, at
//! the next cancellation point outside every release, and the task ends with
//! the recorded outcome once its fiber finishes ([`Scheduler::cancel_task`]).
//! Children started outside every entry stay alive until then, because a
//! release may still use them (the task that serves a pool, a log writer);
//! the task's terminal cancels them.
//!
//! A forced end (`begin_terminal` from a forced path, a forced process body)
//! resumes the fiber with [`ResumeContext::terminal`] set, which tells the
//! boundary to issue no request: a terminal fiber must finish without parking,
//! and releases it has not started do not run.

use super::clock::{Instant, TimerTarget};
use super::{
    ClockEvent, ClockEventKind, IncarnationId, RequestHeader, Scheduler, TaskEventKind, TaskId, TaskOutcome,
    TaskPhase, cause,
};
use crate::ChimiFiberCommand;
use std::cell::{Cell, RefCell};
use std::ffi::{CStr, CString, c_char};

/// Identity of one cancellation scope, unique within the scheduler.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct ScopeId(u64);

impl ScopeId {
    pub fn get(self) -> u64 {
        self.0
    }

    pub(crate) const fn from_raw(raw: u64) -> Self {
        Self(raw)
    }
}

/// One entry of a task's scope stack.
#[derive(Clone, Copy, Debug)]
pub(super) struct Scope {
    pub(super) id: ScopeId,
    pub(super) kind: ScopeKind,
    /// The channel registry's arrival stamp when the entry was pushed.
    pub(super) entered_at: u64,
    pub(super) deadline: Instant,
    pub(super) state: ScopeState,
}

/// Where a scope entry is in its life. It only moves forward: armed, then
/// possibly draining, then fired, then delivered. A root entry is fired as
/// soon as it is pushed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum ScopeState {
    /// Not cancelled. `timer` is the deadline timer while one is armed.
    Armed { timer: Option<super::TimerId> },
    /// `REQUEST_SCOPE_CANCEL` cancelled the scope's children but not the
    /// task, whose operation already ended; leaving waits for them to drain,
    /// as after firing. The deadline timer may still fire it.
    Draining { timer: Option<super::TimerId> },
    /// Cancelled; the cancellation waits for the task's next cancellation
    /// point.
    Fired,
    /// The task was resumed with this scope's cancellation.
    Delivered,
}

impl ScopeState {
    /// The armed deadline timer, which only an entry not yet fired has.
    pub(super) const fn timer(self) -> Option<super::TimerId> {
        match self {
            Self::Armed { timer } | Self::Draining { timer } => timer,
            Self::Fired | Self::Delivered => None,
        }
    }

    /// The deadline timer has fired or gone.
    fn disarm(&mut self) {
        match self {
            Self::Armed { timer } | Self::Draining { timer } => *timer = None,
            Self::Fired | Self::Delivered => {}
        }
    }

    const fn fired(self) -> bool {
        matches!(self, Self::Fired | Self::Delivered)
    }

    /// Fired or draining: leaving waits for the scope's children to drain.
    const fn waits_for_children(self) -> bool {
        !matches!(self, Self::Armed { .. })
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum ScopeKind {
    /// `Task.timeout` or `Task.deadline`, with a deadline timer.
    Timeout,
    /// A `Resource.scoped` call, with how far it holds off cancellation.
    Resource { mask: Mask },
    /// The task's own cancellation while it holds a resource; always fired,
    /// always the bottom entry.
    Root,
}

/// How far a `Resource.scoped` entry holds off the cancellation of the
/// scopes beneath it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Mask {
    /// `use` runs: nothing is held off.
    Open,
    /// `acquire` runs: held off except while it waits (a park a firing scope
    /// can withdraw), since nothing is acquired until the wait ends.
    Acquiring,
    /// `release` runs: held off entirely.
    Releasing,
}

impl Scope {
    /// True for a resource entry that is acquiring or releasing: a firing
    /// scope beneath it leaves the children started above it alone.
    fn is_mask(&self) -> bool {
        matches!(
            self.kind,
            ScopeKind::Resource {
                mask: Mask::Acquiring | Mask::Releasing
            }
        )
    }

    /// True when this entry holds off the scopes beneath it; `waiting` is
    /// whether the task is at a wait.
    fn holds_off(&self, waiting: bool) -> bool {
        match self.kind {
            ScopeKind::Resource { mask: Mask::Releasing } => true,
            ScopeKind::Resource { mask: Mask::Acquiring } => !waiting,
            _ => false,
        }
    }
}

/// What `REQUEST_SCOPE_EXIT` answers.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ScopeExit {
    /// Children cancelled by the scope are still draining.
    Pending,
    /// The scope is gone; `delivered` says whether its own cancellation is the
    /// one unwinding the task.
    Exited { delivered: bool },
    /// The task is not inside that scope.
    Unknown,
}

/// Why a task or one of its scopes was cancelled (time-and-outcomes.md,
/// "Defects, cancellation, and traces"). The runtime reads it after a
/// cancelled resume ([`chimi_fiber_cancel_reason`]) and names it in the
/// cancellation's cause. The discriminants are that call's codes; 0 is none.
#[repr(u32)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CancelReason {
    /// `Task.cancel` by the task's owner.
    Requested = 1,
    /// `Task.all` or `Task.race` decided its outcome and cancelled the rest.
    Decided = 2,
    /// The deadline of a `Task.timeout` or `Task.deadline` scope passed.
    Timeout = 3,
    /// The owner is ending, or left the scope the task was started in.
    OwnerUnwound = 4,
    /// A supervisor or a signal is shutting the task down.
    Shutdown = 5,
}

/// What a cancelled resume tells the fiber about its cancellation.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) struct CancelInfo {
    pub(super) reason: Option<CancelReason>,
    /// The result word of the child whose cancellation this one continues,
    /// or 0: a parent waiting on a child that ended cancelled is cancelled
    /// with the child's cancellation, frames and all. The word stays the
    /// child's ([`Scheduler::release_task`] clears it here first).
    pub(super) inherited: i64,
}

thread_local! {
    static RESUME_TERMINAL: Cell<bool> = const { Cell::new(false) };
    static RESUME_CANCEL: Cell<CancelInfo> = const { Cell::new(CancelInfo { reason: None, inherited: 0 }) };
    static RESUME_SCOPE_PENDING: Cell<bool> = const { Cell::new(false) };
    static RESUME_POLLS: Cell<bool> = const { Cell::new(false) };
    static RESUME_INCARNATION: Cell<u64> = const { Cell::new(0) };
    /// The defect message the running process body reported before its
    /// entry returned (`chimi_fiber_report_defect`); the resume's own
    /// carrier takes it when the entry's result arrives.
    static DEFECT_MESSAGE: RefCell<Option<CString>> = const { RefCell::new(None) };
}

/// What the fiber about to resume may read about its own cancellation state.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct ResumeContext {
    /// The cancellation ends the whole task (`begin_terminal`, or a forced
    /// process body): unwind without any request that can park.
    pub(super) terminal: bool,
    /// A fired scope waits for the task's next cancellation point.
    pub(super) scope_pending: bool,
    /// Loop passes must poll the scheduler for scope deadlines.
    pub(super) polls: bool,
    /// The process incarnation the task runs, when it runs one.
    pub(super) incarnation: Option<IncarnationId>,
    /// Why the task is cancelled, on a resume with the Cancel command.
    pub(super) cancel: CancelInfo,
}

impl ResumeContext {
    /// A task-level cancellation, for `cancel`, of a task running
    /// `incarnation`, if any.
    pub(super) fn terminal(incarnation: Option<IncarnationId>, cancel: CancelInfo) -> Self {
        Self {
            terminal: true,
            scope_pending: false,
            polls: false,
            incarnation,
            cancel,
        }
    }
}

/// Records `context` for the fiber about to resume. Every resume sets it.
pub(super) fn set_resume_context(context: ResumeContext) {
    RESUME_TERMINAL.with(|cell| cell.set(context.terminal));
    RESUME_SCOPE_PENDING.with(|cell| cell.set(context.scope_pending));
    RESUME_POLLS.with(|cell| cell.set(context.polls));
    RESUME_INCARNATION.with(|cell| cell.set(context.incarnation.map_or(0, IncarnationId::get)));
    RESUME_CANCEL.with(|cell| cell.set(context.cancel));
    DEFECT_MESSAGE.with(|cell| cell.borrow_mut().take());
}

/// The defect message the fiber that just returned on this thread reported,
/// if it reported one.
pub(super) fn take_defect_message() -> Option<CString> {
    DEFECT_MESSAGE.with(|cell| cell.borrow_mut().take())
}

#[unsafe(no_mangle)]
/// Reports why the running process body defected, just before its entry
/// returns a defect: the scheduler keeps the message with the incarnation
/// and hands it to the defect report. Ignored outside a process body and in
/// a fiber resumed with a task-level cancellation, whose end the scheduler
/// has decided.
/// `message` is copied; NULL reads as "defect". Never parks.
///
/// # Safety
/// `message` is NULL or a NUL-terminated string readable for the call.
pub unsafe extern "C" fn chimi_fiber_report_defect(message: *const c_char) {
    if RESUME_TERMINAL.with(Cell::get) || RESUME_INCARNATION.with(Cell::get) == 0 {
        return;
    }
    let copy = if message.is_null() {
        CString::from(c"defect")
    } else {
        // SAFETY: the caller passes a NUL-terminated string.
        unsafe { CStr::from_ptr(message) }.to_owned()
    };
    DEFECT_MESSAGE.with(|cell| *cell.borrow_mut() = Some(copy));
}

#[unsafe(no_mangle)]
/// The process incarnation the running fiber's task runs, or 0 when the task
/// is not a process body. It reads no scheduler state and cannot park, so a
/// traced body can name itself without a request a cancellation could answer.
pub extern "C" fn chimi_fiber_current_incarnation() -> u64 {
    RESUME_INCARNATION.with(Cell::get)
}

#[unsafe(no_mangle)]
/// 1 when the running fiber's latest resume was a task-level cancellation:
/// the fiber must unwind without issuing any request that can park.
pub extern "C" fn chimi_fiber_cancel_is_terminal() -> u32 {
    u32::from(RESUME_TERMINAL.with(Cell::get))
}

#[unsafe(no_mangle)]
/// Why the running fiber's latest resume cancelled it: a [`CancelReason`]
/// code, or 0 when that resume was no cancellation or its reason is
/// unknown. `*inherited` (when not null) gets the result word of the child
/// whose cancellation this one continues, or 0. Reads only resume state.
///
/// # Safety
/// `inherited` is null or writable.
pub unsafe extern "C" fn chimi_fiber_cancel_reason(inherited: *mut i64) -> u32 {
    let cancel = RESUME_CANCEL.with(Cell::get);
    if !inherited.is_null() {
        // SAFETY: the caller's contract.
        unsafe { inherited.write(cancel.inherited) };
    }
    cancel.reason.map_or(0, |reason| reason as u32)
}

#[unsafe(no_mangle)]
/// 1 when a fired scope of the running task waits for its next cancellation
/// point. Loop passes check it and then issue `CHIMI_REQUEST_SCOPE_CHECK`.
pub extern "C" fn chimi_fiber_scope_cancel_pending() -> u32 {
    u32::from(RESUME_SCOPE_PENDING.with(Cell::get))
}

#[unsafe(no_mangle)]
/// 1 when the running task is inside a timeout scope under the real clock.
/// A fiber that never parks never lets the scheduler fire timers, so its loop
/// passes issue `CHIMI_REQUEST_SCOPE_CHECK` now and then, and every request
/// first fires the task's due scope deadlines. Under the virtual clock
/// computation takes no time, so this is always 0.
pub extern "C" fn chimi_fiber_scope_polls() -> u32 {
    u32::from(RESUME_POLLS.with(Cell::get))
}

/// Requests a pending scope cancellation answers instead of serving.
pub(super) fn is_cancellation_point(kind: u32) -> bool {
    matches!(
        kind,
        super::REQUEST_TIMER_NOW
            | super::REQUEST_TIMER_SLEEP_UNTIL
            | super::REQUEST_TASK_START
            | super::REQUEST_TASK_RESULT
            | super::REQUEST_CHANNEL_SEND
            | super::REQUEST_CHANNEL_RECEIVE
            | super::REQUEST_PROCESS_RECEIVE
            | super::REQUEST_SELECT
            | super::REQUEST_IO_WAIT
            | super::REQUEST_SIGNAL_WAIT
            | super::REQUEST_CHILD_WAIT
            | super::REQUEST_SCOPE_ENTER
            | super::REQUEST_SCOPE_CHECK
            | super::REQUEST_TASK_ANY
    )
}

/// The request kind of a bare park, which issued no request.
const BARE_PARK: u32 = 0;

/// Parks a firing scope withdraws: they block on something that can be
/// removed without side effects, as a bare park does.
fn is_withdrawable(kind: u32) -> bool {
    matches!(
        kind,
        BARE_PARK | super::REQUEST_TIMER_SLEEP_UNTIL
            | super::REQUEST_TASK_RESULT
            | super::REQUEST_CHANNEL_SEND
            | super::REQUEST_CHANNEL_RECEIVE
            | super::REQUEST_PROCESS_RECEIVE
            | super::REQUEST_TASK_ANY
            | super::REQUEST_SELECT
            | super::REQUEST_IO_WAIT
            | super::REQUEST_SIGNAL_WAIT
            | super::REQUEST_CHILD_WAIT
    )
}

impl Scheduler {
    fn push_entry(
        &mut self,
        task: TaskId,
        kind: ScopeKind,
        deadline: Instant,
    ) -> ScopeId {
        self.next_scope += 1;
        let id = ScopeId(self.next_scope);
        let entered_at = self.channels.tick();
        self.tasks
            .get_mut(&task)
            .expect("a task entering a scope is live")
            .scopes
            .push(Scope {
                id,
                kind,
                entered_at,
                deadline,
                state: ScopeState::Armed { timer: None },
            });
        id
    }

    /// Pushes a scope onto `task`'s stack, with a deadline timer unless
    /// `deadline` is [`Instant::NEVER`] (`Test.capture_defect`'s scope, which
    /// is never cancelled on its own).
    pub(super) fn enter_scope(&mut self, task: TaskId, deadline: Instant) -> ScopeId {
        let id = self.push_entry(task, ScopeKind::Timeout, deadline);
        if deadline == Instant::NEVER {
            return id;
        }
        let timer = self.insert_timer(deadline, TimerTarget::ScopeDeadline(task, id));
        self.emit_timer(ClockEventKind::TimerStarted, Some(task), deadline);
        let record = self.tasks.get_mut(&task).expect("task inside the scope");
        record.scopes.last_mut().expect("pushed entry").state = ScopeState::Armed { timer: Some(timer) };
        id
    }

    /// Pushes a masked resource entry: `Resource.scoped` is about to acquire,
    /// and a cancellation must not land between acquire succeeding and the
    /// entry owning what it returned.
    pub(super) fn enter_resource(&mut self, task: TaskId) -> ScopeId {
        let now = self.clock.now();
        self.push_entry(
            task,
            ScopeKind::Resource {
                mask: Mask::Acquiring,
            },
            now,
        )
    }

    /// Unmasks the resource entry `scope`: acquire returned and use begins.
    /// Entries above it are stale and go. Returns `None` when the task holds
    /// no such entry, and otherwise whether a cancellation the acquire held
    /// off is now delivered, in which case use does not run.
    pub(super) fn use_resource(&mut self, task: TaskId, scope: ScopeId) -> Option<bool> {
        let index = self.entry_index(task, scope, true)?;
        self.pop_entries(task, index + 1);
        let record = self.tasks.get_mut(&task).expect("live task");
        record.scopes[index].kind = ScopeKind::Resource { mask: Mask::Open };
        if let Some(deliverable) = Self::deliverable_in(&record.scopes, false) {
            record.scopes[deliverable].state = ScopeState::Delivered;
            return Some(true);
        }
        Some(false)
    }

    /// Masks the resource entry `scope`: its release begins. Entries above it
    /// are stale (unwinding a forced end skipped their exits) and go.
    pub(super) fn mask_resource(&mut self, task: TaskId, scope: ScopeId) -> bool {
        let Some(index) = self.entry_index(task, scope, true) else {
            return false;
        };
        self.pop_entries(task, index + 1);
        self.tasks.get_mut(&task).expect("live task").scopes[index].kind =
            ScopeKind::Resource {
                mask: Mask::Releasing,
            };
        true
    }

    /// Leaves the resource entry `scope`. Returns `None` when the task holds no
    /// such entry, and otherwise whether a cancellation it held off is now
    /// delivered.
    pub(super) fn exit_resource(&mut self, task: TaskId, scope: ScopeId) -> Option<bool> {
        let index = self.entry_index(task, scope, true)?;
        self.pop_entries(task, index);
        if self.deliverable_scope(task, false).is_some() {
            let record = self.tasks.get_mut(&task).expect("live task");
            let index = Self::deliverable_in(&record.scopes, false).expect("checked");
            record.scopes[index].state = ScopeState::Delivered;
            return Some(true);
        }
        Some(false)
    }

    fn entry_index(&self, task: TaskId, scope: ScopeId, resource: bool) -> Option<usize> {
        let scopes = &self.tasks.get(&task)?.scopes;
        let index = scopes.iter().position(|entry| entry.id == scope)?;
        let is_resource = matches!(scopes[index].kind, ScopeKind::Resource { .. });
        (is_resource == resource).then_some(index)
    }

    /// Removes the entries from `index` up, cancels their timers, and moves
    /// the children started in them to the entry below. A child moved under a
    /// scope that has fired is cancelled, as the firing would have done had
    /// it started there.
    fn pop_entries(&mut self, task: TaskId, index: usize) {
        let record = self.tasks.get_mut(&task).expect("live task");
        if index >= record.scopes.len() {
            return;
        }
        let removed: Vec<Scope> = record.scopes.drain(index..).collect();
        let below = record.scopes.last().map(|entry| entry.id);
        let below_fired = Self::fired_unmasked(&record.scopes);
        for entry in &removed {
            if let Some(timer) = entry.state.timer() {
                self.cancel_timer(timer);
            }
        }
        let leaving: Vec<ScopeId> = removed.iter().map(|entry| entry.id).collect();
        // A root moved under a fired scope is stopped when the task leaves
        // that scope (`exit_scope`).
        self.move_scope_roots(task, &leaving, below);
        let children = self.scope_children(task, &leaving);
        for child in children {
            self.tasks
                .get_mut(&child)
                .expect("live child")
                .started_in_scope = below;
            if below_fired {
                self.cancel_task_for(child, CancelReason::OwnerUnwound);
            }
        }
    }

    /// True when a fired entry lies at or below the top of `scopes` with no
    /// masked entry in between: a child started at the top would be cancelled.
    fn fired_unmasked(scopes: &[Scope]) -> bool {
        for entry in scopes.iter().rev() {
            if entry.state.fired() {
                return true;
            }
            if entry.is_mask() {
                return false;
            }
        }
        false
    }

    /// Leaves `scope` and every scope nested in it that unwinding skipped.
    /// When `cancelled`, the operation's values are being discarded, so the
    /// capabilities the task gained inside the scope are aborted.
    pub(super) fn exit_scope(
        &mut self,
        task: TaskId,
        scope: ScopeId,
        cancelled: bool,
    ) -> ScopeExit {
        if !self.tasks.contains_key(&task) {
            return ScopeExit::Unknown;
        }
        let Some(index) = self.entry_index(task, scope, false) else {
            return ScopeExit::Unknown;
        };
        let record = &self.tasks[&task];
        let leaving: Vec<ScopeId> = record.scopes[index..]
            .iter()
            .map(|entry| entry.id)
            .collect();
        let fired = record.scopes[index..]
            .iter()
            .any(|entry| entry.state.waits_for_children());
        if fired {
            // The scope's children drain first: their releases, like the
            // task's own, may still use its roots. Then the roots started in
            // the fired scope, or moved down to it from the entries above
            // it, are stopped, and the exit waits until they have retired
            // (CHI-237). A stop can retire a root at once, so that wait is
            // decided after it.
            if !self.scope_children(task, &leaving).is_empty() {
                return ScopeExit::Pending;
            }
            let roots = self.scope_roots(task, &leaving);
            self.stop_roots(roots);
            if !self.scope_roots(task, &leaving).is_empty() {
                return ScopeExit::Pending;
            }
        }
        let entry = self.tasks[&task].scopes[index];
        self.pop_entries(task, index);
        if cancelled {
            let transition = self.channels.abort_arrivals(task, entry.entered_at);
            self.apply_channel_transition(transition);
        }
        ScopeExit::Exited {
            delivered: entry.state == ScopeState::Delivered,
        }
    }

    /// The scope deadline timer for `scope` of `task` fired.
    /// `withdraw` is false when `task` is issuing a request right now: that
    /// request has parked nothing yet and meets the gate instead.
    pub(super) fn fire_scope(&mut self, task: TaskId, scope: ScopeId, withdraw: bool) {
        let Some(record) = self.tasks.get(&task) else {
            return;
        };
        let live = record.phase.is_live();
        // A forced incarnation keeps shutdown's own cancellation; a draining
        // one still times out.
        let stopping = self.is_forced(task);
        let record = self.tasks.get_mut(&task).expect("live task");
        let Some(index) = record.scopes.iter().position(|entry| entry.id == scope) else {
            return;
        };
        let entry = &mut record.scopes[index];
        // The timer has fired either way; a stopping task keeps shutdown's
        // own cancellation.
        entry.state.disarm();
        if !live || stopping || entry.state.fired() {
            return;
        }
        let now = self.clock.now();
        self.emit_clock(ClockEvent {
            sequence: 0,
            kind: ClockEventKind::ScopeFired,
            task: Some(task),
            time: now,
            request_kind: 0,
        });
        self.fire_entry(task, index, withdraw);
    }

    /// Marks entry `index` fired, withdraws a withdrawable park when the
    /// cancellation can be delivered now, and cancels the children of the
    /// entry and of the entries above it up to the first masked one.
    fn fire_entry(&mut self, task: TaskId, index: usize, withdraw: bool) {
        let record = self.tasks.get_mut(&task).expect("live task");
        record.scopes[index].state = ScopeState::Fired;
        let end = record.scopes[index + 1..]
            .iter()
            .position(Scope::is_mask)
            .map_or(record.scopes.len(), |offset| index + 1 + offset);
        let nested: Vec<ScopeId> = record.scopes[index..end]
            .iter()
            .map(|entry| entry.id)
            .collect();
        // Withdraw the park first: a parent waiting on a child of this scope
        // must not be cancelled by that child's terminal below.
        if withdraw
            && self.tasks[&task].phase == TaskPhase::Parked
            && is_withdrawable(self.parked_kind(task))
            && self.deliverable_scope(task, self.parked_kind(task) != BARE_PARK).is_some()
        {
            let waiting = self.parked_kind(task) != BARE_PARK;
            self.disarm_wake_sources(task);
            self.deliver_scope_cancel(task, waiting);
        }
        let children: Vec<TaskId> = self.tasks[&task]
            .children
            .iter()
            .copied()
            .filter(|child| {
                let started_in = self
                    .tasks
                    .get(child)
                    .and_then(|record| record.started_in_scope);
                match started_in {
                    Some(scope) => nested.contains(&scope),
                    // A child started outside every entry outlives the
                    // releases, which may still use it (a pool task, a log
                    // writer); the task's terminal cancels it.
                    None => false,
                }
            })
            .collect();
        for child in children {
            if self.tasks.get(&child).is_some_and(|record| {
                record.phase.is_live()
            }) {
                self.cancel_task_for(child, CancelReason::OwnerUnwound);
            }
        }
        // Root supervisors started in these scopes are stopped when the
        // task leaves the fired scope (`exit_scope`), after its releases
        // ran, not here: until the cancellation reaches a cancellation point
        // the task keeps running and may still use them (CHI-237).
    }

    /// Cancels `task` for `reason` (see [`Self::cancel_task`]).
    pub(super) fn cancel_task_for(&mut self, task: TaskId, reason: CancelReason) {
        self.note_cancel(
            task,
            CancelInfo {
                reason: Some(reason),
                inherited: 0,
            },
        );
        self.cancel_task(task, TaskOutcome::Cancelled);
    }

    /// Records why `task` is being cancelled, unless a reason is already
    /// recorded: the first one stands, as the first cancellation does.
    pub(super) fn note_cancel(&mut self, task: TaskId, cancel: CancelInfo) {
        if let Some(record) = self.tasks.get_mut(&task)
            && record.phase.is_live()
            && record.cancel.reason.is_none()
            && record.cancel.inherited == 0
        {
            record.cancel = cancel;
        }
    }

    /// What a resume with `command` tells `task` about its cancellation: a
    /// delivered timeout scope's, or else the task's own.
    pub(super) fn resume_cancel(&self, task: TaskId, command: ChimiFiberCommand) -> CancelInfo {
        if command != ChimiFiberCommand::Cancel {
            return CancelInfo::default();
        }
        let record = &self.tasks[&task];
        let delivered = record.scopes.iter().rev().find(|entry| entry.state == ScopeState::Delivered);
        match delivered {
            Some(entry) if entry.kind == ScopeKind::Timeout => CancelInfo {
                reason: Some(CancelReason::Timeout),
                inherited: 0,
            },
            _ => record.cancel,
        }
    }

    /// Cancels `task` with `outcome`. A task that holds a `Resource.scoped`
    /// entry keeps running: a root scope fires beneath its other entries, its
    /// releases run, and it ends with `outcome` once its fiber finishes
    /// ([`Self::begin_terminal`]). A process body under shutdown is already
    /// being cancelled by shutdown, so it only records a defect. Any other
    /// task, and every task while a forced end is under way (`forcing`), ends
    /// now.
    pub(super) fn cancel_task(&mut self, task: TaskId, outcome: TaskOutcome) {
        let Some(record) = self.tasks.get_mut(&task) else {
            return;
        };
        if !record.phase.is_live() {
            return;
        }
        if let Some(recorded) = record.terminating.as_mut() {
            if outcome.is_defect() && !recorded.is_defect() {
                *recorded = outcome;
            }
            if self.forcing > 0 {
                self.begin_terminal(task, outcome, false);
            }
            return;
        }
        let holds_resource = record
            .scopes
            .iter()
            .any(|entry| matches!(entry.kind, ScopeKind::Resource { .. }));
        let process = record.process.is_some();
        let no_fiber = record.fiber.is_none();
        let stopping = process && self.is_stopping(task);
        if self.forcing == 0 && stopping && !self.is_forced(task) && holds_resource {
            // A draining body keeps running its releases until its own end
            // or its deadline (`Scheduler::begin_shutdown`); a defect only
            // decides how it ends.
            if outcome.is_defect() {
                self.absorbs_child_defect(task);
            }
            return;
        }
        if self.forcing > 0 || no_fiber || !holds_resource || stopping {
            self.begin_terminal(task, outcome, false);
            return;
        }
        self.tasks.get_mut(&task).expect("live task").terminating = Some(outcome);
        self.next_scope += 1;
        let id = ScopeId(self.next_scope);
        let entered_at = self.channels.tick();
        let now = self.clock.now();
        let record = self.tasks.get_mut(&task).expect("live task");
        record.scopes.insert(
            0,
            Scope {
                id,
                kind: ScopeKind::Root,
                entered_at,
                deadline: now,
                state: ScopeState::Armed { timer: None },
            },
        );
        self.emit(
            task,
            TaskEventKind::CancellationRequested,
            cause(outcome),
            false,
        );
        self.fire_entry(task, 0, true);
    }

    /// Cancels every live child of `task` started in `scope` or a scope
    /// nested in it, without cancelling `task` itself: the operation inside
    /// the scope already ended with a defect (`Test.capture_defect`), and
    /// leaving the scope then waits for the children to drain. False when
    /// `task` is not inside `scope`.
    pub(super) fn cancel_scope_children(&mut self, task: TaskId, scope: ScopeId) -> bool {
        let Some(index) = self.entry_index(task, scope, false) else {
            return false;
        };
        let record = self.tasks.get_mut(&task).expect("live task");
        if let ScopeState::Armed { timer } = record.scopes[index].state {
            record.scopes[index].state = ScopeState::Draining { timer };
        }
        let nested: Vec<ScopeId> = record.scopes[index..].iter().map(|entry| entry.id).collect();
        for child in self.scope_children(task, &nested) {
            self.cancel_task_for(child, CancelReason::OwnerUnwound);
        }
        // Its roots are stopped when the task leaves the scope (`exit_scope`).
        true
    }

    /// True when `task`'s loop passes must poll for scope deadlines: it is
    /// inside a scope whose timer is armed, under the real clock.
    pub(super) fn polls_scope_deadlines(&self, task: TaskId) -> bool {
        self.clock.mode() == super::clock::ClockMode::Real
            && self
                .tasks
                .get(&task)
                .is_some_and(|record| record.scopes.iter().any(|entry| entry.state.timer().is_some()))
    }

    /// Fires `task`'s scopes whose deadline has passed, outermost first, while
    /// it issues a request. Under the real clock a task that never parks
    /// would otherwise run past its deadline: the scheduler fires timers only
    /// when it regains control between tasks.
    pub(super) fn poll_scope_deadlines(&mut self, task: TaskId) {
        if !self.polls_scope_deadlines(task) {
            return;
        }
        let now = self.clock.now();
        let due: Vec<_> = self.tasks[&task]
            .scopes
            .iter()
            .filter(|entry| entry.deadline <= now)
            .filter_map(|entry| entry.state.timer().map(|timer| (entry.id, timer, entry.deadline)))
            .collect();
        for (scope, timer, deadline) in due {
            if self.timers.cancel(timer).is_some() {
                self.emit_timer(ClockEventKind::TimerFired, Some(task), deadline);
                self.fire_scope(task, scope, false);
            }
        }
    }

    /// Answers a cancellation-point request with a pending scope cancellation
    /// instead of serving it. Returns true when it did.
    pub(super) fn refuse_for_scope(&mut self, task: TaskId, kind: u32) -> bool {
        let waiting = kind != BARE_PARK && is_withdrawable(kind);
        if !is_cancellation_point(kind)
            || self.deliverable_scope(task, waiting).is_none()
            || self.is_forced(task)
        {
            return false;
        }
        // A send or receive the task re-issues to collect a linearized result
        // is served: the value belongs to the operation.
        if matches!(
            kind,
            super::REQUEST_CHANNEL_SEND | super::REQUEST_CHANNEL_RECEIVE
        ) && self.channels.has_operation(task)
        {
            return false;
        }
        self.deliver_scope_cancel(task, waiting);
        true
    }

    /// True when a fired scope of `task` waits for its next cancellation point.
    pub(super) fn scope_cancel_pending(&self, task: TaskId) -> bool {
        self.deliverable_scope(task, false).is_some()
    }

    /// The outermost fired scope whose cancellation has not been delivered, if
    /// no cancellation is already unwinding the task. Only entries above the
    /// innermost resource entry that holds them off count: a release always
    /// does, an acquire unless the task is `waiting`.
    fn deliverable_scope(&self, task: TaskId, waiting: bool) -> Option<usize> {
        Self::deliverable_in(&self.tasks.get(&task)?.scopes, waiting)
    }

    fn deliverable_in(scopes: &[Scope], waiting: bool) -> Option<usize> {
        let base = scopes
            .iter()
            .rposition(|entry| entry.holds_off(waiting))
            .map_or(0, |index| index + 1);
        let open = &scopes[base..];
        if open.iter().any(|entry| entry.state == ScopeState::Delivered) {
            return None;
        }
        open.iter()
            .position(|entry| entry.state.fired())
            .map(|index| base + index)
    }

    /// Resumes `task` with the outermost fired scope's cancellation. Its
    /// parked request keeps its status, so a withdrawn send's value is
    /// released once, by the scheduler.
    fn deliver_scope_cancel(&mut self, task: TaskId, waiting: bool) {
        let Some(index) = self.deliverable_scope(task, waiting) else {
            return;
        };
        let record = self.tasks.get_mut(&task).expect("live task");
        record.scopes[index].state = ScopeState::Delivered;
        record.command = ChimiFiberCommand::Cancel;
        let _ = self.wake_front(task);
    }

    /// Clears a task's scopes when it ends.
    pub(super) fn clear_scopes(&mut self, task: TaskId) {
        let Some(record) = self.tasks.get_mut(&task) else {
            return;
        };
        let scopes = std::mem::take(&mut record.scopes);
        for entry in scopes {
            if let Some(timer) = entry.state.timer() {
                self.cancel_timer(timer);
            }
        }
    }

    /// Wakes `task` if it is parked leaving a scope, so it asks again whether
    /// the scope's children have drained.
    pub(super) fn wake_scope_exit(&mut self, task: TaskId) {
        if self
            .tasks
            .get(&task)
            .is_some_and(|record| record.phase == TaskPhase::Parked)
            && self.parked_kind(task) == super::REQUEST_SCOPE_EXIT
        {
            let _ = self.wake(task);
        }
    }

    /// The live children of `task` started inside one of `scopes`.
    fn scope_children(&self, task: TaskId, scopes: &[ScopeId]) -> Vec<TaskId> {
        self.tasks[&task]
            .children
            .iter()
            .copied()
            .filter(|child| {
                self.tasks
                    .get(child)
                    .and_then(|record| record.started_in_scope)
                    .is_some_and(|scope| scopes.contains(&scope))
            })
            .collect()
    }

    /// The request kind `task` is parked on, or [`BARE_PARK`].
    fn parked_kind(&self, task: TaskId) -> u32 {
        let request = self.tasks[&task].request;
        if request.is_null() {
            BARE_PARK
        } else {
            // SAFETY: a recorded request stays valid while its fiber is parked,
            // and every request record starts with `RequestHeader`.
            unsafe { (*request.cast::<RequestHeader>()).kind }
        }
    }
}
