//! How a frame is read: its labels out of the text, its payload out of the same text into the type
//! the operation declares, and the fault a `FrameReply` was settled with.

use crate::document_session_schema::{CallError, ServiceFaultKind as SessionFaultKind};
use crate::shelf_desk_schema::{ServiceFault, ServiceFaultKind};
use crate::shelf_transport;
use crate::tests::{WatchRequest, WatchRequestDraft};
use crate::ws_client::{self, DocumentSessionClient, FrameSession};
use crate::ws_transport;
use core::future::{Future, ready};
use core::pin::pin;
use core::task::{Context, Poll, Waker};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tixschema::{model_schema, service_schema};

const REQUEST: &str = r#"{"kind":"request","id":"1","service":"DocumentSession","operation":"watch","payload":{"document_id":"doc-1"}}"#;
const NOTIFY: &str = r#"{"kind":"notify","service":"DocumentSession","operation":"touch","payload":{"document_id":"doc-1"}}"#;
const REPLY: &str = r#"{"kind":"reply","id":"1","service":"DocumentSession","ok":true,"value":{"accepted":true},"headers":{"etag":"v1"}}"#;

/// One book, whose own keys are named like the labels of a frame.
#[model_schema()]
#[derive(Deserialize, Serialize)]
pub struct BookRequest {
    pub id: String,
    pub kind: String,
    pub page: u32,
    pub weights: Vec<f64>,
}

/// Why a book is not opened.
#[model_schema()]
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "kebab-case", tag = "errorCode")]
pub enum ShelfError {
    NoSuchPage,
}

/// The operations a frame's payload is read for.
#[service_schema(transports = ["ws_rpc"])]
pub trait ShelfDesk<Ctx> {
    async fn count_books(&self, ctx: &Ctx) -> Result<u32, ShelfError>;

    #[service_schema_op(one_way)]
    async fn dust(&self, ctx: &Ctx, label: String);

    async fn find_shelf(&self, ctx: &Ctx, label: Option<String>) -> Result<u32, ShelfError>;

    async fn open_book(&self, ctx: &Ctx, req: BookRequest) -> Result<String, ShelfError>;
}

/// A shelf with no label is shelf 1. Page 0 is not there, and page 13 brings the handler down.
struct Desk;

impl ShelfDesk<()> for Desk {
    fn count_books(&self, _ctx: &()) -> impl Future<Output = Result<u32, ShelfError>> {
        ready(Ok(3))
    }

    async fn dust(&self, _ctx: &(), label: String) {
        let _read = ready(label.is_empty()).await;
    }

    fn find_shelf(
        &self,
        _ctx: &(),
        label: Option<String>,
    ) -> impl Future<Output = Result<u32, ShelfError>> {
        ready(Ok(if label.is_none() { 1 } else { 2 }))
    }

    fn open_book(
        &self,
        _ctx: &(),
        req: BookRequest,
    ) -> impl Future<Output = Result<String, ShelfError>> {
        assert_ne!(req.page, 13, "the page is stuck");
        ready(if req.page == 0 {
            Err(ShelfError::NoSuchPage)
        } else {
            Ok(format!("{} {} {}", req.kind, req.id, req.page))
        })
    }
}

fn at_once<Answering>(answering: Answering) -> Answering::Output
where
    Answering: Future,
{
    let polled = pin!(answering).poll(&mut Context::from_waker(Waker::noop()));
    match polled {
        Poll::Ready(answered) => Some(answered),
        Poll::Pending => None,
    }
    .unwrap()
}

fn answer(text: &str) -> Option<Value> {
    at_once(shelf_transport::answer(text, &Desk, &()))
        .map(|reply| serde_json::from_str(&reply).unwrap())
}

/// The reply to a request of `operation` whose frame ends in `rest`, its comma included.
fn asked(operation: &str, rest: &str) -> Value {
    answer(&format!(
        r#"{{"kind":"request","id":"1","service":"ShelfDesk","operation":"{operation}"{rest}}}"#
    ))
    .unwrap()
}

/// The problems a `failed-validation` reply lists.
fn issues(reply: &Value) -> &Value {
    assert_eq!(reply["error"]["fault"]["kind"], "failed-validation");
    &reply["error"]["fault"]["issues"]
}

/// What a dispatcher decodes `text` to, in words: the kind of the frame and what it carries.
fn decoded(text: &str) -> Result<String, String> {
    ws_transport::Frame::decode(text).map(|frame| match frame {
        ws_transport::Frame::Request {
            id,
            service,
            message,
        } => format!("request {id} {service} {}", message.operation()),
        ws_transport::Frame::Notify { service, message } => {
            format!("notify {service} {}", message.operation())
        }
        ws_transport::Frame::Ping => "ping".to_owned(),
        ws_transport::Frame::Ignored => "ignored".to_owned(),
    })
}

/// What a client decodes `text` to, in words.
fn client_decoded(text: &str) -> Result<String, String> {
    ws_client::Frame::decode(text).map(|frame| match frame {
        ws_client::Frame::Reply {
            id,
            service,
            headers,
        } => format!("reply {id} {service} {headers:?}"),
        ws_client::Frame::Ping => "ping".to_owned(),
        ws_client::Frame::Pong => "pong".to_owned(),
        ws_client::Frame::Ignored => "ignored".to_owned(),
    })
}

#[test]
fn each_side_decodes_its_own_frames_and_ignores_the_others() {
    for (text, dispatcher, client) in [
        (REQUEST, "request 1 DocumentSession watch", "ignored"),
        (NOTIFY, "notify DocumentSession touch", "ignored"),
        (r#"{"kind":"ping"}"#, "ping", "ping"),
        (r#"{"kind":"pong"}"#, "ignored", "pong"),
        (
            REPLY,
            "ignored",
            r#"reply 1 DocumentSession [("etag", "\"v1\"")]"#,
        ),
    ] {
        assert_eq!(decoded(text).unwrap(), dispatcher, "{text}");
        assert_eq!(client_decoded(text).unwrap(), client, "{text}");
    }
}

#[test]
fn a_frame_neither_side_can_route_is_refused_saying_why() {
    for (text, said) in [
        (r#"{"id":"1"}"#, "frame carries no string `kind`"),
        (r#"{"kind":null}"#, "frame carries no string `kind`"),
        (r#"{"kind":"hum"}"#, "unknown frame kind `hum`"),
        (
            r#"{"kind":5}"#,
            "not a frame: invalid type: integer `5`, expected a string at line 1 column 9",
        ),
        (
            r#"{"kind":"ping","id":5}"#,
            "not a frame: invalid type: integer `5`, expected a string at line 1 column 21",
        ),
        (
            r#"{"kind":"ping","kind":"pong"}"#,
            "not a frame: duplicate field `kind` at line 1 column 21",
        ),
        (r#"["ping"]"#, "frame is not an object"),
        (r#""ping""#, "frame is not an object"),
        ("ping", "not JSON: expected value at line 1 column 1"),
        ("", "not JSON: EOF while parsing a value at line 1 column 0"),
        (
            r#"{"kind":"ping"} {}"#,
            "not JSON: trailing characters at line 1 column 17",
        ),
        (
            r#"{"kind":"ping","anything":[1e400]}"#,
            "not JSON: it holds a number beyond an `f64`, or half a surrogate pair",
        ),
        (
            r#"{"kind":"ping","anything":["\u00e9 \"1e400\"",-1.5E+3,"\ud800"]}"#,
            "not JSON: it holds a number beyond an `f64`, or half a surrogate pair",
        ),
    ] {
        assert_eq!(decoded(text).unwrap_err(), said, "{text}");
        assert_eq!(client_decoded(text).unwrap_err(), said, "{text}");
    }
}

#[test]
fn a_request_or_a_reply_with_no_label_it_needs_is_refused() {
    assert_eq!(
        decoded(r#"{"kind":"request","service":"DocumentSession","operation":"watch"}"#),
        Err("frame carries no string `id`".to_owned())
    );
    assert_eq!(
        decoded(r#"{"kind":"notify","service":"DocumentSession"}"#),
        Err("frame carries no string `operation`".to_owned())
    );
    assert_eq!(
        client_decoded(r#"{"kind":"reply","id":"1","ok":true}"#),
        Err("frame carries no string `service`".to_owned())
    );
}

#[test]
fn the_labels_are_read_wherever_they_stand_and_never_out_of_the_payload() {
    let reply = answer(
        r#"{"payload":{"id":"b-7","kind":"atlas","page":2,"weights":[]},"operation":"open-book","service":"ShelfDesk","id":"9","kind":"request"}"#,
    )
    .unwrap();
    assert_eq!(
        reply,
        json!({
            "id": "9",
            "kind": "reply",
            "ok": true,
            "service": "ShelfDesk",
            "value": "atlas b-7 2",
        })
    );
}

#[test]
fn a_refused_payload_names_its_field_from_the_message_down() {
    let reply = asked(
        "open-book",
        r#","payload":{"id":"b","kind":"k","page":"two","weights":[]}"#,
    );
    assert_eq!(
        *issues(&reply),
        json!([{ "detail": "invalid type: string \"two\", expected u32", "field": "page" }])
    );
    let deeper = asked(
        "open-book",
        r#","payload":{"id":"b","kind":"k","page":2,"weights":[1.5,"x"]}"#,
    );
    assert_eq!(
        *issues(&deeper),
        json!([{ "detail": "invalid type: string \"x\", expected f64", "field": "weights.1" }])
    );
    let missing = asked(
        "open-book",
        r#","payload":{"id":"b","kind":"k","weights":[]}"#,
    );
    assert_eq!(
        *issues(&missing),
        json!([{ "detail": "missing field `page`", "field": "page" }])
    );
    let whole = asked("open-book", r#","payload":7"#);
    assert_eq!(
        *issues(&whole),
        json!([{ "detail": "invalid type: integer `7`, expected struct BookRequest" }])
    );
}

#[test]
fn a_frame_with_no_payload_reads_as_one_whose_payload_is_null() {
    for rest in ["", r#","payload":null"#] {
        assert_eq!(asked("find-shelf", rest)["value"], 1_i32);
        assert_eq!(
            *issues(&asked("count-books", rest)),
            json!([{ "detail": "invalid type: null, expected an empty object for `CountBooksRequest`" }])
        );
        assert_eq!(
            *issues(&asked("open-book", rest)),
            json!([{ "detail": "invalid type: null, expected struct BookRequest" }])
        );
    }
    assert_eq!(asked("count-books", r#","payload":{}"#)["value"], 3_i32);
}

#[test]
fn a_frame_that_holds_a_number_beyond_an_f64_is_dropped() {
    assert_eq!(
        answer(
            r#"{"kind":"request","id":"1","service":"ShelfDesk","operation":"open-book","payload":{"id":"b","kind":"k","page":2,"weights":[1e400]}}"#
        ),
        None
    );
    assert_eq!(
        answer(
            r#"{"kind":"request","id":"1","service":"ShelfDesk","operation":"count-books","payload":{},"note":1e400}"#
        ),
        None
    );
}

fn session() -> FrameSession {
    FrameSession::new(|_text| ready(Ok(())))
}

fn watching() -> WatchRequest {
    WatchRequestDraft {
        document_id: "doc-1".to_owned(),
    }
    .into()
}

#[test]
fn a_reply_the_client_cannot_route_leaves_the_call_waiting() {
    let session = session();
    let client = DocumentSessionClient::new(session.clone());
    let mut call = pin!(client.watch(watching()));
    let mut waiting = Context::from_waker(Waker::noop());
    assert!(call.as_mut().poll(&mut waiting).is_pending());
    for dropped in [
        r#"{"kind":"reply","id":"1","service":"DocumentSession","ok":true,"value":{"accepted":true,"score":1e400}}"#,
        r#"{"kind":"reply","id":1,"service":"DocumentSession","ok":true,"value":{"accepted":true}}"#,
        r#"{"kind":"reply","id":"1","id":"1","service":"DocumentSession","ok":true,"value":{"accepted":true}}"#,
        r#"{"kind":"reply","id":"2","service":"DocumentSession","ok":true,"value":{"accepted":true}}"#,
    ] {
        at_once(session.deliver(dropped));
        assert!(call.as_mut().poll(&mut waiting).is_pending(), "{dropped}");
    }
    at_once(session.deliver(
        r#"{"value":{"accepted":true},"ok":true,"service":"DocumentSession","id":"1","kind":"reply"}"#,
    ));
    assert!(at_once(call).unwrap().accepted);
}

#[test]
fn a_fault_in_a_reply_reaches_the_caller_as_the_fault_it_is() {
    let session = session();
    let client = DocumentSessionClient::new(session.clone());
    let mut call = pin!(client.watch(watching()));
    let mut waiting = Context::from_waker(Waker::noop());
    assert!(call.as_mut().poll(&mut waiting).is_pending());
    at_once(session.deliver(
        r#"{"kind":"reply","id":"1","service":"DocumentSession","ok":false,"error":{"isServiceFault":true,"fault":{"kind":"unknown-operation","operation":"watch"}}}"#,
    ));
    let answered = at_once(call);
    assert!(
        matches!(&answered, Err(CallError::Fault(fault)) if fault.kind() == SessionFaultKind::UnknownOperation),
        "{answered:?}"
    );
}

#[test]
fn a_request_and_a_notify_frame_hold_the_labels_the_message_and_the_headers() {
    let request = ws_client::request_frame(
        "7",
        "read-range",
        &"doc-1",
        vec![("range".to_owned(), r#""bytes=0-10""#.to_owned())],
    )
    .unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&request).unwrap(),
        json!({
            "headers": { "range": "bytes=0-10" },
            "id": "7",
            "kind": "request",
            "operation": "read-range",
            "payload": "doc-1",
            "service": "DocumentSession",
        })
    );
    let notify =
        ws_client::notify_frame("touch", &json!({ "document_id": "doc-1" }), Vec::new()).unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&notify).unwrap(),
        json!({
            "kind": "notify",
            "operation": "touch",
            "payload": { "document_id": "doc-1" },
            "service": "DocumentSession",
        })
    );
}

#[test]
fn an_f32_crosses_in_its_own_digits() {
    let request = ws_client::request_frame("1", "watch", &0.1_f32, Vec::new()).unwrap();
    assert!(request.contains(r#""payload":0.1,"#), "{request}");
}

/// The fault a request was answered with, beside the frame it was answered in.
fn settled(operation: &str, payload: &str) -> (Option<ServiceFault>, Value) {
    let text = format!(
        r#"{{"kind":"request","id":"1","service":"ShelfDesk","operation":"{operation}","payload":{payload}}}"#
    );
    let message = match shelf_transport::Frame::decode(&text) {
        Ok(shelf_transport::Frame::Request {
            id,
            service,
            message,
        }) => (id == "1" && service == shelf_transport::SERVICE).then_some(message),
        Ok(_) | Err(_) => None,
    }
    .unwrap();
    assert_eq!(message.frame(), text.as_bytes());
    let asked = shelf_transport::FrameReply::new("1");
    at_once(shelf_transport::dispatch(&Desk, &(), &message, &asked));
    let fault = asked.faulted();
    let reply = asked.into_text();

    let unasked = shelf_transport::FrameReply::new("1");
    at_once(shelf_transport::dispatch(&Desk, &(), &message, &unasked));
    assert_eq!(
        reply,
        unasked.into_text(),
        "asking for the fault changes no reply"
    );
    (fault, serde_json::from_str(&reply).unwrap())
}

#[test]
fn a_reply_says_which_fault_it_was_settled_with() {
    for (operation, payload, kind) in [
        (
            "open-book",
            r#"{"id":5,"kind":"k","page":2,"weights":[]}"#,
            ServiceFaultKind::FailedValidation,
        ),
        ("burn-book", "null", ServiceFaultKind::UnknownOperation),
        (
            "open-book",
            r#"{"id":"b","kind":"k","page":13,"weights":[]}"#,
            ServiceFaultKind::HandlerPanic,
        ),
    ] {
        let (fault, reply) = settled(operation, payload);
        let told = fault.unwrap();
        assert_eq!(told.kind(), kind);
        assert_eq!(told.operation(), operation);
        assert_eq!(reply["ok"], false);
        assert_eq!(reply["error"]["isServiceFault"], true);
        assert_eq!(
            reply["error"]["fault"],
            serde_json::to_value(&told).unwrap()
        );
    }
}

#[test]
fn a_reply_that_is_no_fault_says_so() {
    for (operation, payload, ok) in [
        (
            "open-book",
            r#"{"id":"b","kind":"k","page":2,"weights":[]}"#,
            true,
        ),
        (
            "open-book",
            r#"{"id":"b","kind":"k","page":0,"weights":[]}"#,
            false,
        ),
        ("dust", r#""north""#, true),
    ] {
        let (fault, reply) = settled(operation, payload);
        assert!(fault.is_none(), "{operation} {payload}");
        assert_eq!(reply["ok"], ok);
    }
}
