//! The bare `notifications/tools/list_changed` a stdio entry point writes ahead of the answer of
//! `mcp_enable_group` or `mcp_disable_group`, unless a listen that asked for tool list changes is
//! in flight. Nothing here waits on a clock: the listens end on the events the test feeds.

use crate::document_mcp;
use crate::groups::{Caller, Library};
use crate::http_tests::post;
use crate::lookup_mcp::{self, McpChange, McpInFlight};
use crate::support::{Feed, Lines, Recorded, Tasks, block_on, call, id, request};
use crate::tests::Archive;
use serde_json::{Value, json};

const BARE: &str = r#"{"jsonrpc":"2.0","method":"notifications/tools/list_changed"}"#;

fn switch(
    caller: &Caller,
    in_flight: &McpInFlight,
    lines: &Lines,
    tool: &str,
    arguments: &Value,
) -> Option<Value> {
    block_on(lookup_mcp::answer(
        &call(&id(2), tool, arguments).to_string(),
        &Library::default(),
        |_call| caller.clone(),
        lines,
        in_flight,
    ))
    .map(|text| serde_json::from_str(&text).unwrap())
}

fn enable(caller: &Caller, in_flight: &McpInFlight, lines: &Lines) -> Option<Value> {
    switch(
        caller,
        in_flight,
        lines,
        "mcp_enable_group",
        &json!({ "group": "lookups" }),
    )
}

fn listen_for(filter: &Value) -> String {
    request(
        &id(1),
        "subscriptions/listen",
        json!({ "notifications": filter }),
    )
    .to_string()
}

fn lines_of(lines: &Lines) -> Vec<String> {
    lines.written()
}

#[test]
fn enabling_a_group_writes_the_bare_notification_ahead_of_the_answer() {
    let lines = Lines::default();
    let answered = enable(&Caller::default(), &McpInFlight::default(), &lines).unwrap();
    assert_eq!(lines_of(&lines), [BARE]);
    assert_eq!(
        answered["result"]["structuredContent"],
        json!({ "on": ["lookups"] })
    );
}

#[test]
fn disabling_a_group_writes_the_bare_notification() {
    let caller = Caller::default();
    caller.store.turn_on("lookups");
    let lines = Lines::default();
    let answered = switch(
        &caller,
        &McpInFlight::default(),
        &lines,
        "mcp_disable_group",
        &json!({ "group": "lookups" }),
    )
    .unwrap();
    assert_eq!(lines_of(&lines), [BARE]);
    assert_eq!(answered["result"]["structuredContent"], json!({ "on": [] }));
}

#[test]
fn a_group_already_on_writes_the_notification_each_time() {
    let caller = Caller::default();
    let lines = Lines::default();
    enable(&caller, &McpInFlight::default(), &lines).unwrap();
    enable(&caller, &McpInFlight::default(), &lines).unwrap();
    assert_eq!(lines_of(&lines), [BARE, BARE]);
}

#[test]
fn a_listen_that_asked_for_tool_list_changes_announces_the_change_and_the_switch_writes_nothing() {
    let caller = Caller::default();
    let in_flight = McpInFlight::default();
    let feed = Feed::default();
    let mut source = async || feed.next().await;
    let listening = Lines::default();
    let mut tasks = Tasks::default();
    tasks.spawn(async {
        let answered = lookup_mcp::answer_listening(
            &listen_for(&json!({ "toolsListChanged": true })),
            &Library::default(),
            |_call| caller.clone(),
            &listening,
            &in_flight,
            &mut source,
        )
        .await;
        assert!(answered.is_some());
    });
    tasks.run_until_idle();
    let lines = Lines::default();
    enable(&caller, &in_flight, &lines).unwrap();
    assert_eq!(lines_of(&lines), Vec::<String>::new());
    feed.push(McpChange::ToolsListChanged);
    tasks.run_until_idle();
    let written: Vec<Value> = listening
        .written()
        .iter()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(written.len(), 2);
    assert_eq!(
        written[1],
        json!({
            "jsonrpc": "2.0",
            "method": "notifications/tools/list_changed",
            "params": { "_meta": { "io.modelcontextprotocol/subscriptionId": 1_u64 } },
        })
    );
    feed.close();
    tasks.run_until_idle();
    assert_eq!(tasks.running(), 0);
}

#[test]
fn a_listen_that_did_not_ask_for_tool_list_changes_leaves_the_notification_to_the_switch() {
    let caller = Caller::default();
    let in_flight = McpInFlight::default();
    let feed = Feed::default();
    let mut source = async || feed.next().await;
    let listening = Lines::default();
    let mut tasks = Tasks::default();
    tasks.spawn(async {
        lookup_mcp::answer_listening(
            &listen_for(&json!({ "resourcesListChanged": true })),
            &Library::default(),
            |_call| caller.clone(),
            &listening,
            &in_flight,
            &mut source,
        )
        .await;
    });
    tasks.run_until_idle();
    let lines = Lines::default();
    enable(&caller, &in_flight, &lines).unwrap();
    assert_eq!(lines_of(&lines), [BARE]);
    feed.close();
    tasks.run_until_idle();
}

#[test]
fn once_the_listen_has_ended_the_switch_writes_the_notification_again() {
    let caller = Caller::default();
    let in_flight = McpInFlight::default();
    let feed = Feed::default();
    let mut source = async || feed.next().await;
    let listening = Lines::default();
    let mut tasks = Tasks::default();
    tasks.spawn(async {
        lookup_mcp::answer_listening(
            &listen_for(&json!({ "toolsListChanged": true })),
            &Library::default(),
            |_call| caller.clone(),
            &listening,
            &in_flight,
            &mut source,
        )
        .await;
    });
    tasks.run_until_idle();
    let silent = Lines::default();
    enable(&caller, &in_flight, &silent).unwrap();
    assert_eq!(lines_of(&silent), Vec::<String>::new());
    feed.close();
    tasks.run_until_idle();
    assert_eq!(tasks.running(), 0);
    let lines = Lines::default();
    enable(&caller, &in_flight, &lines).unwrap();
    assert_eq!(lines_of(&lines), [BARE]);
}

#[test]
fn a_refused_group_name_writes_nothing() {
    let lines = Lines::default();
    let answered = switch(
        &Caller::default(),
        &McpInFlight::default(),
        &lines,
        "mcp_enable_group",
        &json!({ "group": "exports" }),
    )
    .unwrap();
    assert_eq!(answered["result"]["isError"], true);
    assert_eq!(lines_of(&lines), Vec::<String>::new());
}

#[test]
fn a_set_that_fails_writes_nothing() {
    let caller = Caller::default();
    caller.store.fail_set();
    let lines = Lines::default();
    let answered = enable(&caller, &McpInFlight::default(), &lines).unwrap();
    assert_eq!(answered["result"]["isError"], true);
    assert_eq!(lines_of(&lines), Vec::<String>::new());
}

#[test]
fn an_enabled_that_fails_after_the_set_still_writes_the_notification_before_the_error() {
    let caller = Caller::default();
    caller.store.fail_enabled();
    let lines = Lines::default();
    let answered = enable(&caller, &McpInFlight::default(), &lines).unwrap();
    assert_eq!(answered["error"]["code"], -32603_i64);
    assert_eq!(lines_of(&lines), [BARE]);
}

#[test]
fn other_tools_write_nothing() {
    let caller = Caller::default();
    for (tool, arguments) in [
        ("mcp_list_groups", json!({})),
        ("get-version", json!({ "id": "doc-1" })),
        ("lookup-document", json!({ "id": "doc-1" })),
    ] {
        let lines = Lines::default();
        switch(&caller, &McpInFlight::default(), &lines, tool, &arguments).unwrap();
        assert_eq!(lines_of(&lines), Vec::<String>::new(), "{tool}");
    }
}

#[test]
fn over_http_the_switch_writes_no_bare_notification() {
    let caller = Caller::default();
    let settings = lookup_mcp::McpHttpSettings::new(&[], None);
    for message in [
        call(&id(1), "mcp_enable_group", &json!({ "group": "lookups" })),
        call(&id(2), "mcp_disable_group", &json!({ "group": "lookups" })),
    ] {
        let from = post(&message);
        let stream = Recorded::default();
        let answered = block_on(lookup_mcp::answer_http(
            &lookup_mcp::McpHttpRequest::new(
                from.method().to_owned(),
                from.path().to_owned(),
                from.headers().to_vec(),
                from.body().to_vec(),
            ),
            &settings,
            &stream,
            &Library::default(),
            async |_request, _call| Ok(lookup_mcp::McpAdmitted::new(caller.clone())),
        ))
        .unwrap();
        assert_eq!(answered.status(), 200);
        assert!(!String::from_utf8_lossy(answered.body()).contains("list_changed"));
        assert_eq!(stream.seen(), Vec::new());
    }
}

#[test]
fn a_module_with_no_group_writes_nothing() {
    let lines = Lines::default();
    let answered = block_on(document_mcp::answer(
        &call(&id(1), "mcp_enable_group", &json!({ "group": "lookups" })).to_string(),
        &Archive::default(),
        |_call| (),
        &lines,
        &document_mcp::McpInFlight::default(),
    ));
    assert!(answered.is_some());
    assert_eq!(lines_of(&lines), Vec::<String>::new());
}

#[test]
fn a_write_that_fails_is_a_failed_write_of_the_call() {
    let lines = Lines::gone();
    let answered = enable(&Caller::default(), &McpInFlight::default(), &lines);
    assert_eq!(answered, None);
    assert_eq!(lines_of(&lines), Vec::<String>::new());
}

#[test]
fn an_endpoint_writes_the_notification_too() {
    let endpoint = lookup_mcp::McpEndpoint::new(
        &[crate::LookupServiceSchema::MCP_NAMES],
        &[lookup_mcp::catalog],
        &[crate::LookupServiceSchema::MCP_GROUPS],
    );
    let lines = Lines::default();
    let caller = Caller::default();
    block_on(lookup_mcp::serve(
        &call(&id(1), "mcp_enable_group", &json!({ "group": "lookups" })).to_string(),
        "Workspace",
        None,
        &endpoint,
        |_call| caller.clone(),
        lookup_mcp::McpHost::new(&McpInFlight::default(), &lines),
        &|ctx: &Caller, part, method: &str, params: &Value| {
            Box::pin(async move {
                match part {
                    0 => lookup_mcp::route(method, params, &Library::default(), ctx).await,
                    _ => None,
                }
            })
        },
    ))
    .unwrap();
    assert_eq!(lines_of(&lines), [BARE]);
}
