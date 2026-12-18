//! The emitted Kotlin `mcp` servers of `TorqueService` and `BayService` run under a Kotlin
//! toolchain, each handed the skill source every server is handed: they answer the bytes the Rust
//! dispatchers answer to every row, for every account. One `kotlinc` invocation.

#![cfg(feature = "kotlin")]

use super::mcp_library_rows::assert_answers;
use super::mcp_library_service::{book_error_kotlin, book_info_kotlin, book_request_kotlin};
use super::mcp_source_rows::{
    ACCOUNTS, BAY_ANSWERS, TORQUE_ANSWERS, assert_http, bay_http, http_requests, rows, torque_http,
};
use super::runtime::ran_kotlin;
use super::{BayServiceSchema, TorqueServiceSchema, bay_service_schema, torque_service_schema};
use crate::mcp_streams::kotlin_respond;
use serde_json::{Value, json};

const KOTLIN_IMPORTS: &str = "import kotlinx.coroutines.*\n\
     import kotlinx.coroutines.flow.*\n\
     import kotlinx.serialization.*\n\
     import kotlinx.serialization.json.*\n\
     import kotlinx.serialization.descriptors.*\n\
     import kotlinx.serialization.encoding.*\n\
     import kotlinx.serialization.builtins.*";

const DRIVER: &str = r##"
const val TORQUE = "How to check the torque of a wheel nut. Use it before a car leaves the lift."

fun listedFor(account: String): List<Triple<String, String, List<String>>>? = when (account) {
    "ana", "unreadable" -> listOf(
        Triple("torque-check", TORQUE, listOf("references/values.md", "chart.png")),
        Triple("Bad_Name", "Breaks the rule of a name.", emptyList()),
        Triple("mcp-tool-groups", "Takes the name of the skill of the groups.", emptyList()),
        Triple("escapes", "Names a file outside its root.", listOf("../torque-check/SKILL.md")),
        Triple("alignment", "How to align the wheels.", emptyList()),
    )
    "bob" -> emptyList()
    else -> null
}

fun readFor(account: String, name: String, path: String): Pair<String?, Pair<ByteArray, String>?> {
    check(account != "unreadable") { "the shelf is unreadable" }
    return when (name to path) {
        "torque-check" to "SKILL.md" ->
            "# Torque check\n\n1. Set the wrench to the value in references/values.md.\n2. Tighten in a star pattern.\n" to null
        "torque-check" to "references/values.md" -> "110 Nm\n" to null
        "torque-check" to "chart.png" -> null to (byteArrayOf(137.toByte(), 80, 78, 71) to "image/png")
        "alignment" to "SKILL.md" -> "# Alignment\n\nSet the toe to zero.\n" to null
        else -> null to null
    }
}

class TorqueShelf(private val account: String) : TorqueServiceMcpSkillSource {
    override suspend fun listed(): List<TorqueServiceMcpSourcedSkill>? =
        listedFor(account)?.map { TorqueServiceMcpSourcedSkill(it.first, it.second, it.third) }

    override suspend fun read(name: String, path: String): TorqueServiceMcpSkillFile? {
        val (text, blob) = readFor(account, name, path)
        if (text != null) return TorqueServiceMcpSkillFile.Text(text)
        return blob?.let { TorqueServiceMcpSkillFile.Blob(it.first, it.second) }
    }
}

class BayShelf(private val account: String) : BayServiceMcpSkillSource {
    override suspend fun listed(): List<BayServiceMcpSourcedSkill>? =
        listedFor(account)?.map { BayServiceMcpSourcedSkill(it.first, it.second, it.third) }

    override suspend fun read(name: String, path: String): BayServiceMcpSkillFile? {
        val (text, blob) = readFor(account, name, path)
        if (text != null) return BayServiceMcpSkillFile.Text(text)
        return blob?.let { BayServiceMcpSkillFile.Blob(it.first, it.second) }
    }
}

object NoGroups : BayServiceMcpGroupState {
    override suspend fun enabled(): List<String>? = emptyList()

    override suspend fun set(group: String, on: Boolean): Boolean = false
}

object TorqueHandlers : TorqueServiceHandlers {
    override suspend fun getManual(req: BookRequest): TorqueServiceGetManualResult =
        if (req.bookId == "manual-1") TorqueServiceGetManualResult.Ok(BookInfoDraft(9u).validate())
        else TorqueServiceGetManualResult.Declared(BookErrorNotFound.validate())
}

object BayHandlers : BayServiceHandlers {
    override suspend fun getLift(req: BookRequest): BayServiceGetLiftResult =
        if (req.bookId == "manual-1") BayServiceGetLiftResult.Ok(BookInfoDraft(9u).validate())
        else BayServiceGetLiftResult.Declared(BookErrorNotFound.validate())
}

fun JsonArray(status: Int, body: String): JsonArray = JsonArray(listOf(JsonPrimitive(status), JsonPrimitive(body)))

fun nullable(text: String?): JsonElement = if (text == null) JsonNull else JsonPrimitive(text)

suspend fun report(input: JsonObject): JsonObject {
    val requests = input.getValue("requests").jsonArray.map { it.jsonPrimitive.content }
    val nowhere: TorqueServiceMcpWriter = { }
    val torque = mutableListOf<JsonElement>()
    val bay = mutableListOf<JsonElement>()
    for (account in input.getValue("accounts").jsonArray.map { it.jsonPrimitive.content }) {
        val torqueServer = createTorqueServiceMcpDispatcher { TorqueServiceMcpCaller(TorqueHandlers, TorqueShelf(account)) }
        val bayServer = createBayServiceMcpDispatcher { BayServiceMcpCaller(BayHandlers, NoGroups, BayShelf(account)) }
        torque.add(JsonArray(requests.map { nullable(torqueServer(it, nowhere, TorqueServiceMcpInFlight())) }))
        bay.add(JsonArray(requests.map { nullable(bayServer(it, nowhere, BayServiceMcpInFlight())) }))
    }
    val torqueHttp = createTorqueServiceMcpHttpDispatcher(TorqueServiceMcpHttpSettings(emptyList())) { _, _ ->
        TorqueServiceMcpAdmitted.Caller(TorqueHandlers, TorqueShelf("ana"))
    }
    val bayHttp = createBayServiceMcpHttpDispatcher(BayServiceMcpHttpSettings(emptyList())) { _, _ ->
        BayServiceMcpAdmitted.Caller(BayHandlers, NoGroups, BayShelf("ana"))
    }
    val posted = input.getValue("http").jsonArray.map { row ->
        val headers = row.jsonArray[0].jsonArray.map { it.jsonArray[0].jsonPrimitive.content to it.jsonArray[1].jsonPrimitive.content }
        val body = row.jsonArray[1].jsonPrimitive.content.encodeToByteArray()
        val viaTorque = respondTorqueService(torqueHttp, TorqueServiceMcpHttpRequest("POST", "/mcp", headers, body))
        val viaBay = respondBayService(bayHttp, BayServiceMcpHttpRequest("POST", "/mcp", headers, body))
        JsonArray(viaTorque.status, viaTorque.body.decodeToString()) to JsonArray(viaBay.status, viaBay.body.decodeToString())
    }
    return buildJsonObject {
        put("torque", JsonArray(torque))
        put("bay", JsonArray(bay))
        put("torqueHttp", JsonArray(posted.map { it.first }))
        put("bayHttp", JsonArray(posted.map { it.second }))
    }
}

fun main() = runBlocking {
    println(report(Json.parseToJsonElement(INPUT).jsonObject).toString())
}
"##;

/// `text` as it is written between the quotes of a Kotlin string.
fn kotlin_text(text: &str) -> String {
    let mut written = String::with_capacity(text.len());
    for letter in text.chars() {
        match letter {
            '\\' => written.push_str("\\\\"),
            '"' => written.push_str("\\\""),
            '$' => written.push_str("\\$"),
            '\n' => written.push_str("\\n"),
            '\r' => written.push_str("\\r"),
            '\t' => written.push_str("\\t"),
            other => written.push(other),
        }
    }
    written
}

fn module() -> String {
    let requests: Vec<String> = rows().into_iter().map(|row| row.text).collect();
    let input = json!({ "accounts": ACCOUNTS, "requests": requests, "http": http_requests() });
    [
        KOTLIN_IMPORTS.to_owned(),
        book_info_kotlin::kotlin_definition(),
        book_error_kotlin::kotlin_definition(),
        book_request_kotlin::kotlin_definition(),
        torque_service_schema::torque_service_fault_fields_kotlin::kotlin_definition(),
        torque_service_schema::torque_service_fault_kind_kotlin::kotlin_definition(),
        TorqueServiceSchema::kotlin_http_client(),
        TorqueServiceSchema::kotlin_ws_client(),
        TorqueServiceSchema::kotlin_mcp_service(),
        bay_service_schema::bay_service_fault_fields_kotlin::kotlin_definition(),
        bay_service_schema::bay_service_fault_kind_kotlin::kotlin_definition(),
        BayServiceSchema::kotlin_http_client(),
        BayServiceSchema::kotlin_ws_client(),
        BayServiceSchema::kotlin_mcp_service(),
        kotlin_respond("TorqueService"),
        kotlin_respond("BayService"),
        format!("const val INPUT = \"{}\"", kotlin_text(&input.to_string())),
        DRIVER.to_owned(),
    ]
    .join("\n\n")
}

fn texts(report: &Value) -> Vec<Option<String>> {
    report
        .as_array()
        .unwrap()
        .iter()
        .map(|answered| answered.as_str().map(str::to_owned))
        .collect()
}

#[test]
fn the_kotlin_servers_answer_the_bytes_the_rust_dispatchers_answer_for_every_account() {
    let Some(written) = ran_kotlin(&module()) else {
        return;
    };
    let report: Value = serde_json::from_str(written.trim()).unwrap();
    let rows = rows();
    for (at, account) in ACCOUNTS.iter().enumerate() {
        assert_answers(
            account,
            TORQUE_ANSWERS[at],
            &texts(&report["torque"][at]),
            &rows,
        );
        assert_answers(account, BAY_ANSWERS[at], &texts(&report["bay"][at]), &rows);
    }
    assert_http("torque", torque_http, &posted(&report["torqueHttp"]));
    assert_http("bay", bay_http, &posted(&report["bayHttp"]));
}

/// Each HTTP answer of a report, a status and a body.
fn posted(report: &Value) -> Vec<(u16, String)> {
    report
        .as_array()
        .unwrap()
        .iter()
        .map(|held| {
            (
                u16::try_from(held[0].as_u64().unwrap()).unwrap(),
                held[1].as_str().unwrap().to_owned(),
            )
        })
        .collect()
}
