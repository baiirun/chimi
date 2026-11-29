#ifndef CHIMI_FIBER_H
#define CHIMI_FIBER_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#define CHIMI_FIBER_ABI_VERSION 36u
#define CHIMI_FIBER_MIN_STACK_BYTES (32u * 1024u)
#define CHIMI_FIBER_MAX_STACK_BYTES (8u * 1024u * 1024u)

typedef enum {
  CHIMI_FIBER_RESUME = 1,
  CHIMI_FIBER_CANCEL = 2,
} ChimiFiberCommand;

typedef enum {
  CHIMI_FIBER_PARKED = 1,
  CHIMI_FIBER_SUCCEEDED = 2,
  CHIMI_FIBER_CANCELLED = 3,
  CHIMI_FIBER_DEFECTED = 4,
  CHIMI_FIBER_STACK_OVERFLOW = 5,
} ChimiFiberState;

typedef struct ChimiRootFrame {
  const struct ChimiRootFrame *previous;
  uintptr_t *slots;
  size_t length;
  const char *function_name;
} ChimiRootFrame;

typedef struct {
  uint32_t state;
  int64_t value;
  int64_t defect_code;
  const ChimiRootFrame *roots;
  void *request;
} ChimiFiberEvent;

typedef struct {
  uint32_t state;
  int64_t value;
  int64_t defect_code;
} ChimiFiberResult;

typedef struct {
  size_t stack_bytes;
  uint32_t capture_backtraces;
} ChimiFiberConfig;

typedef ChimiFiberResult (*ChimiFiberEntry)(void *context);
typedef void (*ChimiRootVisitor)(void *context, uintptr_t *slot);
typedef struct ChimiFiber ChimiFiber;

enum {
  /* ChimiSchedulerRequest: an OK reply sets `task` to the child and `owner` to
     the starter, the task the child's result capabilities go to. */
  CHIMI_REQUEST_TASK_START = 1,
  CHIMI_REQUEST_TASK_RESULT = 2,
  CHIMI_REQUEST_TASK_CANCEL = 3,
  CHIMI_REQUEST_CHANNEL_BOUNDED = 4,
  /* ChimiSchedulerRequest: `value` is the message and `context` is null or a
     ChimiMessageCapabilities naming the exclusive capabilities it holds. */
  CHIMI_REQUEST_CHANNEL_SEND = 5,
  CHIMI_REQUEST_CHANNEL_RECEIVE = 6,
  CHIMI_REQUEST_CHANNEL_CLOSE = 7,
  CHIMI_REQUEST_CHANNEL_ABORT = 8,
  CHIMI_REQUEST_CHANNEL_TRANSFER_RECEIVER = 9,
  CHIMI_REQUEST_CHANNEL_TRANSFER_COMPLETION = 10,
  /* ChimiSchedulerRequest: `value` receives the current Instant. */
  CHIMI_REQUEST_TIMER_NOW = 11,
  /* ChimiSchedulerRequest: `value` is the deadline Instant. PENDING until it
     passes; reissue the request after every wake. */
  CHIMI_REQUEST_TIMER_SLEEP_UNTIL = 12,
  /* Kinds 13 to 23 take a ChimiProcessRequest. */
  CHIMI_REQUEST_PROCESS_SELF = 13,
  CHIMI_REQUEST_PROCESS_SEND = 14,
  CHIMI_REQUEST_PROCESS_RECEIVE = 15,
  CHIMI_REQUEST_SUPERVISOR_START = 16,
  CHIMI_REQUEST_SUPERVISOR_START_PROCESS = 17,
  CHIMI_REQUEST_SUPERVISOR_ADDRESS = 18,
  CHIMI_REQUEST_SUPERVISOR_REMOVE_PROCESS = 19,
  /* `supervisor` is a root or a nested supervisor. Stopping a nested one
     ends its membership without a restart. */
  CHIMI_REQUEST_SUPERVISOR_STOP = 20,
  CHIMI_REQUEST_SUPERVISOR_WAIT = 21,
  /* `supervisor` is the parent, `policy` and `restart` describe the dynamic
     nested supervisor. OK replies carry its handle in `membership` and the
     nested supervisor's identity in `supervisor`. */
  CHIMI_REQUEST_SUPERVISOR_START_SUPERVISOR = 22,
  /* `supervisor` is the parent and `membership` the handle from
     START_SUPERVISOR. Parks until the nested subtree has stopped. */
  CHIMI_REQUEST_SUPERVISOR_REMOVE_SUPERVISOR = 23,
  /* Not a request since ABI 33: the scheduler releases a channel itself once
     no counted value names it (chimi_fiber_handle_drop). The kind a
     ChimiCapabilityViolation names when such a release finds the channel
     unknown. See ChimiValueRelease for what happens to the values a released
     channel holds; a task parked on it is answered as if it were aborted. */
  CHIMI_REQUEST_CHANNEL_RELEASE = 24,
  /* ChimiSchedulerRequest: enters a cancellation scope of the calling task
     whose deadline Instant is `value`; the reply's `token` is the scope id.
     INT64_MAX means no deadline: the scope has no timer and is cancelled
     only from outside. A cancellation point (see
     chimi_fiber_scope_cancel_pending). */
  CHIMI_REQUEST_SCOPE_ENTER = 25,
  /* ChimiSchedulerRequest: leaves the scope whose id is `token`, and any
     scope nested in it; `value` is 1 when the operation ended in a
     cancellation, whose values are discarded: the exclusive channel
     capabilities the task gained inside the scope are aborted. PENDING while
     child tasks the scope cancelled still drain; then OK with `value` 1 when
     this scope's own cancellation is the one the task is unwinding, else 0. ERROR when the task is not inside it.
     Never a cancellation point; never issue it after a terminal cancel. */
  CHIMI_REQUEST_SCOPE_EXIT = 26,
  /* ChimiSchedulerRequest: a loop pass's cancellation point. OK, or the
     task resumes with CHIMI_FIBER_CANCEL for a fired scope. */
  CHIMI_REQUEST_SCOPE_CHECK = 27,
  /* Kinds 28 to 30 take a ChimiProcessRequest and come only from a process
     body. MONITOR: `address_kind` and `address` name the target and
     `message` is the notice handle, which the scheduler owns from then on;
     the OK reply carries the monitor's id in `monitor`. */
  CHIMI_REQUEST_PROCESS_MONITOR = 28,
  /* `monitor` is an id from MONITOR. Replies OK; a queued notice of that
     monitor is released. */
  CHIMI_REQUEST_PROCESS_UNMONITOR = 29,
  /* The OK reply carries `queued` and `capacity`. */
  CHIMI_REQUEST_PROCESS_MAILBOX = 30,
  /* From the body of an incarnation that START_PROCESS began with a
     `message` (Supervisor.start_handoff): the OK reply hands that message
     over in `message`, with its carried capabilities, once. ERROR when there
     is none, or it was already taken. */
  CHIMI_REQUEST_PROCESS_ARGUMENT = 31,
  /* ChimiSchedulerRequest: `context` points to `value` ChimiSelectSources.
     OK with the index of the first ready source in `value`, in list order;
     PENDING until one may be ready, so reissue after every wake. It consumes
     nothing: the caller then issues the committed source's own request
     (receive, process receive, task result), which answers at once. ERROR
     for an empty list or an unknown kind. A cancellation point. */
  CHIMI_REQUEST_SELECT = 32,
  /* ChimiSchedulerRequest: Resource.scoped's entry on the scope stack. ENTER
     (before acquire) pushes it masked, so cancellation of the scopes beneath
     waits while acquire runs, and replies with the entry in `token`.
     USE(`token`) unmasks it once acquire succeeded, and replies `value` 1
     when a cancellation it held off is now delivered: run release without
     use. RELEASE(`token`) masks it again before release. EXIT(`token`)
     leaves it and replies `value` 1 when a cancellation it held off is now
     delivered: return a cancellation. None is a cancellation point; issue
     none after a terminal cancel. */
  CHIMI_REQUEST_RESOURCE_ENTER = 33,
  CHIMI_REQUEST_RESOURCE_RELEASE = 34,
  CHIMI_REQUEST_RESOURCE_EXIT = 35,
  /* ChimiSchedulerRequest: `channel`, `owner`, `token` name one of the
     caller's receivers. OK with another receiver of the same queue, owned by
     the caller, in `channel`, `owner`, `token` (Channel.add_receiver). */
  CHIMI_REQUEST_CHANNEL_ADD_RECEIVER = 36,
  /* `value` is a positive capacity per subscription. OK with the
     broadcast's id in `channel`: a SENDER of that id publishes, and
     `owner`, `token` name its completion. ERROR for a capacity below 1. */
  CHIMI_REQUEST_CHANNEL_BROADCAST = 37,
  /* `value` is the watch's initial value, a message the scheduler takes on
     OK (and releases through release_channel_value). Replies as for
     CHIMI_REQUEST_CHANNEL_BROADCAST. A send to a broadcast or watch id
     publishes, and its message must carry no capability. For a broadcast,
     OK carries the number of subscriptions reached in `value`; for a watch,
     `value` is left as the host wrote it, as for a plain send. */
  CHIMI_REQUEST_CHANNEL_WATCH = 38,
  /* `channel` names a broadcast or watch. OK with a new subscription, a
     receiver owned by the caller, in `channel`, `owner`, `token`. */
  CHIMI_REQUEST_CHANNEL_SUBSCRIBE = 39,
  /* ChimiSchedulerRequest: cancels the live child tasks started in the
     scope whose id is `token`, or in a scope nested in it, but not the
     caller (Test.capture_defect after its operation defected). A later
     SCOPE_EXIT is PENDING until they drain. A child started in the scope
     after the cancel is not cancelled, so the caller starts none before it
     leaves. ERROR when the task is not inside the scope. Never a
     cancellation point. */
  CHIMI_REQUEST_SCOPE_CANCEL = 41,
  /* ChimiSchedulerRequest: `context` points to `value` uint64_t ids of the
     caller's children. Replies like a ready TASK_RESULT (SUCCEEDED, CANCELLED,
     DEFECTED or STACK_OVERFLOW) with `task` set to the listed child that
     terminated first, in termination order; PENDING while none has. The
     outcome is only reported: a cancelled child cancels nothing. ERROR for an
     empty list or a task the caller does not own. A cancellation point that
     a firing scope withdraws. */
  CHIMI_REQUEST_TASK_ANY = 42,
  /* TASK_ANY for children the caller already cancelled: neither a
     cancellation point nor withdrawn by a firing scope. */
  CHIMI_REQUEST_TASK_DRAIN = 43,
  /* ChimiSchedulerRequest: waits until descriptor `value` is ready for the
     CHIMI_IO_READABLE and/or CHIMI_IO_WRITABLE interest in `token`. OK with
     the ready conditions (CHIMI_IO_*) in `value` once it is ready; PENDING
     while it is not, so build the request afresh and reissue it after every
     wake. The OK reply wakes the task before any other runs, so a read or
     write right after it finds the descriptor as reported. ERROR for a
     negative or closed descriptor, the signal pipe, or another interest.
     A cancellation point, withdrawn by a cancellation. A wait is a host
     operation in flight: virtual time does not advance while one exists, so
     under the virtual clock no timeout or shutdown deadline fires during it
     (a real signal still ends it).
     `channel` is 0 or the nonzero key of the host resource the
     descriptor belongs to, `slot << 32 | generation` with a slot's
     generation only growing, for CHIMI_REQUEST_IO_WITHDRAW. A wait on a
     withdrawn key (that generation or an older one of its slot) answers
     PENDING at once without registering, even when the descriptor is
     ready. Closing a descriptor a task waits on without withdrawing first
     is a host bug.
     After a failed poll(2) every waiter wakes with its wait answered
     ERROR. Kinds 36 to 39 are the channel-variant requests, 41 cancels a
     scope, 42 and 43 are the task combinators', and 44 withdraws IO
     waits. */
  CHIMI_REQUEST_IO_WAIT = 48,
  /* ChimiSchedulerRequest: wakes every task whose IO wait or child wait
     names the resource key in `channel` (nonzero), so each reissues its
     wait; issue it before closing that resource's descriptors. OK with the number woken
     in `value`; ERROR for key 0. Never parks, and not a cancellation point.
     The withdraw is sticky: a key is `slot << 32 | generation`, with a
     slot's generation only growing, and a later IO or child wait on that
     slot at that generation or an older one answers PENDING at once
     without registering. */
  CHIMI_REQUEST_IO_WITHDRAW = 44,
  /* ChimiSchedulerRequest: waits for a std/signal signal. `value` holds up to
     eight signal codes (1 SIGHUP, 2 SIGUSR1, 3 SIGUSR2), one per byte from
     the lowest, ended by a zero byte. OK with the first listed code that is
     pending in `value`, which consumes it; PENDING while none is, so reissue
     after every wake. ERROR for an empty list or another code. Signals
     coalesce: one pending bit per code. One signal wakes one waiter, the
     oldest that wants it. A cancellation point, withdrawn by a cancellation;
     unlike an IO wait it does not hold virtual time. */
  CHIMI_REQUEST_SIGNAL_WAIT = 45,
  /* ChimiSchedulerRequest: waits until the child process whose pid is in
     `value` has exited. OK once it has; the scheduler only looks (waitid
     with WNOWAIT), so the host reaps it with its own waitpid. PENDING while
     it runs, so reissue after every wake. ERROR for a pid that is not
     positive or not an unreaped child. The runner's SIGCHLD handler writes a
     byte to `signal_fd`, which ends an idle wait at once; without it an
     idle scheduler still rechecks, from every 10 milliseconds backing off
     to every second. Like an IO wait it is a host operation in flight, so
     it holds virtual time. A cancellation point, withdrawn by a
     cancellation. `channel` is 0 or the key of the host resource the child
     belongs to, in CHIMI_REQUEST_IO_WAIT's form, which
     CHIMI_REQUEST_IO_WITHDRAW names to wake the waiter when that resource
     closes; a wait on a withdrawn key answers PENDING at once. */
  CHIMI_REQUEST_CHILD_WAIT = 47,
  /* 46 was CHIMI_REQUEST_TASK_RELEASE until ABI 33: the scheduler releases
     a task itself once no counted value names it. */
  /* ChimiSchedulerRequest: see CHIMI_REQUEST_RESOURCE_ENTER. */
  CHIMI_REQUEST_RESOURCE_USE = 49,
};

/* Interest and ready conditions of CHIMI_REQUEST_IO_WAIT. HANGUP and ERROR
   are ready conditions only: the next read or write reports them. */
enum {
  CHIMI_IO_READABLE = 1,
  CHIMI_IO_WRITABLE = 2,
  CHIMI_IO_HANGUP = 4,
  CHIMI_IO_ERROR = 8,
};

/* `down` of a RECEIVE reply whose `message` is a notice handle. */
enum {
  CHIMI_DOWN_RETURNED = 1,
  CHIMI_DOWN_FAILED = 2,
  CHIMI_DOWN_DEFECTED = 3,
  CHIMI_DOWN_STOPPED = 4,
  CHIMI_DOWN_UNAVAILABLE = 5,
};

enum {
  /* `channel`, `owner` and `token` are the receiver's. */
  CHIMI_SELECT_RECEIVE = 1,
  /* The calling process body's inbox. */
  CHIMI_SELECT_INBOX = 2,
  /* `task` is a child the caller owns. */
  CHIMI_SELECT_TASK = 3,
  /* `deadline` is an Instant of the execution clock. */
  CHIMI_SELECT_TIMER = 4,
};

typedef struct {
  uint32_t kind;
  uint64_t channel;
  uint64_t owner;
  uint64_t token;
  uint64_t task;
  int64_t deadline;
} ChimiSelectSource;

enum {
  CHIMI_RESPONSE_UNSET = 0,
  CHIMI_RESPONSE_OK = 1,
  CHIMI_RESPONSE_PENDING = 2,
  CHIMI_RESPONSE_SUCCEEDED = 3,
  CHIMI_RESPONSE_CANCELLED = 4,
  CHIMI_RESPONSE_DEFECTED = 5,
  CHIMI_RESPONSE_STACK_OVERFLOW = 6,
  CHIMI_RESPONSE_ERROR = 7,
  CHIMI_RESPONSE_CLOSED = 8,
  CHIMI_RESPONSE_ABORTED = 9,
  CHIMI_RESPONSE_DRAINED = 10,
  CHIMI_RESPONSE_FULL = 11,
  CHIMI_RESPONSE_UNAVAILABLE = 12,
  CHIMI_RESPONSE_CAPACITY_REACHED = 13,
  CHIMI_RESPONSE_NAME_TAKEN = 14,
  CHIMI_RESPONSE_STOPPED = 15,
  /* Cleanup missed its shutdown deadline. The body must unwind to its entry
     without running further user code. */
  CHIMI_RESPONSE_FORCED = 16,
};

typedef struct {
  uint32_t kind;
  uint32_t status;
  uint64_t task;
  uint64_t channel;
  uint64_t owner;
  uint64_t token;
  int64_t value;
  ChimiFiberEntry entry;
  void *context;
} ChimiSchedulerRequest;

typedef struct {
  uint32_t state;
  int64_t value;
  uint64_t origin;
  int64_t defect_code;
} ChimiSchedulerOutcome;

/* Scheduler defect codes reported in ChimiSchedulerOutcome.defect_code. */
enum {
  CHIMI_SCHEDULER_DEFECT_DEADLOCK = -5,
  CHIMI_SCHEDULER_DEFECT_RESTART_LIMIT_EXCEEDED = -6,
};

enum {
  CHIMI_ADDRESS_NAMED = 1,
  CHIMI_ADDRESS_DIRECT = 2,
};

enum {
  CHIMI_RESTART_NEVER = 1,
  CHIMI_RESTART_ON_DEFECT = 2,
};

enum {
  CHIMI_MEMBER_PROCESS = 1,
  CHIMI_MEMBER_SUPERVISOR = 2,
};

/* A process entry returns CHIMI_FIBER_SUCCEEDED with one of these values. */
enum {
  CHIMI_PROCESS_END_RETURNED = 0,
  CHIMI_PROCESS_END_FAILED = 1,
};

/* A std/signal signal the scheduler latches when the execution clock
   reaches `at` nanoseconds: `code` 1 SIGHUP, 2 SIGUSR1, 3 SIGUSR2. */
typedef struct {
  uint32_t code;
  int64_t at;
} ChimiInjectedSignal;

/* A process specification. `context` is passed to every incarnation's entry.
   The scheduler owns the context from the moment a fiber issues the
   SUPERVISOR_START, START_PROCESS or START_SUPERVISOR request that names it,
   whether that request is answered, refused, or never answered because the
   caller ended while parked on it. It releases the context once through
   `release_spec_context` when no record needs it; the host never frees a
   context it has sent. */
typedef struct {
  ChimiFiberEntry entry;
  void *context;
  uint32_t mailbox_capacity;
  int64_t shutdown_within;
  uint64_t name;
} ChimiProcessSpec;

struct ChimiSupervisorPolicy;

typedef struct {
  uint32_t kind;
  uint32_t restart;
  ChimiProcessSpec process;
  const struct ChimiSupervisorPolicy *supervisor;
} ChimiSupervisorMember;

typedef struct ChimiSupervisorPolicy {
  const ChimiSupervisorMember *members;
  size_t member_count;
  uint32_t capacity;
  uint32_t restart_limit;
  int64_t restart_within;
} ChimiSupervisorPolicy;

/* Request record for CHIMI_REQUEST_PROCESS_* and CHIMI_REQUEST_SUPERVISOR_*.
   `kind` and `status` share their offsets with ChimiSchedulerRequest. */
typedef struct {
  uint32_t kind;
  uint32_t status;
  uint32_t address_kind;
  uint32_t restart;
  uint64_t address;
  uint64_t supervisor;
  uint64_t membership;
  uint64_t message;
  uint64_t name;
  uint64_t owner;
  const ChimiSupervisorPolicy *policy;
  const ChimiProcessSpec *spec;
  uint64_t monitor;
  uint64_t queued;
  uint32_t capacity;
  /* RECEIVE: 0 for a message, else a CHIMI_DOWN_* code. */
  uint32_t down;
  /* SEND and START_PROCESS: null, or the exclusive capabilities `message`
     holds (see ChimiMessageCapabilities). START_PROCESS with a nonzero
     `message` starts a handoff incarnation: the scheduler owns the message
     from an OK reply, keeps it for PROCESS_ARGUMENT, and releases it if the
     incarnation ends without taking it; any other reply leaves it with the
     caller. */
  const struct ChimiMessageCapabilities *carried;
} ChimiProcessRequest;

enum {
  CHIMI_SCHEDULER_TRACE_TASK = 1,
  CHIMI_SCHEDULER_TRACE_CHANNEL = 2,
  CHIMI_SCHEDULER_TRACE_PROCESS = 3,
  CHIMI_SCHEDULER_TRACE_CLOCK = 4,
};

enum {
  CHIMI_PROCESS_TRACE_STARTED = 1,
  CHIMI_PROCESS_TRACE_ADMISSION_REJECTED = 2,
  CHIMI_PROCESS_TRACE_TERMINATED = 3,
  CHIMI_PROCESS_TRACE_RESTART_ATTEMPTED = 4,
  CHIMI_PROCESS_TRACE_RESTART_LIMIT_EXCEEDED = 5,
  CHIMI_PROCESS_TRACE_SUPERVISOR_ESCALATED = 6,
  CHIMI_PROCESS_TRACE_MEMBERSHIP_REMOVED = 7,
  CHIMI_PROCESS_TRACE_SUPERVISOR_STOPPED = 8,
  CHIMI_PROCESS_TRACE_SEND = 9,
  /* `supervisor`; for a nested supervisor also `parent_supervisor` and
     `membership` (0 for a root). Precedes its members' starts. */
  CHIMI_PROCESS_TRACE_SUPERVISOR_STARTED = 10,
};

/* `cause` of a terminated event. */
enum {
  CHIMI_PROCESS_CAUSE_RETURNED = 1,
  CHIMI_PROCESS_CAUSE_FAILED = 2,
  CHIMI_PROCESS_CAUSE_DEFECTED = 3,
  CHIMI_PROCESS_CAUSE_CANCELLED = 4,
  CHIMI_PROCESS_CAUSE_FORCED = 5,
};

/* `cause` of an admission-rejected event. */
enum {
  CHIMI_ADMISSION_CAPACITY_REACHED = 1,
  CHIMI_ADMISSION_NAME_TAKEN = 2,
  CHIMI_ADMISSION_STOPPED = 3,
  CHIMI_ADMISSION_START_FAILED = 4,
};

/* `outcome` of a terminated event whose cause is defected: 0, or why the
   scheduler saw the body end without returning from its entry. */
enum {
  CHIMI_PROCESS_DEFECT_STACK_OVERFLOW = 1,
};

/* `outcome` of a send event. */
enum {
  CHIMI_SEND_ACCEPTED = 1,
  CHIMI_SEND_FULL = 2,
  CHIMI_SEND_UNAVAILABLE = 3,
};

enum {
  CHIMI_CLOCK_TRACE_ADVANCED = 1,
  CHIMI_CLOCK_TRACE_TIMER_STARTED = 2,
  CHIMI_CLOCK_TRACE_TIMER_FIRED = 3,
  CHIMI_CLOCK_TRACE_TIMER_CANCELLED = 4,
  CHIMI_CLOCK_TRACE_DEADLOCK_WAITER = 5,
  /* A cancellation scope's deadline passed (boundaries). */
  CHIMI_CLOCK_TRACE_SCOPE_FIRED = 6,
  /* A Wait.first parked (boundaries). */
  CHIMI_CLOCK_TRACE_SELECT_PARKED = 7,
  /* A Wait.first committed; `cause` is the event's index (boundaries). */
  CHIMI_CLOCK_TRACE_SELECT_COMMITTED = 8,
  /* SIGINT or SIGTERM cancelled the root; `cause` is the signal number
     (boundaries). */
  CHIMI_CLOCK_TRACE_SIGNAL_RECEIVED = 9,
};

typedef struct {
  uint32_t family;
  uint32_t kind;
  uint64_t sequence;
  uint64_t task;
  uint64_t parent;
  uint64_t cause;
  uint64_t channel;
  uint64_t capacity;
  uint64_t queue_depth;
  uint64_t waiter_depth;
  uint64_t discard_count;
  /* Process and clock families. Identities are 0 when absent. */
  uint64_t supervisor;
  uint64_t membership;
  uint64_t incarnation;
  uint64_t name;
  uint64_t parent_supervisor;
  uint64_t attempts_in_window;
  int64_t time;
  uint32_t address_kind;
  uint32_t outcome;
} ChimiSchedulerTraceEvent;

typedef void (*ChimiSchedulerTraceSink)(void *context,
                                        const ChimiSchedulerTraceEvent *event);
typedef void (*ChimiMessageRelease)(void *context, uint64_t message);
typedef void (*ChimiSpecContextRelease)(void *context, void *spec_context);

/* One task parked in a detected deadlock and the request kind it waits on
   (0 for a bare park). */
typedef struct {
  uint64_t task;
  uint32_t request_kind;
} ChimiDeadlockWaiter;

typedef void (*ChimiDeadlockReport)(void *context,
                                    const ChimiDeadlockWaiter *waiters,
                                    size_t count);

/* Why a channel request broke the capability contract. */
enum {
  /* The capability is not the requesting task's: another task owns it, its
     last owner ended, or this copy's token is stale. */
  CHIMI_VIOLATION_WRONG_OWNER = 1,
  /* The task issued a channel request while its previous one was pending. */
  CHIMI_VIOLATION_OVERLAPPING_OPERATION = 2,
  /* The capability was handed on while an operation on it was pending. */
  CHIMI_VIOLATION_PENDING_OPERATION = 3,
  /* The request named a channel that was released. */
  CHIMI_VIOLATION_UNKNOWN_CHANNEL = 4,
  /* A release named a channel some task still holds. */
  CHIMI_VIOLATION_CHANNEL_STILL_LIVE = 5,
  /* The capability travels in a sent message no task has received yet, so
     the copy used is stale. */
  CHIMI_VIOLATION_IN_FLIGHT = 6,
  /* A broadcast or watch message held a Receiver or Completion, which every
     subscriber's copy would duplicate. */
  CHIMI_VIOLATION_PUBLISHED_CAPABILITY = 7,
  /* The request named a channel of another kind (a subscribe to a plain
     channel, a send to a subscription). */
  CHIMI_VIOLATION_WRONG_KIND = 8,
  /* A send carried the Receiver of the channel it was sent on: once the
     message is queued, no task could ever receive it. */
  CHIMI_VIOLATION_OWN_RECEIVER = 9,
  /* A task request named a task that does not exist. */
  CHIMI_VIOLATION_UNKNOWN_TASK = 10,
};

enum {
  CHIMI_CAPABILITY_NONE = 0,
  CHIMI_CAPABILITY_RECEIVER = 1,
  CHIMI_CAPABILITY_COMPLETION = 2,
  /* A Task handle: a task's result, cancel or wait on a task it did not start. */
  CHIMI_CAPABILITY_TASK = 3,
};

/* One capability violation. The scheduler defects `task` with a channel
   capability violation code (or, for CHIMI_CAPABILITY_TASK, the task one)
   and reports this record first. Identities are 0 when absent: `owner` is 0
   when the capability's last owner ended or no task owns the handle.
   `destination` is the receiving task of a transfer, and for
   CHIMI_CAPABILITY_TASK the task the handle names; `channel` is then 0.
   `reason` is CHIMI_VIOLATION_WRONG_OWNER or _UNKNOWN_TASK for a task handle. */
typedef struct {
  uint64_t task;
  uint64_t channel;
  uint64_t owner;
  uint64_t destination;
  uint32_t request_kind;
  uint32_t capability;
  uint32_t reason;
} ChimiCapabilityViolation;

/* One Receiver or Completion inside a sent message: its channel, the token of
   the sender's copy, and CHIMI_CAPABILITY_RECEIVER or _COMPLETION.

   A send whose reply is OK or PENDING puts each one in flight with token + 1,
   so the host writes token + 1 into the message's copies before it sends and
   the sender's own copies are stale from then on. The task that receives the
   message owns them. A reply of CLOSED or ABORTED gives them back to the
   sender with their old tokens, and a discarded message aborts their
   channels as its owner's exit would. Any ERROR reply changes nothing: one
   that is not the sender's current copy defects the sender. */
typedef struct {
  uint64_t channel;
  uint64_t token;
  uint32_t capability;
} ChimiCarriedCapability;

typedef struct ChimiMessageCapabilities {
  const ChimiCarriedCapability *items;
  size_t count;
} ChimiMessageCapabilities;

/* Called once per violation, before the violating task begins to end, under
   the conditions of ChimiValueRelease: on the scheduler's thread with no task
   running, and it must not call back into the scheduler. The record lives
   for the call. */
typedef void (*ChimiCapabilityViolationReport)(void *context,
                                               const ChimiCapabilityViolation *violation);

/* How one incarnation ended (`cause` is the process_terminated event's cause
   code). The kernel builds it for every end, under any trace mode. */
typedef struct {
  uint64_t membership;
  uint64_t incarnation;
  uint64_t cause;
  /* 1 when the body overflowed its fiber stack, which the host cannot see:
     the body never returns from its entry. */
  uint32_t stack_overflow;
  /* The message the body reported with chimi_fiber_report_defect, or NULL.
     It lives for the report's call. */
  const char *message;
} ChimiProcessTermination;

/* Called with the record of every incarnation that defected, as it finishes
   and before its process_terminated event, whatever the trace mode. It runs
   on the scheduler's thread with no task running and must not call back
   into the scheduler. The record lives for the call. */
typedef void (*ChimiProcessDefectReport)(void *context,
                                         const ChimiProcessTermination *termination);

enum {
  CHIMI_SCHEDULER_CLOCK_REAL = 0,
  CHIMI_SCHEDULER_CLOCK_VIRTUAL = 1,
};

/* Releases one host word the scheduler took over and will never hand back.

   Ownership. The scheduler takes over a word at these points:
   - A task value: the `value` of a CHIMI_FIBER_SUCCEEDED, or the
     `defect_code` of a CHIMI_FIBER_DEFECTED, that a task's fiber returns
     from its entry (or from its cleanup after a cancel). Process bodies are
     not tasks here: their end codes belong to the kernel. Scheduler-made
     defect codes (deadlock, capability violations) are not host words and
     are never released. Every word a task returns reaches the hook, so a
     host whose tasks return both owned and plain words must tell them
     apart itself, for example by a tag bit.
   - A channel value: the `value` of a CHIMI_REQUEST_CHANNEL_SEND once the
     reply is OK or PENDING. A reply of ERROR leaves it with the sender.

   It leaves the scheduler exactly once, by one of:
   - delivery: a CHIMI_REQUEST_CHANNEL_RECEIVE reply of SUCCEEDED hands a
     channel value to the receiver;
   - return: a CHIMI_REQUEST_CHANNEL_SEND reply of CLOSED or ABORTED hands
     the value back to its sender;
   - the outcome: chimi_scheduler_execute_with_config or
     chimi_scheduler_run returns the root's result, or the defect code of the task the outcome's `origin` names,
     and that word passes to the caller;
   - release: this hook, called once per word.

   Delivery and return happen when the scheduler writes the reply into the
   request record, not when the fiber reads it. A fiber resumed with
   CHIMI_FIBER_CANCEL still owns the value its record's last reply carries
   (SUCCEEDED for a receive, CLOSED or ABORTED for a send) and must free it.
   A record still saying PENDING carries nothing the fiber owns: a parked
   send's value stays the scheduler's.

   A CHIMI_REQUEST_TASK_RESULT reply copies a task value without consuming
   it (Task.result may be asked again), so every task value except the one
   the outcome carries is released, whether it was observed or not, after
   the root is terminal and before the call returns. A channel value is
   released when it is discarded: its parked send is cancelled, its channel
   is aborted or released (no value names it) while it is queued, or the task
   it was handed to (a receiver, or a refused sender) is cancelled before the
   reply is written. A channel's release releases each queued value at once;
   values already delivered are never released. Releasing a channel answers a parked send ABORTED, which hands
   its value back, and a parked receive ABORTED. Any value still held when
   the call returns is released then.

   The hook runs on the thread that called the scheduler, on that thread's
   own stack: never inside a task fiber, and with no task
   running, so it must not assume any task's heap is current. It must not
   call back into the scheduler. */
typedef void (*ChimiValueRelease)(void *context, int64_t value);
/* Returns a copy of the channel message `value` for another broadcast or
   watch subscription; the scheduler then holds the copy like any accepted
   message. Receives `release_context`. */
typedef int64_t (*ChimiValueCopy)(void *context, int64_t value);

/* Releases the `context` of a CHIMI_REQUEST_TASK_START whose task never runs
   its entry.

   The scheduler takes over the context when it replies OK to the start; a
   reply of ERROR leaves it with the starter. Once the task's entry runs, the
   context belongs to the entry. A task can end before its entry runs: it is
   cancelled, or its owner ends, while it is still queued. Its fiber then
   ends without calling the entry, and this hook receives the context once;
   no entry ever sees it. A null context is never passed. The hook
   runs under the same conditions as ChimiValueRelease. */
typedef void (*ChimiTaskContextRelease)(void *context, void *task_context);

/* Frees the heap of a fiber the scheduler abandons: one that parked again
   while it was being forced or while its cancellation unwound. Such a fiber
   can never run again, and destroying it would unwind through C, so the
   scheduler forgets it with its stack. Called with `release_context` on the
   fiber's own carrier thread, right after the resume in which it parked
   again, before any other fiber runs on that thread, and at most once for
   each fiber; the fiber's request is never served. The hook must not run code
   on the fiber's stack. May be null, which leaves the heap to process exit. */
typedef void (*ChimiAbandonedHeapRelease)(void *context);

/* Called on a carrier thread other than the caller's, with `carrier_context`
   and the carrier's index (1 and up), before that carrier runs any fiber or
   any other hook; see ChimiSchedulerConfig.carriers. It runs outside the
   scheduler's lock, so it may run at the same time as another carrier's
   enter hook or any other hook, and never when a carrier could not get a
   thread. */
typedef void (*ChimiCarrierEnter)(void *context, uint32_t carrier);

/* The arguments of chimi_scheduler_run.

   Threads: the entry and every task run on their carrier's thread, without
   the scheduler's lock, and carrier_enter as it says. Every other hook (the
   trace sink, the release and copy hooks, and the violation and
   defect reports) runs one call at a time: during the run on whichever
   carrier thread holds the lock, so with several carriers it may run on a
   thread the host did not start, and before and after the run (starting
   the entry, tearing the scheduler down) on the calling thread. The deadlock
   report runs on the calling thread before chimi_scheduler_run returns.
   With one carrier, everything runs on the calling thread. */
typedef struct {
  ChimiFiberEntry entry;
  void *context;
  size_t stack_bytes;
  uint32_t trace_mode;
  uint32_t clock_mode;
  ChimiSchedulerTraceSink trace_sink;
  void *trace_context;
  /* Called once for each accepted message the scheduler discards unread. */
  ChimiMessageRelease release_message;
  ChimiSpecContextRelease release_spec_context;
  void *release_context;
  /* Under the virtual clock, called once before chimi_scheduler_run returns
     when the root defected with CHIMI_SCHEDULER_DEFECT_DEADLOCK, with every
     parked task and the operation it waits on. May be null. */
  ChimiDeadlockReport deadlock_report;
  void *deadlock_context;
  /* The task and channel hooks of ChimiSchedulerExecuteConfig, with the same
     contract; both receive `release_context`. The root's value or defect
     code passes to the caller as the outcome, except when the call returns
     CHIMI_FIBER_PARKED: the suspended execution then keeps every word it
     holds. May be null. */
  ChimiValueRelease release_task_value;
  ChimiValueRelease release_channel_value;
  ChimiTaskContextRelease release_task_context;
  /* Called for each channel capability violation; may be null. */
  ChimiCapabilityViolationReport capability_violation_report;
  void *capability_violation_context;
  /* Called for each process incarnation that defected; may be null. */
  ChimiProcessDefectReport process_defect_report;
  void *process_defect_context;
  /* The runner's received-signal word: 0, or the number of the first SIGINT or
     SIGTERM its handler saw. The scheduler reads it between resumes and
     cancels the root once; an injected signal is written here when it fires.
     May be null. */
  volatile int32_t *signal;
  /* Read end of a non-blocking pipe the handler writes a byte to, so a
     real-clock wait wakes; 0 or negative for none, so a zeroed config has
     none. While a supervisor runs, a real-clock
     run with nothing to do waits on it instead of reporting a deadlock. */
  int32_t signal_fd;
  /* Nonzero: deliver this signal when the execution clock reaches
     `injected_signal_at` nanoseconds (the runner's --signal option). */
  int32_t injected_signal;
  int64_t injected_signal_at;
  /* Copies a message for each broadcast or watch subscription past the
     first; may be null only when no program publishes to more than one. */
  ChimiValueCopy copy_channel_value;
  /* The runner's std/signal word: its handler sets bit `code - 1` (see
     CHIMI_REQUEST_SIGNAL_WAIT) with an atomic OR and writes a byte to
     `signal_fd`; the scheduler takes the bits between resumes. May be null. */
  volatile uint32_t *user_signals;
  /* std/signal signals to latch at virtual instants (the runner's
     --signal=HUP@... option); `count` entries, or null and 0. */
  const ChimiInjectedSignal *injected_user_signals;
  size_t injected_user_signal_count;
  /* How many carriers run the program: 0 or 1 runs one, on the calling
     thread; n above 1 runs carrier 0 there and carriers 1 to n-1 on threads
     the scheduler starts and joins before it returns. A root other than the
     entry starts on carrier 0. More than one with CHIMI_SCHEDULER_CLOCK_VIRTUAL,
     or a carrier that cannot get a thread or a wake pipe, defects with
     CHIMI_SCHEDULER_DEFECT_CODE before any task runs. A run that returns
     CHIMI_FIBER_PARKED on several carriers can never be continued. */
  uint32_t carriers;
  /* Called on each carrier thread the scheduler starts, before the carrier
     runs a fiber, so the host can bind its per-thread state (see
     ChimiCarrierEnter). May be null. */
  ChimiCarrierEnter carrier_enter;
  void *carrier_context;
  /* Receives `release_context`; see ChimiAbandonedHeapRelease. */
  ChimiAbandonedHeapRelease release_abandoned_heap;
} ChimiSchedulerConfig;

/* The arguments of chimi_scheduler_execute_with_config. The release hooks
   may be null; all three receive `release_context`. */
typedef struct {
  ChimiFiberEntry entry;
  void *context;
  size_t stack_bytes;
  uint32_t trace_mode;
  ChimiSchedulerTraceSink trace_sink;
  void *trace_context;
  ChimiValueRelease release_task_value;
  ChimiValueRelease release_channel_value;
  void *release_context;
  ChimiTaskContextRelease release_task_context;
} ChimiSchedulerExecuteConfig;

uint32_t chimi_fiber_abi_version(void);
ChimiFiber *chimi_fiber_create(ChimiFiberEntry entry, void *context,
                               ChimiFiberConfig config);
ChimiFiberEvent chimi_fiber_resume(ChimiFiber *fiber, uint32_t command);
void chimi_fiber_visit_roots(const ChimiFiber *fiber, ChimiRootVisitor visitor,
                             void *context);
size_t chimi_fiber_backtrace(const ChimiFiber *fiber, char *output,
                             size_t capacity);
void chimi_fiber_destroy(ChimiFiber *fiber);

ChimiFiberCommand chimi_fiber_park(const ChimiRootFrame *roots);
ChimiFiberCommand chimi_fiber_request(void *request, const ChimiRootFrame *roots);
/* Read by the running fiber after a resume. 1 when that resume was a
   task-level cancellation: the fiber must unwind without any request that can
   park, CHIMI_REQUEST_SCOPE_EXIT included. A scope's cancellation, or the
   cancellation a process body's receive returns once its drain is done, is
   not terminal. */
uint32_t chimi_fiber_cancel_is_terminal(void);
/* Read by the running fiber after a resume: why that resume cancelled it,
   as a CHIMI_CANCEL_* code, or 0 when it was no cancellation or the reason
   is unknown. When `inherited` is not NULL it gets the result word of the
   child whose cancellation this one continues (a parent waiting in
   CHIMI_REQUEST_TASK_RESULT on a child that ended cancelled), or 0; the word
   stays the scheduler's, so the host copies what it needs. A
   CHIMI_RESPONSE_CANCELLED reply to a task result, any or drain request
   carries the child's word in `value` the same way. A
   CHIMI_REQUEST_TASK_CANCEL names its reason in `value`:
   CHIMI_CANCEL_DECIDED or CHIMI_CANCEL_OWNER_UNWOUND for a combinator
   cancelling the children it has left, anything else Task.cancel. Cannot
   park. */
enum {
  CHIMI_CANCEL_REQUESTED = 1,
  CHIMI_CANCEL_DECIDED = 2,
  CHIMI_CANCEL_TIMEOUT = 3,
  CHIMI_CANCEL_OWNER_UNWOUND = 4,
  CHIMI_CANCEL_SHUTDOWN = 5
};
uint32_t chimi_fiber_cancel_reason(int64_t *inherited);
/* The process incarnation the running fiber's task runs, or 0 when it is not
   a process body. It reads only the fiber's resume state and cannot park. */
uint64_t chimi_fiber_current_incarnation(void);
/* Called by a process body just before its entry returns
   CHIMI_FIBER_DEFECTED: why it defected. The scheduler keeps a copy with the
   incarnation and passes it to the ChimiProcessDefectReport as `message`.
   Ignored outside a process body and in a fiber resumed with a task-level
   cancellation (chimi_fiber_cancel_is_terminal), whose end the scheduler has
   decided. An end decided on another carrier while the body runs takes
   effect only at its next park, so a body that defects first ends defected.
   NULL reads as "defect". Never parks. */
void chimi_fiber_report_defect(const char *message);

/* Handle counts. Every live Sender, Receiver or Completion value the host
   holds is one reference to its channel, and every live Task value one
   reference to its task, wherever the value is allocated, so a copy in
   transit (a message, a task's captures or result) counts while the
   scheduler holds it. The host calls chimi_fiber_handle_retain when it makes
   or copies such a value and chimi_fiber_handle_drop when it frees one; the
   key is the channel id, or the task id with CHIMI_TASK_HANDLE_KEY set. Both
   may be called from any thread, with or without a fiber, inside any hook
   of the scheduler's, and never park. A retain must be counted before the
   copy it counts can reach another carrier.

   When a key's count reaches zero no value can name it again, and the
   scheduler releases it: at the next request of a fiber on the thread that
   dropped it, on behalf of that fiber's task, or once
   that thread's carrier has no ready task, on behalf of none. A key dropped
   on a thread that runs no carrier, or after chimi_scheduler_run returned,
   is not released: teardown releases every value the scheduler holds.

   The counts belong to the process, so runs must not overlap: each
   chimi_scheduler_run or chimi_scheduler_execute starts with no handle
   counted, and keys an earlier run queued are never released. A value an
   earlier run counted must not be freed during a later run, since its key
   may name one of the later run's channels or tasks; a drop of a key the
   current run has not counted does nothing. */
#define CHIMI_TASK_HANDLE_KEY (UINT64_C(1) << 63)
void chimi_fiber_handle_retain(uint64_t key);
void chimi_fiber_handle_drop(uint64_t key);
/* 1 when a fired cancellation scope of the running task waits for its next
   cancellation point; a loop pass then issues CHIMI_REQUEST_SCOPE_CHECK. */
uint32_t chimi_fiber_scope_cancel_pending(void);
/* 1 when the running task is inside a timeout scope under the real clock:
   loop passes then issue CHIMI_REQUEST_SCOPE_CHECK every so often, because
   every request first fires the task's due scope deadlines. */
uint32_t chimi_fiber_scope_polls(void);
/* The execution clock's now in nanoseconds since its origin, read without a
   scheduler request, so it parks nothing and checks no cancellation. From a
   running fiber it is what CHIMI_REQUEST_TIMER_NOW would answer. After a run
   it is the clock the last fiber resumed on this thread read: still moving
   under the real clock, and where that fiber left virtual time. 0 before any
   resume. */
int64_t chimi_fiber_now(void);
ChimiSchedulerOutcome chimi_scheduler_execute(ChimiFiberEntry entry, void *context,
                                              size_t stack_bytes,
                                              uint32_t trace_mode,
                                              ChimiSchedulerTraceSink trace_sink,
                                              void *trace_context);
/* chimi_scheduler_execute with release hooks; chimi_scheduler_execute is
   this call with both hooks null. */
ChimiSchedulerOutcome chimi_scheduler_execute_with_config(
    const ChimiSchedulerExecuteConfig *config);
/* Runs the root to its outcome, then stops every supervisor still running.
   Under the real clock a root parked with no timer pending and no host
   operation in flight is not a deadlock, because a host event may still
   arrive: the call returns state CHIMI_FIBER_PARKED and leaves the
   suspended execution in place. */
ChimiSchedulerOutcome chimi_scheduler_run(const ChimiSchedulerConfig *config);
/* The memberships the process kernel still held when the last
   chimi_scheduler_run finished its root and stopped every supervisor: zero
   unless a removal or stop leaked one. Zero before any run. */
size_t chimi_scheduler_live_memberships(void);
/* The most task records the scheduler held at once during the last
   chimi_scheduler_run, the root included. A loop that starts and drops
   tasks keeps it bounded, because each record goes once its task is
   released (no value names it) and terminal. Zero before any run. */
size_t chimi_scheduler_peak_task_records(void);

#endif
