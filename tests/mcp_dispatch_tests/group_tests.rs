//! Groups of tools: the `tools/list` of each caller, the three tools that turn a group on and off,
//! the state manager, and the endpoint that holds the groups of two services.

use crate::groups::{Caller, GroupStore, Library};
use crate::http_tests::post;
use crate::lookup_mcp;
use crate::support::{
    INTERNAL_ERROR, Lines, Recorded, assert_error, assert_result, assert_valid, block_on, call, id,
    request, server_info, through,
};
use alloc::collections::VecDeque;
use alloc::sync::Arc;
use serde_json::{Value, json};

const SHELF_NAMES: &[(&str, &str)] = &[("tool", "find-shelf"), ("group", "lookups")];
const SHELF_GROUPS: &[(&str, Option<&str>)] = &[("lookups", None)];

const FIRST_FOUR: [&str; 4] = [
    "mcp_list_groups",
    "mcp_enable_group",
    "mcp_disable_group",
    "get-version",
];

const WORKSPACE: lookup_mcp::McpEndpoint = lookup_mcp::McpEndpoint::new(
    &[crate::LookupServiceSchema::MCP_NAMES, SHELF_NAMES],
    &[lookup_mcp::catalog, shelf_catalog],
    &[crate::LookupServiceSchema::MCP_GROUPS, SHELF_GROUPS],
);

/// The catalog of a second service that declares `lookups` with no description of its own.
fn shelf_catalog() -> Value {
    json!({
        "groups": [{ "name": "lookups" }],
        "tools": [{
            "description": "Answers the shelf a document stands on.",
            "inputSchema": { "type": "object" },
            "name": "find-shelf",
        }],
        "toolGroups": { "find-shelf": "lookups" },
    })
}

fn caller() -> Caller {
    Caller::default()
}

fn ask(caller: &Caller, asked: &Value) -> Option<Value> {
    block_on(lookup_mcp::answer(
        &asked.to_string(),
        &Library::default(),
        |_call| caller.clone(),
        &Lines::default(),
        &lookup_mcp::McpInFlight::default(),
    ))
    .map(|text| serde_json::from_str(&text).unwrap())
}

fn ask_workspace(caller: &Caller, asked: &Value) -> Value {
    block_on(lookup_mcp::serve(
        &asked.to_string(),
        "Workspace",
        None,
        &WORKSPACE,
        |_call| caller.clone(),
        lookup_mcp::McpHost::new(&lookup_mcp::McpInFlight::default(), &Lines::default()),
        &|ctx: &Caller, part, method: &str, params: &Value| {
            Box::pin(async move {
                let held = Library::default();
                match part {
                    0 => lookup_mcp::route(method, params, &held, ctx).await,
                    _ => None,
                }
            })
        },
    ))
    .map(|text| serde_json::from_str(&text).unwrap())
    .unwrap()
}

fn asking(message: &Value) -> lookup_mcp::McpHttpRequest {
    let from = post(message);
    lookup_mcp::McpHttpRequest::new(
        from.method().to_owned(),
        from.path().to_owned(),
        from.headers().to_vec(),
        from.body().to_vec(),
    )
}

fn list(caller: &Caller) -> Value {
    let answered = ask(caller, &request(&id(1), "tools/list", json!({}))).unwrap();
    assert_result("ListToolsResult", &answered);
    answered
}

fn names(listed: &Value) -> Vec<String> {
    listed["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|tool| tool["name"].as_str().unwrap().to_owned())
        .collect()
}

fn run(caller: &Caller, tool: &str, arguments: &Value) -> Value {
    let answered = ask(caller, &call(&id(2), tool, arguments)).unwrap();
    assert_valid("JSONRPCResultResponse", &answered);
    answered
}

#[test]
fn a_list_with_no_group_on_holds_the_three_tools_and_leaves_out_the_tool_of_the_group() {
    let listed = list(&caller());
    assert_eq!(names(&listed), FIRST_FOUR);
    assert_eq!(listed["result"]["ttlMs"], 0_u64);
    assert_eq!(listed["result"]["cacheScope"], "private");
}

#[test]
fn turning_a_group_on_adds_its_tool_after_the_others_and_turning_it_off_removes_it() {
    let caller = caller();
    let enabled = run(&caller, "mcp_enable_group", &json!({ "group": "lookups" }));
    assert_eq!(
        enabled["result"]["structuredContent"],
        json!({ "on": ["lookups"] })
    );
    assert_eq!(enabled["result"]["isError"], false);
    assert_eq!(
        enabled["result"]["content"][0]["text"],
        r#"{"on":["lookups"]}"#
    );
    assert_eq!(
        names(&list(&caller)),
        [&FIRST_FOUR[..], &["lookup-document"]].concat()
    );
    let disabled = run(&caller, "mcp_disable_group", &json!({ "group": "lookups" }));
    assert_eq!(disabled["result"]["structuredContent"], json!({ "on": [] }));
    assert_eq!(names(&list(&caller)), FIRST_FOUR);
}

#[test]
fn the_three_tools_are_written_with_the_owners_text() {
    let listed = list(&caller());
    let groups = json!({ "enum": ["lookups"], "type": "string" });
    let chosen = json!({
        "additionalProperties": false,
        "properties": { "group": groups },
        "required": ["group"],
        "type": "object",
    });
    assert_eq!(
        listed["result"]["tools"][0],
        json!({
            "annotations": { "readOnlyHint": true },
            "description": "Some tools of this server are in groups that are off. This tool answers each group, what it holds, its tools, and whether it is on for you. To use a tool of a group, call mcp_enable_group with the group. Its tools are then in your list of tools.",
            "inputSchema": {
                "additionalProperties": false,
                "properties": {},
                "required": [],
                "type": "object",
            },
            "name": "mcp_list_groups",
            "title": "Mcp List Groups",
        })
    );
    assert_eq!(
        listed["result"]["tools"][1],
        json!({
            "description": "Turns one group on for you. Its tools are then in your list of tools.",
            "inputSchema": chosen,
            "name": "mcp_enable_group",
            "title": "Mcp Enable Group",
        })
    );
    assert_eq!(
        listed["result"]["tools"][2],
        json!({
            "description": "Turns one group off for you. Its tools leave your list of tools.",
            "inputSchema": chosen,
            "name": "mcp_disable_group",
            "title": "Mcp Disable Group",
        })
    );
    assert_eq!(
        listed["result"]["tools"][3],
        lookup_mcp::catalog()["tools"][0]
    );
}

#[test]
fn a_call_to_the_tool_of_a_group_that_is_off_runs_the_handler_and_asks_the_state_nothing() {
    let caller = caller();
    let answered = run(&caller, "lookup-document", &json!({ "id": "doc-1" }));
    assert_eq!(
        answered["result"]["structuredContent"],
        json!({ "version": 7_u32 })
    );
    assert_eq!(caller.store.calls(), ["seen"]);
}

#[test]
fn the_groups_answer_what_they_hold_and_whether_each_is_on() {
    let caller = caller();
    let expected = json!({
        "groups": [{
            "description": "Finds a document by its identifier.",
            "name": "lookups",
            "on": false,
            "tools": ["lookup-document"],
        }],
    });
    let answered = run(&caller, "mcp_list_groups", &json!({}));
    assert_eq!(answered["result"]["structuredContent"], expected);
    assert_eq!(
        answered["result"]["content"][0]["text"],
        r#"{"groups":[{"description":"Finds a document by its identifier.","name":"lookups","on":false,"tools":["lookup-document"]}]}"#
    );
    caller.store.turn_on("lookups");
    let on = run(&caller, "mcp_list_groups", &json!({}));
    assert_eq!(on["result"]["structuredContent"]["groups"][0]["on"], true);
}

#[test]
fn a_group_the_endpoint_does_not_hold_is_refused_and_sets_nothing() {
    let caller = caller();
    for arguments in [
        json!({ "group": "exports" }),
        json!({}),
        json!({ "group": 1_u8 }),
    ] {
        let answered = run(&caller, "mcp_enable_group", &arguments);
        assert_eq!(answered["result"]["isError"], true);
        let fault: Value =
            serde_json::from_str(answered["result"]["content"][0]["text"].as_str().unwrap())
                .unwrap();
        assert_eq!(fault["fault"]["kind"], "failed-validation");
        assert_eq!(fault["fault"]["operation"], "mcp_enable_group");
        assert_eq!(fault["fault"]["issues"][0]["field"], "group");
    }
    assert_eq!(caller.store.count("set lookups true"), 0);
    assert!(
        !caller
            .store
            .calls()
            .iter()
            .any(|held| held.starts_with("set"))
    );
}

#[test]
fn a_state_manager_that_cannot_read_fails_the_list_and_the_groups_with_an_internal_error() {
    let caller = caller();
    caller.store.fail_enabled();
    for asked in [
        request(&id(1), "tools/list", json!({})),
        call(&id(2), "mcp_list_groups", &json!({})),
    ] {
        let answered = ask(&caller, &asked).unwrap();
        assert_error("JSONRPCErrorResponse", &answered);
        assert_eq!(answered["error"]["code"], INTERNAL_ERROR);
    }
}

#[test]
fn a_state_manager_that_cannot_write_fails_the_tool_with_the_text_of_the_refusal() {
    let caller = caller();
    caller.store.fail_set();
    for (tool, text) in [
        ("mcp_enable_group", "The group could not be turned on."),
        ("mcp_disable_group", "The group could not be turned off."),
    ] {
        let answered = run(&caller, tool, &json!({ "group": "lookups" }));
        assert_eq!(answered["result"]["isError"], true);
        assert_eq!(
            answered["result"]["content"],
            json!([{ "text": text, "type": "text" }])
        );
    }
}

#[test]
fn a_group_the_state_manager_names_and_the_endpoint_does_not_hold_is_ignored() {
    let caller = caller();
    caller.store.turn_on("exports");
    assert_eq!(names(&list(&caller)), FIRST_FOUR);
    let answered = run(&caller, "mcp_enable_group", &json!({ "group": "lookups" }));
    assert_eq!(
        answered["result"]["structuredContent"],
        json!({ "on": ["lookups"] })
    );
}

#[test]
fn seen_is_called_once_for_each_request_that_carries_an_id_and_passes_the_checks() {
    let caller = caller();
    for method in ["server/discover", "tools/list", "prompts/list"] {
        ask(&caller, &request(&id(1), method, json!({})));
    }
    ask(
        &caller,
        &call(&id(2), "lookup-document", &json!({ "id": "doc-1" })),
    );
    assert_eq!(caller.store.count("seen"), 4);
    let before = caller.store.count("seen");
    let notification = json!({ "jsonrpc": "2.0", "method": "notifications/initialized" });
    assert!(ask(&caller, &notification).is_none());
    let unversioned = json!({ "jsonrpc": "2.0", "id": 3_u8, "method": "tools/list", "params": {} });
    ask(&caller, &unversioned);
    ask(&caller, &json!("not a request"));
    assert_eq!(caller.store.count("seen"), before);
}

#[test]
fn server_discover_of_a_grouped_endpoint_is_the_answer_of_a_plain_one() {
    let answered = ask(&caller(), &request(&id(1), "server/discover", json!({}))).unwrap();
    assert_result("DiscoverResult", &answered);
    assert_eq!(answered["result"]["_meta"], server_info("LookupService"));
    assert_eq!(answered["result"]["cacheScope"], "public");
}

#[test]
fn two_services_that_declare_one_group_answer_it_once_with_the_one_description() {
    let caller = caller();
    let answered = ask_workspace(&caller, &call(&id(1), "mcp_list_groups", &json!({})));
    assert_eq!(
        answered["result"]["structuredContent"],
        json!({
            "groups": [{
                "description": "Finds a document by its identifier.",
                "name": "lookups",
                "on": false,
                "tools": ["lookup-document", "find-shelf"],
            }],
        })
    );
    ask_workspace(
        &caller,
        &call(&id(2), "mcp_enable_group", &json!({ "group": "lookups" })),
    );
    let listed = ask_workspace(&caller, &request(&id(3), "tools/list", json!({})));
    assert_eq!(
        names(&listed),
        [&FIRST_FOUR[..], &["lookup-document", "find-shelf"]].concat()
    );
}

#[test]
fn over_http_the_list_and_the_switch_answer_the_same_results() {
    let caller = caller();
    let settings = lookup_mcp::McpHttpSettings::new(&[], None);
    let asked = |message: &Value| {
        through(|stream: &Recorded| {
            block_on(lookup_mcp::answer_http(
                &asking(message),
                &settings,
                stream,
                &Library::default(),
                async |_request, _call| Ok(lookup_mcp::McpAdmitted::new(caller.clone())),
            ))
        })
    };
    let enable = asked(&call(
        &id(1),
        "mcp_enable_group",
        &json!({ "group": "lookups" }),
    ));
    assert_eq!(enable.status(), 200);
    let enabled: Value = serde_json::from_slice(enable.body()).unwrap();
    assert_result("CallToolResult", &enabled);
    assert_eq!(
        enabled["result"]["structuredContent"],
        json!({ "on": ["lookups"] })
    );
    let listing = asked(&request(&id(2), "tools/list", json!({})));
    let listed: Value = serde_json::from_slice(listing.body()).unwrap();
    assert_result("ListToolsResult", &listed);
    assert_eq!(
        names(&listed),
        [&FIRST_FOUR[..], &["lookup-document"]].concat()
    );
}

#[test]
fn the_state_is_kept_for_the_caller_that_holds_the_store() {
    let shared = Arc::new(GroupStore::default());
    let first = Caller {
        store: Arc::clone(&shared),
    };
    let second = Caller {
        store: Arc::clone(&shared),
    };
    run(&first, "mcp_enable_group", &json!({ "group": "lookups" }));
    assert_eq!(names(&list(&second)).len(), 5);
}

#[test]
fn an_endpoint_of_two_services_is_served_over_http_and_denies_a_caller_it_does_not_admit() {
    let caller = caller();
    let settings = lookup_mcp::McpHttpSettings::new(&[], None);
    let server = lookup_mcp::McpServer::new(&WORKSPACE, None, "Workspace");
    let serve = |message: &Value, denied: Option<&lookup_mcp::McpDenied>| {
        through(|stream: &Recorded| {
            block_on(lookup_mcp::serve_http(
                &asking(message),
                &settings,
                stream,
                &server,
                async |request: &lookup_mcp::McpHttpRequest, call: lookup_mcp::McpCall| {
                    assert_ne!(request.headers().len(), 0);
                    assert_eq!(
                        request.mcp_name().as_deref(),
                        message["params"]["name"].as_str()
                    );
                    call.progress(1.0_f64, None, None);
                    denied.map_or_else(
                        || {
                            Ok(lookup_mcp::McpAdmitted::named(
                                caller.clone(),
                                "Workspace-acme".to_owned(),
                            ))
                        },
                        |refused| Err(refused.clone()),
                    )
                },
                &|ctx: &Caller, part, method: &str, params: &Value| {
                    Box::pin(async move {
                        let held = Library::default();
                        match part {
                            0 => lookup_mcp::route(method, params, &held, ctx).await,
                            _ => None,
                        }
                    })
                },
            ))
        })
    };
    let listing = call(&id(1), "mcp_list_groups", &json!({}));
    let answered = serve(&listing, None);
    assert_eq!(answered.status(), 200);
    let body: Value = serde_json::from_slice(answered.body()).unwrap();
    assert_eq!(
        body["result"]["structuredContent"]["groups"][0]["tools"],
        json!(["lookup-document", "find-shelf"])
    );
    for denied in [
        lookup_mcp::McpDenied::NoValidCredentials { scope: None },
        lookup_mcp::McpDenied::InsufficientScope {
            scope: "documents:read".to_owned(),
        },
        lookup_mcp::McpDenied::Forbidden,
    ] {
        let refused = serve(&listing, Some(&denied));
        assert!(matches!(refused.status(), 401 | 403), "{denied:?}");
    }
}

fn listening_to(
    caller: &Caller,
    asked: &Value,
    changes: Vec<lookup_mcp::McpChange>,
    lines: &Lines,
) -> Value {
    let mut queue = VecDeque::from(changes);
    let mut source = async || queue.pop_front();
    let text = block_on(lookup_mcp::answer_listening(
        &asked.to_string(),
        &Library::default(),
        |_call| caller.clone(),
        lines,
        &lookup_mcp::McpInFlight::default(),
        &mut source,
    ))
    .unwrap();
    serde_json::from_str(&text).unwrap()
}

fn listen_for(filter: &Value) -> Value {
    let asked = request(
        &id(1),
        "subscriptions/listen",
        json!({ "notifications": filter }),
    );
    assert_valid("SubscriptionsListenRequest", &asked);
    asked
}

fn written(lines: &Lines) -> Vec<Value> {
    lines
        .written()
        .iter()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

fn acknowledged(notifications: &Value) -> Value {
    json!({
        "jsonrpc": "2.0",
        "method": "notifications/subscriptions/acknowledged",
        "params": {
            "_meta": { "io.modelcontextprotocol/subscriptionId": 1_u64 },
            "notifications": notifications,
        },
    })
}

fn tools_changed() -> Value {
    json!({
        "jsonrpc": "2.0",
        "method": "notifications/tools/list_changed",
        "params": { "_meta": { "io.modelcontextprotocol/subscriptionId": 1_u64 } },
    })
}

#[test]
fn a_tool_list_change_is_written_to_a_stream_that_asked_for_it() {
    let asked = listen_for(&json!({ "toolsListChanged": true }));
    let lines = Lines::default();
    let answered = listening_to(
        &caller(),
        &asked,
        vec![
            lookup_mcp::McpChange::ToolsListChanged,
            lookup_mcp::McpChange::ToolsListChanged,
        ],
        &lines,
    );
    let notifications = written(&lines);
    assert_eq!(
        notifications,
        vec![
            acknowledged(&json!({ "toolsListChanged": true })),
            tools_changed(),
            tools_changed(),
        ]
    );
    assert_valid("SubscriptionsAcknowledgedNotification", &notifications[0]);
    assert_valid("ToolListChangedNotification", &notifications[1]);
    assert_valid("SubscriptionsListenResultResponse", &answered);
}

#[test]
fn a_tool_list_change_is_written_to_no_stream_that_did_not_ask_for_it() {
    let asked = listen_for(&json!({ "resourcesListChanged": true }));
    let lines = Lines::default();
    listening_to(
        &caller(),
        &asked,
        vec![lookup_mcp::McpChange::ToolsListChanged],
        &lines,
    );
    assert_eq!(written(&lines), vec![acknowledged(&json!({}))]);
}

#[test]
fn the_prompt_list_is_still_never_acknowledged_in_a_grouped_module() {
    let asked = listen_for(&json!({ "toolsListChanged": true, "promptsListChanged": true }));
    let lines = Lines::default();
    listening_to(&caller(), &asked, Vec::new(), &lines);
    assert_eq!(
        written(&lines),
        vec![acknowledged(&json!({ "toolsListChanged": true }))]
    );
}

#[test]
fn a_tool_list_filter_that_is_not_a_boolean_is_refused_and_nothing_is_written() {
    let mut asked = listen_for(&json!({}));
    asked["params"]["notifications"] = json!({ "toolsListChanged": "yes" });
    let lines = Lines::default();
    let refused = listening_to(&caller(), &asked, Vec::new(), &lines);
    assert_error("JSONRPCErrorResponse", &refused);
    assert_eq!(refused["error"]["code"], -32_602_i64);
    assert_eq!(
        refused["error"]["message"],
        "Invalid params: `toolsListChanged` is not a boolean"
    );
    assert_eq!(lines.written(), Vec::<String>::new());
}

#[test]
fn server_discover_announces_the_tool_list_only_through_the_listening_entry_points() {
    let asked = request(&id(1), "server/discover", json!({}));
    let mut queue = VecDeque::<lookup_mcp::McpChange>::new();
    let mut source = async || queue.pop_front();
    let listening: Value = serde_json::from_str(
        &block_on(lookup_mcp::answer_listening(
            &asked.to_string(),
            &Library::default(),
            |_call| caller(),
            &Lines::default(),
            &lookup_mcp::McpInFlight::default(),
            &mut source,
        ))
        .unwrap(),
    )
    .unwrap();
    assert_result("DiscoverResult", &listening);
    assert_eq!(
        listening["result"]["capabilities"]["tools"],
        json!({ "listChanged": true })
    );
    let plain = ask(&caller(), &asked).unwrap();
    assert_eq!(plain["result"]["capabilities"]["tools"], json!({}));
}

#[test]
fn over_http_a_tool_list_change_is_written_as_an_event() {
    let asked = listen_for(&json!({ "toolsListChanged": true }));
    let mut queue = VecDeque::from([lookup_mcp::McpChange::ToolsListChanged]);
    let mut source = async || queue.pop_front();
    let settings = lookup_mcp::McpHttpSettings::new(&[], None);
    let response = through(|stream: &Recorded| {
        block_on(lookup_mcp::answer_http_listening(
            &asking(&asked),
            &settings,
            stream,
            &Library::default(),
            async |_request, _call| Ok(lookup_mcp::McpAdmitted::new(caller())),
            &mut source,
        ))
    });
    assert_eq!(response.status(), 200);
    let body = String::from_utf8(response.body().to_vec()).unwrap();
    let events: Vec<Value> = body
        .split_terminator("\n\n")
        .map(|event| {
            serde_json::from_str(event.strip_prefix("event: message\ndata: ").unwrap()).unwrap()
        })
        .collect();
    assert_eq!(
        events[0],
        acknowledged(&json!({ "toolsListChanged": true }))
    );
    assert_eq!(events[1], tools_changed());
    assert_valid("ToolListChangedNotification", &events[1]);
    assert_eq!(events.len(), 3);
}
