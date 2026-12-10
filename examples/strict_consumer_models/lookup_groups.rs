//! The request context and the state manager of the groups of `LedgerService`, written outside
//! the module that expands its dispatcher.

use crate::lookup_dispatcher::{McpGroupState, McpGroupStateFailed, McpGrouped};
use alloc::sync::Arc;
use core::future::{Future, ready};
use std::sync::Mutex;

/// Keeps the groups that are on, for every caller alike.
#[derive(Debug, Default)]
pub struct GroupLedger {
    on: Mutex<Vec<String>>,
}

/// The context of one request: it leads to the state manager.
#[derive(Clone, Debug, Default)]
pub struct LedgerContext {
    groups: Arc<GroupLedger>,
}

impl McpGrouped for LedgerContext {
    type State = GroupLedger;

    fn group_state(&self) -> &GroupLedger {
        &self.groups
    }
}

impl McpGroupState<LedgerContext> for GroupLedger {
    fn enabled(
        &self,
        _ctx: &LedgerContext,
    ) -> impl Future<Output = Result<Vec<String>, McpGroupStateFailed>> + Send {
        ready(
            self.on
                .lock()
                .map(|on| on.clone())
                .map_err(|_poisoned| McpGroupStateFailed::new()),
        )
    }

    fn seen(&self, _ctx: &LedgerContext) -> impl Future<Output = ()> + Send {
        ready(())
    }

    fn set(
        &self,
        _ctx: &LedgerContext,
        group: &str,
        on: bool,
    ) -> impl Future<Output = Result<(), McpGroupStateFailed>> + Send {
        ready(self.on.lock().map_or_else(
            |_poisoned| Err(McpGroupStateFailed::new()),
            |mut held| {
                held.retain(|name| name != group);
                if on {
                    held.push(group.to_owned());
                }
                Ok(())
            },
        ))
    }
}
