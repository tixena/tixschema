//! The messages that are no JSON-RPC request, as the TypeScript, Dart and Kotlin `mcp` servers are
//! held to them: each is handed to every server over stdio and over HTTP, and each answers what the
//! Rust dispatcher of `LibraryService` answers, byte for byte, save the text of a language's own
//! JSON parser.

use super::mcp_library_dispatcher::McpHttpRequest;
use super::mcp_listen_rows::{
    ListenRow, asked, headers_of, plain_http, plain_http_request, plain_stdio,
};
use serde_json::{Value, json};

/// A body that is no UTF-8 text.
pub const NOT_UTF_8: [u8; 2] = [0xff, 0xfe];

/// One text every server is handed, and whether the message of its answer is a parser's.
pub struct Invalid {
    pub name: &'static str,
    pub parser_says: bool,
    pub text: String,
}

fn row(name: &'static str, text: &str) -> Invalid {
    Invalid {
        name,
        parser_says: false,
        text: text.to_owned(),
    }
}

/// The five texts the task names, then the orders and the notifications the checks must keep.
pub fn invalids() -> Vec<Invalid> {
    vec![
        row("a list", "[1, 2]"),
        row("no jsonrpc", r#"{"id":1,"method":"tools/list"}"#),
        row("no method", r#"{"jsonrpc":"2.0","id":1}"#),
        row(
            "an id that is a boolean",
            r#"{"jsonrpc":"2.0","id":true,"method":"tools/list"}"#,
        ),
        Invalid {
            name: "text that is no JSON",
            parser_says: true,
            text: "not a request".to_owned(),
        },
        row("a number", "7"),
        row("a null", "null"),
        row(
            "a jsonrpc that is a number",
            r#"{"jsonrpc":2,"id":1,"method":"tools/list"}"#,
        ),
        row(
            "a jsonrpc of another version",
            r#"{"jsonrpc":"1.0","id":1,"method":"tools/list"}"#,
        ),
        row(
            "a method that is no string",
            r#"{"jsonrpc":"2.0","id":1,"method":7}"#,
        ),
        row(
            "an id that is null",
            r#"{"jsonrpc":"2.0","id":null,"method":"tools/list"}"#,
        ),
        row(
            "an id that is an object",
            r#"{"jsonrpc":"2.0","id":{},"method":"tools/list"}"#,
        ),
        row("no jsonrpc and a bad id", r#"{"id":true}"#),
        row("no method and a bad id", r#"{"jsonrpc":"2.0","id":true}"#),
        row(
            "a notification of another version",
            r#"{"jsonrpc":"1.0","method":"notifications/initialized"}"#,
        ),
        row("a notification with no method", r#"{"jsonrpc":"2.0"}"#),
        row(
            "a notification with a method that is no string",
            r#"{"jsonrpc":"2.0","method":7}"#,
        ),
        row(
            "a notification",
            r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
        ),
        row(
            "a request of the server",
            &asked("tools/list", &json!({})).to_string(),
        ),
    ]
}

fn http_row(text: &str) -> ListenRow {
    ListenRow {
        body: text.to_owned(),
        headers: headers_of("tools/list"),
        method: "POST",
        path: "/mcp",
    }
}

/// What the Rust side hands each language's program.
pub fn input() -> Value {
    json!({
        "rows": invalids().iter().map(|held| {
            let http = http_row(&held.text);
            json!({
                "name": held.name,
                "text": held.text,
                "headers": http.headers.iter().map(|(name, value)| json!([name, value])).collect::<Vec<_>>(),
            })
        }).collect::<Vec<_>>(),
        "bytes": {
            "body": NOT_UTF_8,
            "headers": headers_of("tools/list").iter().map(|(name, value)| json!([name, value])).collect::<Vec<_>>(),
        },
    })
}

/// What the Rust dispatcher answers to each text, and to the bytes, in the shape each language's
/// program reports.
pub fn rust_report() -> Value {
    let rows: Vec<Value> = invalids()
        .iter()
        .map(|held| {
            let http = plain_http(&http_row(&held.text));
            json!({
                "http": { "body": http["body"], "status": http["status"] },
                "stdio": plain_stdio(&held.text),
            })
        })
        .collect();
    let bytes = plain_http_request(&McpHttpRequest::new(
        "POST".to_owned(),
        "/mcp".to_owned(),
        headers_of("tools/list"),
        NOT_UTF_8.to_vec(),
    ));
    json!({ "bytes": { "body": bytes["body"], "status": bytes["status"] }, "rows": rows })
}

/// The code of a refusal, whether it carries no `id`, and whether its message has the prefix.
fn refusal(answer: &Value) -> (Value, bool, bool) {
    let parsed: Value =
        serde_json::from_str(answer.as_str().unwrap_or("null")).unwrap_or(Value::Null);
    (
        parsed["error"]["code"].clone(),
        parsed.get("id").is_none(),
        parsed["error"]["message"]
            .as_str()
            .is_some_and(|said| said.starts_with("Invalid request: ")),
    )
}

/// Holds `report` to what `rust` answers: the bytes of every answer, save the message of a
/// parser's, which is held to its code, to carrying no `id` and to its prefix. Every text that
/// differs is named.
pub fn assert_matches(report: &Value, rust: &Value) {
    let reported = report["rows"].as_array().unwrap();
    let expected = rust["rows"].as_array().unwrap();
    let held = invalids();
    assert_eq!(reported.len(), held.len(), "{report:#}");
    let mut differing = Vec::new();
    for ((answered, wanted), invalid) in reported.iter().zip(expected).zip(&held) {
        let name = invalid.name;
        let same = if invalid.parser_says {
            let refused = (json!(-32_600_i32), true, true);
            answered["http"]["status"] == wanted["http"]["status"]
                && refusal(&answered["stdio"]) == refused
                && refusal(&answered["http"]["body"]) == refused
        } else {
            answered == wanted
        };
        if !same {
            differing.push(format!("{name}: {answered} against {wanted}"));
        }
    }
    if report["bytes"] != rust["bytes"] {
        differing.push(format!(
            "a body that is not UTF-8: {} against {}",
            report["bytes"], rust["bytes"]
        ));
    }
    assert!(differing.is_empty(), "{}", differing.join("\n"));
}

#[test]
fn the_rust_dispatcher_refuses_a_message_that_is_no_request_with_the_detail_of_the_refusal() {
    let report = rust_report()["rows"].clone();
    let refused = |detail: &str| {
        json!({
            "error": { "code": -32_600_i32, "message": format!("Invalid request: {detail}") },
            "jsonrpc": "2.0",
        })
        .to_string()
    };
    let answers = report.as_array().unwrap();
    let stdio = |at: usize| answers[at]["stdio"].as_str().unwrap().to_owned();
    assert_eq!(stdio(0), refused("not a JSON object"));
    assert_eq!(stdio(1), refused("`jsonrpc` is not \"2.0\""));
    assert_eq!(stdio(2), refused("no `method`"));
    assert_eq!(stdio(3), refused("`id` is neither a string nor a number"));
    assert!(stdio(4).contains("\"code\":-32600"), "{}", stdio(4));
    assert!(stdio(4).contains("Invalid request: "), "{}", stdio(4));
    for (at, answer) in answers.iter().take(4).enumerate() {
        assert_eq!(answer["http"]["status"], 400_i32, "{}", invalids()[at].name);
        assert_eq!(answer["http"]["body"].as_str().unwrap(), stdio(at));
    }
}

#[test]
fn the_rust_dispatcher_answers_a_notification_only_where_it_is_no_request() {
    let report = rust_report()["rows"].clone();
    let answers = report.as_array().unwrap();
    let named = |name: &str| {
        let at = invalids()
            .iter()
            .position(|held| held.name == name)
            .unwrap();
        &answers[at]
    };
    assert!(named("a notification")["stdio"].is_null());
    assert_eq!(named("a notification")["http"]["status"], 202_i32);
    for refused in [
        "a notification of another version",
        "a notification with no method",
        "a notification with a method that is no string",
    ] {
        assert!(named(refused)["stdio"].is_string(), "{refused}");
        assert_eq!(named(refused)["http"]["status"], 400_i32, "{refused}");
    }
}

#[test]
fn the_rust_dispatcher_refuses_a_body_that_is_no_utf_8_text() {
    let report = rust_report();
    assert_eq!(report["bytes"]["status"], 400_i32);
    assert_eq!(
        report["bytes"]["body"],
        r#"{"error":{"code":-32600,"message":"Invalid request: the body is not UTF-8 text"},"jsonrpc":"2.0"}"#
    );
}
