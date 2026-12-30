//! The most memory that a generated transport takes to carry one large message, as a multiple of
//! the size of its text. A test binary of its own: the allocator that counts is the whole binary's.

#[cfg(test)]
mod counted {
    use core::alloc::{GlobalAlloc, Layout};
    use core::cell::Cell;
    use std::alloc::System;

    #[global_allocator]
    static HEAP: Counted = Counted;

    thread_local! {
        static LIVE: Cell<usize> = const { Cell::new(0) };
        static PEAK: Cell<usize> = const { Cell::new(0) };
    }

    /// The system's allocator, with a count of the bytes that each thread holds.
    pub struct Counted;

    // SAFETY: every call goes to `System` unchanged, and the counters allocate nothing.
    unsafe impl GlobalAlloc for Counted {
        unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
            let held = LIVE.get().saturating_add(layout.size());
            LIVE.set(held);
            PEAK.set(PEAK.get().max(held));
            // SAFETY: the caller's own promise about `layout`, passed on.
            unsafe { System.alloc(layout) }
        }

        unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
            LIVE.set(LIVE.get().saturating_sub(layout.size()));
            // SAFETY: the caller's own promise about `ptr` and `layout`, passed on.
            unsafe { System.dealloc(ptr, layout) }
        }
    }

    /// What `run` makes, and the most bytes it held at once beyond what was held before it.
    pub fn peak_of<Made, Run>(run: Run) -> (Made, usize)
    where
        Run: FnOnce() -> Made,
    {
        let before = LIVE.get();
        PEAK.set(before);
        let made = run();
        (made, PEAK.get().saturating_sub(before))
    }
}

#[cfg(test)]
mod tests {
    use core::future::{Future, ready};
    use core::pin::pin;
    use core::task::{Context, Poll, Waker};
    use std::sync::Mutex;

    use large_rows::{Page, PageDraft, RowDesk, RowError, Rows};
    use large_rows::{amqp_server, mcp_client, mcp_server, ws_client, ws_server};

    use crate::counted::peak_of;

    const MESSAGE: usize = 1024 * 1024;

    struct Desk(Mutex<Option<Rows>>);

    impl RowDesk<()> for Desk {
        fn list_rows(
            &self,
            _ctx: &(),
            _req: Page,
        ) -> impl Future<Output = Result<Rows, RowError>> + Send {
            ready(self.0.lock().unwrap().take().ok_or(RowError::NotFound))
        }

        fn store_rows(
            &self,
            _ctx: &(),
            req: Rows,
        ) -> impl Future<Output = Result<Page, RowError>> + Send {
            ready(Ok(page(&req.rows.len().to_string())))
        }
    }

    /// Where a stdio host writes, for a handler that reports nothing.
    struct Nowhere;

    impl mcp_server::McpEventWriter for Nowhere {
        fn write(
            &self,
            _message: String,
        ) -> impl Future<Output = Result<(), mcp_server::McpClientGone>> + Send {
            ready(Ok(()))
        }
    }

    /// Hands over one answer it holds already.
    struct Held(Mutex<Option<String>>);

    impl mcp_client::Transport for Held {
        fn send(
            &self,
            _message: mcp_client::McpMessage,
        ) -> impl Future<Output = Result<String, String>> + Send {
            ready(
                self.0
                    .lock()
                    .unwrap()
                    .take()
                    .ok_or_else(|| "no answer is left".to_owned()),
            )
        }
    }

    fn page(named: &str) -> Page {
        PageDraft {
            page: named.to_owned(),
        }
        .into()
    }

    /// The text of one message of about `MESSAGE` bytes.
    fn text() -> String {
        let row = r#"{"readings":[{"name":"name","value":"1"}]}"#;
        let rows = vec![row; MESSAGE / (row.len() + 1)].join(",");
        format!(r#"{{"rows":[{rows}]}}"#)
    }

    fn rows() -> Rows {
        serde_json::from_str(&text()).unwrap()
    }

    /// What `answering` answers at its first poll, or `None` where it waits.
    fn at_once<Answering>(answering: Answering) -> Option<Answering::Output>
    where
        Answering: Future,
    {
        match pin!(answering).poll(&mut Context::from_waker(Waker::noop())) {
            Poll::Ready(answered) => Some(answered),
            Poll::Pending => None,
        }
    }

    #[track_caller]
    fn assert_within(times: usize, peak: usize) {
        assert!(
            peak <= MESSAGE * times,
            "one message of {MESSAGE} bytes took {peak} bytes, over {times} times its size"
        );
    }

    #[test]
    fn a_ws_service_sends_a_large_answer_within_4_times_its_size() {
        let desk = Desk(Mutex::new(Some(rows())));
        let asked = r#"{"kind":"request","id":"1","service":"RowDesk","operation":"list-rows","payload":{"page":"1"}}"#;
        let (answered, peak) = peak_of(|| at_once(ws_server::answer(asked, &desk, &())));
        assert!(answered.flatten().unwrap().contains(r#""ok":true"#));
        assert_within(4, peak);
    }

    #[test]
    fn a_ws_service_reads_a_large_request_within_10_times_its_size() {
        let desk = Desk(Mutex::new(None));
        let asked = format!(
            r#"{{"kind":"request","id":"1","service":"RowDesk","operation":"store-rows","payload":{}}}"#,
            text()
        );
        let (answered, peak) = peak_of(|| at_once(ws_server::answer(&asked, &desk, &())));
        assert!(answered.flatten().unwrap().contains(r#""ok":true"#));
        assert_within(10, peak);
    }

    #[test]
    fn a_ws_client_writes_a_large_request_within_4_times_its_size() {
        let sent = rows();
        let (asked, peak) =
            peak_of(|| ws_client::request_frame("1", "store-rows", &sent, Vec::new()).unwrap());
        assert!(asked.contains(r#""operation":"store-rows""#));
        assert_within(4, peak);
    }

    #[test]
    fn a_ws_client_reads_a_large_answer_within_10_times_its_size() {
        let answer = format!(
            r#"{{"kind":"reply","id":"1","service":"RowDesk","ok":true,"value":{}}}"#,
            text()
        );
        let session = ws_client::FrameSession::new(|_frame: String| ready(Ok(())));
        let caller = ws_client::RowDeskClient::new(session.clone());
        let mut asking = Box::pin(caller.list_rows(page("1")));
        let mut waiting = Context::from_waker(Waker::noop());
        assert!(asking.as_mut().poll(&mut waiting).is_pending());
        let (listed, peak) = peak_of(|| {
            at_once(session.deliver(&answer)).unwrap();
            asking.as_mut().poll(&mut waiting)
        });
        assert!(matches!(listed, Poll::Ready(Ok(_))));
        assert_within(10, peak);
    }

    #[test]
    fn an_amqp_service_sends_a_large_answer_within_10_times_its_size_with_the_answer() {
        let message = text();
        let ((kind, body), peak) = peak_of(|| {
            let answer: Result<Rows, RowError> = Ok(serde_json::from_str(&message).unwrap());
            amqp_server::reply(&answer).unwrap()
        });
        assert_eq!((kind, body.len()), ("response", message.len()));
        assert_within(10, peak);
    }

    #[test]
    fn an_mcp_service_answers_a_large_value_within_4_times_its_size() {
        let desk = Desk(Mutex::new(Some(rows())));
        let asked = r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"list-rows","arguments":{"page":"1"},"_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28","io.modelcontextprotocol/clientCapabilities":{}}}}"#;
        let in_flight = mcp_server::McpInFlight::default();
        let (answered, peak) = peak_of(|| {
            at_once(mcp_server::answer(
                asked,
                &desk,
                |_call| (),
                &Nowhere,
                &in_flight,
            ))
        });
        assert!(
            answered
                .flatten()
                .unwrap()
                .contains(r#""structuredContent":{"rows":["#)
        );
        assert_within(4, peak);
    }

    #[test]
    fn an_mcp_client_reads_a_large_answer_within_10_times_its_size() {
        let answer = format!(r#"{{"result":{{"structuredContent":{}}}}}"#, text());
        let caller = mcp_client::RowDeskClient::new(Held(Mutex::new(Some(answer))));
        let (listed, peak) = peak_of(|| at_once(caller.list_rows(page("1"))));
        assert!(matches!(listed, Some(Ok(_))));
        assert_within(10, peak);
    }
}
