//! The text a tool's answer is written as, held to its bytes, and what the client reads out of
//! each answer a server can write.

use crate::http_tests::headers_for;
use crate::support::{Lines, block_on, call, id, through};
use crate::tests::Archive;
use crate::{DocumentServiceSchema, document_mcp};
use core::fmt::Debug;
use core::future::{Future, ready};
use serde_json::{Value, json};
use specimen_desk::client::{McpMessage, SpecimenDeskClient, Transport};
use specimen_desk::specimen_desk_schema::CallError;
use specimen_desk::{Collection, SpecimenDeskSchema, SpecimenError, SpecimenLookup};
use specimen_desk::{SpecimenLookupDraft, dispatcher as specimen_mcp};

/// Two services behind one endpoint, each expanded in a crate of its own.
const SHARED: document_mcp::McpEndpoint = document_mcp::McpEndpoint::new(
    &[
        SpecimenDeskSchema::MCP_NAMES,
        DocumentServiceSchema::MCP_NAMES,
    ],
    &[specimen_mcp::catalog, document_mcp::catalog],
);

/// What `amber` measures: the keys in order, an `f32` as the `f64` it widens to except as a key,
/// and `null` for each number JSON has no text for.
const AMBER: &str = r#"{"counted":{"-3":true,"10":false,"9":true},"density":0.1,"graded":{"0.1":1,"2.5":7},"label":"}],\"{[ \\\" /\t","layers":[[3,1],[],[2]],"weight":0.10000000149011612,"weights":{"":[null,null],"a \"quoted\" {key}, [too]: \\ \n":[],"under":[16777216.0,1.0000000116860974e-7]}}"#;

/// The server the service answers for alone.
const ALONE: &str = r#"{"name":"SpecimenDesk","version":"0.0.0"}"#;

/// The declared error of a specimen out on loan.
const ON_LOAN: &str =
    r#"{"after":0.10000000149011612,"borrower":"the \"north\" museum","errorCode":"on-loan"}"#;

/// A value the client reads, and what it reads it as.
const MEASURED: &str = r#"{"counted":{"-3":true},"density":0.5,"graded":{"0.1":1},"label":"amber","layers":[[1]],"weight":0.10000000149011612,"weights":{"scale":[1.5]}}"#;
const READ: &str = r#"Measurements { weight: 0.1, density: 0.5, weights: {"scale": [1.5]}, layers: [[1]], graded: {Grade(0.1): 1}, counted: {-3: true}, label: "amber", also: None }"#;

/// The answers a client is handed, and what `measure`, `revise` and `remark` each read out of it.
/// `<measured>` stands for `MEASURED` and `<read>` for `READ`.
const READS: [(&str, [&str; 3]); 30] = [
    (
        r#"{"result":{"structuredContent":<measured>}}"#,
        [
            "<read>",
            "undeserializable payload: invalid type: null, expected struct Measurements",
            "undeserializable payload: invalid type: map, expected a string",
        ],
    ),
    (
        r#"{"result":{"structuredContent":{"value":<measured>,"x-signed-by":"ana","etag":0.1}}}"#,
        [
            "undeserializable payload: 'value': unknown field `value`, expected one of `weight`, `density`, `weights`, `layers`, `graded`, `counted`, `label`, `also`",
            r#"(<read>, Some("ana"), 0.1)"#,
            "undeserializable payload: invalid type: map, expected a string",
        ],
    ),
    (
        r#"{"result":{"structuredContent":{"value":<measured>,"etag":0.1}}}"#,
        [
            "undeserializable payload: 'value': unknown field `value`, expected one of `weight`, `density`, `weights`, `layers`, `graded`, `counted`, `label`, `also`",
            "(<read>, None, 0.1)",
            "undeserializable payload: invalid type: map, expected a string",
        ],
    ),
    (
        r#"{"result":{"structuredContent":{"value":<measured>}}}"#,
        [
            "undeserializable payload: 'value': unknown field `value`, expected one of `weight`, `density`, `weights`, `layers`, `graded`, `counted`, `label`, `also`",
            "undeserializable payload: invalid type: null, expected f32",
            "undeserializable payload: invalid type: map, expected a string",
        ],
    ),
    (
        r#"{"result":{"structuredContent":"chipped"}}"#,
        [
            r#"undeserializable payload: invalid type: string "chipped", expected struct Measurements"#,
            "undeserializable payload: the answer holds no object",
            r#"Some("chipped")"#,
        ],
    ),
    (
        r#"{"result":5}"#,
        [
            "undeserializable payload: invalid type: null, expected struct Measurements",
            "undeserializable payload: the answer holds no object",
            "None",
        ],
    ),
    (
        r#"{"result":null}"#,
        [
            "undeserializable payload: invalid type: null, expected struct Measurements",
            "undeserializable payload: the answer holds no object",
            "None",
        ],
    ),
    (
        r#"{"result":{}}"#,
        [
            "undeserializable payload: invalid type: null, expected struct Measurements",
            "undeserializable payload: the answer holds no object",
            "None",
        ],
    ),
    (
        r#"{"result":{"structuredContent":5}}"#,
        [
            "undeserializable payload: invalid type: integer `5`, expected struct Measurements",
            "undeserializable payload: the answer holds no object",
            "undeserializable payload: invalid type: integer `5`, expected a string",
        ],
    ),
    (
        r#"{"result":{"structuredContent":null}}"#,
        [
            "undeserializable payload: invalid type: null, expected struct Measurements",
            "undeserializable payload: the answer holds no object",
            "None",
        ],
    ),
    (
        "no answer",
        ["undeserializable payload: expected ident at line 1 column 2"; 3],
    ),
    (
        r#"[{"result":{}}]"#,
        ["undeserializable payload: the answer holds neither a result nor an error"; 3],
    ),
    (
        "{}",
        ["undeserializable payload: the answer holds neither a result nor an error"; 3],
    ),
    (
        r#"{"error":{"code":-32602,"message":"Unknown tool: measure"}}"#,
        ["transport failure: -32602: Unknown tool: measure"; 3],
    ),
    (
        r#"{"error":{"code":-32603,"message":"m","data":{"isServiceFault":true,"fault":{"kind":"handler-panic","operation":"measure","detail":"it broke"}}}}"#,
        ["handler panic: it broke"; 3],
    ),
    (
        r#"{"error":null,"result":{"structuredContent":"chipped"}}"#,
        ["transport failure: null: "; 3],
    ),
    (
        r#"{"result":{"isError":true,"content":[{"type":"text","text":"{\"errorCode\":\"on-loan\",\"borrower\":\"ana\",\"after\":0.5}"}]}}"#,
        [r#"declared OnLoan { borrower: "ana", after: 0.5 }"#; 3],
    ),
    (
        r#"{"result":{"isError":true,"content":[{"type":"text","text":"{\"isServiceFault\":true,\"fault\":{\"kind\":\"unknown-operation\",\"operation\":\"measure\"}}"}]}}"#,
        ["unknown operation: the service answers to no operation by that name"; 3],
    ),
    (
        r#"{"result":{"isError":true,"content":[]}}"#,
        ["undeserializable payload: the error holds no text"; 3],
    ),
    (
        r#"{"result":{"structuredContent":{"counted":{"-3":true},"density":0.5,"graded":{"0.1":1},"label":"amber","layers":[[1]],"weight":0.10000000149011612,"weights":{"scale":[1.5,"x"]}}}}"#,
        [
            r#"undeserializable payload: 'weights.scale.1': invalid type: string "x", expected f32"#,
            "undeserializable payload: invalid type: null, expected struct Measurements",
            "undeserializable payload: invalid type: map, expected a string",
        ],
    ),
    (
        r#"{"result":{"structuredContent":{"counted":{"-3":true},"density":0.5,"graded":{"0.1":1},"layers":[[1]],"weight":0.10000000149011612,"weights":{"scale":[1.5]}}}}"#,
        [
            "undeserializable payload: missing field `label`",
            "undeserializable payload: invalid type: null, expected struct Measurements",
            "undeserializable payload: invalid type: map, expected a string",
        ],
    ),
    (
        r#"{"result":{"structuredContent":{"value":{"counted":{"-3":true},"density":0.5,"graded":{"0.1":1},"label":"amber","layers":[[1],[true]],"weight":0.10000000149011612,"weights":{"scale":[1.5]}},"etag":0.1}}}"#,
        [
            "undeserializable payload: 'value': unknown field `value`, expected one of `weight`, `density`, `weights`, `layers`, `graded`, `counted`, `label`, `also`",
            "undeserializable payload: 'layers.1.0': invalid type: boolean `true`, expected u32",
            "undeserializable payload: invalid type: map, expected a string",
        ],
    ),
    (
        r#"{"result":{"structuredContent":{"value":<measured>,"etag":"x"}}}"#,
        [
            "undeserializable payload: 'value': unknown field `value`, expected one of `weight`, `density`, `weights`, `layers`, `graded`, `counted`, `label`, `also`",
            r#"undeserializable payload: invalid type: string "x", expected f32"#,
            "undeserializable payload: invalid type: map, expected a string",
        ],
    ),
    (
        r#"{"result":{"structuredContent":"chipped"}} more"#,
        ["undeserializable payload: trailing characters at line 1 column 44"; 3],
    ),
    (
        r#"{"result":{"structuredContent":"chipped","ttlMs":1e400}}"#,
        ["undeserializable payload: number out of range at line 1 column 54"; 3],
    ),
    (
        r#"{"result":{"structuredContent":"chipped","content":[{"text":"\ud800"}]}}"#,
        ["undeserializable payload: unexpected end of hex escape at line 1 column 68"; 3],
    ),
    (
        r#"{"result":{"structuredContent":"cracked","structuredContent":"chipped"}}"#,
        [
            r#"undeserializable payload: invalid type: string "chipped", expected struct Measurements"#,
            "undeserializable payload: the answer holds no object",
            r#"Some("chipped")"#,
        ],
    ),
    (
        r#"{"result":{"structuredContent":"chipped","isError":true,"isError":false}}"#,
        [
            r#"undeserializable payload: invalid type: string "chipped", expected struct Measurements"#,
            "undeserializable payload: the answer holds no object",
            r#"Some("chipped")"#,
        ],
    ),
    (
        r#"{"result":{"structuredContent":5,"structuredContent":"chipped"}}"#,
        [
            r#"undeserializable payload: invalid type: string "chipped", expected struct Measurements"#,
            "undeserializable payload: the answer holds no object",
            r#"Some("chipped")"#,
        ],
    ),
    (
        r#"{"result":{"structuredContent":{"counted":{"-3":true},"density":0.5,"graded":{"0.1":1},"label":"jet","label":"amber","layers":[[1]],"weight":0.10000000149011612,"weights":{"scale":[1.5]}}}}"#,
        [
            "<read>",
            "undeserializable payload: invalid type: null, expected struct Measurements",
            "undeserializable payload: invalid type: map, expected a string",
        ],
    ),
];

/// Answers the same text to every message.
struct Canned(String);

impl Transport for Canned {
    fn send(&self, _message: McpMessage) -> impl Future<Output = Result<String, String>> + Send {
        ready(Ok(self.0.clone()))
    }
}

/// Hands each message to the dispatcher of the same service.
struct Dispatching;

impl Transport for Dispatching {
    fn send(&self, message: McpMessage) -> impl Future<Output = Result<String, String>> + Send {
        ready(Ok(answered(message.text())))
    }
}

/// The answer of `SpecimenDesk` alone to the message `text`.
fn answered(text: &str) -> String {
    block_on(specimen_mcp::answer(
        text,
        &Collection,
        |_call| (),
        &Lines::default(),
        &specimen_mcp::McpInFlight::default(),
    ))
    .unwrap()
}

fn asked(tool: &str, specimen: &str) -> Value {
    call(&id(1), tool, &json!({ "specimen": specimen }))
}

/// The whole text of a success whose value is written `structured`, from the server `named`.
fn success(named: &str, structured: &str) -> String {
    let text = Value::String(structured.to_owned());
    format!(
        r#"{{"id":1,"jsonrpc":"2.0","result":{{"_meta":{{"io.modelcontextprotocol/serverInfo":{named}}},"content":[{{"text":{text},"type":"text"}}],"isError":false,"resultType":"complete","structuredContent":{structured}}}}}"#
    )
}

/// What `signed` measures, every weight of it a number JSON writes.
fn signed_value() -> String {
    AMBER.replace("[null,null]", "[0.10000000149011612]")
}

fn lookup(specimen: &str) -> SpecimenLookup {
    SpecimenLookupDraft {
        specimen: specimen.to_owned(),
    }
    .into()
}

/// A read answer in words: the value, the declared error, or the kind and the words of the fault.
fn in_words<Read>(read: Result<Read, CallError<SpecimenError>>) -> String
where
    Read: Debug,
{
    match read {
        Ok(value) => format!("{value:?}"),
        Err(CallError::Operation(declared)) => format!("declared {declared:?}"),
        Err(CallError::Fault(fault)) => {
            format!("{}: {}", fault.kind(), fault.detail().unwrap_or_default())
        }
    }
}

#[test]
fn a_success_is_written_with_its_keys_in_order_and_its_numbers_as_a_value_holds_them() {
    for (tool, specimen, structured) in [
        ("measure", "amber", AMBER.to_owned()),
        (
            "revise",
            "amber",
            format!(r#"{{"etag":0.10000000149011612,"value":{AMBER}}}"#),
        ),
        (
            "revise",
            "signed",
            format!(
                r#"{{"etag":0.10000000149011612,"value":{},"x-signed-by":"ana"}}"#,
                signed_value()
            ),
        ),
        ("name-specimen", "amber", r#""the \"amber\"""#.to_owned()),
        (
            "name-specimen",
            "\u{e9}\u{1f600}",
            "\"the \\\"\u{e9}\u{1f600}\\\"\"".to_owned(),
        ),
        ("remark", "signed", r#""chipped""#.to_owned()),
        ("remark", "amber", "null".to_owned()),
    ] {
        assert_eq!(
            answered(&asked(tool, specimen).to_string()),
            success(ALONE, &structured),
            "{tool} {specimen}"
        );
    }
}

#[test]
fn a_declared_error_is_written_with_its_keys_in_order() {
    let text = Value::String(ON_LOAN.to_owned());
    for tool in ["measure", "revise"] {
        assert_eq!(
            answered(&asked(tool, "lent").to_string()),
            format!(
                r#"{{"id":1,"jsonrpc":"2.0","result":{{"_meta":{{"io.modelcontextprotocol/serverInfo":{ALONE}}},"content":[{{"text":{text},"type":"text"}}],"isError":true,"resultType":"complete"}}}}"#
            )
        );
    }
}

#[test]
fn a_value_serde_cannot_write_and_an_unknown_tool_answer_the_json_rpc_error() {
    assert_eq!(
        answered(&asked("measure", "burnt").to_string()),
        r#"{"error":{"code":-32603,"data":{"fault":{"detail":"the answer would not serialize: float key must be finite (got NaN or +/-inf)","kind":"handler-panic","operation":"measure"},"isServiceFault":true},"message":"measure: the answer would not serialize: float key must be finite (got NaN or +/-inf)"},"id":1,"jsonrpc":"2.0"}"#
    );
    assert_eq!(
        answered(&asked("burn", "amber").to_string()),
        r#"{"error":{"code":-32602,"data":{"fault":{"detail":"the service answers to no operation by that name","kind":"unknown-operation","operation":"burn"},"isServiceFault":true},"message":"Unknown tool: burn"},"id":1,"jsonrpc":"2.0"}"#
    );
}

/// The endpoint is the other service's expansion, which writes what this one's `route` answered.
#[test]
fn a_service_routed_by_another_expansion_answers_the_same_text() {
    let reply = block_on(document_mcp::serve(
        &asked("measure", "amber").to_string(),
        "Shared",
        None,
        &SHARED,
        |_call| (),
        document_mcp::McpHost::new(&document_mcp::McpInFlight::default(), &Lines::default()),
        &|ctx: &(), part, method: &str, params: &Value| {
            Box::pin(async move {
                match part {
                    0 => specimen_mcp::route(method, params, &Collection, ctx).await,
                    1 => document_mcp::route(method, params, &Archive::default(), ctx).await,
                    _ => None,
                }
            })
        },
    ))
    .unwrap();
    assert_eq!(
        reply,
        success(
            &format!(
                r#"{{"name":"Shared","version":"{}"}}"#,
                env!("CARGO_PKG_VERSION")
            ),
            AMBER
        )
    );
}

#[test]
fn a_success_crosses_http_as_the_same_text_with_a_progress_token_and_without() {
    for progress_token in [None, Some("measure-1")] {
        let mut message = asked("measure", "amber");
        if let Some(token) = progress_token {
            message["params"]["_meta"]["progressToken"] = json!(token);
        }
        let response = through(|stream| {
            block_on(specimen_mcp::answer_http(
                &specimen_mcp::McpHttpRequest::new(
                    "POST".to_owned(),
                    "/mcp".to_owned(),
                    headers_for(&message),
                    message.to_string().into_bytes(),
                ),
                &specimen_mcp::McpHttpSettings::new(&[], None),
                stream,
                &Collection,
                async |_request, _call| Ok(specimen_mcp::McpAdmitted::new(())),
            ))
        });
        let body = str::from_utf8(response.body()).unwrap();
        assert!(body.contains(&success(ALONE, AMBER)), "{body}");
    }
}

#[test]
fn a_client_reads_back_what_the_dispatcher_wrote() {
    let client = SpecimenDeskClient::new(Dispatching);
    let held = block_on(client.measure(lookup("signed"))).unwrap();
    assert_eq!(held.label, "}],\"{[ \\\" /\t");
    let (again, signed, etag) = block_on(client.revise(lookup("signed"))).unwrap();
    assert_eq!(again.layers, held.layers);
    assert_eq!(
        (signed.as_deref(), etag.to_bits()),
        (Some("ana"), 0.1_f32.to_bits())
    );
    assert_eq!(
        in_words(block_on(client.revise(lookup("lent")))),
        r#"declared OnLoan { borrower: "the \"north\" museum", after: 0.1 }"#
    );
}

#[test]
fn a_client_reads_the_value_the_declared_error_or_the_fault_an_answer_holds() {
    for (answer, [measure, revise, remark]) in READS {
        let client = SpecimenDeskClient::new(Canned(answer.replace("<measured>", MEASURED)));
        for (read, told) in [
            (in_words(block_on(client.measure(lookup("amber")))), measure),
            (in_words(block_on(client.revise(lookup("amber")))), revise),
            (in_words(block_on(client.remark(lookup("amber")))), remark),
        ] {
            assert_eq!(read, told.replace("<read>", READ), "{answer}");
        }
    }
}
