//! The emitted Kotlin `mcp` server run under a Kotlin toolchain over messages that are no request:
//! it answers the bytes the Rust dispatcher answers, over stdio and over HTTP, save the text of the
//! parser's own message. One `kotlinc` invocation.

#![cfg(feature = "kotlin")]

use super::LibraryServiceSchema;
use super::mcp_invalid_rows::{assert_matches, input, rust_report};
use super::run_kotlin_mcp_resources::{
    HANDLERS, KOTLIN_IMPORTS, definitions, kotlin_text, wrapper_of_bytes,
};
use super::runtime::ran_kotlin;
use crate::mcp_streams::kotlin_respond;
use serde_json::Value;

const DRIVER: &str = r#"
suspend fun report(input: JsonObject): JsonObject {
    val denied: suspend (LibraryServiceMcpHttpRequest, LibraryServiceMcpCall) -> LibraryServiceMcpAdmitted =
        { _, _ -> LibraryServiceMcpAdmitted.Caller(LibraryHandlers) }
    val dispatch = createLibraryServiceMcpDispatcher { LibraryHandlers }
    val over = createLibraryServiceMcpHttpDispatcher(LibraryServiceMcpHttpSettings(emptyList()), null, denied)
    val rows = JsonArray(input.getValue("rows").jsonArray.map { held ->
        val row = held.jsonObject
        val text = row.getValue("text").jsonPrimitive.content
        val reply = dispatch(text, { }, LibraryServiceMcpInFlight())
        val response = respondLibraryService(
            over,
            LibraryServiceMcpHttpRequest(
                "POST",
                "/mcp",
                row.getValue("headers").jsonArray.map { it.jsonArray[0].jsonPrimitive.content to it.jsonArray[1].jsonPrimitive.content },
                text.encodeToByteArray(),
            ),
        )
        buildJsonObject {
            put("stdio", if (reply == null) JsonNull else JsonPrimitive(reply))
            put("http", buildJsonObject { put("body", response.body.decodeToString()); put("status", response.status) })
        }
    })
    val bytes = input.getValue("bytes").jsonObject
    val held = respondLibraryService(
        over,
        LibraryServiceMcpHttpRequest(
            "POST",
            "/mcp",
            bytes.getValue("headers").jsonArray.map { it.jsonArray[0].jsonPrimitive.content to it.jsonArray[1].jsonPrimitive.content },
            ByteArray(2) { bytes.getValue("body").jsonArray[it].jsonPrimitive.int.toByte() },
        ),
    )
    return buildJsonObject {
        put("rows", rows)
        put("bytes", buildJsonObject { put("body", held.body.decodeToString()); put("status", held.status) })
    }
}

fun main() = runBlocking {
    println(report(Json.parseToJsonElement(INPUT).jsonObject).toString())
}
"#;

fn module() -> String {
    let literal = kotlin_text(&input().to_string());
    let mut parts = vec![KOTLIN_IMPORTS.to_owned()];
    parts.extend(definitions());
    parts.push(HANDLERS.replace(
        "%TUPLE%",
        &wrapper_of_bytes(&LibraryServiceSchema::kotlin_http_client()),
    ));
    parts.push(kotlin_respond("LibraryService"));
    parts.push(format!("const val INPUT = \"{literal}\""));
    parts.push(DRIVER.to_owned());
    parts.join("\n\n")
}

#[test]
fn the_kotlin_server_refuses_a_message_that_is_no_request_as_the_rust_dispatcher_does() {
    let Some(wrote) = ran_kotlin(&module()) else {
        return;
    };
    let report: Value = serde_json::from_str(wrote.trim()).unwrap();
    assert_matches(&report, &rust_report());
}
