//! A service whose messages hold many small rows, with its `amqp_rpc`, `mcp` and `ws_rpc`
//! transports placed, for the test binary that counts the memory a large message takes.

#![cfg(feature = "service")]
#![deny(warnings)]

use serde::{Deserialize, Serialize};
use tixschema::{model_schema, service_schema};

/// One value of a row.
#[model_schema(enable = ["jsonschema"])]
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Reading {
    /// The name of the value.
    pub name: String,
    /// The value, as text.
    pub value: String,
}

/// One row, small and repeated many times.
#[model_schema(enable = ["jsonschema"])]
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Row {
    /// The values of the row.
    pub readings: Vec<Reading>,
}

/// The rows of one message.
#[model_schema(enable = ["jsonschema"])]
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Rows {
    /// The rows, in order.
    pub rows: Vec<Row>,
}

/// The page that a call is about.
#[model_schema(enable = ["jsonschema"])]
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Page {
    /// The number of the page, as text.
    pub page: String,
}

/// Why there are no rows.
#[model_schema(enable = ["jsonschema"])]
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(tag = "errorCode", rename_all = "kebab-case")]
pub enum RowError {
    /// The desk holds no rows.
    NotFound,
}

/// Answers and takes many rows at once.
#[service_schema(transports = ["amqp_rpc", "mcp", "ws_rpc"])]
pub trait RowDesk<Ctx> {
    /// Answers the rows of a page.
    async fn list_rows(&self, ctx: &Ctx, req: Page) -> Result<Rows, RowError>;
    /// Takes rows, and answers the page they are in.
    async fn store_rows(&self, ctx: &Ctx, req: Rows) -> Result<Page, RowError>;
}

/// The `amqp_rpc` server of `RowDesk`.
pub mod amqp_server {
    row_desk_amqp_rpc_server!();
}

/// The `mcp` client of `RowDesk`.
pub mod mcp_client {
    use crate::{Page, RowError, Rows};

    row_desk_mcp_client!();
}

/// The `mcp` dispatcher of `RowDesk`.
pub mod mcp_server {
    row_desk_mcp_dispatcher!();
}

/// The `ws_rpc` client of `RowDesk`.
pub mod ws_client {
    use crate::{Page, RowError, Rows};

    row_desk_ws_rpc_client!();
}

/// The `ws_rpc` dispatcher of `RowDesk`.
pub mod ws_server {
    row_desk_ws_rpc_dispatcher!();
}
