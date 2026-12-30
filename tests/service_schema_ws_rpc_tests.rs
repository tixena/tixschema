//! `answer`, the `ws_rpc` dispatcher's one per-frame call, driven against a real expansion: every
//! frame kind the wire carries, each answered as the reply table specifies. And the generated
//! client, driven over `FrameSession` polled by hand and over `FrameWriter` for a one-way push.
//!
//! Gated on the `serde` feature, which `#[service_schema]` requires: a build without it is
//! refused at the declaration, so a harness declaring a service would not compile at all.

extern crate alloc;

#[cfg(test)]
#[macro_use]
#[path = "service_schema_ws_rpc_tests/tests.rs"]
mod tests;

#[cfg(test)]
#[macro_use]
#[path = "service_schema_ws_rpc_tests/frame_tests.rs"]
mod frame_tests;

#[cfg(test)]
#[path = "service_schema_ws_rpc_tests/shelf_transport.rs"]
mod shelf_transport;

#[cfg(test)]
#[path = "service_schema_ws_rpc_tests/ws_transport.rs"]
mod ws_transport;

#[cfg(test)]
#[path = "service_schema_ws_rpc_tests/ws_client.rs"]
mod ws_client;

#[cfg(test)]
#[path = "service_schema_ws_rpc_tests/events_client.rs"]
mod events_client;

#[cfg(test)]
use frame_tests::{ShelfDesk, shelf_desk_schema};
#[cfg(test)]
use tests::{DocumentSession, SessionEvents, document_session_schema, session_events_schema};
