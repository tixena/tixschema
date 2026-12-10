//! Two services that describe one group with different texts stop a `const` endpoint's build, and
//! two that write the same text build.

use serde::{Deserialize, Serialize};
use tixschema::{model_schema, service_schema};

#[model_schema(enable = ["jsonschema"])]
#[derive(Debug, Deserialize, Serialize)]
pub struct VersionResponse {
    pub version: u32,
}

#[model_schema(enable = ["jsonschema"])]
#[derive(Debug, Deserialize, Serialize)]
#[serde(tag = "errorCode")]
pub enum VersionError {
    NotFound,
}

/// Reads documents.
#[service_schema(transports = ["mcp"], mcp(groups(lookups = "Finds a document by its identifier.")))]
pub trait DocumentService<Ctx> {
    /// Answers the current version of one document.
    #[service_schema_op(mcp(group = "lookups"))]
    async fn get_version(&self, ctx: &Ctx) -> Result<VersionResponse, VersionError>;
}

/// Shelves documents.
#[service_schema(transports = ["mcp"], mcp(groups(lookups = "Finds a document by its identifier.")))]
pub trait ShelfService<Ctx> {
    /// Answers the shelf of one document.
    #[service_schema_op(mcp(group = "lookups"))]
    async fn find_shelf(&self, ctx: &Ctx) -> Result<VersionResponse, VersionError>;
}

/// Bills accounts.
#[service_schema(transports = ["mcp"], mcp(groups(lookups = "Finds an account by its number.")))]
pub trait BillingService<Ctx> {
    /// Answers the version of the ledger.
    #[service_schema_op(mcp(group = "lookups"))]
    async fn read_version(&self, ctx: &Ctx) -> Result<VersionResponse, VersionError>;
}

mod document_mcp {
    document_service_mcp_dispatcher!();
}

mod shelf_mcp {
    shelf_service_mcp_dispatcher!();
}

mod billing_mcp {
    billing_service_mcp_dispatcher!();
}

const SAME_TEXT: document_mcp::McpEndpoint = document_mcp::McpEndpoint::new(
    &[DocumentServiceSchema::MCP_NAMES, ShelfServiceSchema::MCP_NAMES],
    &[document_mcp::catalog, shelf_mcp::catalog],
    &[DocumentServiceSchema::MCP_GROUPS, ShelfServiceSchema::MCP_GROUPS],
);

const TWO_TEXTS: document_mcp::McpEndpoint = document_mcp::McpEndpoint::new(
    &[DocumentServiceSchema::MCP_NAMES, BillingServiceSchema::MCP_NAMES],
    &[document_mcp::catalog, billing_mcp::catalog],
    &[DocumentServiceSchema::MCP_GROUPS, BillingServiceSchema::MCP_GROUPS],
);

fn main() {}
