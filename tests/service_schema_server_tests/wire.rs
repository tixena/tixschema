//! What the server macro puts on the queue: the `type` property and the body of every reply, and
//! the headers beside them. The answers are `serde_json::json!` literals, since the framing takes
//! any type serde writes.

#[cfg(test)]
mod tests {
    use lapin::types::{AMQPValue, FieldTable, LongString, ShortString};
    use serde::ser::Error as _;
    use serde::{Serialize, Serializer};
    use serde_json::{Value, json};

    use crate::amqp_server::{fault_reply, outgoing_headers, reply};
    use crate::ping_service_schema::{ServiceFault, ServiceFaultIssue};

    /// A value serde refuses to write.
    struct Unwritable;

    impl Serialize for Unwritable {
        fn serialize<S>(&self, _serializer: S) -> Result<S::Ok, S::Error>
        where
            S: Serializer,
        {
            Err(S::Error::custom("this value is not written"))
        }
    }

    fn succeeded<T>(value: T) -> (&'static str, String)
    where
        T: Serialize,
    {
        let (kind, body) = reply(&Ok::<T, Value>(value)).unwrap();
        (kind, String::from_utf8(body).unwrap())
    }

    fn failed<E>(declared: E) -> (&'static str, String)
    where
        E: Serialize,
    {
        let (kind, body) = reply(&Err::<Value, E>(declared)).unwrap();
        (kind, String::from_utf8(body).unwrap())
    }

    #[test]
    fn a_success_crosses_as_the_value_alone() {
        assert_eq!(
            succeeded(json!({ "invoiceId": "64de3d95ff45b119e5b53ad1" })),
            (
                "response",
                r#"{"invoiceId":"64de3d95ff45b119e5b53ad1"}"#.to_owned()
            ),
        );
        assert_eq!(succeeded("paid"), ("response", r#""paid""#.to_owned()));
    }

    #[test]
    fn a_value_crosses_with_every_field_the_caller_reads() {
        let value = json!({
            "type": "response",
            "customerId": "acme",
            "openInvoices": [{
                "invoiceId": "64de3d95ff45b119e5b53ad1",
                "isPostPaid": false,
                "priority": 0_i32,
                "remainingInvoices": 4_250_i32,
            }],
        });
        assert_eq!(succeeded(&value), ("response", value.to_string()));
    }

    #[test]
    fn a_unit_success_crosses_as_null() {
        assert_eq!(succeeded(()), ("response", "null".to_owned()));
    }

    #[test]
    fn a_declared_error_crosses_with_every_field_it_carries() {
        let declared = json!({
            "errorCode": "resource-not-found",
            "errorMessage": "no guide is served at \"guide://data-dictionary\"",
            "uri": "guide://data-dictionary",
        });
        assert_eq!(failed(&declared), ("error", declared.to_string()));
    }

    #[test]
    fn a_declared_error_crosses_with_nothing_added() {
        for declared in [
            json!({ "errorCode": "not-found" }),
            json!({ "errorMessage": "Forbidden" }),
        ] {
            assert_eq!(failed(&declared), ("error", declared.to_string()));
        }
    }

    #[test]
    fn a_declared_error_that_is_not_an_object_crosses_as_it_was_written() {
        assert_eq!(failed("Missing"), ("error", r#""Missing""#.to_owned()));
        assert_eq!(failed(()), ("error", "null".to_owned()));
    }

    #[test]
    fn a_declared_error_tagged_type_keeps_its_own_tag() {
        let declared = json!({ "type": "quota-exceeded", "limit": 3_i32 });
        assert_eq!(failed(&declared), ("error", declared.to_string()));
    }

    #[test]
    fn an_answer_serde_cannot_write_is_no_reply() {
        let refused = reply(&Ok::<_, Value>(vec![Unwritable])).unwrap_err();
        assert_eq!(refused.to_string(), "this value is not written");
    }

    #[test]
    fn a_fault_crosses_as_the_fault_alone() {
        let fault = ServiceFault::failed_validation(
            "billing-generation-request",
            vec![ServiceFaultIssue::new(
                Some("invoiceCount"),
                "expected number, received string",
            )],
        );
        let (kind, body) = fault_reply(&fault).unwrap();
        assert_eq!(kind, "fault");
        assert_eq!(
            serde_json::from_slice::<Value>(&body).unwrap(),
            json!({
                "issues": [{
                    "detail": "expected number, received string",
                    "field": "invoiceCount",
                }],
                "kind": "failed-validation",
                "operation": "billing-generation-request",
            }),
        );
    }

    #[test]
    fn a_fault_is_never_mistaken_for_an_error_the_operation_declared() {
        let (kind, _) =
            fault_reply(&ServiceFault::unknown_operation("void-generation-invoice")).unwrap();
        assert_eq!(kind, "fault");
    }

    fn table(entries: Vec<(&str, AMQPValue)>) -> FieldTable {
        let mut table = FieldTable::default();
        for (name, value) in entries {
            table.insert(ShortString::from(name), value);
        }
        table
    }

    fn text(value: &str) -> AMQPValue {
        AMQPValue::LongString(LongString::from(value))
    }

    #[test]
    fn a_success_carries_no_is_error_header() {
        assert_eq!(outgoing_headers(false, Vec::new()), FieldTable::default());
    }

    #[test]
    fn a_declared_error_and_a_fault_carry_the_is_error_header_as_a_boolean() {
        assert_eq!(
            outgoing_headers(true, Vec::new()),
            table(vec![("is_error", AMQPValue::Boolean(true))]),
        );
    }

    #[test]
    fn a_declared_header_out_still_arrives_as_text_beside_is_error_on_an_error() {
        assert_eq!(
            outgoing_headers(true, vec![("etag".to_owned(), "\"v1\"".to_owned())]),
            table(vec![
                ("etag", text("\"v1\"")),
                ("is_error", AMQPValue::Boolean(true)),
            ]),
        );
    }

    #[test]
    fn a_declared_header_out_is_alone_on_a_success() {
        assert_eq!(
            outgoing_headers(false, vec![("etag".to_owned(), "\"v1\"".to_owned())]),
            table(vec![("etag", text("\"v1\""))]),
        );
    }
}
