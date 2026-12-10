//! `tools/list` over HTTP for a caller whose scopes `admit` gave: a tool that needs a scope the
//! caller does not hold is left out, in a module with no group and in a grouped one.

use crate::DocumentServiceSchema;
use crate::document_mcp::{self, McpCall, McpHttpRequest, McpHttpSettings};
use crate::group_skill_tests::{SKILL_URI, text_with};
use crate::groups::{Caller, Library};
use crate::http_tests::{ORIGIN, body_of, post};
use crate::lookup_mcp;
use crate::support::{Lines, Recorded, assert_result, block_on, call, id, request, through};
use crate::tests::Archive;
use serde_json::{Value, json};

const SETTINGS: McpHttpSettings<'static> = McpHttpSettings::new(&[ORIGIN], None);
const SCOPED: [&str; 3] = ["lookup-document", "rename-document", "touch-document"];

const STACK_NAMES: &[(&str, &str)] = &[
    ("tool", "find-stack"),
    ("tool", "list-stacks"),
    ("tool", "open-archive"),
    ("group", "lookups"),
    ("group", "archive"),
];
const STACK_GROUPS: &[(&str, Option<&str>)] =
    &[("lookups", None), ("archive", Some("Reads the archive."))];

const STACKS: lookup_mcp::McpEndpoint = lookup_mcp::McpEndpoint::new(
    &[crate::LookupServiceSchema::MCP_NAMES, STACK_NAMES],
    &[lookup_mcp::catalog, stack_catalog],
    &[crate::LookupServiceSchema::MCP_GROUPS, STACK_GROUPS],
);

const THREE: [&str; 3] = ["mcp_list_groups", "mcp_enable_group", "mcp_disable_group"];

const VAULT: &[(&str, &str)] = &[("tool", "find-vault"), ("tool", "open-vault")];

const DESK: document_mcp::McpEndpoint = document_mcp::McpEndpoint::new(
    &[DocumentServiceSchema::MCP_NAMES, VAULT],
    &[document_mcp::catalog, vault_catalog],
);

fn vault_catalog() -> Value {
    json!({
        "tools": [
            {
                "description": "Finds a vault.",
                "inputSchema": { "type": "object" },
                "name": "find-vault",
            },
            {
                "description": "Opens a vault.",
                "inputSchema": { "type": "object" },
                "name": "open-vault",
            },
        ],
        "toolScopes": { "find-vault": ["vaults:read"] },
    })
}

fn owned(scopes: &[&str]) -> Vec<String> {
    scopes.iter().map(|scope| (*scope).to_owned()).collect()
}

fn names(listed: &Value) -> Vec<String> {
    listed["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|tool| tool["name"].as_str().unwrap().to_owned())
        .collect()
}

fn listing() -> Value {
    request(&id(1), "tools/list", json!({}))
}

fn documents(message: &Value, scopes: Option<&[&str]>, named: Option<&str>) -> Value {
    let answered = through(|stream: &Recorded| {
        block_on(document_mcp::answer_http(
            &post(message),
            &SETTINGS,
            stream,
            &Archive::default(),
            async |_request: &McpHttpRequest, _call: McpCall| {
                let admitted = named.map_or_else(
                    || document_mcp::McpAdmitted::new(()),
                    |name| document_mcp::McpAdmitted::named((), name.to_owned()),
                );
                Ok(match scopes {
                    Some(held) => admitted.with_scopes(owned(held)),
                    None => admitted,
                })
            },
        ))
    });
    assert_eq!(answered.status(), 200);
    body_of(&answered)
}

fn listed_documents(scopes: Option<&[&str]>) -> Value {
    let listed = documents(&listing(), scopes, None);
    assert_result("ListToolsResult", &listed);
    listed
}

fn without(all: &[String], left_out: &[&str]) -> Vec<String> {
    all.iter()
        .filter(|name| !left_out.contains(&name.as_str()))
        .cloned()
        .collect()
}

#[test]
fn a_caller_that_holds_one_scope_is_listed_the_tools_that_scope_opens_and_the_ones_with_none() {
    let all = names(&listed_documents(None));
    for tool in SCOPED {
        assert!(all.iter().any(|name| name == tool), "{tool}");
    }
    let listed = listed_documents(Some(&["documents:read"]));
    assert_eq!(
        names(&listed),
        without(&all, &["rename-document", "touch-document"])
    );
    assert_eq!(listed["result"]["cacheScope"], "private");
    assert_eq!(
        listed["result"]["ttlMs"],
        listed_documents(None)["result"]["ttlMs"]
    );
}

#[test]
fn a_caller_that_holds_no_scope_is_listed_only_the_tools_with_none() {
    let all = names(&listed_documents(None));
    let listed = listed_documents(Some(&[]));
    assert_eq!(
        names(&listed),
        without(
            &all,
            &[
                "get-version",
                "lookup-document",
                "rename-document",
                "touch-document"
            ]
        )
    );
    assert_eq!(listed["result"]["cacheScope"], "private");
}

#[test]
fn a_tool_that_needs_two_scopes_is_listed_only_for_a_caller_that_holds_both() {
    let one = names(&listed_documents(Some(&["documents:read"])));
    let touch = names(&listed_documents(Some(&["documents:touch"])));
    let both = names(&listed_documents(Some(&[
        "documents:touch",
        "documents:read",
    ])));
    assert!(!one.iter().any(|name| name == "touch-document"));
    assert!(!touch.iter().any(|name| name == "touch-document"));
    assert!(both.iter().any(|name| name == "touch-document"));
    assert!(!both.iter().any(|name| name == "rename-document"));
}

#[test]
fn scopes_are_compared_as_text() {
    let listed = names(&listed_documents(Some(&[
        "Documents:Read",
        "documents:rea",
    ])));
    assert!(!listed.iter().any(|name| name == "get-version"));
}

#[test]
fn an_admit_that_gives_no_scopes_lists_every_tool_as_a_public_answer() {
    let listed = listed_documents(None);
    assert_eq!(listed["result"]["cacheScope"], "public");
    let written = block_on(document_mcp::answer(
        &listing().to_string(),
        &Archive::default(),
        |_call| (),
        &Lines::default(),
        &document_mcp::McpInFlight::default(),
    ))
    .unwrap();
    let stdio: Value = serde_json::from_str(&written).unwrap();
    assert_eq!(stdio["result"], listed["result"]);
    assert_eq!(names(&stdio), names(&listed));
}

#[test]
fn a_caller_the_server_names_is_listed_the_tools_it_holds_as_a_private_answer() {
    let listed = documents(
        &listing(),
        Some(&["documents:read"]),
        Some("Workspace-acme"),
    );
    assert_result("ListToolsResult", &listed);
    assert_eq!(listed["result"]["cacheScope"], "private");
    assert_eq!(
        listed["result"]["_meta"]["io.modelcontextprotocol/serverInfo"]["name"],
        "Workspace-acme"
    );
    assert!(!names(&listed).iter().any(|name| name == "rename-document"));
}

#[test]
fn a_call_of_a_tool_that_the_list_leaves_out_is_not_refused_by_the_dispatcher() {
    let archive = Archive::default();
    let asked = call(
        &id(2),
        "rename-document",
        &json!({ "documentId": "doc-1", "title": "New" }),
    );
    let answered = through(|stream: &Recorded| {
        block_on(document_mcp::answer_http(
            &post(&asked),
            &SETTINGS,
            stream,
            &archive,
            async |_request: &McpHttpRequest, _call: McpCall| {
                Ok(document_mcp::McpAdmitted::new(()).with_scopes(Vec::new()))
            },
        ))
    });
    assert_eq!(answered.status(), 200);
    let body = body_of(&answered);
    assert!(body.get("error").is_none(), "{body}");
    assert_eq!(
        archive.reached.lock().unwrap().as_slice(),
        ["rename-document doc-1 New"]
    );
}

#[test]
fn the_other_lists_are_the_same_for_a_caller_that_holds_no_scope() {
    for method in [
        "prompts/list",
        "resources/list",
        "resources/templates/list",
        "skills/list",
    ] {
        let asked = request(&id(3), method, json!({}));
        assert_eq!(
            documents(&asked, Some(&[]), None)["result"],
            documents(&asked, None, None)["result"],
            "{method}"
        );
    }
}

#[test]
fn each_service_of_an_endpoint_is_filtered_by_the_scopes_of_its_own_tools() {
    let list = |scopes: &[&str]| {
        let held = owned(scopes);
        let answered = through(|stream: &Recorded| {
            block_on(document_mcp::serve_http(
                &post(&listing()),
                &SETTINGS,
                stream,
                &document_mcp::McpServer::new(&DESK, None, "Desk"),
                async |_request: &McpHttpRequest, _call: McpCall| {
                    Ok(document_mcp::McpAdmitted::new(()).with_scopes(held.clone()))
                },
                &|_ctx: &(), _part, _method: &str, _params: &Value| Box::pin(async { None }),
            ))
        });
        body_of(&answered)
    };
    let listed = names(&list(&["documents:read"]));
    assert!(listed.iter().any(|name| name == "get-version"));
    assert!(!listed.iter().any(|name| name == "rename-document"));
    assert!(!listed.iter().any(|name| name == "find-vault"));
    assert_eq!(listed.last().map(String::as_str), Some("open-vault"));
    let both = names(&list(&["documents:write", "vaults:read"]));
    assert!(both.iter().any(|name| name == "rename-document"));
    assert!(both.iter().any(|name| name == "find-vault"));
    assert!(!both.iter().any(|name| name == "get-version"));
}

/// The catalog of a second service: two tools in `lookups`, one of them with no scope, and one in
/// a group of its own.
fn stack_catalog() -> Value {
    let tool = |name: &str| json!({ "description": "A tool.", "inputSchema": { "type": "object" }, "name": name });
    json!({
        "groups": [{ "name": "lookups" }, { "name": "archive", "description": "Reads the archive." }],
        "tools": [tool("find-stack"), tool("list-stacks"), tool("open-archive")],
        "toolGroups": { "find-stack": "lookups", "list-stacks": "lookups", "open-archive": "archive" },
        "toolScopes": { "find-stack": ["stacks:read"], "open-archive": ["archive:read"] },
    })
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

/// What an endpoint of the two services answers a caller that holds `scopes` and has `on` turned on.
fn visited(scopes: Option<&[&str]>, on: &[&str], message: &Value) -> Value {
    let caller = Caller::default();
    *caller.store.on.lock().unwrap() = on.iter().map(|group| (*group).to_owned()).collect();
    let settings = lookup_mcp::McpHttpSettings::new(&[], None);
    let server = lookup_mcp::McpServer::new(&STACKS, None, "Stacks");
    let answered = through(|stream: &Recorded| {
        block_on(lookup_mcp::serve_http(
            &asking(message),
            &settings,
            stream,
            &server,
            async |_request: &lookup_mcp::McpHttpRequest, _call: lookup_mcp::McpCall| {
                let admitted = lookup_mcp::McpAdmitted::new(caller.clone());
                Ok(match scopes {
                    Some(held) => admitted.with_scopes(owned(held)),
                    None => admitted,
                })
            },
            &|ctx: &Caller, part, method: &str, params: &Value| {
                Box::pin(async move {
                    match part {
                        0 => lookup_mcp::route(method, params, &Library::default(), ctx).await,
                        _ => None,
                    }
                })
            },
        ))
    });
    assert_eq!(answered.status(), 200);
    serde_json::from_slice(answered.body()).unwrap()
}

fn grouped_names(scopes: Option<&[&str]>, on: &[&str]) -> Vec<String> {
    let listed = visited(scopes, on, &listing());
    assert_result("ListToolsResult", &listed);
    names(&listed)
}

fn groups(scopes: Option<&[&str]>, on: &[&str]) -> Value {
    visited(scopes, on, &call(&id(4), "mcp_list_groups", &json!({})))["result"]["structuredContent"]
        .clone()
}

fn choices(scopes: Option<&[&str]>, tool: &str) -> Value {
    let listed = visited(scopes, &[], &listing());
    let held = listed["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .find(|held| held["name"] == tool)
        .cloned()
        .unwrap();
    held["inputSchema"]["properties"]["group"]["enum"].clone()
}

#[test]
fn a_group_loses_the_tools_the_caller_may_not_use_and_keeps_the_others() {
    let held = Some(&["archive:read"][..]);
    assert_eq!(
        groups(held, &[]),
        json!({
            "groups": [
                { "description": "Reads the archive.", "name": "archive", "on": false, "tools": ["open-archive"] },
                {
                    "description": "Finds a document by its identifier.",
                    "name": "lookups",
                    "on": false,
                    "tools": ["list-stacks"],
                },
            ],
        })
    );
    assert_eq!(
        grouped_names(held, &["lookups", "archive"]),
        [&THREE[..], &["get-version", "list-stacks", "open-archive"]].concat()
    );
    assert_eq!(
        choices(held, "mcp_enable_group"),
        json!(["archive", "lookups"])
    );
    assert_eq!(
        choices(held, "mcp_disable_group"),
        json!(["archive", "lookups"])
    );
}

#[test]
fn a_caller_that_holds_every_scope_is_listed_each_group_and_each_tool_of_the_groups_that_are_on() {
    let held = Some(&["documents:read", "stacks:read", "archive:read"][..]);
    assert_eq!(
        choices(held, "mcp_enable_group"),
        json!(["archive", "lookups"])
    );
    assert_eq!(
        grouped_names(held, &["lookups", "archive"]),
        [
            &THREE[..],
            &[
                "get-version",
                "lookup-document",
                "find-stack",
                "list-stacks",
                "open-archive"
            ]
        ]
        .concat()
    );
    assert_eq!(
        grouped_names(None, &["lookups", "archive"]).len(),
        3_usize + 5,
        "no scopes given lists every tool of the groups that are on"
    );
}

#[test]
fn a_group_the_caller_may_use_no_tool_of_is_left_out_and_cannot_be_turned_on() {
    let held = Some(&[][..]);
    assert_eq!(choices(held, "mcp_enable_group"), json!(["lookups"]));
    for (number, tool) in [(5, "mcp_enable_group"), (6, "mcp_disable_group")] {
        let refused = visited(
            held,
            &[],
            &call(&id(number), tool, &json!({ "group": "archive" })),
        );
        assert_eq!(refused["result"]["isError"], true, "{tool}");
        let fault: Value =
            serde_json::from_str(refused["result"]["content"][0]["text"].as_str().unwrap())
                .unwrap();
        assert_eq!(fault["fault"]["kind"], "failed-validation", "{tool}");
        assert_eq!(fault["fault"]["issues"][0]["field"], "group", "{tool}");
    }
    let turned_on = visited(
        held,
        &[],
        &call(&id(7), "mcp_enable_group", &json!({ "group": "lookups" })),
    );
    assert_eq!(turned_on["result"]["isError"], false);
}

#[test]
fn a_caller_with_every_group_left_out_is_not_listed_the_three_tools() {
    let documents = |scopes: &[&str]| {
        let caller = Caller::default();
        *caller.store.on.lock().unwrap() = vec!["lookups".to_owned()];
        let answered = through(|stream: &Recorded| {
            block_on(lookup_mcp::answer_http(
                &asking(&listing()),
                &lookup_mcp::McpHttpSettings::new(&[], None),
                stream,
                &Library::default(),
                async |_request: &lookup_mcp::McpHttpRequest, _call: lookup_mcp::McpCall| {
                    Ok(lookup_mcp::McpAdmitted::new(caller.clone()).with_scopes(owned(scopes)))
                },
            ))
        });
        let listed: Value = serde_json::from_slice(answered.body()).unwrap();
        assert_result("ListToolsResult", &listed);
        names(&listed)
    };
    assert_eq!(documents(&[]), ["get-version"]);
    assert_eq!(
        documents(&["documents:read"]),
        [&THREE[..], &["get-version", "lookup-document"]].concat()
    );
}

#[test]
fn a_grouped_list_is_private_and_not_cached_whether_or_not_scopes_are_given() {
    for held in [None, Some(&["archive:read"][..])] {
        let listed = visited(held, &[], &listing());
        assert_eq!(listed["result"]["cacheScope"], "private");
        assert_eq!(listed["result"]["ttlMs"], 0_u64);
    }
}

#[test]
fn the_stdio_entry_point_of_a_grouped_module_lists_every_tool() {
    let caller = Caller::default();
    *caller.store.on.lock().unwrap() = vec!["lookups".to_owned()];
    let answered = block_on(lookup_mcp::answer(
        &listing().to_string(),
        &Library::default(),
        |_call| caller.clone(),
        &Lines::default(),
        &lookup_mcp::McpInFlight::default(),
    ))
    .unwrap();
    let listed: Value = serde_json::from_str(&answered).unwrap();
    assert_eq!(
        names(&listed),
        [&THREE[..], &["get-version", "lookup-document"]].concat()
    );
}

fn skill_text(scopes: Option<&[&str]>) -> String {
    let read = visited(
        scopes,
        &[],
        &request(&id(4), "resources/read", json!({ "uri": SKILL_URI })),
    );
    read["result"]["contents"][0]["text"]
        .as_str()
        .unwrap()
        .to_owned()
}

#[test]
fn the_table_of_the_skill_has_neither_the_tool_a_caller_may_not_use_nor_a_group_left_with_none() {
    assert_eq!(
        skill_text(Some(&["archive:read"][..])),
        text_with(&[
            "| `archive` | Reads the archive. | `open-archive` |\n",
            "| `lookups` | Finds a document by its identifier. | `list-stacks` |\n",
        ])
    );
    assert_eq!(
        skill_text(Some(&[][..])),
        text_with(&["| `lookups` | Finds a document by its identifier. | `list-stacks` |\n"])
    );
    assert_eq!(
        skill_text(None),
        text_with(&[
            "| `archive` | Reads the archive. | `open-archive` |\n",
            "| `lookups` | Finds a document by its identifier. | `lookup-document`, `find-stack`, `list-stacks` |\n",
        ])
    );
}
