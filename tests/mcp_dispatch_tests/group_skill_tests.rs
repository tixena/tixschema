//! The skill `mcp-tool-groups`: the entry in `skills/list`, `skills/get`, the text `resources/read`
//! answers for the groups the caller holds, and the capabilities `server/discover` adds.

use crate::ExportServiceSchema;
use crate::export_mcp;
use crate::groups::{Caller, Library};
use crate::lookup_mcp;
use crate::support::{
    Lines, METHOD_NOT_FOUND, assert_error, assert_result, assert_valid, block_on, digest_of, id,
    request, server_info,
};
use crate::tests::{Archive, Reporting};
use serde_json::{Value, json};

pub const SKILL_URI: &str = "skill://mcp-tool-groups/SKILL.md";

const HEAD: &str = r#"---
name: mcp-tool-groups
description: "How to find and turn on the tools of this server. Some of its tools are in groups that are off. Read this before you say that a tool is missing."
---

# Some tools of this server are in groups

Some tools of this server are always in your list. The others are in groups, and a group is off until you turn it on.

1. Call `mcp_list_groups`. It answers each group, what it holds, its tools, and whether it is on.
2. Call `mcp_enable_group` with the group you need. Its tools are then in your list of tools.
3. Call the tool.
4. Call `mcp_disable_group` when you need the group no more. A group stays on for your next conversations.

| Group | What it holds | Tools |
|---|---|---|
"#;

const LOOKUPS_ROW: &str =
    "| `lookups` | Finds a document by its identifier. | `lookup-document` |\n";

const SHELF_NAMES: &[(&str, &str)] = &[
    ("tool", "find-shelf"),
    ("tool", "list-exports"),
    ("tool", "send-export"),
    ("group", "lookups"),
    ("group", "exports"),
];
const SHELF_GROUPS: &[(&str, Option<&str>)] =
    &[("lookups", None), ("exports", Some("Sends files out."))];

const TWO_SERVICES: lookup_mcp::McpEndpoint = lookup_mcp::McpEndpoint::new(
    &[crate::LookupServiceSchema::MCP_NAMES, SHELF_NAMES],
    &[lookup_mcp::catalog, shelf_catalog],
    &[crate::LookupServiceSchema::MCP_GROUPS, SHELF_GROUPS],
);

const ODD_NAMES: &[(&str, &str)] = &[("tool", "find-odd"), ("group", "odd")];
const ODD_GROUPS: &[(&str, Option<&str>)] = &[(
    "odd",
    Some("Finds a document | or an invoice.\nSecond line."),
)];

const ODD: lookup_mcp::McpEndpoint =
    lookup_mcp::McpEndpoint::new(&[ODD_NAMES], &[odd_catalog], &[ODD_GROUPS]);

const EMPTY_NAMES: &[(&str, &str)] = &[("group", "idle")];
const EMPTY_GROUPS: &[(&str, Option<&str>)] = &[("idle", Some("Holds nothing."))];

const EMPTY: lookup_mcp::McpEndpoint =
    lookup_mcp::McpEndpoint::new(&[EMPTY_NAMES], &[empty_catalog], &[EMPTY_GROUPS]);

const BESIDE_FOLDER: lookup_mcp::McpEndpoint = lookup_mcp::McpEndpoint::new(
    &[
        crate::LookupServiceSchema::MCP_NAMES,
        ExportServiceSchema::MCP_NAMES,
    ],
    &[lookup_mcp::catalog, export_mcp::catalog],
    &[crate::LookupServiceSchema::MCP_GROUPS, &[]],
);

/// The entry of the skill for a caller who reads `text`: its one file, with the digest and size of
/// that text.
fn entry_of(text: &str) -> Value {
    json!({
        "frontmatter": {
            "description": "How to find and turn on the tools of this server. Some of its tools are in groups that are off. Read this before you say that a tool is missing.",
            "name": "mcp-tool-groups",
        },
        "resources": [{ "digest": digest_of(text.as_bytes()), "size": text.len(), "uri": SKILL_URI }],
        "uri": SKILL_URI,
    })
}

/// The entry of the skill for the caller `alone` and `on` serve, who reads the `lookups` row.
fn entry() -> Value {
    entry_of(&text_with(&[LOOKUPS_ROW]))
}

/// The text of the skill with `rows` under the table's head.
pub fn text_with(rows: &[&str]) -> String {
    format!("{HEAD}{}", rows.concat())
}

fn tool(name: &str) -> Value {
    json!({ "description": "A tool.", "inputSchema": { "type": "object" }, "name": name })
}

fn shelf_catalog() -> Value {
    json!({
        "groups": [{ "name": "lookups" }, { "name": "exports", "description": "Sends files out." }],
        "tools": [tool("find-shelf"), tool("send-export"), tool("list-exports")],
        "toolGroups": { "find-shelf": "lookups", "send-export": "exports", "list-exports": "exports" },
    })
}

fn odd_catalog() -> Value {
    json!({
        "groups": [{ "name": "odd", "description": "Finds a document | or an invoice.\nSecond line." }],
        "tools": [tool("find-odd")],
        "toolGroups": { "find-odd": "odd" },
    })
}

fn empty_catalog() -> Value {
    json!({ "groups": [{ "name": "idle", "description": "Holds nothing." }] })
}

fn asked(method: &str, params: Value) -> String {
    request(&id(3), method, params).to_string()
}

fn alone(method: &str, params: Value) -> Value {
    let text = block_on(lookup_mcp::answer(
        &asked(method, params),
        &Library::default(),
        |_call| Caller::default(),
        &Lines::default(),
        &lookup_mcp::McpInFlight::default(),
    ))
    .unwrap();
    serde_json::from_str(&text).unwrap()
}

fn on(endpoint: &lookup_mcp::McpEndpoint, method: &str, params: Value) -> Value {
    let text = block_on(lookup_mcp::serve(
        &asked(method, params),
        "Workspace",
        None,
        endpoint,
        |_call| Caller::default(),
        lookup_mcp::McpHost::new(&lookup_mcp::McpInFlight::default(), &Lines::default()),
        &|ctx: &Caller, part, called: &str, held: &Value| {
            Box::pin(async move {
                match part {
                    0 => lookup_mcp::route(called, held, &Library::default(), ctx).await,
                    _ => None,
                }
            })
        },
    ))
    .unwrap();
    serde_json::from_str(&text).unwrap()
}

fn read_on(endpoint: &lookup_mcp::McpEndpoint, uri: &str) -> Value {
    on(endpoint, "resources/read", json!({ "uri": uri }))
}

fn text_of(answered: &Value) -> &str {
    answered["result"]["contents"][0]["text"].as_str().unwrap()
}

#[test]
fn the_skill_is_read_as_markdown_with_a_row_for_the_group() {
    let answered = alone("resources/read", json!({ "uri": SKILL_URI }));
    assert_result("ReadResourceResult", &answered);
    assert_eq!(
        answered["result"],
        json!({
            "_meta": server_info("LookupService"),
            "cacheScope": "private",
            "contents": [{
                "mimeType": "text/markdown",
                "text": text_with(&[LOOKUPS_ROW]),
                "uri": SKILL_URI,
            }],
            "resultType": "complete",
            "ttlMs": 0_u64,
        })
    );
}

#[test]
fn the_list_holds_the_entry_and_it_is_not_cached() {
    let answered = alone("skills/list", json!({}));
    assert_valid("JSONRPCResultResponse", &answered);
    assert_eq!(
        answered,
        json!({
            "id": 3_u64,
            "jsonrpc": "2.0",
            "result": {
                "_meta": server_info("LookupService"),
                "cacheScope": "private",
                "resultType": "complete",
                "skills": [entry()],
                "ttlMs": 0_u64,
            },
        })
    );
}

#[test]
fn the_skill_is_got_by_name_and_by_uri_and_is_not_cached() {
    for params in [
        json!({ "name": "mcp-tool-groups" }),
        json!({ "uri": SKILL_URI }),
    ] {
        let answered = alone("skills/get", params);
        assert_valid("JSONRPCResultResponse", &answered);
        assert_eq!(answered["result"]["skill"], entry());
        assert_eq!(answered["result"]["ttlMs"], 0_u64);
        assert_eq!(answered["result"]["cacheScope"], "private");
        assert_eq!(answered["result"]["resultType"], "complete");
    }
}

#[test]
fn two_services_give_two_rows_in_name_order_with_the_tools_of_both() {
    let answered = read_on(&TWO_SERVICES, SKILL_URI);
    assert_eq!(
        text_of(&answered),
        text_with(&[
            "| `exports` | Sends files out. | `send-export`, `list-exports` |\n",
            "| `lookups` | Finds a document by its identifier. | `lookup-document`, `find-shelf` |\n",
        ])
    );
}

#[test]
fn a_bar_in_a_description_is_escaped_and_a_line_break_is_a_space() {
    let answered = read_on(&ODD, SKILL_URI);
    assert_eq!(
        text_of(&answered),
        text_with(&["| `odd` | Finds a document \\| or an invoice. Second line. | `find-odd` |\n"])
    );
}

#[test]
fn another_path_under_the_skill_is_not_found_as_a_file_no_skill_holds_is() {
    let answered = alone(
        "resources/read",
        json!({ "uri": "skill://mcp-tool-groups/other.md" }),
    );
    let plain = on(
        &TWO_SERVICES,
        "resources/read",
        json!({ "uri": "skill://no-such-skill/other.md" }),
    );
    assert_eq!(answered["error"]["code"], plain["error"]["code"]);
    assert_eq!(
        answered["error"]["message"],
        "Resource not found: skill://mcp-tool-groups/other.md"
    );
    assert_error("JSONRPCErrorResponse", &answered);
}

/// The route of `on` answers the lookup service alone, so the export service's skills are those of
/// its folder: the ones its operations write need its handlers to be read.
#[test]
fn the_entry_comes_first_and_the_folder_skills_of_a_service_the_route_skips_follow() {
    let listed = on(&BESIDE_FOLDER, "skills/list", json!({}));
    let alone = {
        let text = block_on(export_mcp::answer(
            &asked("skills/list", json!({})),
            &Archive::default(),
            |_call| Reporting::new(|_done, _total, _message| {}, || false),
            &Lines::default(),
            &export_mcp::McpInFlight::default(),
        ))
        .unwrap();
        serde_json::from_str::<Value>(&text).unwrap()
    };
    let mut expected = vec![entry()];
    expected.extend(
        alone["result"]["skills"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|skill| {
                ["code-review", "pack-parcels"]
                    .contains(&skill["frontmatter"]["name"].as_str().unwrap())
            })
            .cloned(),
    );
    assert_eq!(listed["result"]["skills"], json!(expected));
    assert_eq!(
        listed["result"]["skills"][1]["frontmatter"]["name"],
        "code-review"
    );
    assert_eq!(listed["result"]["ttlMs"], 0_u64);
    assert_eq!(listed["result"]["cacheScope"], "private");
}

#[test]
fn discover_names_the_resources_capability_and_the_skills_extension() {
    let answered = alone("server/discover", json!({}));
    assert_eq!(
        answered["result"]["capabilities"],
        json!({
            "resources": {},
            "tools": {},
            "extensions": { "io.modelcontextprotocol/skills": {} },
        })
    );
    assert_result("DiscoverResult", &answered);
}

#[test]
fn a_service_that_adds_the_capabilities_keeps_them_as_they_are() {
    let answered = on(&BESIDE_FOLDER, "server/discover", json!({}));
    assert_eq!(
        answered["result"]["capabilities"]["extensions"]["io.modelcontextprotocol/skills"],
        json!({})
    );
    assert_eq!(answered["result"]["capabilities"]["resources"], json!({}));
    assert_result("DiscoverResult", &answered);
}

#[test]
fn an_endpoint_in_which_no_group_holds_a_tool_has_no_such_skill() {
    let listed = on(&EMPTY, "skills/list", json!({}));
    assert_eq!(listed["result"]["skills"], json!([]));
    assert_eq!(listed["result"]["cacheScope"], "public");
    let got = on(&EMPTY, "skills/get", json!({ "name": "mcp-tool-groups" }));
    assert_eq!(got["error"]["message"], "Skill not found: mcp-tool-groups");
    let read = read_on(&EMPTY, SKILL_URI);
    assert_eq!(
        read["error"]["message"],
        format!("Resource not found: {SKILL_URI}")
    );
    let discovered = on(&EMPTY, "server/discover", json!({}));
    assert!(
        discovered["result"]["capabilities"]
            .get("resources")
            .is_none()
    );
    assert!(
        discovered["result"]["capabilities"]
            .get("extensions")
            .is_none()
    );
}

#[test]
fn a_module_of_a_service_with_no_group_has_no_such_skill() {
    let ask = |method: &str, params: Value| -> Value {
        let text = block_on(export_mcp::answer(
            &asked(method, params),
            &Archive::default(),
            |_call| Reporting::new(|_done, _total, _message| {}, || false),
            &Lines::default(),
            &export_mcp::McpInFlight::default(),
        ))
        .unwrap();
        serde_json::from_str(&text).unwrap()
    };
    let listed = ask("skills/list", json!({}));
    assert!(
        listed["result"]["skills"]
            .as_array()
            .unwrap()
            .iter()
            .all(|skill| skill["frontmatter"]["name"] != "mcp-tool-groups")
    );
    let read = ask("resources/read", json!({ "uri": SKILL_URI }));
    assert_eq!(
        read["error"]["message"],
        format!("Resource not found: {SKILL_URI}")
    );
    let got = ask("skills/get", json!({ "name": "mcp-tool-groups" }));
    assert_eq!(got["error"]["message"], "Skill not found: mcp-tool-groups");
    assert_ne!(read["error"]["code"], METHOD_NOT_FOUND);
}
