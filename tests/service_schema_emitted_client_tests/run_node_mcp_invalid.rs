//! The emitted TypeScript `mcp` server run by node over messages that are no request: it answers
//! the bytes the Rust dispatcher answers, over stdio and over HTTP, save the text of the parser's
//! own message.

use super::mcp_invalid_rows::{assert_matches, input, rust_report};
use super::mcp_library_service::{BookError, BookInfo, BookRequest};
use super::runtime::{node_modules, ran_with_modules, stand_down_modules};
use super::{DepotServiceSchema, LibraryServiceSchema};
use crate::mcp_streams::NODE_RESPOND;
use serde_json::Value;

const RUNTIME_VAR: &str = "TIXSCHEMA_NODE";

const REQUIRED_PACKAGES: &[&str] = &["zod"];

const DRIVER: &str = r#"
const nothing = {};

async function main() {
  const input = JSON.parse(INPUT);
  const dispatch = createLibraryServiceMcpDispatcher(nothing);
  const over = createLibraryServiceMcpHttpDispatcher(nothing, { allowedOrigins: [] }, async () => ({ ctx: {} }));
  const rows = [];
  for (const row of input.rows) {
    const reply = await dispatch(row.text, () => ({}), async () => {}, new LibraryServiceMcpInFlight());
    const response = await respond(over, { method: "POST", path: "/mcp", headers: row.headers, body: new TextEncoder().encode(row.text) });
    rows.push({ stdio: reply ?? null, http: { body: new TextDecoder().decode(response.body), status: response.status } });
  }
  const held = await respond(over, { method: "POST", path: "/mcp", headers: input.bytes.headers, body: new Uint8Array(input.bytes.body) });
  console.log(JSON.stringify({ rows, bytes: { body: new TextDecoder().decode(held.body), status: held.status } }));
  process.stdout.write("", () => process.exit(0));
}
main().catch((error) => { console.error(error); process.exit(1); });
"#;

fn bundle() -> String {
    [
        "import { z, type ZodType, type $brand } from \"zod\";".to_owned(),
        BookRequest::ts_definition(),
        BookRequest::zod_schema(),
        BookInfo::ts_definition(),
        BookInfo::zod_schema(),
        BookError::ts_definition(),
        BookError::zod_schema(),
        LibraryServiceSchema::ts_definition(),
        LibraryServiceSchema::ts_service(),
        LibraryServiceSchema::ts_mcp_content(),
        LibraryServiceSchema::ts_mcp_service(),
        DepotServiceSchema::ts_definition(),
        DepotServiceSchema::ts_service(),
        DepotServiceSchema::ts_mcp_content(),
        DepotServiceSchema::ts_mcp_service(),
    ]
    .join("\n\n")
}

fn driven() -> Option<Value> {
    let Some(modules) = node_modules(REQUIRED_PACKAGES) else {
        stand_down_modules(
            REQUIRED_PACKAGES,
            "the emitted TypeScript MCP server over messages that are no request",
        );
        return None;
    };
    let literal = Value::String(input().to_string());
    let source = format!(
        "{}\n\n{}\nconst INPUT = {literal};\n{DRIVER}",
        bundle(),
        NODE_RESPOND
    );
    let wrote = ran_with_modules(
        "mcp-invalid",
        RUNTIME_VAR,
        "node",
        "mcp-invalid.mts",
        &source,
        &modules,
    )?;
    Some(serde_json::from_str(wrote.trim()).unwrap())
}

#[test]
fn the_typescript_server_refuses_a_message_that_is_no_request_as_the_rust_dispatcher_does() {
    let Some(report) = driven() else {
        return;
    };
    assert_matches(&report, &rust_report());
}
