//! The emitted TypeScript `mcp` servers of `TorqueService` and `BayService` run by node, each handed
//! the skill source every server is handed: they answer the bytes the Rust dispatchers answer to
//! every row, for every account.

use super::mcp_library_rows::assert_answers;
use super::mcp_library_service::{BookError, BookInfo, BookRequest};
use super::mcp_source_rows::{
    ACCOUNTS, BAY_ANSWERS, TORQUE_ANSWERS, assert_http, bay_http, http_requests, rows, torque_http,
};
use super::runtime::{compiled_with_modules, node_modules, ran_with_modules, stand_down_modules};
use super::{BayServiceSchema, TorqueServiceSchema};
use crate::mcp_streams::NODE_RESPOND;
use serde_json::{Value, json};

const RUNTIME_VAR: &str = "TIXSCHEMA_NODE";
const COMPILER_VAR: &str = "TIXSCHEMA_TSC";
const REQUIRED_PACKAGES: &[&str] = &["zod"];

const DRIVER: &str = r##"
const torque = "How to check the torque of a wheel nut. Use it before a car leaves the lift.";
const listedFor = (account) => {
  if (account === "ana" || account === "unreadable") {
    return { ok: true, value: [
      { name: "torque-check", description: torque, files: ["references/values.md", "chart.png"] },
      { name: "Bad_Name", description: "Breaks the rule of a name.", files: [] },
      { name: "mcp-tool-groups", description: "Takes the name of the skill of the groups.", files: [] },
      { name: "escapes", description: "Names a file outside its root.", files: ["../torque-check/SKILL.md"] },
      { name: "alignment", description: "How to align the wheels.", files: [] },
    ] };
  }
  if (account === "bob") return { ok: true, value: [] };
  return { ok: false };
};
const readFor = (account, name, path) => {
  if (account === "unreadable") return { ok: false };
  if (name === "torque-check" && path === "SKILL.md") {
    return { ok: true, value: { text: "# Torque check\n\n1. Set the wrench to the value in references/values.md.\n2. Tighten in a star pattern.\n" } };
  }
  if (name === "torque-check" && path === "references/values.md") return { ok: true, value: { text: "110 Nm\n" } };
  if (name === "torque-check" && path === "chart.png") {
    return { ok: true, value: { bytes: new Uint8Array([137, 80, 78, 71]), contentType: "image/png" } };
  }
  if (name === "alignment" && path === "SKILL.md") return { ok: true, value: { text: "# Alignment\n\nSet the toe to zero.\n" } };
  return { ok: true, value: null };
};
const skills = {
  listed: async (ctx) => listedFor(ctx),
  read: async (ctx, name, path) => readFor(ctx, name, path),
};
const groups = { enabled: async () => ({ ok: true, value: [] }), set: async () => ({ ok: false }) };
const notFound = { ok: false, error: { errorCode: "not-found" } };
const manual = async (ctx, req) => (req.book_id === "manual-1" ? { ok: true, value: { pages: 9 } } : notFound);

async function main() {
  const input = JSON.parse(INPUT);
  const writer = async () => {};
  const torqueServer = createTorqueServiceMcpDispatcher({ getManual: manual });
  const bayServer = createBayServiceMcpDispatcher({ getLift: manual });
  const report = { torque: [], bay: [], torqueHttp: [], bayHttp: [] };
  for (const account of input.accounts) {
    const torqueAnswers = [];
    const bayAnswers = [];
    for (const text of input.requests) {
      torqueAnswers.push((await torqueServer(text, () => account, writer, new TorqueServiceMcpInFlight(), skills)) ?? null);
      bayAnswers.push((await bayServer(text, () => account, writer, new BayServiceMcpInFlight(), groups, skills)) ?? null);
    }
    report.torque.push(torqueAnswers);
    report.bay.push(bayAnswers);
  }
  const admit = async () => ({ ctx: "ana" });
  const torqueHttp = createTorqueServiceMcpHttpDispatcher({ getManual: manual }, { allowedOrigins: [] }, admit, skills);
  const bayHttp = createBayServiceMcpHttpDispatcher({ getLift: manual }, { allowedOrigins: [] }, admit, groups, skills);
  const posted = async (dispatch) => {
    const answered = [];
    for (const [headers, body] of input.http) {
      const response = await respond(dispatch, { method: "POST", path: "/mcp", headers, body: new TextEncoder().encode(body) });
      answered.push([response.status, new TextDecoder().decode(response.body)]);
    }
    return answered;
  };
  report.torqueHttp = await posted(torqueHttp);
  report.bayHttp = await posted(bayHttp);
  console.log(JSON.stringify(report));
  process.stdout.write("", () => process.exit(0));
}
main().catch((error) => { console.error(error); process.exit(1); });
"##;

fn bundle() -> String {
    [
        "import { z, type ZodType, type $brand } from \"zod\";".to_owned(),
        BookRequest::ts_definition(),
        BookRequest::zod_schema(),
        BookInfo::ts_definition(),
        BookInfo::zod_schema(),
        BookError::ts_definition(),
        BookError::zod_schema(),
        TorqueServiceSchema::ts_definition(),
        TorqueServiceSchema::ts_service(),
        TorqueServiceSchema::ts_mcp_service(),
        BayServiceSchema::ts_definition(),
        BayServiceSchema::ts_service(),
        BayServiceSchema::ts_mcp_service(),
    ]
    .join("\n\n")
}

/// The report of the one node run; `None` where no node toolchain was reachable.
fn driven() -> Option<Value> {
    let Some(modules) = node_modules(REQUIRED_PACKAGES) else {
        stand_down_modules(
            REQUIRED_PACKAGES,
            "the emitted TypeScript MCP servers with a skill source",
        );
        return None;
    };
    let requests: Vec<String> = rows().into_iter().map(|row| row.text).collect();
    let input = json!({ "accounts": ACCOUNTS, "requests": requests, "http": http_requests() });
    let literal = Value::String(input.to_string());
    let source = format!(
        "{}\n\n{NODE_RESPOND}\nconst INPUT = {literal};\n{DRIVER}",
        bundle()
    );
    let wrote = ran_with_modules(
        "mcp-skill-source",
        RUNTIME_VAR,
        "node",
        "mcp-skill-source.mts",
        &source,
        &modules,
    )?;
    Some(serde_json::from_str(wrote.trim()).unwrap())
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
fn the_typescript_servers_answer_the_bytes_the_rust_dispatchers_answer_for_every_account() {
    let Some(report) = driven() else {
        return;
    };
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

#[test]
fn the_typescript_servers_answer_over_http_as_the_rust_dispatchers_do() {
    let Some(report) = driven() else {
        return;
    };
    assert_http("torque", torque_http, &posted(&report["torqueHttp"]));
    assert_http("bay", bay_http, &posted(&report["bayHttp"]));
}

#[test]
fn the_skill_source_text_type_checks_under_strict() {
    let Some(modules) = node_modules(REQUIRED_PACKAGES) else {
        stand_down_modules(
            REQUIRED_PACKAGES,
            "the type-check of the emitted MCP text with a skill source",
        );
        return;
    };
    let Some((succeeded, said)) = compiled_with_modules(
        "mcp-skill-source-types",
        COMPILER_VAR,
        &[("bundle.ts", &bundle())],
        &modules,
    ) else {
        return;
    };
    assert!(succeeded, "the emitted text does not type-check:\n{said}");
}
