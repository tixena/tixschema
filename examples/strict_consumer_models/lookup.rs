//! A service another crate reads, whose tools sit in a group, with a skill an operation writes
//! and skills the application serves while it runs.

use serde::{Deserialize, Serialize};
use tixschema::{model_schema, service_schema};

/// What a lookup names a ledger entry by.
#[model_schema(enable = ["jsonschema"])]
#[derive(Debug, Deserialize, Serialize)]
#[non_exhaustive]
pub struct EntryLookup {
    /// The number of the entry.
    pub number: String,
}

/// An entry the ledger holds.
#[model_schema(enable = ["jsonschema"])]
#[derive(Debug, Deserialize, Serialize)]
#[non_exhaustive]
pub struct Entry {
    /// The number of the entry.
    pub number: String,
}

/// Why a lookup found no entry.
#[model_schema(enable = ["jsonschema"])]
#[derive(Debug, Deserialize, Serialize)]
#[non_exhaustive]
#[serde(rename_all = "kebab-case", tag = "errorCode")]
pub enum EntryError {
    /// No entry has the number.
    NotFound,
}

/// Looks entries up in a ledger.
#[service_schema(non_exhaustive, transports = ["mcp"], mcp(groups(lookups = "Finds an entry by its number."), skill_source))]
pub trait LedgerService<Ctx> {
    /// Answers the entry a number names.
    #[service_schema_op(mcp(group = "lookups"))]
    async fn find_entry(&self, ctx: &Ctx, req: EntryLookup) -> Result<Entry, EntryError>;

    /// Answers the entry the number names, from the front of the ledger.
    async fn latest_entry(&self, ctx: &Ctx, req: EntryLookup) -> Result<Entry, EntryError>;

    /// How to read the ledger's entries.
    #[service_schema_op(mcp(skill = "ledger-reading", files = ["references/columns.md"]))]
    async fn ledger_reading_skill(&self, ctx: &Ctx, path: String) -> Result<String, EntryError>;
}
