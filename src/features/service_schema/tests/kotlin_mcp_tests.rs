//! The Kotlin `mcp` server and client, read off the emitted text. The runtime groups in
//! `tests/service_schema_emitted_client_tests/run_kotlin_mcp.rs` compile and run them.

use super::{MCP_SHADOWED_SERVICE, kotlin_mcp_client_of, kotlin_mcp_service_of, parsed};
use crate::features::service_schema::kotlin_mcp_service;
use crate::service_schema::parse::McpGroup;
use crate::service_schema::transport::mcp::groups::{
    DISABLE_GROUP_DESCRIPTION, ENABLE_GROUP_DESCRIPTION, LIST_GROUPS_DESCRIPTION, SKILL_DESCRIPTION,
};

const GROUPED_SERVICE: &str = "
    pub trait DocumentService<Ctx> {
        #[service_schema_op(mcp(name = \"lookup-document\", group = \"lookups\", scopes = [\"documents:read\"]))]
        async fn lookup(&self, ctx: &Ctx, label: String) -> Result<Found, FindError>;

        #[service_schema_op(mcp(name = \"get-version\"))]
        async fn version(&self, ctx: &Ctx, label: String) -> Result<Found, FindError>;
    }
";

fn grouped_server() -> String {
    let mut declared = parsed(GROUPED_SERVICE);
    declared.groups = vec![McpGroup {
        description: Some("Finds a document.".to_owned()),
        name: "lookups".to_owned(),
    }];
    kotlin_mcp_service::emit(&declared).join("\n\n")
}

/// The text from `marker` through the end of the line that ends the block it opens.
fn from_marker<'written>(written: &'written str, marker: &str) -> &'written str {
    let start = written.find(marker);
    assert!(start.is_some(), "no `{marker}` in: {written}");
    let rest = &written[start.unwrap()..];
    let end = rest.find("\n    }\n").map_or(rest.len(), |at| at + 7);
    &rest[..end]
}

#[test]
fn a_header_is_read_into_a_local_moved_off_the_names_the_route_writes() {
    let written = kotlin_mcp_service_of(MCP_SHADOWED_SERVICE);
    let arm = from_marker(&written, "\"shadow\" ->");
    for held in ["arguments_", "outcome_"] {
        assert!(
            arm.contains(&format!("val {held} = shadowServiceMcpHeader(")),
            "the header read into `{held}`, because the arm writes `{}` itself. Got: {arm}",
            held.trim_end_matches('_')
        );
    }
    assert!(
        arm.contains("handlers.shadow(decoded, arguments_, outcome_, carried, trace)"),
        "the handler is called with the locals the headers were read into. Got: {arm}"
    );
}

#[test]
fn an_optional_header_is_read_as_absent_when_it_is_missing() {
    let written = kotlin_mcp_service_of(MCP_SHADOWED_SERVICE);
    let arm = from_marker(&written, "\"shadow\" ->");
    assert!(
        arm.contains("val trace = shadowServiceMcpOptionalHeader(\"shadow\", \"x-trace\","),
        "got: {arm}"
    );
}

#[test]
fn a_one_way_operation_answers_the_empty_success_whatever_its_handler_did() {
    let written = kotlin_mcp_service_of(MCP_SHADOWED_SERVICE);
    let arm = from_marker(&written, "\"touch\" ->");
    assert!(
        arm.contains("if (unexpected is CancellationException) throw unexpected")
            && arm.contains("shadowServiceMcpDone(null, null)"),
        "a panic of a one-way handler is swallowed and a cancellation is not. Got: {arm}"
    );
}

#[test]
fn an_endpoint_that_holds_a_name_twice_throws_when_it_is_built() {
    let written = kotlin_mcp_service_of(MCP_SHADOWED_SERVICE);
    assert!(
        written
            .contains("class ShadowServiceMcpEndpoint(vararg catalogs: Map<String, List<String>>)")
            && written
                .contains("check(name !in earlier) { \"two services share the MCP name $name\" }"),
        "got: {written}"
    );
}

#[test]
fn the_catalog_and_the_wrapping_are_left_for_the_accessor() {
    let written = kotlin_mcp_service_of(MCP_SHADOWED_SERVICE);
    for marker in [
        "@MCP_TOOLS@",
        "@MCP_NAMES@",
        "@MCP_INSTRUCTIONS@",
        "@MCP_VERSION@",
    ] {
        assert_eq!(
            written.matches(marker).count(),
            1,
            "`{marker}` in: {written}"
        );
    }
    assert!(
        written.contains("\"shadow\" to @MCP_WRAPPED_0@,")
            && written.contains("\"touch\" to @MCP_WRAPPED_1@,"),
        "one wrapping marker per tool, in declaration order. Got: {written}"
    );
}

#[test]
fn the_client_copies_an_argument_named_after_a_local_and_reads_the_copy() {
    let written = kotlin_mcp_client_of(MCP_SHADOWED_SERVICE);
    assert!(
        written.contains("val arguments_ = arguments")
            && written.contains("val outcome_ = outcome"),
        "got: {written}"
    );
    assert!(
        written.contains(
            "sent[\"x-arguments\"] = Json.encodeToJsonElement(serializer<String>(), arguments_)"
        ),
        "got: {written}"
    );
}

#[test]
fn a_one_way_method_throws_the_refusal_the_client_declares() {
    let written = kotlin_mcp_client_of(MCP_SHADOWED_SERVICE);
    assert!(
        written.contains("class ShadowServiceMcpRefusal(val fault: ShadowServiceFaultFields)")
            && written.contains("throw ShadowServiceMcpRefusal(outcome.fault)"),
        "got: {written}"
    );
}

#[test]
fn a_handler_cancelled_while_a_reply_waits_on_it_lets_the_cancellation_through() {
    let written = kotlin_mcp_service_of(MCP_SHADOWED_SERVICE);
    let arm = from_marker(&written, "\"shadow\" ->");
    assert!(
        arm.contains(
            "val answered = try {\n        handlers.shadow(decoded, arguments_, outcome_, carried, \
             trace)\n      } catch (unexpected: Throwable) {\n        if (unexpected is \
             CancellationException) throw unexpected\n"
        ),
        "a cancelled call ends cancelled rather than answering an internal error. Got: {arm}"
    );
}

#[test]
fn a_client_call_cancelled_while_send_waits_lets_the_cancellation_through() {
    let written = kotlin_mcp_client_of(MCP_SHADOWED_SERVICE);
    assert!(
        written.contains(
            "} catch (uncarried: Exception) {\n    if (uncarried is CancellationException) throw \
             uncarried\n    return "
        ),
        "a cancelled caller ends cancelled rather than answering `transport-failure`. \
         Got: {written}"
    );
}

#[test]
fn a_service_that_declares_groups_writes_the_state_manager_and_requires_it_of_the_caller() {
    let written = grouped_server();
    for wanted in [
        "interface DocumentServiceMcpGroupState {",
        "suspend fun enabled(): List<String>?",
        "suspend fun seen() {}",
        "suspend fun set(group: String, on: Boolean): Boolean",
        "data class DocumentServiceMcpCaller(val handlers: DocumentServiceHandlers, val groups: DocumentServiceMcpGroupState)",
        "data class Caller(val handlers: DocumentServiceHandlers, val groups: DocumentServiceMcpGroupState, val serverName: String? = null, val scopes: List<String>? = null)",
        "handlers: (DocumentServiceMcpCall) -> DocumentServiceMcpCaller,",
        "class DocumentServiceMcpHost(val writer: DocumentServiceMcpWriter, val inFlight: DocumentServiceMcpInFlight, val groups: (DocumentServiceMcpCall) -> DocumentServiceMcpGroupState, val changes: DocumentServiceMcpChanges? = null)",
        "object ToolsListChanged : DocumentServiceMcpChange",
        "class DocumentServiceMcpMemoryGroups<Key>(",
        "expiryMinutes: Int,",
        "private val clock: () -> Long = { System.nanoTime() / 1_000_000L },",
        "fun of(key: Key): DocumentServiceMcpGroupState",
        "fun changes(key: Key): DocumentServiceMcpChanges",
    ] {
        assert!(written.contains(wanted), "no `{wanted}` in: {written}");
    }
}

#[test]
fn a_state_manager_that_cannot_answer_is_read_as_null_and_false() {
    let written = grouped_server();
    assert!(
        written.contains(
            "private suspend fun documentServiceMcpGroupList(endpoint: DocumentServiceMcpEndpoint, scopes: List<String>?, groups: documentServiceMcpGroups): JsonObject {\n  val on = groups.enabled() ?: return documentServiceMcpGroupsUnread()"
        ) && written.contains("\"The group could not be turned on.\"")
            && written.contains("\"The group could not be turned off.\"")
            && written.contains("-32603, \"The groups that are on could not be read.\""),
        "got: {written}"
    );
    assert!(
        written.matches("catch (failed: Exception) {").count() >= 3,
        "a state manager that throws is one that cannot answer. Got: {written}"
    );
}

#[test]
fn the_texts_of_the_three_tools_and_of_the_skill_are_the_ones_the_owner_wrote() {
    let written = grouped_server();
    for text in [
        LIST_GROUPS_DESCRIPTION,
        ENABLE_GROUP_DESCRIPTION,
        DISABLE_GROUP_DESCRIPTION,
        SKILL_DESCRIPTION,
    ] {
        assert!(written.contains(text), "no `{text}` in: {written}");
    }
    for name in ["mcp_list_groups", "mcp_enable_group", "mcp_disable_group"] {
        assert!(
            written.contains(&format!("put(\"name\", \"{name}\")")),
            "{name}"
        );
    }
}

#[test]
fn the_catalog_names_the_groups_the_tools_in_them_and_the_scopes_they_need() {
    let written = grouped_server();
    assert!(
        written.contains("\"groups\" to listOf<String>(\"{\\\"description\\\":\\\"Finds a document.\\\",\\\"name\\\":\\\"lookups\\\"}\"),")
            && written.contains("\"toolGroups\" to listOf<String>(\"{\\\"group\\\":\\\"lookups\\\",\\\"tool\\\":\\\"lookup-document\\\"}\"),")
            && written.contains("\"toolScopes\" to listOf<String>(\"{\\\"scopes\\\":[\\\"documents:read\\\"],\\\"tool\\\":\\\"lookup-document\\\"}\"),"),
        "got: {written}"
    );
}

#[test]
fn an_endpoint_of_grouped_services_joins_their_groups_and_refuses_the_ones_it_cannot_describe() {
    let written = grouped_server();
    for wanted in [
        "check(name.startsWith(\"group:\") || name !in earlier)",
        "check(earlier == null || earlier == description) { \"two services describe the group `$name` differently\" }",
        "check(name in described) { \"no service describes the group `$name`\" }",
    ] {
        assert!(written.contains(wanted), "no `{wanted}` in: {written}");
    }
    let alone = kotlin_mcp_service_of(GROUPED_SERVICE);
    assert!(
        alone.contains(
            "this endpoint serves no groups, and a service declares the group `$declared`"
        ),
        "got: {alone}"
    );
}

#[test]
fn the_server_calls_seen_once_for_each_request_that_passes_the_checks_and_asks_the_groups_first() {
    let written = grouped_server();
    let begin = written
        .find("private suspend fun documentServiceMcpBegin(")
        .unwrap();
    let body = &written[begin..];
    let checked = body
        .find("val unchecked = documentServiceMcpChecked(request)")
        .unwrap();
    let seen = body.find("grouping.seen()").unwrap();
    let answered = body.find("documentServiceMcpGroupAnswer(method").unwrap();
    let routed = body
        .find("val answered: JsonObject = when (method)")
        .unwrap();
    assert!(
        checked < seen && seen < answered && answered < routed,
        "seen follows the checks and the groups answer before the methods. Got: {body}"
    );
    assert_eq!(body.matches("grouping.seen()").count(), 1, "{body}");
}

#[test]
fn a_service_with_no_group_writes_what_it_wrote_before_but_for_the_change_and_the_scopes() {
    let written = kotlin_mcp_service_of(GROUPED_SERVICE);
    assert!(
        written.contains("data class Caller(val handlers: DocumentServiceHandlers, val serverName: String? = null, val scopes: List<String>? = null)")
            && written.contains("object ToolsListChanged : DocumentServiceMcpChange")
            && written.contains("class DocumentServiceMcpHost(val writer: DocumentServiceMcpWriter, val inFlight: DocumentServiceMcpInFlight, val changes: DocumentServiceMcpChanges? = null)")
            && written.contains("handlers: (DocumentServiceMcpCall) -> DocumentServiceHandlers,")
            && written.contains("private fun documentServiceMcpBegin("),
        "got: {written}"
    );
    for absent in [
        "McpGroupState",
        "McpCaller",
        "McpMemoryGroups",
        "mcp_list_groups",
        "McpHeldGroups",
    ] {
        assert!(!written.contains(absent), "`{absent}` in: {written}");
    }
}
