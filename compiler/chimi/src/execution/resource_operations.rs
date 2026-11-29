//! `std/resource.scoped` on the reference interpreter. The native runtime
//! implements the same contract in `intrinsics/scopes.rs` `resource_scoped`; the `std-tests/resource` programs
//! run on both and must agree. The interpreter has no scheduler, so nothing
//! can cancel a release here and masking is a native concern.

use std::sync::Arc;

use super::causes::Suppression;
use super::{Control, Environment, Evaluator, RuntimeValue, Trail};
use crate::ids::CoreNodeId;
use crate::standard::StandardFunction;

impl Evaluator<'_> {
    pub(super) fn invoke_resource_scoped(
        &mut self,
        arguments: Vec<RuntimeValue>,
        span: u64,
        call_node: CoreNodeId,
        environment: Environment,
    ) -> Control {
        let [
            RuntimeValue::Callable(acquire),
            RuntimeValue::Callable(release),
            RuntimeValue::Callable(use_resource),
        ] = arguments.as_slice()
        else {
            return self.intrinsic_shape_defect(StandardFunction::ResourceScoped, call_node);
        };
        let (release, use_resource) = (release.clone(), use_resource.clone());
        let handle = match self.invoke(
            acquire.clone(),
            Vec::new(),
            span,
            call_node,
            environment.clone(),
        ) {
            Control::Success(handle) => handle,
            other => return other,
        };
        let used = self.invoke(
            use_resource,
            vec![handle.clone()],
            span,
            call_node,
            environment.clone(),
        );
        let released = self.invoke(release, vec![handle], span, call_node, environment);
        after_release(used, released, call_node)
    }
}

/// The outcome of a scoped use once its release has run
/// (`std/resource.chimi`, `scoped`): a release failure replaces the use's value
/// or failure; a defect or cancellation in the use stays primary; a release
/// defect replaces everything except a use defect. The outcome that loses,
/// unless it is a success, is kept as a suppressed cause of the winner's: a
/// losing release as `Cleanup`, a replaced use as `Displaced` (CHI-236). A
/// failure raised without a source construction starts at `call_node` first,
/// as the call would have stamped it, since a cause fixes its location.
fn after_release(used: Control, released: Control, call_node: CoreNodeId) -> Control {
    let use_wins = match (&used, &released) {
        (Control::Defect { .. }, _) => true,
        (_, Control::Defect { .. }) => false,
        (Control::Cancellation(_), _) => true,
        (_, Control::Failure(..) | Control::Cancellation(_)) => false,
        _ => true,
    };
    let (winner, loser, reason) = if use_wins {
        (used, released, Suppression::Cleanup)
    } else {
        (released, used, Suppression::Displaced)
    };
    let located = |control: Control| match control {
        Control::Failure(value, trail) if trail.cause.is_none() && trail.origin.is_none() => {
            Control::Failure(value, Trail::at(call_node))
        }
        control => control,
    };
    let (winner, loser) = (located(winner), located(loser));
    match (winner.cause(), loser.cause()) {
        (Some(cause), Some(lost)) => {
            let cause = cause.with_suppressed(Arc::unwrap_or_clone(lost), reason);
            winner.with_cause(cause)
        }
        _ => winner,
    }
}
