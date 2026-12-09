//! `LookupService`, which declares the group `lookups`, the context that
//! leads to the state manager, and the stand-in state manager that writes down every call.

use crate::lookup_mcp;
use alloc::sync::Arc;
use core::future::{Future, ready};
use serde::{Deserialize, Serialize};
use std::sync::Mutex;
use tixschema::{model_schema, service_schema};

#[model_schema(enable = ["jsonschema"])]
#[derive(Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case", tag = "errorCode")]
pub enum LookupError {
    NotFound,
}

#[model_schema(enable = ["jsonschema"])]
#[derive(Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct LookupRequest {
    pub id: String,
}

#[model_schema(enable = ["jsonschema"])]
#[derive(Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct LookupReply {
    pub version: u32,
}

/// Reads documents in the caller's workspace.
#[service_schema(transports = ["mcp"], mcp(groups(lookups = "Finds a document by its identifier.")))]
pub trait LookupService<Ctx> {
    /// Answers the current version of one document.
    #[service_schema_op(mcp(title = "Current Document Version", read_only))]
    async fn get_version(&self, ctx: &Ctx, req: LookupRequest) -> Result<LookupReply, LookupError>;

    /// Answers the current version of the document the identifier names.
    #[service_schema_op(mcp(name = "lookup-document", group = "lookups", scopes = ["documents:read"]))]
    async fn lookup(&self, ctx: &Ctx, req: LookupRequest) -> Result<LookupReply, LookupError>;
}

/// Answers every operation of the service, and writes down what reached it.
#[derive(Clone, Default)]
pub struct Library {
    pub reached: Arc<Mutex<Vec<String>>>,
}

impl Library {
    fn answer(&self, call: &str, req: &LookupRequest) -> Result<LookupReply, LookupError> {
        self.reach(format!("{call} {}", req.id));
        if req.id == "doc-1" {
            Ok(LookupReplyDraft { version: 7 }.into())
        } else {
            Err(LookupError::NotFound)
        }
    }

    fn reach(&self, call: String) {
        self.reached.lock().unwrap().push(call);
    }
}

// Every method below is synchronous work wrapped in an already-ready `Future`: nothing here waits
// on anything.
impl LookupService<Caller> for Library {
    fn get_version(
        &self,
        _ctx: &Caller,
        req: LookupRequest,
    ) -> impl Future<Output = Result<LookupReply, LookupError>> {
        ready(self.answer("get-version", &req))
    }

    fn lookup(
        &self,
        _ctx: &Caller,
        req: LookupRequest,
    ) -> impl Future<Output = Result<LookupReply, LookupError>> {
        ready(self.answer("lookup-document", &req))
    }
}

/// Keeps the groups that are on in one list, writes down every call the dispatcher makes, and
/// fails the call a test asks it to.
#[derive(Default)]
pub struct GroupStore {
    pub calls: Mutex<Vec<String>>,
    pub fails_enabled: Mutex<bool>,
    pub fails_set: Mutex<bool>,
    pub on: Mutex<Vec<String>>,
}

impl GroupStore {
    pub fn calls(&self) -> Vec<String> {
        self.calls.lock().unwrap().clone()
    }

    pub fn count(&self, call: &str) -> usize {
        self.calls().iter().filter(|held| *held == call).count()
    }

    pub fn fail_enabled(&self) {
        *self.fails_enabled.lock().unwrap() = true;
    }

    pub fn fail_set(&self) {
        *self.fails_set.lock().unwrap() = true;
    }

    pub fn note(&self, call: &str) {
        self.calls.lock().unwrap().push(call.to_owned());
    }

    fn switch(&self, group: &str, on: bool) {
        let mut held = self.on.lock().unwrap();
        held.retain(|name| name != group);
        if on {
            held.push(group.to_owned());
        }
    }

    pub fn turn_on(&self, group: &str) {
        self.on.lock().unwrap().push(group.to_owned());
    }
}

/// The context of one request: it leads to the state manager.
#[derive(Clone, Default)]
pub struct Caller {
    pub store: Arc<GroupStore>,
}

impl lookup_mcp::McpGrouped for Caller {
    type State = GroupStore;

    fn group_state(&self) -> &GroupStore {
        &self.store
    }
}

impl lookup_mcp::McpGroupState<Caller> for GroupStore {
    fn enabled(
        &self,
        _ctx: &Caller,
    ) -> impl Future<Output = Result<Vec<String>, lookup_mcp::McpGroupStateFailed>> {
        self.note("enabled");
        ready(if *self.fails_enabled.lock().unwrap() {
            Err(lookup_mcp::McpGroupStateFailed::new())
        } else {
            Ok(self.on.lock().unwrap().clone())
        })
    }

    fn seen(&self, _ctx: &Caller) -> impl Future<Output = ()> {
        self.note("seen");
        ready(())
    }

    fn set(
        &self,
        _ctx: &Caller,
        group: &str,
        on: bool,
    ) -> impl Future<Output = Result<(), lookup_mcp::McpGroupStateFailed>> {
        self.note(&format!("set {group} {on}"));
        if *self.fails_set.lock().unwrap() {
            return ready(Err(lookup_mcp::McpGroupStateFailed::new()));
        }
        self.switch(group, on);
        ready(Ok(()))
    }
}
