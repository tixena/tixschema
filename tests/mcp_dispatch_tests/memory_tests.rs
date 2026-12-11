//! `McpMemoryGroupState`: the groups of each caller kept in memory, their expiry, and the source of
//! changes. Every state manager here reads a clock the test moves.

use crate::LookupService;
use crate::groups::{Library, LookupError, LookupReply, LookupRequest};
use crate::lookup_mcp::{
    self, McpChange, McpClock, McpGroupState as _, McpGrouped, McpMemoryGroupState,
};
use crate::support::{Lines, Recorded, Tasks, block_on, call, id, request};
use alloc::collections::VecDeque;
use alloc::sync::Arc;
use alloc::task::Wake;
use core::future::{Future, ready};
use core::iter::repeat_with;
use core::panic::AssertUnwindSafe;
use core::pin::pin;
use core::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use core::task::{Context, Poll, Waker};
use serde_json::{Value, json};
use std::panic::catch_unwind;

const LIBRARY: lookup_mcp::McpEndpoint = lookup_mcp::McpEndpoint::new(
    &[crate::LookupServiceSchema::MCP_NAMES],
    &[lookup_mcp::catalog],
    &[crate::LookupServiceSchema::MCP_GROUPS],
);

const MINUTE: u64 = 60_000;

type Groups = McpMemoryGroupState<&'static str, fn(&Member) -> &'static str, Moved>;

type Source<'state> =
    lookup_mcp::McpGroupChanges<'state, &'static str, fn(&Member) -> &'static str, Moved>;

/// A context that holds the call of its request, as an application's may.
struct Calling {
    call: lookup_mcp::McpCall,
    name: &'static str,
}

#[derive(Default)]
struct Counted(AtomicUsize);

#[derive(Clone)]
struct Member {
    groups: Arc<Groups>,
    name: &'static str,
}

/// A clock the test moves, and that panics when the test asks it to.
#[derive(Clone, Default)]
struct Moved {
    breaks: Arc<AtomicBool>,
    now: Arc<AtomicU64>,
}

struct Named(&'static str);

/// A source of changes an application writes: it yields what it was built with, then ends.
struct Scripted(VecDeque<McpChange>);

impl LookupService<Member> for Library {
    fn get_version(
        &self,
        _ctx: &Member,
        _req: LookupRequest,
    ) -> impl Future<Output = Result<LookupReply, LookupError>> {
        ready(Err(LookupError::NotFound))
    }

    fn lookup(
        &self,
        _ctx: &Member,
        _req: LookupRequest,
    ) -> impl Future<Output = Result<LookupReply, LookupError>> {
        ready(Err(LookupError::NotFound))
    }
}

impl McpClock for Moved {
    fn now_ms(&self) -> u64 {
        assert!(
            !self.breaks.swap(false, Ordering::SeqCst),
            "the clock broke"
        );
        self.now.load(Ordering::SeqCst)
    }
}

impl McpGrouped for Member {
    type State = Groups;

    fn group_state(&self) -> &Groups {
        &self.groups
    }
}

impl Moved {
    fn break_the_next_read(&self) {
        self.breaks.store(true, Ordering::SeqCst);
    }

    fn forward_minutes(&self, minutes: u64) {
        self.now.fetch_add(minutes * MINUTE, Ordering::SeqCst);
    }
}

impl lookup_mcp::McpChanges for Scripted {
    fn next_change(&mut self) -> impl Future<Output = Option<McpChange>> {
        ready(self.0.pop_front())
    }
}

impl Wake for Counted {
    fn wake(self: Arc<Self>) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}

/// A waker that counts how often it is woken.
fn counting() -> (Arc<Counted>, Waker) {
    let counter = Arc::new(Counted::default());
    (Arc::clone(&counter), Waker::from(counter))
}

fn member(groups: &Arc<Groups>, name: &'static str) -> Member {
    Member {
        groups: Arc::clone(groups),
        name,
    }
}

fn named(ctx: &Member) -> &'static str {
    ctx.name
}

fn none() -> Vec<String> {
    Vec::new()
}

fn on(ctx: &Member) -> Vec<String> {
    block_on(ctx.groups.enabled(ctx)).unwrap()
}

fn listen() -> Value {
    request(
        &id(1),
        "subscriptions/listen",
        json!({ "notifications": { "toolsListChanged": true } }),
    )
}

fn poll_next(source: &mut Source<'_>, waker: &Waker) -> Poll<Option<McpChange>> {
    pin!(source.next()).poll(&mut Context::from_waker(waker))
}

fn ready_change() -> Poll<Option<McpChange>> {
    Poll::Ready(Some(McpChange::ToolsListChanged))
}

fn posted() -> lookup_mcp::McpHttpRequest {
    lookup_mcp::McpHttpRequest::new(
        "POST".to_owned(),
        "/mcp".to_owned(),
        Vec::new(),
        listen().to_string().into_bytes(),
    )
}

fn spawned<Task>(task: Task) -> Task
where
    Task: Future + Send + 'static,
{
    task
}

fn state(expiry_minutes: u32) -> (Arc<Groups>, Moved) {
    let clock = Moved::default();
    (
        Arc::new(Groups::with_clock(expiry_minutes, named, clock.clone())),
        clock,
    )
}

fn switch(ctx: &Member, group: &str, to: bool) {
    block_on(ctx.groups.set(ctx, group, to)).unwrap();
}

fn woken(counter: &Counted) -> usize {
    counter.0.load(Ordering::SeqCst)
}

#[test]
fn a_state_manager_built_with_new_accepts_an_expiry_and_a_key_reader() {
    let groups = McpMemoryGroupState::new(0, |ctx: &Named| ctx.0);
    let ana = Named("ana");
    block_on(groups.set(&ana, "lookups", true)).unwrap();
    assert_eq!(
        block_on(groups.enabled(&ana)).unwrap(),
        Vec::<String>::new()
    );
}

#[test]
fn a_group_is_on_for_the_caller_that_turned_it_on_and_for_no_other() {
    let (groups, _clock) = state(30);
    switch(&member(&groups, "ana"), "lookups", true);
    assert_eq!(on(&member(&groups, "ana")), ["lookups"]);
    assert_eq!(on(&member(&groups, "luis")), none());
}

#[test]
fn the_groups_come_in_name_order_each_once() {
    let (groups, _clock) = state(30);
    let ana = member(&groups, "ana");
    for group in ["templates", "lookups", "lookups", "archive"] {
        switch(&ana, group, true);
    }
    assert_eq!(on(&ana), ["archive", "lookups", "templates"]);
}

#[test]
fn turning_a_group_off_removes_it() {
    let (groups, _clock) = state(30);
    let ana = member(&groups, "ana");
    switch(&ana, "lookups", true);
    switch(&ana, "templates", true);
    switch(&ana, "lookups", false);
    assert_eq!(on(&ana), ["templates"]);
    switch(&ana, "templates", false);
    assert_eq!(on(&ana), none());
    switch(&ana, "templates", false);
    assert_eq!(on(&ana), none());
}

#[test]
fn the_groups_expire_thirty_minutes_after_the_last_request() {
    let (groups, clock) = state(30);
    let ana = member(&groups, "ana");
    switch(&ana, "lookups", true);
    clock.forward_minutes(29);
    assert_eq!(on(&ana), ["lookups"]);
    clock.forward_minutes(1);
    assert_eq!(on(&ana), none());
    switch(&ana, "templates", true);
    assert_eq!(on(&ana), ["templates"]);
}

#[test]
fn enabled_does_not_renew_but_seen_does() {
    let (groups, clock) = state(30);
    let ana = member(&groups, "ana");
    switch(&ana, "lookups", true);
    clock.forward_minutes(29);
    assert_eq!(on(&ana), ["lookups"]);
    block_on(groups.seen(&ana));
    clock.forward_minutes(29);
    assert_eq!(on(&ana), ["lookups"]);
    clock.forward_minutes(1);
    assert_eq!(on(&ana), none());
}

#[test]
fn seen_by_a_caller_with_no_group_on_keeps_no_time_for_the_next_group() {
    let (groups, clock) = state(30);
    let ana = member(&groups, "ana");
    block_on(groups.seen(&ana));
    clock.forward_minutes(10);
    switch(&ana, "lookups", true);
    clock.forward_minutes(25);
    assert_eq!(on(&ana), ["lookups"]);
}

#[test]
fn seen_after_the_groups_expired_does_not_bring_them_back() {
    let (groups, clock) = state(30);
    let ana = member(&groups, "ana");
    switch(&ana, "lookups", true);
    clock.forward_minutes(30);
    block_on(groups.seen(&ana));
    assert_eq!(on(&ana), none());
}

#[test]
fn an_expiry_of_zero_turns_the_groups_off_at_the_next_request() {
    let (groups, _clock) = state(0);
    let ana = member(&groups, "ana");
    switch(&ana, "lookups", true);
    assert_eq!(on(&ana), none());
}

#[test]
fn a_source_resolves_once_for_each_change_of_its_caller() {
    let (groups, _clock) = state(30);
    let ana = member(&groups, "ana");
    let (counter, waker) = counting();
    let mut source = groups.changes(&ana);
    assert!(poll_next(&mut source, &waker).is_pending());
    assert_eq!(woken(&counter), 0);
    switch(&ana, "lookups", true);
    assert_eq!(woken(&counter), 1);
    assert_eq!(poll_next(&mut source, &waker), ready_change());
    assert!(poll_next(&mut source, &waker).is_pending());
    switch(&ana, "lookups", false);
    assert_eq!(woken(&counter), 2);
    assert_eq!(poll_next(&mut source, &waker), ready_change());
    assert!(poll_next(&mut source, &waker).is_pending());
}

#[test]
fn a_change_of_another_caller_does_not_resolve_the_source() {
    let (groups, _clock) = state(30);
    let (counter, waker) = counting();
    let mut source = groups.changes(&member(&groups, "ana"));
    assert!(poll_next(&mut source, &waker).is_pending());
    switch(&member(&groups, "luis"), "lookups", true);
    assert_eq!(woken(&counter), 0);
    assert!(poll_next(&mut source, &waker).is_pending());
    switch(&member(&groups, "luis"), "lookups", false);
    assert!(poll_next(&mut source, &waker).is_pending());
    assert_eq!(woken(&counter), 0);
}

#[test]
fn a_set_that_changes_nothing_does_not_resolve_the_source() {
    let (groups, _clock) = state(30);
    let ana = member(&groups, "ana");
    switch(&ana, "lookups", true);
    let (counter, waker) = counting();
    let mut source = groups.changes(&ana);
    assert!(poll_next(&mut source, &waker).is_pending());
    switch(&ana, "lookups", true);
    switch(&ana, "templates", false);
    assert_eq!(woken(&counter), 0);
    assert!(poll_next(&mut source, &waker).is_pending());
}

#[test]
fn an_expiry_is_not_announced() {
    let (groups, clock) = state(30);
    let ana = member(&groups, "ana");
    switch(&ana, "lookups", true);
    let (counter, waker) = counting();
    let mut source = groups.changes(&ana);
    assert!(poll_next(&mut source, &waker).is_pending());
    clock.forward_minutes(30);
    assert_eq!(on(&ana), none());
    assert!(poll_next(&mut source, &waker).is_pending());
    assert_eq!(woken(&counter), 0);
}

#[test]
fn a_set_on_an_expired_caller_is_a_change_and_a_set_off_is_not() {
    let (groups, clock) = state(30);
    let ana = member(&groups, "ana");
    switch(&ana, "lookups", true);
    let (counter, waker) = counting();
    let mut source = groups.changes(&ana);
    assert!(poll_next(&mut source, &waker).is_pending());
    clock.forward_minutes(30);
    switch(&ana, "lookups", false);
    assert_eq!(woken(&counter), 0);
    switch(&ana, "lookups", true);
    assert_eq!(woken(&counter), 1);
    assert_eq!(poll_next(&mut source, &waker), ready_change());
}

#[test]
fn every_source_of_a_caller_is_woken_and_a_source_made_after_the_others_dropped_works() {
    let (groups, _clock) = state(30);
    let ana = member(&groups, "ana");
    let (_first_counter, first_waker) = counting();
    let (second_counter, second_waker) = counting();
    let mut first = groups.changes(&ana);
    let mut second = groups.changes(&ana);
    assert!(poll_next(&mut first, &first_waker).is_pending());
    assert!(poll_next(&mut second, &second_waker).is_pending());
    assert!(poll_next(&mut second, &second_waker).is_pending());
    drop(first);
    switch(&ana, "lookups", true);
    assert_eq!(woken(&second_counter), 1);
    assert_eq!(poll_next(&mut second, &second_waker), ready_change());
    drop(second);
    let (later_counter, later_waker) = counting();
    let mut later = groups.changes(&ana);
    assert!(poll_next(&mut later, &later_waker).is_pending());
    switch(&ana, "lookups", false);
    assert_eq!(woken(&later_counter), 1);
}

#[test]
fn a_poisoned_lock_fails_enabled_and_set_and_leaves_seen_alone() {
    let (groups, clock) = state(30);
    let ana = member(&groups, "ana");
    clock.break_the_next_read();
    assert!(catch_unwind(AssertUnwindSafe(|| groups.enabled(&ana))).is_err());
    assert_eq!(
        block_on(groups.enabled(&ana)),
        Err(lookup_mcp::McpGroupStateFailed::new())
    );
    assert_eq!(
        block_on(groups.set(&ana, "lookups", true)),
        Err(lookup_mcp::McpGroupStateFailed::new())
    );
    block_on(groups.seen(&ana));
    let (_counter, waker) = counting();
    let mut source = groups.changes(&ana);
    assert_eq!(poll_next(&mut source, &waker), Poll::Ready(None));
}

fn asked(ctx: &Member, message: &Value) -> Value {
    let text = block_on(lookup_mcp::answer(
        &message.to_string(),
        &Library::default(),
        |_call| ctx.clone(),
        &Lines::default(),
        &lookup_mcp::McpInFlight::default(),
    ))
    .unwrap();
    serde_json::from_str(&text).unwrap()
}

fn listed(ctx: &Member) -> Vec<String> {
    asked(ctx, &request(&id(2), "tools/list", json!({})))["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|tool| tool["name"].as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn the_state_manager_drives_the_tool_list_and_announces_the_change_to_a_listening_stream() {
    let (groups, _clock) = state(30);
    let ana = member(&groups, "ana");
    let luis = member(&groups, "luis");
    let lines = Lines::default();
    let in_flight = lookup_mcp::McpInFlight::default();
    let mut source = groups.changes(&ana);
    let mut tasks = Tasks::default();
    tasks.spawn(async {
        let answered = lookup_mcp::answer_listening(
            &listen().to_string(),
            &Library::default(),
            |_call| ana.clone(),
            &lines,
            &in_flight,
            &mut source,
        )
        .await;
        assert_eq!(answered, None);
    });
    tasks.run_until_idle();
    assert_eq!(lines.written().len(), 1);

    assert!(!listed(&ana).contains(&"lookup-document".to_owned()));
    let enabled = asked(
        &ana,
        &call(&id(3), "mcp_enable_group", &json!({ "group": "lookups" })),
    );
    assert_eq!(
        enabled["result"]["structuredContent"],
        json!({ "on": ["lookups"] })
    );
    tasks.run_until_idle();
    assert!(listed(&ana).contains(&"lookup-document".to_owned()));
    assert!(!listed(&luis).contains(&"lookup-document".to_owned()));
    let written = lines.written();
    assert_eq!(written.len(), 2);
    assert_eq!(
        serde_json::from_str::<Value>(&written[1]).unwrap()["method"],
        "notifications/tools/list_changed"
    );

    asked(
        &luis,
        &call(&id(4), "mcp_enable_group", &json!({ "group": "lookups" })),
    );
    tasks.run_until_idle();
    assert_eq!(lines.written().len(), 2);
    assert_eq!(tasks.running(), 1);
}

#[test]
fn one_source_polled_with_many_wakers_keeps_only_the_last() {
    let (groups, _clock) = state(30);
    let ana = member(&groups, "ana");
    let mut source = groups.changes(&ana);
    let held: Vec<_> = repeat_with(counting).take(100).collect();
    for (_counter, waker) in &held {
        assert!(poll_next(&mut source, waker).is_pending());
    }
    switch(&ana, "lookups", true);
    let woken_by: Vec<usize> = held
        .iter()
        .map(|(counter, _waker)| woken(counter))
        .collect();
    assert_eq!(woken_by.iter().sum::<usize>(), 1);
    assert_eq!(woken_by[99], 1);
}

#[test]
fn the_waker_of_a_dropped_source_is_not_woken_while_another_source_lives() {
    let (groups, _clock) = state(30);
    let ana = member(&groups, "ana");
    let (dropped_counter, dropped_waker) = counting();
    let (kept_counter, kept_waker) = counting();
    let mut dropped = groups.changes(&ana);
    let mut kept = groups.changes(&ana);
    assert!(poll_next(&mut dropped, &dropped_waker).is_pending());
    assert!(poll_next(&mut kept, &kept_waker).is_pending());
    drop(dropped);
    switch(&ana, "lookups", true);
    assert_eq!(woken(&dropped_counter), 0);
    assert_eq!(woken(&kept_counter), 1);
}

#[test]
fn a_closure_over_the_source_of_the_state_manager_is_a_source_too() {
    let (groups, _clock) = state(30);
    let ana = member(&groups, "ana");
    let lines = Lines::default();
    let in_flight = lookup_mcp::McpInFlight::default();
    let mut changes = groups.changes(&ana);
    let mut source = async || changes.next().await;
    let mut tasks = Tasks::default();
    tasks.spawn(async {
        lookup_mcp::answer_listening(
            &listen().to_string(),
            &Library::default(),
            |_call| ana.clone(),
            &lines,
            &in_flight,
            &mut source,
        )
        .await;
    });
    tasks.run_until_idle();
    switch(&ana, "lookups", true);
    tasks.run_until_idle();
    assert_eq!(lines.written().len(), 2);
}

#[test]
fn a_source_the_application_writes_is_handed_in_as_it_is() {
    let (groups, _clock) = state(30);
    let ana = member(&groups, "ana");
    let lines = Lines::default();
    let mut source = Scripted(VecDeque::from([McpChange::ToolsListChanged]));
    let answered = block_on(lookup_mcp::answer_listening(
        &listen().to_string(),
        &Library::default(),
        |_call| ana.clone(),
        &lines,
        &lookup_mcp::McpInFlight::default(),
        &mut source,
    ));
    assert!(answered.is_some());
    let written = lines.written();
    assert_eq!(written.len(), 2);
    assert_eq!(
        serde_json::from_str::<Value>(&written[1]).unwrap()["method"],
        "notifications/tools/list_changed"
    );
}

#[test]
fn the_futures_of_the_listening_entry_points_are_send_with_a_source_handed_in() {
    drop(spawned(async move {
        let (groups, _clock) = state(30);
        let ana = member(&groups, "ana");
        let mut source = groups.changes(&ana);
        lookup_mcp::answer_listening(
            &listen().to_string(),
            &Library::default(),
            |_call| ana.clone(),
            &Lines::default(),
            &lookup_mcp::McpInFlight::default(),
            &mut source,
        )
        .await
    }));
    drop(spawned(async move {
        let (groups, _clock) = state(30);
        let ana = member(&groups, "ana");
        let library = Library::default();
        let mut source = groups.changes(&ana);
        lookup_mcp::serve_listening(
            &listen().to_string(),
            &lookup_mcp::McpServer::new(&LIBRARY, None, "Library"),
            |_call| ana.clone(),
            lookup_mcp::McpHost::new(&lookup_mcp::McpInFlight::default(), &Lines::default()),
            &|ctx: &Member, part, method: &str, params: &Value| {
                let held = library.clone();
                Box::pin(async move {
                    match part {
                        0 => lookup_mcp::route(method, params, &held, ctx).await,
                        _ => None,
                    }
                })
            },
            &mut source,
        )
        .await
    }));
    drop(spawned(async move {
        let (groups, _clock) = state(30);
        let ana = member(&groups, "ana");
        let settings = lookup_mcp::McpHttpSettings::new(&[], None);
        let mut source = groups.changes(&ana);
        lookup_mcp::answer_http_listening(
            &posted(),
            &settings,
            &Recorded::default(),
            &Library::default(),
            async move |_request: &lookup_mcp::McpHttpRequest, _call: lookup_mcp::McpCall| {
                Ok::<_, lookup_mcp::McpDenied>(lookup_mcp::McpAdmitted::new(ana.clone()))
            },
            &mut source,
        )
        .await
    }));
    drop(spawned(async move {
        let (groups, _clock) = state(30);
        let ana = member(&groups, "ana");
        let library = Library::default();
        let settings = lookup_mcp::McpHttpSettings::new(&[], None);
        let mut source = Scripted(VecDeque::new());
        lookup_mcp::serve_http_listening(
            &posted(),
            &settings,
            &Recorded::default(),
            &lookup_mcp::McpServer::new(&LIBRARY, None, "Library"),
            async move |_request: &lookup_mcp::McpHttpRequest, _call: lookup_mcp::McpCall| {
                Ok::<_, lookup_mcp::McpDenied>(lookup_mcp::McpAdmitted::new(ana.clone()))
            },
            &|ctx: &Member, part, method: &str, params: &Value| {
                let held = library.clone();
                Box::pin(async move {
                    match part {
                        0 => lookup_mcp::route(method, params, &held, ctx).await,
                        _ => None,
                    }
                })
            },
            &mut source,
        )
        .await
    }));
}

#[test]
fn a_test_builds_the_call_its_context_holds() {
    let groups = McpMemoryGroupState::new(30, |ctx: &Calling| ctx.name);
    let ana = Calling {
        call: lookup_mcp::McpCall::default(),
        name: "ana",
    };
    block_on(groups.set(&ana, "lookups", true)).unwrap();
    assert_eq!(block_on(groups.enabled(&ana)).unwrap(), ["lookups"]);
    assert!(!ana.call.cancelled());
    ana.call.progress(1.0, None, None);
}
