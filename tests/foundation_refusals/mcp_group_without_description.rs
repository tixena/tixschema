//! A group that no service of an endpoint describes stops a `const` endpoint's build, and the
//! group's name is the panic.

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
#[service_schema(transports = ["mcp"], mcp(groups(lookups)))]
pub trait DocumentService<Ctx> {
    /// Answers the current version of one document.
    #[service_schema_op(mcp(group = "lookups"))]
    async fn get_version(&self, ctx: &Ctx) -> Result<VersionResponse, VersionError>;
}

mod document_mcp {
    document_service_mcp_dispatcher!();
}

const WORKSPACE: document_mcp::McpEndpoint = document_mcp::McpEndpoint::new(
    &[DocumentServiceSchema::MCP_NAMES],
    &[document_mcp::catalog],
    &[DocumentServiceSchema::MCP_GROUPS],
);

fn main() {}
