//! An entry point of a grouped module needs a `Ctx` that implements `McpGrouped`.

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

mod document_mcp {
    document_service_mcp_dispatcher!();
}

async fn serve_it<Svc, Writer>(svc: &Svc, writer: &Writer)
where
    Svc: DocumentService<()> + Sync,
    Writer: document_mcp::McpEventWriter + Sync,
{
    let _ = document_mcp::answer(
        "",
        svc,
        |_call| (),
        writer,
        &document_mcp::McpInFlight::default(),
    )
    .await;
}

fn main() {}
