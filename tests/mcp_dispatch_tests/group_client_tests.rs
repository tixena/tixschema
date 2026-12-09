//! The generated client against the grouped dispatcher: it calls a tool of a group that is off, and
//! writes no call to turn the group on.

use crate::groups::{Caller, Library, LookupReplyDraft, LookupRequest, LookupRequestDraft};
use crate::support::{Lines, block_on};
use crate::{lookup_client, lookup_mcp};
use core::future::Future;
use std::sync::Mutex;

/// What the client handed the seam: the method, the tool and the protocol version.
type Sent = (&'static str, Option<String>, &'static str);

/// Hands each message the client writes to the grouped dispatcher.
struct Dispatching<'caller> {
    caller: &'caller Caller,
    sent: Mutex<Vec<Sent>>,
}

impl lookup_client::Transport for Dispatching<'_> {
    fn send(
        &self,
        message: lookup_client::McpMessage,
    ) -> impl Future<Output = Result<String, String>> + Send {
        let text = message.text().to_owned();
        self.sent.lock().unwrap().push((
            message.method(),
            message.name().map(str::to_owned),
            message.protocol_version(),
        ));
        let caller = self.caller.clone();
        async move {
            let answered = lookup_mcp::answer(
                &text,
                &Library::default(),
                |_call| caller,
                &Lines::default(),
                &lookup_mcp::McpInFlight::default(),
            )
            .await;
            Ok(answered.unwrap())
        }
    }
}

#[test]
fn the_client_calls_a_tool_of_a_group_that_is_off_with_no_call_to_turn_it_on() {
    let caller = Caller::default();
    let client = lookup_client::LookupServiceClient::new(Dispatching {
        caller: &caller,
        sent: Mutex::default(),
    });
    let asked = || {
        LookupRequest::model_schema_wrap_unjudged(LookupRequestDraft {
            id: "doc-1".to_owned(),
        })
    };
    assert_eq!(
        block_on(client.lookup(asked())),
        Ok(LookupReplyDraft { version: 7 }.into())
    );
    assert_eq!(
        block_on(client.get_version(asked())),
        Ok(LookupReplyDraft { version: 7 }.into())
    );
    assert_eq!(caller.store.calls(), ["seen", "seen"]);
    let sent = client.transport().sent.lock().unwrap().clone();
    assert_eq!(
        sent.iter()
            .map(|(method, name, _version)| (*method, name.as_deref()))
            .collect::<Vec<_>>(),
        [
            ("tools/call", Some("lookup-document")),
            ("tools/call", Some("get-version"))
        ]
    );
    assert!(sent.iter().all(|(_, _, version)| *version == "2026-07-28"));
}
