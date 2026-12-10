//! The emitted Kotlin `mcp` server run under a Kotlin toolchain over groups of tools: it answers
//! the bytes the Rust dispatchers answer to every row of `mcp_group_rows`, with a state manager
//! that writes down every call, and its memory state manager keeps the groups as the cases say,
//! reading a clock the script moves. One `kotlinc` invocation answers the rows; a second refuses a
//! server started with no state manager.

#![cfg(feature = "kotlin")]

use super::mcp_group_rows::{assert_matches, input};
use super::mcp_library_service::{book_error_kotlin, book_info_kotlin, book_request_kotlin};
use super::run_kotlin_mcp_resources::{KOTLIN_IMPORTS, kotlin_text};
use super::runtime::{ran_kotlin, refused_by_kotlinc};
use super::{
    AtlasServiceSchema, ChartServiceSchema, VaultServiceSchema, atlas_service_schema,
    chart_service_schema, vault_service_schema,
};
use crate::mcp_streams::kotlin_respond;
use serde_json::Value;
use std::sync::OnceLock;

const HANDLERS: &str = r#"
object AtlasHandlers : AtlasServiceHandlers {
    override suspend fun findMap(req: BookRequest): AtlasServiceFindMapResult =
        if (req.bookId == "book-1") AtlasServiceFindMapResult.Ok(BookInfoDraft(7u).validate())
        else AtlasServiceFindMapResult.Declared(BookErrorNotFound.validate())

    override suspend fun getEdition(req: BookRequest): AtlasServiceGetEditionResult =
        if (req.bookId == "book-1") AtlasServiceGetEditionResult.Ok(BookInfoDraft(7u).validate())
        else AtlasServiceGetEditionResult.Declared(BookErrorNotFound.validate())
}

object ChartHandlers : ChartServiceHandlers {
    override suspend fun findChart(req: BookRequest): ChartServiceFindChartResult =
        if (req.bookId == "book-1") ChartServiceFindChartResult.Ok(BookInfoDraft(7u).validate())
        else ChartServiceFindChartResult.Declared(BookErrorNotFound.validate())

    override suspend fun listCharts(req: BookRequest): ChartServiceListChartsResult =
        if (req.bookId == "book-1") ChartServiceListChartsResult.Ok(BookInfoDraft(7u).validate())
        else ChartServiceListChartsResult.Declared(BookErrorNotFound.validate())

    override suspend fun openArchive(req: BookRequest): ChartServiceOpenArchiveResult =
        if (req.bookId == "book-1") ChartServiceOpenArchiveResult.Ok(BookInfoDraft(7u).validate())
        else ChartServiceOpenArchiveResult.Declared(BookErrorNotFound.validate())
}

object VaultHandlers : VaultServiceHandlers {
    override suspend fun findVault(req: BookRequest): VaultServiceFindVaultResult =
        if (req.bookId == "book-1") VaultServiceFindVaultResult.Ok(BookInfoDraft(7u).validate())
        else VaultServiceFindVaultResult.Declared(BookErrorNotFound.validate())

    override suspend fun openVault(req: BookRequest): VaultServiceOpenVaultResult =
        if (req.bookId == "book-1") VaultServiceOpenVaultResult.Ok(BookInfoDraft(7u).validate())
        else VaultServiceOpenVaultResult.Declared(BookErrorNotFound.validate())
}

fun nullable(text: String?): JsonElement = if (text == null) JsonNull else JsonPrimitive(text)
"#;

const DRIVER: &str = r#"
class Recording(private val failsEnabled: Boolean, private val failsSet: Boolean, start: List<String>) : AtlasServiceMcpGroupState {
    val calls = mutableListOf<String>()
    val held = start.toMutableList()

    override suspend fun enabled(): List<String>? {
        calls.add("enabled")
        return if (failsEnabled) null else held.toList()
    }

    override suspend fun seen() {
        calls.add("seen")
    }

    override suspend fun set(group: String, on: Boolean): Boolean {
        calls.add("set $group $on")
        if (failsSet) return false
        held.removeAll { it == group }
        if (on) held.add(group)
        return true
    }
}

class Lines(private val gone: Boolean = false) {
    val written = mutableListOf<String>()
    val write: AtlasServiceMcpWriter = { message ->
        if (gone) throw IllegalStateException("gone")
        written.add(message)
    }
    fun json(): JsonElement = JsonArray(written.map { JsonPrimitive(it) })
}

fun kindsOf(script: JsonElement): ArrayDeque<String> =
    ArrayDeque(if (script is JsonArray) script.map { it.jsonObject.getValue("kind").jsonPrimitive.content } else emptyList())

fun atlasChange(kind: String): AtlasServiceMcpChange = when (kind) {
    "resourcesListChanged" -> AtlasServiceMcpChange.ResourcesListChanged
    "toolsListChanged" -> AtlasServiceMcpChange.ToolsListChanged
    else -> AtlasServiceMcpChange.KeepAlive
}

fun vaultChange(kind: String): VaultServiceMcpChange = when (kind) {
    "resourcesListChanged" -> VaultServiceMcpChange.ResourcesListChanged
    "toolsListChanged" -> VaultServiceMcpChange.ToolsListChanged
    else -> VaultServiceMcpChange.KeepAlive
}

fun atlasChanges(script: JsonElement, ask: suspend (String) -> Unit = {}): AtlasServiceMcpChanges? {
    if (script !is JsonArray) return null
    val specs = ArrayDeque(script.map { it.jsonObject })
    return {
        var change: AtlasServiceMcpChange? = null
        while (change == null && specs.isNotEmpty()) {
            val spec = specs.removeFirst()
            val kind = spec.getValue("kind").jsonPrimitive.content
            if (kind == "after") specs.clear() else if (kind == "ask") ask(spec.getValue("request").jsonPrimitive.content) else change = atlasChange(kind)
        }
        change
    }
}

fun vaultChanges(script: JsonElement): VaultServiceMcpChanges? {
    if (script !is JsonArray) return null
    val kinds = kindsOf(script)
    return { kinds.removeFirstOrNull()?.let { vaultChange(it) } }
}

fun headersOf(step: JsonObject): List<Pair<String, String>> =
    step.getValue("headers").jsonArray.map { it.jsonArray[0].jsonPrimitive.content to it.jsonArray[1].jsonPrimitive.content }

fun bodyOf(step: JsonObject): ByteArray = step.getValue("request").jsonPrimitive.content.encodeToByteArray()

fun namedOf(step: JsonObject): String? = step["named"]?.takeIf { it !is JsonNull }?.jsonPrimitive?.content

fun scopesOf(step: JsonObject): List<String>? = (step["scopes"] as? JsonArray)?.map { it.jsonPrimitive.content }

fun httpReport(status: Int, headers: List<Pair<String, String>>, body: ByteArray): JsonObject = buildJsonObject {
    put("status", status)
    put("headers", JsonArray(headers.map { JsonArray(listOf(JsonPrimitive(it.first), JsonPrimitive(it.second))) }))
    put("body", body.decodeToString())
}

val atlasRoute = createAtlasServiceMcpRoute(AtlasHandlers)
val chartRoute = createChartServiceMcpRoute(ChartHandlers)
val workspace = AtlasServiceMcpEndpoint(atlasServiceMcpCatalog, chartServiceMcpCatalog)
val settings = AtlasServiceMcpHttpSettings(emptyList())
val vaultSettings = VaultServiceMcpHttpSettings(emptyList())

suspend fun stdio(step: JsonObject, state: Recording): JsonObject {
    val out = Lines(step.getValue("gone").jsonPrimitive.boolean)
    val request = step.getValue("request").jsonPrimitive.content
    val script = step.getValue("script")
    val asked = mutableListOf<String?>()
    val flight = AtlasServiceMcpInFlight()
    val nested = createAtlasServiceMcpDispatcher(null) { AtlasServiceMcpCaller(AtlasHandlers, state) }
    val ask: suspend (String) -> Unit = { asked.add(nested(it, out.write, flight)) }
    val reply = when (step.getValue("at").jsonPrimitive.content) {
        "atlas" -> createAtlasServiceMcpDispatcher(atlasChanges(script, ask)) { AtlasServiceMcpCaller(AtlasHandlers, state) }(request, out.write, flight)
        "vault" -> createVaultServiceMcpDispatcher(vaultChanges(script)) { VaultHandlers }(request, out.write, VaultServiceMcpInFlight())
        else -> atlasServiceMcpServe(request, "Workspace", null, workspace, AtlasServiceMcpHost(out.write, AtlasServiceMcpInFlight(), { state }, atlasChanges(script))) { _, part, method, params ->
            when (part) {
                0 -> atlasRoute(method, params)
                1 -> chartRoute(method, params)
                else -> null
            }
        }
    }
    if (script is JsonArray) {
        for (spec in script.map { it.jsonObject }) {
            if (spec.getValue("kind").jsonPrimitive.content == "after") ask(spec.getValue("request").jsonPrimitive.content)
        }
    }
    return buildJsonObject {
        put("reply", nullable(reply))
        put("written", out.json())
        if (asked.isNotEmpty()) put("asked", JsonArray(asked.map { nullable(it) }))
    }
}

suspend fun http(step: JsonObject, state: Recording): JsonObject {
    val script = step.getValue("script")
    val request = { AtlasServiceMcpHttpRequest("POST", "/mcp", headersOf(step), bodyOf(step)) }
    return when (step.getValue("at").jsonPrimitive.content) {
        "atlas" -> {
            val over = createAtlasServiceMcpHttpDispatcher(settings, atlasChanges(script)) { _, _ ->
                AtlasServiceMcpAdmitted.Caller(AtlasHandlers, state, namedOf(step), scopesOf(step))
            }
            val answered = respondAtlasService(over, request())
            httpReport(answered.status, answered.headers, answered.body)
        }
        "vault" -> {
            val over = createVaultServiceMcpHttpDispatcher(vaultSettings, vaultChanges(script)) { _, _ ->
                VaultServiceMcpAdmitted.Caller(VaultHandlers, namedOf(step), scopesOf(step))
            }
            val answered = respondVaultService(over, VaultServiceMcpHttpRequest("POST", "/mcp", headersOf(step), bodyOf(step)))
            httpReport(answered.status, answered.headers, answered.body)
        }
        else -> {
            val over: suspend (AtlasServiceMcpHttpRequest, AtlasServiceMcpHttpStream) -> AtlasServiceMcpHttpResponse? = { held, stream ->
                atlasServiceMcpServeHttp(
                    held, settings, stream, "Workspace", null, workspace,
                    { _, _ -> AtlasServiceMcpAdmitted.Caller(AtlasHandlers, state, namedOf(step), scopesOf(step)) },
                    atlasChanges(script),
                ) { _, part, method, params ->
                    when (part) {
                        0 -> atlasRoute(method, params)
                        1 -> chartRoute(method, params)
                        else -> null
                    }
                }
            }
            val answered = respondAtlasService(over, request())
            httpReport(answered.status, answered.headers, answered.body)
        }
    }
}

suspend fun row(held: JsonObject): JsonObject {
    val state = Recording(
        held.getValue("failsEnabled").jsonPrimitive.boolean,
        held.getValue("failsSet").jsonPrimitive.boolean,
        held.getValue("on").jsonArray.map { it.jsonPrimitive.content },
    )
    val steps = mutableListOf<JsonElement>()
    for (step in held.getValue("steps").jsonArray) {
        val given = step.jsonObject
        steps.add(if (given.getValue("via").jsonPrimitive.content == "http") http(given, state) else stdio(given, state))
    }
    return buildJsonObject {
        put("calls", JsonArray(state.calls.map { JsonPrimitive(it) }))
        put("on", JsonArray(state.held.map { JsonPrimitive(it) }))
        put("steps", JsonArray(steps))
    }
}

class Polled(val call: Deferred<AtlasServiceMcpChange?>)

suspend fun memory(held: JsonObject): JsonElement = coroutineScope {
    var now = 0L
    val groups = AtlasServiceMcpMemoryGroups<String>(held.getValue("expiryMinutes").jsonPrimitive.int, { now })
    val sources = mutableMapOf<String, AtlasServiceMcpChanges>()
    val waiting = mutableMapOf<String, Polled>()
    val answers = mutableListOf<JsonElement>()
    for (step in held.getValue("steps").jsonArray) {
        val given = step.jsonObject
        val who = given["who"]?.jsonPrimitive?.content
        when (given.getValue("op").jsonPrimitive.content) {
            "set" -> groups.of(who!!).set(given.getValue("group").jsonPrimitive.content, given.getValue("on").jsonPrimitive.boolean)
            "seen" -> groups.of(who!!).seen()
            "enabled" -> answers.add(groups.of(who!!).enabled()?.let { listed -> JsonArray(listed.map { JsonPrimitive(it) }) } ?: JsonNull)
            "forward" -> now += given.getValue("minutes").jsonPrimitive.long * 60000L
            "open" -> sources[given.getValue("source").jsonPrimitive.content] = groups.changes(who!!)
            else -> {
                val name = given.getValue("source").jsonPrimitive.content
                val polled = waiting.getOrPut(name) { Polled(async(start = CoroutineStart.UNDISPATCHED) { sources.getValue(name)() }) }
                for (turn in 0 until 20) yield()
                if (polled.call.isCompleted) {
                    waiting.remove(name)
                    answers.add(JsonPrimitive(if (polled.call.await() is AtlasServiceMcpChange.ToolsListChanged) "change" else "ended"))
                } else {
                    answers.add(JsonPrimitive("pending"))
                }
            }
        }
    }
    for (polled in waiting.values) polled.call.cancel()
    JsonArray(answers)
}

fun refused(build: () -> Unit): JsonElement =
    try {
        build()
        JsonNull
    } catch (failed: IllegalStateException) {
        JsonPrimitive(failed.message ?: "")
    }

fun endpoints(): JsonObject {
    val other = chartServiceMcpCatalog + ("groups" to listOf(
        "{\"description\":\"Finds a chart by its identifier.\",\"name\":\"maps\"}",
        "{\"description\":\"Reads the archive.\",\"name\":\"archive\"}",
    ))
    val same = chartServiceMcpCatalog + ("groups" to listOf(
        "{\"description\":\"Finds a map by its identifier.\",\"name\":\"maps\"}",
        "{\"description\":\"Reads the archive.\",\"name\":\"archive\"}",
    ))
    return buildJsonObject {
        put("joined", refused { AtlasServiceMcpEndpoint(atlasServiceMcpCatalog, chartServiceMcpCatalog) })
        put("sameText", refused { AtlasServiceMcpEndpoint(atlasServiceMcpCatalog, same) })
        put("describedByNone", refused { AtlasServiceMcpEndpoint(chartServiceMcpCatalog) })
        put("twoDescriptions", refused { AtlasServiceMcpEndpoint(atlasServiceMcpCatalog, other) })
        put("shared", refused { AtlasServiceMcpEndpoint(atlasServiceMcpCatalog, atlasServiceMcpCatalog) })
        put("ungroupedHoldsNone", refused { VaultServiceMcpEndpoint(vaultServiceMcpCatalog) })
        put("ungroupedWithGroups", refused { VaultServiceMcpEndpoint(vaultServiceMcpCatalog, atlasServiceMcpCatalog) })
        put("groupedWithUngrouped", refused { AtlasServiceMcpEndpoint(vaultServiceMcpCatalog, atlasServiceMcpCatalog) })
    }
}

fun main() = runBlocking {
    val input = Json.parseToJsonElement(INPUT).jsonObject
    val rows = input.getValue("rows").jsonArray.map { row(it.jsonObject) }
    val cases = input.getValue("memory").jsonArray.map { memory(it.jsonObject) }
    val clocked = AtlasServiceMcpMemoryGroups<String>(30).of("ana").enabled()
    println(buildJsonObject {
        put("clocked", JsonArray((clocked ?: listOf("unread")).map { JsonPrimitive(it) }))
        put("endpoint", endpoints())
        put("memory", JsonArray(cases))
        put("rows", JsonArray(rows))
    }.toString())
}
"#;

/// Starts each server of a service that declares groups with no state manager, which the compiler
/// refuses, one start for each of the three ways the server is handed one.
const MISSING: [&str; 3] = [
    "val withoutCaller = createAtlasServiceMcpDispatcher { AtlasHandlers }",
    "val withoutGroups = AtlasServiceMcpAdmitted.Caller(AtlasHandlers)",
    "val withoutHost = AtlasServiceMcpHost({ }, AtlasServiceMcpInFlight())",
];

fn definitions() -> Vec<String> {
    vec![
        book_info_kotlin::kotlin_definition(),
        book_error_kotlin::kotlin_definition(),
        book_request_kotlin::kotlin_definition(),
        atlas_service_schema::atlas_service_fault_fields_kotlin::kotlin_definition(),
        atlas_service_schema::atlas_service_fault_kind_kotlin::kotlin_definition(),
        AtlasServiceSchema::kotlin_http_client(),
        AtlasServiceSchema::kotlin_ws_client(),
        AtlasServiceSchema::kotlin_mcp_service(),
        chart_service_schema::chart_service_fault_fields_kotlin::kotlin_definition(),
        chart_service_schema::chart_service_fault_kind_kotlin::kotlin_definition(),
        ChartServiceSchema::kotlin_http_client(),
        ChartServiceSchema::kotlin_ws_client(),
        ChartServiceSchema::kotlin_mcp_service(),
        vault_service_schema::vault_service_fault_fields_kotlin::kotlin_definition(),
        vault_service_schema::vault_service_fault_kind_kotlin::kotlin_definition(),
        VaultServiceSchema::kotlin_http_client(),
        VaultServiceSchema::kotlin_ws_client(),
        VaultServiceSchema::kotlin_mcp_service(),
    ]
}

fn module(driver: &str) -> String {
    let text: Vec<char> = input().to_string().chars().collect();
    let literal = text
        .chunks(10_000)
        .map(|chunk| format!("\"{}\"", kotlin_text(&chunk.iter().collect::<String>())))
        .collect::<Vec<_>>()
        .join(", ");
    let mut parts = vec![KOTLIN_IMPORTS.to_owned()];
    parts.extend(definitions());
    parts.push(HANDLERS.to_owned());
    parts.push(kotlin_respond("AtlasService"));
    parts.push(kotlin_respond("VaultService"));
    parts.push(format!("val INPUT = arrayOf({literal}).joinToString(\"\")"));
    parts.push(driver.to_owned());
    parts.join("\n\n")
}

/// The report of the one Kotlin run; `None` where no Kotlin toolchain was reachable.
fn driven() -> Option<&'static Value> {
    static REPORT: OnceLock<Option<Value>> = OnceLock::new();
    REPORT
        .get_or_init(|| {
            let written = ran_kotlin(&module(DRIVER))?;
            Some(serde_json::from_str(written.trim()).unwrap())
        })
        .as_ref()
}

#[test]
fn the_kotlin_server_answers_what_the_rust_dispatchers_do_for_every_row_of_the_groups() {
    let Some(report) = driven() else {
        return;
    };
    assert_matches(report);
}

#[test]
fn the_memory_state_manager_holds_a_default_clock_and_its_groups_start_off() {
    let Some(report) = driven() else {
        return;
    };
    assert_eq!(report["clocked"], serde_json::json!([]), "{report:#}");
}

#[test]
fn the_endpoint_joins_the_groups_of_its_catalogs_and_refuses_what_it_cannot_answer_for() {
    let Some(report) = driven() else {
        return;
    };
    let held = &report["endpoint"];
    assert_eq!(held["joined"], Value::Null, "{held:#}");
    assert_eq!(held["sameText"], Value::Null, "{held:#}");
    assert_eq!(
        held["describedByNone"],
        "no service describes the group `maps`"
    );
    assert_eq!(
        held["twoDescriptions"],
        "two services describe the group `maps` differently"
    );
    assert_eq!(
        held["shared"],
        "two services share the MCP name tool:find-map"
    );
    assert_eq!(held["ungroupedHoldsNone"], Value::Null, "{held:#}");
    assert_eq!(
        held["ungroupedWithGroups"],
        "this endpoint serves no groups, and a service declares the group `maps`"
    );
    assert_eq!(held["groupedWithUngrouped"], Value::Null, "{held:#}");
}

#[test]
fn a_server_of_a_service_with_groups_started_with_no_state_manager_does_not_compile() {
    let driver = format!("{}\n\n{}\n", MISSING.join("\n"), "fun main() {}");
    let source = module(&driver);
    let Some(refused) = refused_by_kotlinc(&source) else {
        return;
    };
    let first = source.lines().position(|line| line == MISSING[0]).unwrap() + 1;
    for (at, start) in MISSING.iter().enumerate() {
        let line = first + at;
        assert!(
            refused.contains(&format!("main.kt:{line}:")),
            "`{start}` compiled. The compiler said:\n{refused}"
        );
    }
}
