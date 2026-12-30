//! Two services declared through the macro, one transport serving both, and the call error a
//! client hands back.

use crate::{amqp_transport, billing_amqp_transport};
use core::future::{Future, ready};
use core::pin::pin;
use core::task::{Context as PollContext, Poll, Waker};
use serde::{Deserialize, Serialize};
use std::sync::Mutex;
use tixschema::service_schema;

/// The message of the purge operation.
#[derive(Deserialize, Serialize)]
pub struct PurgeRequest {
    pub customer_id: String,
}

/// The error the sweep service declares.
#[derive(Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case", tag = "errorCode")]
pub enum SweepError {
    DbError,
}

/// What a sweep answers with.
#[derive(Deserialize, Serialize)]
pub struct SweepReport {
    pub swept: u32,
}

/// The implementation these tests call: it records what it purged and answers a fixed sweep count.
pub struct ProbeBackEnd {
    purged: Mutex<Vec<String>>,
    swept: u32,
}

/// A transport that writes down what it was asked to do instead of publishing it.
pub struct ProbeTransport {
    settled: Mutex<Vec<String>>,
}

#[service_schema(transports = ["amqp_rpc"])]
pub trait SweepService<Ctx> {
    #[service_schema_op(one_way)]
    async fn purge(&self, ctx: &Ctx, req: PurgeRequest);

    async fn sweep(&self, ctx: &Ctx) -> Result<SweepReport, SweepError>;
}

#[service_schema(transports = ["amqp_rpc"])]
pub trait BillingService<Ctx> {
    async fn count(&self, ctx: &Ctx) -> Result<SweepReport, SweepError>;
}

impl SweepService<String> for ProbeBackEnd {
    async fn purge(&self, ctx: &String, req: PurgeRequest) {
        let _read = ready(ctx.len()).await;
        self.purged.lock().unwrap().push(req.customer_id);
    }

    async fn sweep(&self, ctx: &String) -> Result<SweepReport, SweepError> {
        let named = ready(ctx.is_empty()).await;
        if named {
            Err(SweepError::DbError)
        } else {
            Ok(SweepReport { swept: self.swept })
        }
    }
}

impl BillingService<String> for ProbeBackEnd {
    async fn count(&self, ctx: &String) -> Result<SweepReport, SweepError> {
        SweepService::sweep(self, ctx).await
    }
}

// One transport, two services, two unrelated reply handles: the handle travels with each service's
// own dispatcher, so serving both means implementing both.
impl amqp_transport::Reply for ProbeTransport {
    async fn fault(&self, fault: sweep_service_schema::ServiceFault) {
        self.record(fault.to_string());
    }

    async fn send<T, E>(&self, outcome: Result<T, E>, _headers: Vec<(String, String)>)
    where
        T: Serialize + Send,
        E: Serialize + Send,
    {
        self.record(match outcome {
            Ok(value) => format!("Ok {}", serde_json::to_string(&value).unwrap()),
            Err(declared) => format!("Err {}", serde_json::to_string(&declared).unwrap()),
        });
    }
}

impl billing_amqp_transport::Reply for ProbeTransport {
    async fn fault(&self, fault: billing_service_schema::ServiceFault) {
        self.record(fault.to_string());
    }

    async fn send<T, E>(&self, outcome: Result<T, E>, _headers: Vec<(String, String)>)
    where
        T: Serialize + Send,
        E: Serialize + Send,
    {
        let value = billing_service_schema::Answered::answering(outcome);
        self.record(serde_json::to_string(&value).unwrap());
    }
}

impl ProbeBackEnd {
    fn new(swept: u32) -> Self {
        Self {
            purged: Mutex::new(Vec::new()),
            swept,
        }
    }

    fn purged(&self) -> Vec<String> {
        self.purged.lock().unwrap().clone()
    }
}

impl ProbeTransport {
    fn new() -> Self {
        Self {
            settled: Mutex::new(Vec::new()),
        }
    }

    fn record(&self, what: String) {
        self.settled.lock().unwrap().push(what);
    }

    fn settled(&self) -> Vec<String> {
        self.settled.lock().unwrap().clone()
    }
}

/// The probe never suspends, so one poll answers it; `None` says an assumption about the bodies
/// above stopped holding rather than that the runtime is missing.
fn poll_once<Answered>(answering: Answered) -> Option<Answered::Output>
where
    Answered: Future,
{
    let mut pinned = pin!(answering);
    let mut polling = PollContext::from_waker(Waker::noop());
    match pinned.as_mut().poll(&mut polling) {
        Poll::Ready(answer) => Some(answer),
        Poll::Pending => None,
    }
}

#[test]
fn a_one_way_operation_runs_and_leaves_the_handle_it_was_given_untouched() {
    let service = ProbeBackEnd::new(12);
    let transport = ProbeTransport::new();
    let ctx = "probe".to_owned();
    poll_once(amqp_transport::dispatch(
        &service,
        &ctx,
        &amqp_transport::IncomingMessage::new(
            "purge".to_owned(),
            br#"{"customer_id":"acme"}"#.to_vec(),
            Vec::new(),
        ),
        &transport,
    ))
    .unwrap();
    assert_eq!(
        service.purged(),
        vec!["acme".to_owned()],
        "the implementation is the whole of what a one-way arm reaches"
    );
    assert!(
        transport.settled().is_empty(),
        "a one-way operation answers nothing, so the handle it was given is never touched at \
         all; acknowledgement is the transport adapter's, after `dispatch` returns. Got: {:?}",
        transport.settled()
    );
}

#[test]
fn a_reply_is_handed_the_outcome_and_the_transport_serializes_it() {
    use amqp_transport::Reply as _;

    let service = ProbeBackEnd::new(12);
    let transport = ProbeTransport::new();
    let ctx = "probe".to_owned();
    let answered = poll_once(service.sweep(&ctx)).unwrap();
    poll_once(transport.send(answered, Vec::new())).unwrap();
    assert_eq!(
        transport.settled(),
        vec![r#"Ok {"swept":12}"#.to_owned()],
        "the encoding sits behind the trait, so `send` takes the outcome rather than a buffer"
    );
}

/// A context `sweep` refuses is empty, and any other is answered.
#[test]
fn dispatch_hands_a_reply_the_success_as_ok_and_the_declared_error_as_err() {
    let service = ProbeBackEnd::new(12);
    let transport = ProbeTransport::new();
    for ctx in ["probe".to_owned(), String::new()] {
        poll_once(amqp_transport::dispatch(
            &service,
            &ctx,
            &amqp_transport::IncomingMessage::new("sweep".to_owned(), b"{}".to_vec(), Vec::new()),
            &transport,
        ))
        .unwrap();
    }
    assert_eq!(
        transport.settled(),
        vec![
            r#"Ok {"swept":12}"#.to_owned(),
            r#"Err {"errorCode":"db-error"}"#.to_owned()
        ],
    );
}

#[test]
fn one_transport_serves_two_services_through_two_reply_handles() {
    let service = ProbeBackEnd::new(12);
    let transport = ProbeTransport::new();
    let ctx = "probe".to_owned();
    let counted = poll_once(service.count(&ctx)).unwrap();
    poll_once(billing_amqp_transport::Reply::send(
        &transport,
        counted,
        Vec::new(),
    ))
    .unwrap();
    poll_once(amqp_transport::Reply::send(
        &transport,
        Ok::<_, SweepError>(SweepReport { swept: 7 }),
        Vec::new(),
    ))
    .unwrap();
    assert_eq!(
        transport.settled(),
        vec![
            r#"{"ok":true,"value":{"swept":12}}"#.to_owned(),
            r#"Ok {"swept":7}"#.to_owned()
        ],
        "each service's dispatcher declares its own `Reply`, so nothing is shared between the two"
    );
}

#[test]
fn a_second_service_s_dispatcher_stands_beside_the_first_in_one_crate() {
    let service = ProbeBackEnd::new(12);
    let transport = ProbeTransport::new();
    let ctx = "probe".to_owned();
    poll_once(billing_amqp_transport::dispatch(
        &service,
        &ctx,
        &billing_amqp_transport::IncomingMessage::new(
            "count".to_owned(),
            b"{}".to_vec(),
            Vec::new(),
        ),
        &transport,
    ))
    .unwrap();
    assert_eq!(
        transport.settled(),
        vec![r#"{"ok":true,"value":{"swept":12}}"#.to_owned()],
        "the second placement is its own set of items, and answers through the handle it declared \
         itself"
    );
}

/// The call site the design writes out: three outcomes matched at two levels, the declared error
/// and the defect reaching separate arms.
fn acted_on(answered: Result<SweepReport, sweep_service_schema::CallError<SweepError>>) -> String {
    match answered {
        Ok(report) => format!("rendered {}", report.swept),
        Err(sweep_service_schema::CallError::Operation(SweepError::DbError)) => {
            "retried later".to_owned()
        }
        Err(sweep_service_schema::CallError::Fault(defect)) => format!("paged a human: {defect}"),
    }
}

#[test]
fn a_call_error_carries_the_error_the_operation_declared() {
    assert_eq!(
        acted_on(Err(sweep_service_schema::CallError::Operation(
            SweepError::DbError,
        ))),
        "retried later",
        "the declared arm carries the operation's own error, and the caller acts on it"
    );
    assert_eq!(
        acted_on(Ok(SweepReport { swept: 3 })),
        "rendered 3",
        "and the success arm is untouched by the failure arm gaining a second shape"
    );
}

#[test]
fn every_kind_of_fault_is_built_through_its_own_constructor_from_outside_the_module() {
    use sweep_service_schema::{ServiceFault, ServiceFaultIssue, ServiceFaultKind};

    let issues = vec![
        ServiceFaultIssue::new(Some("customer_id"), "is empty"),
        ServiceFaultIssue::new(None, "a sweep names a customer"),
    ];
    let refused = ServiceFault::failed_validation("sweep", issues.clone());
    assert_eq!(refused.kind(), ServiceFaultKind::FailedValidation);
    assert_eq!(refused.operation(), "sweep");
    assert_eq!(refused.field(), None, "each problem names its own field");
    assert_eq!(refused.detail(), None, "each problem says its own words");
    assert_eq!(refused.issues(), issues.as_slice());

    let unread = ServiceFault::undeserializable_payload("sweep", "expected value at line 1");
    assert_eq!(unread.kind(), ServiceFaultKind::UndeserializablePayload);
    assert_eq!(unread.operation(), "sweep");
    assert_eq!(unread.field(), None, "nothing was read far enough to name");
    assert_eq!(unread.detail(), Some("expected value at line 1"));
    assert_eq!(unread.issues(), []);

    let panicked = ServiceFault::handler_panic("purge", "index out of bounds");
    assert_eq!(panicked.kind(), ServiceFaultKind::HandlerPanic);
    assert_eq!(panicked.operation(), "purge");
    assert_eq!(panicked.field(), None);
    assert_eq!(panicked.detail(), Some("index out of bounds"));

    let uncarried = ServiceFault::transport_failure("sweep", "the connection went away");
    assert_eq!(uncarried.kind(), ServiceFaultKind::TransportFailure);
    assert_eq!(uncarried.operation(), "sweep");
    assert_eq!(uncarried.field(), None);
    assert_eq!(uncarried.detail(), Some("the connection went away"));

    let unrecognised = ServiceFault::unknown_operation("rebuild");
    assert_eq!(unrecognised.kind(), ServiceFaultKind::UnknownOperation);
    assert_eq!(unrecognised.operation(), "rebuild");
    assert_eq!(unrecognised.field(), None);
    assert_eq!(
        unrecognised.detail(),
        Some("the service answers to no operation by that name"),
        "the one constructor that writes its own detail, the name being all it was given"
    );
}

#[test]
fn a_fault_built_outside_the_module_settles_through_the_reply_handle_a_transport_implements() {
    use amqp_transport::Reply as _;

    let transport = ProbeTransport::new();
    poll_once(
        transport.fault(sweep_service_schema::ServiceFault::unknown_operation(
            "rebuild",
        )),
    )
    .unwrap();
    assert_eq!(
        transport.settled(),
        vec![
            "unknown operation in operation `rebuild`: the service answers to no operation by \
             that name"
                .to_owned()
        ],
        "a hand-written dispatcher builds the fault and hands it to the same handle the generated \
         one does"
    );
}
