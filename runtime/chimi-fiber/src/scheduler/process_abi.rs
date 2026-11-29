//! C ABI for supervised processes: request records, policy parsing, and the
//! configurable scheduler entry point. Layouts match `chimi_fiber.h`.

use super::process::{
    Address, HandleKind, IncarnationId, Member, MembershipId, MonitorId, NameId, Policy,
    ProcessSpec, Receipt, Restart, Restarts, StartError, SupervisorId, SupervisorState, Waiter,
};
use super::{
    AbandonedHeapRelease, CapabilityViolationReport, MessageRelease, ProcessDefectReport,
    SendFailure, SpecContextRelease, TaskContextRelease, ValueCopy, ValueRelease,
};
use super::{
    ClockMode, DEADLOCK_DEFECT_CODE, Idle, ParkedTask, RESPONSE_CANCELLED,
    RESPONSE_CAPACITY_REACHED, RESPONSE_DEFECTED, RESPONSE_ERROR, RESPONSE_FORCED, RESPONSE_FULL,
    RESPONSE_NAME_TAKEN, RESPONSE_OK, RESPONSE_PENDING, RESPONSE_STOPPED, RESPONSE_SUCCEEDED,
    RESPONSE_UNAVAILABLE, SCHEDULER_DEFECT_CODE, Scheduler, SchedulerOptions, SchedulerOutcome,
    SchedulerTraceSink, TaskId, TaskOutcome, TaskPhase, TaskResult, TraceMode,
};
use super::carrier::{KernelAccess, Locked};
use super::ready::Carrier;
use crate::{ChimiFiberCommand, ChimiFiberEntry, ChimiFiberState};
use std::ffi::c_void;
use std::num::NonZeroU32;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

pub const ADDRESS_NAMED: u32 = 1;
pub const ADDRESS_DIRECT: u32 = 2;
pub const RESTART_NEVER: u32 = 1;
pub const RESTART_ON_DEFECT: u32 = 2;
pub const MEMBER_PROCESS: u32 = 1;
pub const MEMBER_SUPERVISOR: u32 = 2;
pub const CLOCK_REAL: u32 = 0;
pub const CLOCK_VIRTUAL: u32 = 1;

/// Nesting beyond this depth is rejected as a malformed policy.
const MAX_POLICY_DEPTH: usize = 64;

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct ChimiProcessRequest {
    pub kind: u32,
    pub status: u32,
    pub address_kind: u32,
    pub restart: u32,
    pub address: u64,
    pub supervisor: u64,
    pub membership: u64,
    pub message: u64,
    pub name: u64,
    pub owner: u64,
    pub policy: *const ChimiSupervisorPolicy,
    pub spec: *const ChimiProcessSpec,
    /// MONITOR's reply and UNMONITOR's input.
    pub monitor: u64,
    /// MAILBOX's reply: messages and notices waiting.
    pub queued: u64,
    /// MAILBOX's reply.
    pub capacity: u32,
    /// RECEIVE's reply: 0 for a message, else the `Down` code of a notice,
    /// whose handle is then in `message`.
    pub down: u32,
    /// SEND's and START_PROCESS's: null, or the exclusive capabilities the
    /// message or start argument holds.
    pub carried: *const super::ChimiMessageCapabilities,
}

impl ChimiProcessRequest {
    pub const fn new(kind: u32) -> Self {
        Self {
            kind,
            status: 0,
            address_kind: 0,
            restart: 0,
            address: 0,
            supervisor: 0,
            membership: 0,
            message: 0,
            name: 0,
            owner: 0,
            policy: std::ptr::null(),
            spec: std::ptr::null(),
            monitor: 0,
            queued: 0,
            capacity: 0,
            down: 0,
            carried: std::ptr::null(),
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct ChimiProcessSpec {
    pub entry: Option<ChimiFiberEntry>,
    pub context: *mut c_void,
    pub mailbox_capacity: u32,
    pub shutdown_within: i64,
    pub name: u64,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct ChimiSupervisorMember {
    pub kind: u32,
    pub restart: u32,
    pub process: ChimiProcessSpec,
    pub supervisor: *const ChimiSupervisorPolicy,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct ChimiSupervisorPolicy {
    pub members: *const ChimiSupervisorMember,
    pub member_count: usize,
    pub capacity: u32,
    pub restart_limit: u32,
    pub restart_within: i64,
}

#[repr(C)]
pub struct ChimiSchedulerConfig {
    pub entry: Option<ChimiFiberEntry>,
    pub context: *mut c_void,
    pub stack_bytes: usize,
    pub trace_mode: u32,
    pub clock_mode: u32,
    pub trace_sink: Option<SchedulerTraceSink>,
    pub trace_context: *mut c_void,
    pub release_message: Option<MessageRelease>,
    pub release_spec_context: Option<SpecContextRelease>,
    pub release_context: *mut c_void,
    pub deadlock_report: Option<DeadlockReport>,
    pub deadlock_context: *mut c_void,
    pub release_task_value: Option<ValueRelease>,
    pub release_channel_value: Option<ValueRelease>,
    pub release_task_context: Option<TaskContextRelease>,
    pub capability_violation_report: Option<CapabilityViolationReport>,
    pub capability_violation_context: *mut c_void,
    pub process_defect_report: Option<ProcessDefectReport>,
    pub process_defect_context: *mut c_void,
    /// The runner's received-signal word: 0, or the number of the first
    /// SIGINT or SIGTERM. Read between resumes; an injected signal is
    /// written here when it fires. May be null.
    pub signal: *mut i32,
    /// Read end of the pipe the runner's handler writes to; 0 or negative
    /// for none, so a zeroed config has none.
    pub signal_fd: i32,
    /// Nonzero: deliver this signal when the clock reaches
    /// `injected_signal_at` nanoseconds.
    pub injected_signal: i32,
    pub injected_signal_at: i64,
    /// Copies a value for each broadcast or watch subscription past the
    /// first, with `release_context`. May be null only when no program
    /// publishes to more than one subscription.
    pub copy_channel_value: Option<ValueCopy>,
    /// The runner's `std/signal` word: its handler sets bit `code - 1`. May
    /// be null.
    pub user_signals: *mut u32,
    /// `std/signal` signals to latch at virtual instants; `count` entries,
    /// or null and 0.
    pub injected_user_signals: *const ChimiInjectedSignal,
    pub injected_user_signal_count: usize,
    /// How many carriers run the program: 0 or 1 runs one on the calling
    /// thread, n above 1 runs carriers 1 to n-1 on threads of their own.
    /// Above 1 with the virtual clock is a defect.
    pub carriers: u32,
    /// Called on each carrier thread the scheduler starts, before its first
    /// fiber, with `carrier_context` and the carrier's index. May be null.
    pub carrier_enter: Option<CarrierEnter>,
    pub carrier_context: *mut c_void,
    /// Frees an abandoned fiber's heap, with `release_context`
    /// (`ChimiAbandonedHeapRelease` in chimi_fiber.h). May be null.
    pub release_abandoned_heap: Option<AbandonedHeapRelease>,
}

pub type CarrierEnter = unsafe extern "C" fn(*mut c_void, u32);

/// A host's carrier-enter hook and its context, called on each carrier
/// thread `run_on_carriers` starts.
#[derive(Clone, Copy)]
pub(super) struct EnterHook {
    pub(super) hook: CarrierEnter,
    pub(super) context: *mut c_void,
}

// SAFETY: the host that passes the hook promises, by
// `ChimiSchedulerConfig::carrier_enter`'s contract, that it may be called
// with its context on any carrier thread, at the same time as on another,
// for the length of the run.
unsafe impl Send for EnterHook {}

impl EnterHook {
    fn call(self, carrier: u32) {
        // SAFETY: the host keeps the hook and its context valid until
        // `chimi_scheduler_run` returns, which is after every carrier joins.
        unsafe { (self.hook)(self.context, carrier) };
    }
}

/// A `std/signal` signal to latch when the clock reaches `at` nanoseconds:
/// `code` 1 SIGHUP, 2 SIGUSR1, 3 SIGUSR2.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct ChimiInjectedSignal {
    pub code: u32,
    pub at: i64,
}

/// One task parked in a detected deadlock and the request kind it waits on
/// (0 for a bare park).
#[repr(C)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ChimiDeadlockWaiter {
    pub task: u64,
    pub request_kind: u32,
}

pub type DeadlockReport = unsafe extern "C" fn(*mut c_void, *const ChimiDeadlockWaiter, usize);

/// How `Scheduler::run_root` ended.
pub struct RootRun {
    pub outcome: SchedulerOutcome,
    /// Under virtual time, the parked tasks of the deadlock that defected
    /// the root, each with the request it waits on; empty otherwise.
    pub deadlock: Vec<ParkedTask>,
}

fn restart(raw: u32) -> Option<Restart> {
    match raw {
        RESTART_NEVER => Some(Restart::Never),
        RESTART_ON_DEFECT => Some(Restart::OnDefect),
        _ => None,
    }
}

fn address(kind: u32, raw: u64) -> Option<Address> {
    match kind {
        ADDRESS_NAMED => NameId::from_raw(raw).map(Address::Named),
        ADDRESS_DIRECT => Some(Address::Direct(IncarnationId::from_raw(raw))),
        _ => None,
    }
}

/// Validates a C specification. Parsing takes no ownership of the context;
/// the request handler adopts or releases it.
fn read_spec(spec: &ChimiProcessSpec) -> Option<ProcessSpec> {
    let shutdown_within = u64::try_from(spec.shutdown_within).ok()?;
    Some(ProcessSpec {
        entry: spec.entry?,
        context: spec.context,
        mailbox_capacity: NonZeroU32::new(spec.mailbox_capacity)?,
        shutdown_within: Duration::from_nanos(shutdown_within),
        name: NameId::from_raw(spec.name),
    })
}

/// # Safety
/// `policy` is null or points to a policy whose member arrays and nested
/// policies are valid for reads.
unsafe fn read_policy(policy: *const ChimiSupervisorPolicy, depth: usize) -> Option<Policy> {
    if depth > MAX_POLICY_DEPTH {
        return None;
    }
    // SAFETY: the caller guarantees a null or readable policy.
    let policy = unsafe { policy.as_ref() }?;
    let members = if policy.member_count == 0 {
        &[][..]
    } else if policy.members.is_null() {
        return None;
    } else {
        // SAFETY: a non-empty member array is readable for its count.
        unsafe { std::slice::from_raw_parts(policy.members, policy.member_count) }
    };
    let members = members
        .iter()
        .map(|member| {
            let restart = restart(member.restart)?;
            match member.kind {
                MEMBER_PROCESS => Some(Member::Process(read_spec(&member.process)?, restart)),
                MEMBER_SUPERVISOR => Some(Member::Supervisor(
                    // SAFETY: nested policies satisfy the same contract.
                    unsafe { read_policy(member.supervisor, depth + 1) }?,
                    restart,
                )),
                _ => None,
            }
        })
        .collect::<Option<Vec<_>>>()?;
    let within = Duration::from_nanos(u64::try_from(policy.restart_within).ok()?);
    let restarts = Restarts::new(policy.restart_limit, within).ok()?;
    Policy::new(members, NonZeroU32::new(policy.capacity)?, restarts).ok()
}

/// Visits the context of every process member of a policy the request
/// handed over, as far as the policy can be read: the same reads
/// `read_policy` makes, without validating any value. Unlike `read_policy`
/// it has no depth limit, so a policy refused for its depth still has every
/// context released; the host built it by recursing as deep.
///
/// # Safety
/// As for `read_policy`.
unsafe fn visit_policy_contexts(
    policy: *const ChimiSupervisorPolicy,
    visit: &mut impl FnMut(*mut c_void),
) {
    // SAFETY: the caller guarantees a null or readable policy.
    let Some(policy) = (unsafe { policy.as_ref() }) else {
        return;
    };
    if policy.member_count == 0 || policy.members.is_null() {
        return;
    }
    // SAFETY: a non-empty member array is readable for its count.
    let members = unsafe { std::slice::from_raw_parts(policy.members, policy.member_count) };
    for member in members {
        match member.kind {
            MEMBER_PROCESS => visit(member.process.context),
            // SAFETY: nested policies satisfy the same contract.
            MEMBER_SUPERVISOR => unsafe {
                visit_policy_contexts(member.supervisor, visit)
            },
            _ => {}
        }
    }
}

/// The specification contexts a start request hands over: once a fiber
/// issues `SUPERVISOR_START`, `START_PROCESS` or `START_SUPERVISOR`, the
/// scheduler owns every context it names, whether or not it serves the
/// request. Empty for any other kind.
///
/// # Safety
/// `request` points to a live `ChimiProcessRequest` whose policy or spec is
/// null or readable, as the generated runtime passes them.
pub(super) unsafe fn start_contexts(request: *const ChimiProcessRequest) -> Vec<*mut c_void> {
    // SAFETY: the caller guarantees a live record.
    let input = unsafe { request.read() };
    let mut contexts = Vec::new();
    match input.kind {
        super::REQUEST_SUPERVISOR_START | super::REQUEST_SUPERVISOR_START_SUPERVISOR => {
            // SAFETY: as for `read_policy`.
            unsafe { visit_policy_contexts(input.policy, &mut |context| contexts.push(context)) }
        }
        super::REQUEST_SUPERVISOR_START_PROCESS => {
            // SAFETY: a null or readable spec.
            if let Some(spec) = unsafe { input.spec.as_ref() } {
                contexts.push(spec.context);
            }
        }
        _ => {}
    }
    contexts
}

/// True for the requests whose specification contexts the scheduler owns
/// once issued (`start_contexts`).
pub(super) fn is_start(kind: u32) -> bool {
    matches!(
        kind,
        super::REQUEST_SUPERVISOR_START
            | super::REQUEST_SUPERVISOR_START_PROCESS
            | super::REQUEST_SUPERVISOR_START_SUPERVISOR
    )
}

fn start_status(error: StartError) -> u32 {
    match error {
        StartError::CapacityReached => RESPONSE_CAPACITY_REACHED,
        StartError::NameTaken(_) => RESPONSE_NAME_TAKEN,
        StartError::Stopped => RESPONSE_STOPPED,
        StartError::SpawnFailed => RESPONSE_ERROR,
    }
}

impl Scheduler {
    /// Serves one process or supervisor request from a parked task. Replies
    /// are written only while the task is still parked on this request, so
    /// an operation that cancels its own caller never touches a dead stack.
    pub(super) fn handle_process_request(
        &mut self,
        owner: TaskId,
        request: *mut ChimiProcessRequest,
    ) {
        // SAFETY: `chimi_fiber_request` keeps the record alive while parked;
        // it is copied before any operation can resume the owner.
        let input = unsafe { request.read() };
        let waiter = Waiter {
            task: owner,
            park: self.tasks[&owner].park,
        };
        if self.request_awaits_own_shutdown(owner, &input) {
            // It could finish only after the caller's own incarnation ends.
            self.respond_cancel(waiter, super::RESPONSE_CANCELLED);
            return;
        }
        match input.kind {
            super::REQUEST_PROCESS_SELF => match self.self_address(owner) {
                Ok(incarnation) => self.respond(waiter, RESPONSE_OK, |r| {
                    r.address_kind = ADDRESS_DIRECT;
                    r.address = incarnation.get();
                }),
                Err(_) => self.respond(waiter, RESPONSE_ERROR, |_| {}),
            },
            super::REQUEST_PROCESS_MONITOR => {
                let (Some(watcher), Some(target)) = (
                    self.incarnation_of(owner),
                    address(input.address_kind, input.address),
                ) else {
                    return self.respond(waiter, RESPONSE_ERROR, |_| {});
                };
                // SAFETY: the host's record names capabilities that stay
                // valid while it is suspended on the request.
                let carried =
                    unsafe { super::carried_capabilities(input.carried.cast_mut().cast()) };
                if let Err(error) = self.channels.check_carried(owner, &carried) {
                    let _ = self.channel_violation::<()>(
                        owner,
                        error,
                        super::REQUEST_PROCESS_MONITOR,
                        None,
                    );
                    return;
                }
                // The notice carries its capabilities as a message does: in
                // flight until the watcher receives it, ended if it is
                // dropped unread.
                self.channels.dispatch_carried(owner, input.message as usize, &carried);
                let monitor = self.process_monitor(watcher, target, input.message);
                self.respond(waiter, RESPONSE_OK, |r| r.monitor = monitor.get());
            }
            super::REQUEST_PROCESS_UNMONITOR => {
                let (Some(watcher), Some(monitor)) = (
                    self.incarnation_of(owner),
                    MonitorId::from_raw(input.monitor),
                ) else {
                    return self.respond(waiter, RESPONSE_ERROR, |_| {});
                };
                self.process_unmonitor(watcher, monitor);
                self.respond(waiter, RESPONSE_OK, |_| {});
            }
            super::REQUEST_PROCESS_ARGUMENT => match self.take_argument(owner) {
                Some(argument) => self.respond(waiter, RESPONSE_OK, |r| r.message = argument),
                None => self.respond(waiter, RESPONSE_ERROR, |_| {}),
            },
            super::REQUEST_PROCESS_MAILBOX => {
                let Some(incarnation) = self.incarnation_of(owner) else {
                    return self.respond(waiter, RESPONSE_ERROR, |_| {});
                };
                let (queued, capacity) = self.mailbox_metrics(incarnation);
                self.respond(waiter, RESPONSE_OK, |r| {
                    r.queued = queued as u64;
                    r.capacity = capacity;
                });
            }
            super::REQUEST_PROCESS_SEND => {
                let Some(target) = address(input.address_kind, input.address) else {
                    return self.respond(waiter, RESPONSE_ERROR, |_| {});
                };
                // SAFETY: the host's record names capabilities that stay
                // valid while it is suspended on the request.
                let carried =
                    unsafe { super::carried_capabilities(input.carried.cast_mut().cast()) };
                if let Err(error) = self.channels.check_carried(owner, &carried) {
                    let _ = self.channel_violation::<()>(
                        owner,
                        error,
                        super::REQUEST_PROCESS_SEND,
                        None,
                    );
                    return;
                }
                let status = match self.process_send_carrying(
                    target,
                    input.message,
                    Some((owner, &carried)),
                ) {
                    Ok(()) => RESPONSE_OK,
                    Err(rejected) => match rejected.failure {
                        SendFailure::Full => RESPONSE_FULL,
                        SendFailure::Unavailable => RESPONSE_UNAVAILABLE,
                    },
                };
                self.respond(waiter, status, |_| {});
            }
            super::REQUEST_PROCESS_RECEIVE => {
                let Some(incarnation) = self.incarnation_of(owner) else {
                    return self.respond(waiter, RESPONSE_ERROR, |_| {});
                };
                match self.receive_for(incarnation) {
                    Receipt::Message(message) => self.respond(waiter, RESPONSE_SUCCEEDED, |r| {
                        r.message = message;
                        r.down = 0;
                    }),
                    Receipt::Notice(notice) => self.respond(waiter, RESPONSE_SUCCEEDED, |r| {
                        r.message = notice.handle;
                        r.down = notice.down.code();
                    }),
                    Receipt::Pending => self.write(waiter, RESPONSE_PENDING, |_| {}),
                    Receipt::Cancelled => self.respond_cancel(waiter, RESPONSE_CANCELLED),
                    Receipt::Forced => self.respond_cancel(waiter, RESPONSE_FORCED),
                }
            }
            super::REQUEST_SUPERVISOR_START => {
                // SAFETY: the generated runtime passes a readable policy.
                let Some(policy) = (unsafe { read_policy(input.policy, 0) }) else {
                    // SAFETY: as above; the request handed these contexts over.
                    unsafe {
                        visit_policy_contexts(input.policy, &mut |context| {
                            self.release_spec_context(context)
                        })
                    };
                    return self.respond(waiter, RESPONSE_ERROR, |_| {});
                };
                match self.start_supervisor_for(Some(owner), policy) {
                    Ok(supervisor) => {
                        self.respond(waiter, RESPONSE_OK, |r| r.supervisor = supervisor.get())
                    }
                    Err(error) => self.respond(waiter, start_status(error), |r| {
                        if let StartError::NameTaken(name) = error {
                            r.name = name.get();
                        }
                    }),
                }
            }
            super::REQUEST_SUPERVISOR_START_PROCESS => {
                let supervisor = SupervisorId::from_raw(input.supervisor);
                // SAFETY: the generated runtime passes a null or readable spec.
                let raw = unsafe { input.spec.as_ref() };
                let (Some(spec), Some(restart), Some(_)) = (
                    raw.and_then(read_spec),
                    restart(input.restart),
                    self.supervisor_state(supervisor),
                ) else {
                    if let Some(raw) = raw {
                        self.release_spec_context(raw.context);
                    }
                    return self.respond(waiter, RESPONSE_ERROR, |_| {});
                };
                // SAFETY: the host's record names capabilities that stay
                // valid while it is suspended on the request.
                let carried =
                    unsafe { super::carried_capabilities(input.carried.cast_mut().cast()) };
                let started = if input.message == 0 {
                    self.start_process(supervisor, spec, restart)
                } else {
                    // A violation leaves the request unanswered: the host
                    // keeps the message, and the context is released here.
                    if let Err(error) = self.channels.check_carried(owner, &carried) {
                        self.release_spec_context(spec.context);
                        let _ = self.channel_violation::<()>(
                            owner,
                            error,
                            super::REQUEST_SUPERVISOR_START_PROCESS,
                            None,
                        );
                        return;
                    }
                    self.start_handoff(supervisor, spec, owner, input.message, &carried)
                };
                match started {
                    Ok(membership) => {
                        let direct = self.process_address(membership);
                        self.respond(waiter, RESPONSE_OK, |r| {
                            r.membership = membership.get();
                            if let Ok(Address::Direct(incarnation)) = direct {
                                r.address_kind = ADDRESS_DIRECT;
                                r.address = incarnation.get();
                            }
                        })
                    }
                    Err(error) => self.respond(waiter, start_status(error), |r| {
                        if let StartError::NameTaken(name) = error {
                            r.name = name.get();
                        }
                    }),
                }
            }
            super::REQUEST_SUPERVISOR_ADDRESS => {
                match self.process_address(MembershipId::from_raw(input.membership)) {
                    Ok(Address::Direct(incarnation)) => self.respond(waiter, RESPONSE_OK, |r| {
                        r.address_kind = ADDRESS_DIRECT;
                        r.address = incarnation.get();
                    }),
                    _ => self.respond(waiter, RESPONSE_ERROR, |_| {}),
                }
            }
            super::REQUEST_SUPERVISOR_START_SUPERVISOR => {
                let parent = SupervisorId::from_raw(input.supervisor);
                // SAFETY: the generated runtime passes a readable policy.
                let policy = unsafe { read_policy(input.policy, 0) };
                let (Some(policy), Some(restart), Some(_)) = (
                    policy,
                    restart(input.restart),
                    self.supervisor_state(parent),
                ) else {
                    // SAFETY: as above; the request handed these contexts over.
                    unsafe {
                        visit_policy_contexts(input.policy, &mut |context| {
                            self.release_spec_context(context)
                        })
                    };
                    return self.respond(waiter, RESPONSE_ERROR, |_| {});
                };
                match self.start_nested_supervisor(parent, policy, restart) {
                    Ok(membership) => {
                        let nested = self.nested_supervisor(membership);
                        self.respond(waiter, RESPONSE_OK, |r| {
                            r.membership = membership.get();
                            r.supervisor = nested.map_or(0, SupervisorId::get);
                        })
                    }
                    Err(error) => self.respond(waiter, start_status(error), |r| {
                        if let StartError::NameTaken(name) = error {
                            r.name = name.get();
                        }
                    }),
                }
            }
            super::REQUEST_SUPERVISOR_REMOVE_PROCESS
            | super::REQUEST_SUPERVISOR_REMOVE_SUPERVISOR => {
                self.write(waiter, RESPONSE_PENDING, |_| {});
                let kind = if input.kind == super::REQUEST_SUPERVISOR_REMOVE_PROCESS {
                    HandleKind::Process
                } else {
                    HandleKind::Supervisor
                };
                let result = self.remove_for(
                    Some(waiter),
                    SupervisorId::from_raw(input.supervisor),
                    MembershipId::from_raw(input.membership),
                    kind,
                );
                if let Err(error) = result {
                    let owner = match error {
                        super::ProcessError::WrongSupervisor { owner, .. } => owner.get(),
                        _ => 0,
                    };
                    self.respond(waiter, RESPONSE_ERROR, |r| r.owner = owner);
                }
            }
            super::REQUEST_SUPERVISOR_STOP => {
                self.write(waiter, RESPONSE_PENDING, |_| {});
                if self
                    .stop_for(Some(waiter), SupervisorId::from_raw(input.supervisor))
                    .is_err()
                {
                    self.respond(waiter, RESPONSE_ERROR, |_| {});
                }
            }
            super::REQUEST_SUPERVISOR_WAIT => {
                match self.wait_for(waiter, SupervisorId::from_raw(input.supervisor)) {
                    Ok(SupervisorState::Stopped) => self.respond(waiter, RESPONSE_OK, |_| {}),
                    Ok(SupervisorState::Escalated) => {
                        self.respond(waiter, RESPONSE_DEFECTED, |_| {})
                    }
                    Ok(_) => self.write(waiter, RESPONSE_PENDING, |_| {}),
                    Err(_) => self.respond(waiter, RESPONSE_ERROR, |_| {}),
                }
            }
            _ => self.respond(waiter, RESPONSE_ERROR, |_| {}),
        }
    }

    /// Writes into the waiter's record if it is still parked on it.
    fn write(&mut self, waiter: Waiter, status: u32, fill: impl FnOnce(&mut ChimiProcessRequest)) {
        if !self.still_waiting(waiter) {
            return;
        }
        let request = self.tasks[&waiter.task]
            .request
            .cast::<ChimiProcessRequest>();
        // SAFETY: the waiter is parked on this process request record.
        let request = unsafe { &mut *request };
        fill(request);
        request.status = status;
    }

    /// Writes an immediate reply and resumes the caller next.
    fn respond(
        &mut self,
        waiter: Waiter,
        status: u32,
        fill: impl FnOnce(&mut ChimiProcessRequest),
    ) {
        if self.still_waiting(waiter) {
            self.write(waiter, status, fill);
            let _ = self.wake_front(waiter.task);
        }
    }

    /// Replies with a cancellation the body must propagate.
    fn respond_cancel(&mut self, waiter: Waiter, status: u32) {
        if self.still_waiting(waiter) {
            let shutdown = super::scope::CancelInfo {
                reason: Some(super::CancelReason::Shutdown),
                inherited: 0,
            };
            self.note_cancel(waiter.task, shutdown);
            self.tasks
                .get_mut(&waiter.task)
                .expect("waiting task")
                .command = ChimiFiberCommand::Cancel;
            self.respond(waiter, status, |_| {});
        }
    }
}

/// The root's `outcome`; a cancellation's value is the word its fiber ended
/// with (`cancellation`), or 0.
fn outcome_of(outcome: TaskOutcome, cancellation: i64) -> SchedulerOutcome {
    match outcome {
        TaskOutcome::Succeeded(value) => SchedulerOutcome {
            state: ChimiFiberState::Succeeded as u32,
            value,
            origin: 0,
            defect_code: 0,
        },
        TaskOutcome::Cancelled => SchedulerOutcome {
            state: ChimiFiberState::Cancelled as u32,
            value: cancellation,
            origin: 0,
            defect_code: 0,
        },
        TaskOutcome::Defected { origin, code } => SchedulerOutcome {
            state: ChimiFiberState::Defected as u32,
            value: 0,
            origin: origin.get(),
            defect_code: code,
        },
        TaskOutcome::StackOverflow { origin } => SchedulerOutcome {
            state: ChimiFiberState::StackOverflow as u32,
            value: 0,
            origin: origin.get(),
            defect_code: 0,
        },
    }
}

fn defect_outcome(code: i64) -> SchedulerOutcome {
    SchedulerOutcome {
        state: ChimiFiberState::Defected as u32,
        value: 0,
        origin: 0,
        defect_code: code,
    }
}

impl Scheduler {
    /// Runs a root task to its outcome on this scheduler's clock. Under
    /// virtual time a root that can never wake defects with
    /// `deadlock_code`, and the run reports each parked task. Under the
    /// real clock a host event may still wake it, so a root parked with
    /// nothing pending returns with state `Parked` and stays suspended; a
    /// later call continues it. Once the root is terminal, every supervisor
    /// still running is stopped and its cleanup is driven to completion.
    pub fn run_root(&mut self, root: TaskId, deadlock_code: i64) -> RootRun {
        run_root(self, root, deadlock_code)
    }

    /// What the root's run does after the carrier went idle with `idle`.
    pub(super) fn root_step(
        &mut self,
        root: TaskId,
        idle: Idle,
        deadlock_code: i64,
        deadlock: &mut Vec<ParkedTask>,
    ) -> RootStep {
        let root_live = |scheduler: &Self| {
            scheduler.tasks.get(&root).is_some_and(|record| record.phase.is_live())
        };
        match idle {
            Idle::AwaitingHost => return RootStep::Continue,
            Idle::Deadlock(parked) => {
                if root_live(self) {
                    *deadlock = parked;
                    self.force_terminal(
                        root,
                        TaskOutcome::Defected {
                            origin: root,
                            code: deadlock_code,
                        },
                        false,
                    );
                }
            }
            Idle::Stalled(_) if root_live(self) && self.stall_waits_for_signal() => {
                return RootStep::WaitForSignal(self.idle_wake_fds());
            }
            Idle::Stalled(_) if root_live(self) => {
                self.stop_carriers(super::carrier::RunEnd::Parked);
                return RootStep::Parked;
            }
            Idle::Stalled(_) | Idle::Quiescent => {}
        }
        let root_done = matches!(
            self.tasks.get(&root).map(|record| record.phase),
            Some(TaskPhase::Terminal(_))
        );
        if !root_done {
            return RootStep::Continue;
        }
        self.shutdown_processes();
        if !self.shards.no_ready() || !self.shards.no_jobs() {
            return RootStep::Continue;
        }
        // A process left with a timer pending (a shutdown deadline) is
        // given it. With none, every carrier is idle and nothing can move a
        // process but forcing it, so the run forces what is left and ends
        // once nothing is, or forcing moves nothing.
        let left = !self.kernel.incarnations.is_empty() || self.has_blocked_plans();
        if left && (self.timers.earliest().is_some() || self.force_survivors()) {
            return RootStep::Continue;
        }
        self.stop_carriers(super::carrier::RunEnd::Finished);
        RootStep::Finished
    }

    /// The finished root's outcome, its value handed to the caller.
    fn root_outcome(&mut self, root: TaskId) -> SchedulerOutcome {
        match self.result(None, root) {
            Ok(TaskResult::Ready(outcome)) => {
                // The outcome's value passes to the caller; the scheduler
                // releases every other value when it is dropped.
                let cancellation = self.cancellation_word(root);
                self.hand_out_outcome_value(root, outcome);
                outcome_of(outcome, cancellation)
            }
            Ok(TaskResult::Pending) | Err(_) => defect_outcome(SCHEDULER_DEFECT_CODE),
        }
    }
}

/// What a root's run does next once its carrier is idle.
pub(super) enum RootStep {
    Continue,
    /// Wait, without the kernel, until the signal pipe or the carrier's wake
    /// pipe is readable.
    WaitForSignal(super::wake::WakeFds),
    /// The root waits on the host; the run returns with it parked.
    Parked,
    Finished,
}

/// Runs a root task to its outcome on the scheduler's clock. Under virtual
/// time a root that can never wake defects with `deadlock_code`, and the run
/// reports each parked task. Under the real clock a host event may still
/// wake it, so a root parked with nothing pending returns with state
/// `Parked` and stays suspended; a later call continues it. Once the root is
/// terminal, every supervisor still running is stopped and its cleanup is
/// driven to completion.
fn run_root(kernel: &mut impl KernelAccess, root: TaskId, deadlock_code: i64) -> RootRun {
    let mut deadlock = Vec::new();
    kernel.with(|kernel| kernel.begin_run(root));
    loop {
        let idle = super::carrier::run_until_idle(kernel);
        match kernel.with(|kernel| kernel.root_step(root, idle, deadlock_code, &mut deadlock)) {
            RootStep::Continue => {}
            RootStep::WaitForSignal(fds) => {
                if !fds.as_slice().is_empty() {
                    super::signal::wait_readable(fds.as_slice(), None);
                }
            }
            RootStep::Parked => {
                return RootRun {
                    outcome: parked_outcome(),
                    deadlock,
                };
            }
            RootStep::Finished => break,
        }
    }
    let outcome = kernel.with(|kernel| kernel.root_outcome(root));
    RootRun { outcome, deadlock }
}

/// Runs `root` as `Scheduler::run_root` does, with each carrier on its own
/// thread: carrier 0 on this one, which runs the root's loop, and carriers
/// 1 and up on scoped threads spawned for the run and joined before it
/// returns, so no carrier reaches the kernel between the run's end and its
/// exit (parallel-scheduler.md, "5c-5 as landed"). The kernel is shared
/// behind its lock for the run and handed back with its outcome. One
/// carrier spawns no thread.
///
/// Requires, with several carriers: every root other than `root` is
/// started on carrier 0 or ends within the run, since a finished run's
/// other carriers must hold no fiber (`Scheduler::retire_carrier`). A run
/// that parks leaves fibers homed on the threads it joined, where nothing
/// can resume or destroy them, so its kernel must be forgotten, never run
/// again or dropped. The spawned carriers wait at a gate until every one
/// has its thread; if one cannot get a thread, the others leave without
/// touching the kernel and the run defects with `SCHEDULER_DEFECT_CODE`,
/// its root unstarted. A panic on any carrier aborts the process, since
/// the other carriers would wait for it forever.
pub(super) fn run_on_carriers(
    scheduler: Scheduler,
    root: TaskId,
    deadlock_code: i64,
    enter: Option<EnterHook>,
) -> (RootRun, Scheduler) {
    let kernel = super::carrier::Kernel::new(scheduler);
    let carriers = {
        let mut held = kernel.lock_all();
        // Before any carrier starts, so none sees the last run's end and
        // leaves before carrier 0's `run_root` would clear it.
        held.begin_run(root);
        assert!(held.run_end.is_none(), "a carrier would start into the last run's end");
        // Work the caller queued through the kernel directly marked the
        // carriers it is for without waking them. Every carrier of the run
        // drives before it first waits, so it finds that work anyway; the
        // marks are only cleared, as `Locked` expects none left.
        drop(held.take_wakes());
        held.shards.carriers()
    };
    let gate = StartGate::default();
    let run = std::thread::scope(|scope| {
        // Should anything below unwind, the scope would join carriers still
        // waiting at the gate; send them away first.
        let _undecided = CloseOnUnwind(&gate);
        for index in 1..carriers {
            let (kernel, gate) = (&kernel, &gate);
            let body = move || {
                if gate.wait() {
                    abort_on_panic(|| {
                        if let Some(enter) = enter {
                            enter.call(index);
                        }
                        super::carrier::run_carrier(&mut Locked::new(kernel, Carrier(index)));
                    });
                }
            };
            if spawn_carrier(scope, index, body).is_err() {
                gate.open(false);
                return RootRun {
                    outcome: defect_outcome(SCHEDULER_DEFECT_CODE),
                    deadlock: Vec::new(),
                };
            }
        }
        gate.open(true);
        abort_on_panic(|| run_root(&mut Locked::new(&kernel, Carrier::default()), root, deadlock_code))
    });
    (run, kernel.into_inner())
}

/// Spawns carrier `index`'s thread in `scope`.
fn spawn_carrier<'scope>(
    scope: &'scope std::thread::Scope<'scope, '_>,
    index: u32,
    body: impl FnOnce() + Send + 'scope,
) -> std::io::Result<()> {
    #[cfg(test)]
    if test_hooks::FAIL_SPAWN_OF.with(|carrier| carrier.get() == Some(index)) {
        // Slowly, so the carriers already spawned are waiting at the gate.
        std::thread::sleep(std::time::Duration::from_millis(20));
        return Err(std::io::Error::other("injected spawn failure"));
    }
    std::thread::Builder::new()
        .name(format!("carrier {index}"))
        .spawn_scoped(scope, body)
        .map(drop)
}

#[cfg(test)]
pub(super) mod test_hooks {
    use std::cell::Cell;

    thread_local! {
        /// The carrier whose thread `run_on_carriers` fails to spawn, after
        /// a pause.
        pub(in crate::scheduler) static FAIL_SPAWN_OF: Cell<Option<u32>> = const { Cell::new(None) };
    }
}

/// Holds spawned carriers until the run knows every carrier has a thread:
/// `wait` returns true to run, false to leave without the kernel.
#[derive(Default)]
struct StartGate {
    decision: Mutex<Option<bool>>,
    opened: std::sync::Condvar,
}

impl StartGate {
    fn open(&self, run: bool) {
        *self.decision.lock().unwrap_or_else(PoisonError::into_inner) = Some(run);
        self.opened.notify_all();
    }

    /// Opens the gate with `false` unless it was already decided.
    fn close_if_undecided(&self) {
        let mut decision = self.decision.lock().unwrap_or_else(PoisonError::into_inner);
        if decision.is_none() {
            *decision = Some(false);
            drop(decision);
            self.opened.notify_all();
        }
    }

    fn wait(&self) -> bool {
        let mut decision = self.decision.lock().unwrap_or_else(PoisonError::into_inner);
        loop {
            if let Some(run) = *decision {
                return run;
            }
            decision = self.opened.wait(decision).unwrap_or_else(PoisonError::into_inner);
        }
    }
}

/// Sends the carriers waiting at a gate away when dropped undecided, as
/// when the spawning loop unwinds.
struct CloseOnUnwind<'gate>(&'gate StartGate);

impl Drop for CloseOnUnwind<'_> {
    fn drop(&mut self) {
        self.0.close_if_undecided();
    }
}

/// Runs `root` on carrier threads (`run_on_carriers`) against `scheduler`,
/// and panics if a run on several threads parks, since the kernel it hands
/// back could then be neither run again nor dropped.
#[cfg(test)]
pub(super) fn run_root_on_threads(
    scheduler: &mut Scheduler,
    root: TaskId,
    deadlock_code: i64,
) -> RootRun {
    let placeholder = Scheduler::new(scheduler.config.stack_bytes, scheduler.config.trace_mode);
    let carriers = scheduler.shards.carriers();
    let (run, kernel) =
        run_on_carriers(std::mem::replace(scheduler, placeholder), root, deadlock_code, None);
    drop(std::mem::replace(scheduler, kernel));
    assert!(
        carriers == 1 || run.outcome.state != ChimiFiberState::Parked as u32,
        "a run on several carrier threads parked, leaving fibers on joined threads"
    );
    run
}

/// Runs `body`, aborting the process if it panics (the panic hook has
/// printed the message by then): with several carriers the others would
/// wait for this one forever.
fn abort_on_panic<R>(body: impl FnOnce() -> R) -> R {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(body)).unwrap_or_else(|_| {
        eprintln!("a carrier panicked; the run cannot go on without it, so the process aborts");
        std::process::abort()
    })
}

fn parked_outcome() -> SchedulerOutcome {
    SchedulerOutcome {
        state: ChimiFiberState::Parked as u32,
        value: 0,
        origin: 0,
        defect_code: 0,
    }
}

/// See `chimi_scheduler_live_memberships`.
static LAST_RUN_MEMBERSHIPS: AtomicUsize = AtomicUsize::new(0);

#[unsafe(no_mangle)]
/// The memberships the process kernel still held when the last
/// `chimi_scheduler_run` finished its root and stopped every supervisor.
/// Removal and stop each release theirs, so a nonzero count is a leaked
/// membership (lab scenario MF03). Zero before any run.
pub extern "C" fn chimi_scheduler_live_memberships() -> usize {
    LAST_RUN_MEMBERSHIPS.load(Ordering::Relaxed)
}

/// See `chimi_scheduler_peak_task_records`.
static LAST_RUN_PEAK_TASKS: AtomicUsize = AtomicUsize::new(0);

#[unsafe(no_mangle)]
/// The most task records the scheduler held at once during the last
/// `chimi_scheduler_run`, the root included. Zero before any run.
pub extern "C" fn chimi_scheduler_peak_task_records() -> usize {
    LAST_RUN_PEAK_TASKS.load(Ordering::Relaxed)
}

#[unsafe(no_mangle)]
/// Executes one root with the configured clock, trace sink, and release
/// hooks, then stops every supervisor still running.
///
/// # Safety
///
/// `config` must be null or valid for reads. Its entry and context satisfy
/// the Chimi fiber entry contract, and every callback and context stays
/// valid until this call returns.
pub unsafe extern "C" fn chimi_scheduler_run(
    config: *const ChimiSchedulerConfig,
) -> SchedulerOutcome {
    // SAFETY: the caller guarantees a null or readable config.
    let Some(config) = (unsafe { config.as_ref() }) else {
        return defect_outcome(SCHEDULER_DEFECT_CODE);
    };
    let Some(entry) = config.entry else {
        return defect_outcome(SCHEDULER_DEFECT_CODE);
    };
    let trace_mode = match config.trace_mode {
        0 => TraceMode::Off,
        1 => TraceMode::Boundaries,
        2 => TraceMode::Full,
        _ => return defect_outcome(SCHEDULER_DEFECT_CODE),
    };
    let clock = match config.clock_mode {
        CLOCK_REAL => ClockMode::Real,
        CLOCK_VIRTUAL => ClockMode::Virtual,
        _ => return defect_outcome(SCHEDULER_DEFECT_CODE),
    };
    let carriers = config.carriers.max(1);
    if carriers > 1 && clock == ClockMode::Virtual {
        return defect_outcome(SCHEDULER_DEFECT_CODE);
    }
    crate::handles::begin_run();
    let options = SchedulerOptions {
        stack_bytes: config.stack_bytes,
        trace_mode,
        clock,
        release_message: config.release_message,
        release_spec_context: config.release_spec_context,
        release_task_value: config.release_task_value,
        release_channel_value: config.release_channel_value,
        copy_channel_value: config.copy_channel_value,
        release_task_context: config.release_task_context,
        release_abandoned_heap: config.release_abandoned_heap,
        release_context: config.release_context,
        capability_violation_report: config.capability_violation_report,
        violation_context: config.capability_violation_context,
    };
    let Ok(mut scheduler) = Scheduler::with_options_carriers(options, carriers) else {
        return defect_outcome(SCHEDULER_DEFECT_CODE);
    };
    let enter = config.carrier_enter.map(|hook| EnterHook {
        hook,
        context: config.carrier_context,
    });
    scheduler.set_trace_sink(config.trace_sink, config.trace_context);
    scheduler
        .set_process_defect_report(config.process_defect_report, config.process_defect_context);
    scheduler.set_signal_source(config.signal, config.signal_fd);
    if config.injected_signal != 0 {
        scheduler.inject_signal_at(
            super::Instant::ORIGIN.saturating_add(Duration::from_nanos(
                u64::try_from(config.injected_signal_at).unwrap_or(0),
            )),
            config.injected_signal,
        );
    }
    scheduler.set_user_signal_source(config.user_signals);
    if !config.injected_user_signals.is_null() {
        // SAFETY: the caller guarantees `count` readable entries.
        let injections = unsafe {
            std::slice::from_raw_parts(
                config.injected_user_signals,
                config.injected_user_signal_count,
            )
        };
        for injection in injections {
            scheduler.inject_user_signal_at(
                super::Instant::ORIGIN.saturating_add(Duration::from_nanos(
                    u64::try_from(injection.at).unwrap_or(0),
                )),
                injection.code,
            );
        }
    }
    let Ok(root) = scheduler.start_root_with_context(entry, config.context) else {
        return defect_outcome(SCHEDULER_DEFECT_CODE);
    };
    // The carrier loop runs against the kernel behind its lock even with
    // one carrier, so the performance gates measure the lock.
    let (run, scheduler) = run_on_carriers(scheduler, root, DEADLOCK_DEFECT_CODE, enter);
    LAST_RUN_MEMBERSHIPS.store(scheduler.process_metrics().memberships, Ordering::Relaxed);
    LAST_RUN_PEAK_TASKS.store(scheduler.peak_tasks(), Ordering::Relaxed);
    if let Some(report) = config.deadlock_report
        && !run.deadlock.is_empty()
    {
        let waiters: Vec<_> = run
            .deadlock
            .iter()
            .map(|parked| ChimiDeadlockWaiter {
                task: parked.task.get(),
                request_kind: parked.request_kind,
            })
            .collect();
        // SAFETY: the caller keeps the callback and its context valid until
        // this call returns; the array lives for the call.
        unsafe { report(config.deadlock_context, waiters.as_ptr(), waiters.len()) };
    }
    if run.outcome.state == ChimiFiberState::Parked as u32 {
        // The root waits on the host. Its fibers cannot be destroyed while
        // parked (destruction unwinds through foreign frames), and with
        // several carriers some are homed on threads already joined, so
        // the suspended execution is left in place rather than torn down.
        std::mem::forget(scheduler);
    }
    run.outcome
}
