//! The `McpEndpoint::new` of a module with no group stops a `const` endpoint's build when it is
//! handed the names of a service that declares one.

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

/// Bills accounts.
#[service_schema(transports = ["mcp"])]
pub trait BillingService<Ctx> {
    /// Answers the version of the ledger.
    async fn read_version(&self, ctx: &Ctx) -> Result<VersionResponse, VersionError>;
}

mod billing_mcp {
    billing_service_mcp_dispatcher!();
}

mod document_mcp {
    document_service_mcp_dispatcher!();
}

const WORKSPACE: billing_mcp::McpEndpoint = billing_mcp::McpEndpoint::new(
    &[BillingServiceSchema::MCP_NAMES, DocumentServiceSchema::MCP_NAMES],
    &[billing_mcp::catalog, document_mcp::catalog],
);

fn main() {}
