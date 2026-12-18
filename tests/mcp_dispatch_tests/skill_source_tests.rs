//! Skills the application lists and serves while the server runs: `skills/list`, `skills/get` and
//! `resources/read` of a sourced skill, the tools `mcp_list_skills` and `mcp_read_skill`, the checks
//! a listed skill passes, a source that fails, and a module that also declares groups. Every message
//! an assertion reads passes the official schema.

serves_the_two_tools_through!(
    the_handbook_serves_the_two_tools,
    handbook_mcp,
    HandbookServiceSchema
);
serves_the_two_tools_through!(
    the_shelf_serves_the_two_tools,
    shelf_mcp,
    ShelfServiceSchema,
    MCP_GROUPS
);

use crate::handbook::{Account, Shelved, ShelvedSkill, SkillShelf, Workshop};
use crate::http_tests::post;
use crate::support::{
    INTERNAL_ERROR, INVALID_PARAMS, LISTED_FOR_MS, Lines, Recorded, assert_result, assert_valid,
    block_on, digest_of, id, request, through,
};
use crate::{HandbookServiceSchema, handbook_mcp, lookup_mcp, shelf_mcp};
use alloc::sync::Arc;
use serde_json::{Value, json};
use std::panic::catch_unwind;

const TORQUE: &str = "How to check the torque of a wheel nut. Use it before a car leaves the lift.";

const TORQUE_TEXT: &str = "# Torque check\n\n1. Set the wrench to the value in references/values.md.\n2. Tighten in a star pattern.\n";

const TORQUE_MANIFEST: &str = "---\nname: torque-check\ndescription: \"How to check the torque of a wheel nut. Use it before a car leaves the lift.\"\n---\n\n# Torque check\n\n1. Set the wrench to the value in references/values.md.\n2. Tighten in a star pattern.\n";

const CHART: [u8; 4] = [137, 80, 78, 71];

/// A clock that stands still, for a state manager built with `with_clock`.
#[derive(Clone, Copy)]
struct Still;

impl shelf_mcp::McpClock for Still {
    fn now_ms(&self) -> u64 {
        0
    }
}

fn torque_check() -> ShelvedSkill {
    ShelvedSkill::new(
        "torque-check",
        TORQUE,
        vec![
            ("SKILL.md", Shelved::Text(TORQUE_TEXT)),
            ("references/values.md", Shelved::Text("110 Nm\n")),
            ("chart.png", Shelved::Blob(CHART.to_vec(), "image/png")),
        ],
    )
}

/// A shelf on which `ana` holds `torque-check` and `bob` holds nothing.
fn shelf() -> Arc<SkillShelf> {
    let shelf = Arc::new(SkillShelf::default());
    shelf.shelve("ana", torque_check());
    shelf
}

fn ask(account: &Account, method: &str, params: Value) -> Value {
    let asked = request(&id(1), method, params);
    block_on(handbook_mcp::answer(
        &asked.to_string(),
        &Workshop,
        |_call| account.clone(),
        &Lines::default(),
        &handbook_mcp::McpInFlight::default(),
    ))
    .map(|text| serde_json::from_str(&text).unwrap())
    .unwrap()
}

fn ask_shelf(account: &Account, method: &str, params: Value) -> Value {
    let asked = request(&id(1), method, params);
    block_on(shelf_mcp::answer(
        &asked.to_string(),
        &Workshop,
        |_call| account.clone(),
        &Lines::default(),
        &shelf_mcp::McpInFlight::default(),
    ))
    .map(|text| serde_json::from_str(&text).unwrap())
    .unwrap()
}

fn call(account: &Account, tool: &str, arguments: &Value) -> Value {
    ask(
        account,
        "tools/call",
        json!({ "name": tool, "arguments": arguments }),
    )
}

fn read(account: &Account, uri: &str) -> Value {
    ask(account, "resources/read", json!({ "uri": uri }))
}

/// The names of the skills a `skills/list` answers, in order.
fn skill_names(listed: &Value) -> Vec<String> {
    listed["result"]["skills"]
        .as_array()
        .unwrap()
        .iter()
        .map(|skill| skill["frontmatter"]["name"].as_str().unwrap().to_owned())
        .collect()
}

fn tool_names(listed: &Value) -> Vec<String> {
    listed["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|tool| tool["name"].as_str().unwrap().to_owned())
        .collect()
}

/// The manifest entry of the file at `uri`: the digest and size of what a read of it answers.
fn listed_file(account: &Account, uri: &str) -> Value {
    let content = &read(account, uri)["result"]["contents"][0];
    let bytes = content["text"].as_str().map_or_else(
        || {
            assert_eq!(content["blob"], "iVBORw==");
            CHART.to_vec()
        },
        |text| text.as_bytes().to_vec(),
    );
    json!({ "digest": digest_of(&bytes), "size": bytes.len(), "uri": uri })
}

#[test]
fn skills_list_answers_the_skills_of_the_endpoint_then_the_sourced_ones_not_cached() {
    let ana = Account::of("ana", &shelf());
    let listed = ask(&ana, "skills/list", json!({}));
    assert_valid("JSONRPCResultResponse", &listed);
    assert_eq!(
        skill_names(&listed),
        [
            "code-review",
            "pack-parcels",
            "release-notes",
            "torque-check"
        ]
    );
    assert_eq!(
        listed["result"]["skills"][3],
        json!({
            "frontmatter": { "description": TORQUE, "name": "torque-check" },
            "resources": [
                listed_file(&ana, "skill://torque-check/SKILL.md"),
                listed_file(&ana, "skill://torque-check/references/values.md"),
                listed_file(&ana, "skill://torque-check/chart.png"),
            ],
            "uri": "skill://torque-check/SKILL.md",
        })
    );
    assert_eq!(listed["result"]["ttlMs"], 0_u8);
    assert_eq!(listed["result"]["cacheScope"], "private");
}

#[test]
fn a_caller_the_source_lists_nothing_for_holds_only_the_endpoints_skills() {
    let bob = Account::of("bob", &shelf());
    let listed = ask(&bob, "skills/list", json!({}));
    assert_eq!(
        skill_names(&listed),
        ["code-review", "pack-parcels", "release-notes"]
    );
    let tool = call(&bob, "mcp_list_skills", &json!({}));
    let names: Vec<&str> = tool["result"]["structuredContent"]["skills"]
        .as_array()
        .unwrap()
        .iter()
        .map(|skill| skill["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["code-review", "pack-parcels", "release-notes"]);
}

#[test]
fn mcp_list_skills_answers_each_skill_of_the_list_with_its_description_and_reads_no_file() {
    let shelf = shelf();
    let ana = Account::of("ana", &shelf);
    let tool = call(&ana, "mcp_list_skills", &json!({}));
    assert_result("CallToolResult", &tool);
    assert_eq!(
        tool["result"]["structuredContent"]["skills"][3],
        json!({ "description": TORQUE, "name": "torque-check" })
    );
    assert_eq!(tool["result"]["isError"], false);
    assert_eq!(shelf.count("read"), 0);
}

#[test]
fn the_manifest_reads_alike_through_the_tool_and_the_resource() {
    let ana = Account::of("ana", &shelf());
    let tool = call(&ana, "mcp_read_skill", &json!({ "name": "torque-check" }));
    assert_result("CallToolResult", &tool);
    assert_eq!(
        tool["result"]["content"],
        json!([{ "text": TORQUE_MANIFEST, "type": "text" }])
    );
    assert_eq!(tool["result"]["isError"], false);
    let resource = read(&ana, "skill://torque-check/SKILL.md");
    assert_result("ReadResourceResult", &resource);
    assert_eq!(
        resource["result"]["contents"],
        json!([{
            "mimeType": "text/markdown",
            "text": TORQUE_MANIFEST,
            "uri": "skill://torque-check/SKILL.md",
        }])
    );
    assert_eq!(resource["result"]["ttlMs"], 0_u8);
    assert_eq!(resource["result"]["cacheScope"], "private");
}

#[test]
fn another_file_reads_as_the_source_wrote_it() {
    let ana = Account::of("ana", &shelf());
    let tool = call(
        &ana,
        "mcp_read_skill",
        &json!({ "name": "torque-check", "path": "references/values.md" }),
    );
    assert_eq!(
        tool["result"]["content"],
        json!([{ "text": "110 Nm\n", "type": "text" }])
    );
}

#[test]
fn a_blob_reads_as_base64_with_its_content_type_and_the_tool_answers_a_resource_block() {
    let ana = Account::of("ana", &shelf());
    let resource = read(&ana, "skill://torque-check/chart.png");
    let content = json!({
        "blob": "iVBORw==",
        "mimeType": "image/png",
        "uri": "skill://torque-check/chart.png",
    });
    assert_eq!(resource["result"]["contents"], json!([&content]));
    let tool = call(
        &ana,
        "mcp_read_skill",
        &json!({ "name": "torque-check", "path": "chart.png" }),
    );
    assert_result("CallToolResult", &tool);
    assert_eq!(
        tool["result"]["content"],
        json!([{ "resource": content, "type": "resource" }])
    );
}

#[test]
fn another_callers_skill_is_refused_and_reads_nothing() {
    let shelf = shelf();
    let bob = Account::of("bob", &shelf);
    let tool = call(&bob, "mcp_read_skill", &json!({ "name": "torque-check" }));
    assert_eq!(tool["result"]["isError"], true);
    let fault: Value =
        serde_json::from_str(tool["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(fault["fault"]["kind"], "failed-validation");
    assert_eq!(fault["fault"]["issues"][0]["field"], "name");
    let resource = read(&bob, "skill://torque-check/SKILL.md");
    assert_eq!(resource["error"]["code"], INVALID_PARAMS);
    assert_eq!(resource["error"]["message"], "Skill file not found");
    assert_eq!(shelf.count("read"), 0);
}

#[test]
fn a_path_the_skill_does_not_list_or_that_leaves_its_root_reads_nothing() {
    let shelf = shelf();
    let ana = Account::of("ana", &shelf);
    let tool = call(
        &ana,
        "mcp_read_skill",
        &json!({ "name": "torque-check", "path": "references/other.md" }),
    );
    let fault: Value =
        serde_json::from_str(tool["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(fault["fault"]["issues"][0]["field"], "path");
    for uri in [
        "skill://torque-check/references/other.md",
        "skill://torque-check/../code-review/SKILL.md",
        "skill://torque-check//etc/passwd",
        "skill://torque-check/a\\b.md",
        "skill://torque-check/",
    ] {
        let resource = read(&ana, uri);
        assert_eq!(resource["error"]["code"], INVALID_PARAMS, "{uri}");
        assert_eq!(
            resource["error"]["message"], "Skill file not found",
            "{uri}"
        );
    }
    assert_eq!(shelf.count("read"), 0);
}

#[test]
fn a_source_that_fails_answers_32603_on_every_request_that_asks_it() {
    for fails_listed in [true, false] {
        let shelf = shelf();
        if fails_listed {
            shelf.fail_listed();
        } else {
            shelf.fail_read();
        }
        let ana = Account::of("ana", &shelf);
        let mut answers = vec![
            ask(&ana, "skills/list", json!({})),
            ask(&ana, "skills/get", json!({ "name": "torque-check" })),
            read(&ana, "skill://torque-check/SKILL.md"),
            call(&ana, "mcp_read_skill", &json!({ "name": "torque-check" })),
        ];
        if fails_listed {
            answers.push(call(&ana, "mcp_list_skills", &json!({})));
        }
        for answered in answers {
            assert_eq!(answered["error"]["code"], INTERNAL_ERROR, "{answered}");
            assert_eq!(
                answered["error"]["message"], "The skills could not be read.",
                "{answered}"
            );
        }
    }
}

#[test]
fn a_skill_that_breaks_a_rule_or_takes_a_held_name_is_left_out_of_every_answer() {
    let shelf = Arc::new(SkillShelf::default());
    let skill_md = || vec![("SKILL.md", Shelved::Text("# Fine\n"))];
    for skill in [
        ShelvedSkill::new("Torque_Check", "Bad name.", skill_md()),
        ShelvedSkill::new("empty-description", "", skill_md()),
        ShelvedSkill::new("long-description", &"a".repeat(1025), skill_md()),
        ShelvedSkill::new("twice", "The first.", skill_md()),
        ShelvedSkill::new("twice", "The second.", skill_md()),
        ShelvedSkill::new("code-review", "Takes the folder's name.", skill_md()),
        ShelvedSkill::new("mcp-tool-groups", "Takes the reserved name.", skill_md()),
        ShelvedSkill::new("bad-path", "Leaves its root.", skill_md()).listing(vec!["../x.md"]),
        ShelvedSkill::new("manifest-twice", "Lists SKILL.md.", skill_md())
            .listing(vec!["SKILL.md"]),
        ShelvedSkill::new("missing-file", "Lists a file it lacks.", skill_md())
            .listing(vec!["gone.md"]),
        ShelvedSkill::new("fine", "Passes every rule.", skill_md()),
    ] {
        shelf.shelve("ana", skill);
    }
    let ana = Account::of("ana", &shelf);
    let listed = ask(&ana, "skills/list", json!({}));
    assert_eq!(
        skill_names(&listed),
        [
            "code-review",
            "pack-parcels",
            "release-notes",
            "fine",
            "twice"
        ]
    );
    assert_eq!(
        listed["result"]["skills"][4]["frontmatter"]["description"],
        "The first."
    );
    let folder = read(&ana, "skill://code-review/SKILL.md");
    assert_eq!(folder["result"]["ttlMs"], LISTED_FOR_MS);
    let tool = call(&ana, "mcp_list_skills", &json!({}));
    let names: Vec<&str> = tool["result"]["structuredContent"]["skills"]
        .as_array()
        .unwrap()
        .iter()
        .map(|skill| skill["name"].as_str().unwrap())
        .collect();
    assert_eq!(
        names,
        [
            "code-review",
            "pack-parcels",
            "release-notes",
            "fine",
            "missing-file",
            "twice",
        ],
        "the tool reads no file, so a skill missing one is listed"
    );
}

#[test]
fn skills_get_answers_a_sourced_skill_by_name_and_by_uri() {
    let ana = Account::of("ana", &shelf());
    let listed = ask(&ana, "skills/list", json!({}));
    for params in [
        json!({ "name": "torque-check" }),
        json!({ "uri": "skill://torque-check/SKILL.md" }),
    ] {
        let got = ask(&ana, "skills/get", params);
        assert_valid("JSONRPCResultResponse", &got);
        assert_eq!(got["result"]["skill"], listed["result"]["skills"][3]);
        assert_eq!(got["result"]["ttlMs"], 0_u8);
        assert_eq!(got["result"]["cacheScope"], "private");
    }
    let bob = Account::of("bob", &shelf());
    let missing = ask(&bob, "skills/get", json!({ "name": "torque-check" }));
    assert_eq!(missing["error"]["code"], INVALID_PARAMS);
    assert_eq!(
        missing["error"]["data"]["fault"]["kind"],
        "unknown-operation"
    );
}

#[test]
fn tools_list_puts_the_two_tools_first_and_asks_the_source_nothing() {
    let shelf = shelf();
    let ana = Account::of("ana", &shelf);
    let listed = ask(&ana, "tools/list", json!({}));
    assert_result("ListToolsResult", &listed);
    assert_eq!(
        tool_names(&listed),
        ["mcp_list_skills", "mcp_read_skill", "find-page"]
    );
    assert_eq!(listed["result"]["ttlMs"], LISTED_FOR_MS);
    assert_eq!(listed["result"]["cacheScope"], "public");
    ask(&ana, "server/discover", json!({}));
    call(&ana, "find-page", &json!({ "title": "brakes" }));
    assert_eq!(shelf.calls(), Vec::<String>::new());
}

#[test]
fn mcp_read_skill_reads_a_folder_skill_and_an_operation_skill_as_resources_read_does() {
    let ana = Account::of("ana", &shelf());
    for (name, path, uri) in [
        (
            "code-review",
            "references/checklist.md",
            "skill://code-review/references/checklist.md",
        ),
        (
            "release-notes",
            "SKILL.md",
            "skill://release-notes/SKILL.md",
        ),
    ] {
        let tool = call(
            &ana,
            "mcp_read_skill",
            &json!({ "name": name, "path": path }),
        );
        let resource = read(&ana, uri);
        assert_eq!(
            tool["result"]["content"][0]["text"], resource["result"]["contents"][0]["text"],
            "{uri}"
        );
    }
}

#[test]
fn discover_names_the_resources_capability_and_the_skills_extension() {
    let ana = Account::of("ana", &shelf());
    let answered = ask(&ana, "server/discover", json!({}));
    assert_eq!(answered["result"]["capabilities"]["resources"], json!({}));
    assert_eq!(
        answered["result"]["capabilities"]["extensions"]["io.modelcontextprotocol/skills"],
        json!({})
    );
}

#[test]
fn a_module_with_groups_lists_the_group_tools_then_the_skill_tools_and_its_skill_first() {
    let shelf = shelf();
    let ana = Account::of("ana", &shelf);
    let listed = ask_shelf(&ana, "tools/list", json!({}));
    assert_eq!(
        tool_names(&listed),
        [
            "mcp_list_groups",
            "mcp_enable_group",
            "mcp_disable_group",
            "mcp_list_skills",
            "mcp_read_skill",
        ]
    );
    let skills = ask_shelf(&ana, "skills/list", json!({}));
    assert_eq!(skill_names(&skills), ["mcp-tool-groups", "torque-check"]);
    let tool = ask_shelf(
        &ana,
        "tools/call",
        json!({ "name": "mcp_read_skill", "arguments": { "name": "mcp-tool-groups" } }),
    );
    let resource = ask_shelf(
        &ana,
        "resources/read",
        json!({ "uri": "skill://mcp-tool-groups/SKILL.md" }),
    );
    assert_eq!(
        tool["result"]["content"][0]["text"],
        resource["result"]["contents"][0]["text"]
    );
}

#[test]
fn the_names_hold_the_source_and_an_endpoint_with_no_source_refuses_it() {
    assert!(HandbookServiceSchema::MCP_NAMES.contains(&("skill-source", "HandbookService")));
    let refused = catch_unwind(|| {
        lookup_mcp::McpEndpoint::new(
            &[HandbookServiceSchema::MCP_NAMES],
            &[handbook_mcp::catalog],
            &[&[]],
        )
    });
    assert!(refused.is_err());
}

#[test]
fn the_rules_of_a_name_and_a_path_are_the_macros() {
    for name in ["a", "release-notes", "r2-d2", &"a".repeat(64)] {
        assert!(handbook_mcp::skill_name_allowed(name), "{name}");
    }
    for name in [
        "",
        "Release",
        "release_notes",
        "-notes",
        "notes-",
        "release--notes",
        &"a".repeat(65),
    ] {
        assert!(!handbook_mcp::skill_name_allowed(name), "{name}");
    }
    for path in [
        "references/checklist.md",
        "figures.bin",
        "a/b/c.md",
        ".hidden/x.md",
    ] {
        assert!(handbook_mcp::skill_path_allowed(path), "{path}");
    }
    for path in [
        "",
        "/etc/passwd",
        "a\\b.md",
        "a//b.md",
        "./a.md",
        "a/./b.md",
        "../other/SKILL.md",
        "a/..",
        "references/",
    ] {
        assert!(!handbook_mcp::skill_path_allowed(path), "{path}");
    }
}

#[test]
fn a_handbook_caller_without_the_scope_loses_find_page_and_keeps_the_two_tools() {
    let account = Account::of("ana", &shelf());
    let settings = handbook_mcp::McpHttpSettings::new(&[], None);
    let listing = request(&id(1), "tools/list", json!({}));
    let names = |held: Vec<String>| {
        let answered = through(|stream: &Recorded| {
            block_on(handbook_mcp::answer_http(
                &posted_to!(handbook_mcp, &listing),
                &settings,
                stream,
                &Workshop,
                async |_asked: &handbook_mcp::McpHttpRequest, _call: handbook_mcp::McpCall| {
                    Ok(handbook_mcp::McpAdmitted::new(account.clone()).with_scopes(held.clone()))
                },
            ))
        });
        tool_names(&serde_json::from_slice(answered.body()).unwrap())
    };
    assert_eq!(
        names(vec!["handbook:read".to_owned()]),
        ["mcp_list_skills", "mcp_read_skill", "find-page"]
    );
    assert_eq!(names(Vec::new()), ["mcp_list_skills", "mcp_read_skill"]);
}

#[test]
fn the_shelf_announces_a_group_turned_on_to_its_source_of_changes() {
    use shelf_mcp::McpGroupState as _;
    let groups = shelf_mcp::McpMemoryGroupState::with_clock(30, |ctx: &Account| ctx.name, Still);
    let ana = Account::default();
    let mut changes = groups.changes(&ana);
    block_on(groups.set(&ana, "pages", true)).unwrap();
    assert!(matches!(
        block_on(changes.next()),
        Some(shelf_mcp::McpChange::ToolsListChanged)
    ));
}

#[test]
fn the_futures_of_the_sourced_entry_points_are_send() {
    fn is_send<Held>(held: Held) -> Held
    where
        Held: Send,
    {
        held
    }
    let account = Account::of("ana", &shelf());
    let listing = request(&id(1), "skills/list", json!({})).to_string();
    let lines = Lines::default();
    drop(is_send(handbook_mcp::answer(
        &listing,
        &Workshop,
        |_call| account.clone(),
        &lines,
        &handbook_mcp::McpInFlight::default(),
    )));
    drop(is_send(shelf_mcp::answer(
        &listing,
        &Workshop,
        |_call| account.clone(),
        &lines,
        &shelf_mcp::McpInFlight::default(),
    )));
    let asked = posted_to!(handbook_mcp, &request(&id(1), "skills/list", json!({})));
    let settings = handbook_mcp::McpHttpSettings::new(&[], None);
    let stream = Recorded::default();
    drop(is_send(handbook_mcp::answer_http(
        &asked,
        &settings,
        &stream,
        &Workshop,
        async move |_asked: &handbook_mcp::McpHttpRequest, _call: handbook_mcp::McpCall| {
            Ok(handbook_mcp::McpAdmitted::new(account.clone()))
        },
    )));
}
