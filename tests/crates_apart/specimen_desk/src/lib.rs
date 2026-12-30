//! A service whose answers hold what a JSON text can be written differently for, with its `mcp`
//! dispatcher and client placed: an `f32`, keys declared out of order, a number for a key, a text
//! to escape, and headers beside the value.

#![cfg(feature = "service")]
#![deny(warnings)]

use core::cmp::Ordering;
use core::future::{Future, ready};
use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use tixschema::{model_schema, service_schema};

/// A grade a map is keyed by.
#[model_schema(enable = ["jsonschema"])]
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(transparent)]
pub struct Grade(f32);

impl Eq for Grade {}

impl PartialOrd for Grade {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Grade {
    fn cmp(&self, other: &Self) -> Ordering {
        self.as_inner().total_cmp(other.as_inner())
    }
}

/// Which specimen a call is about.
#[model_schema(enable = ["jsonschema"])]
#[derive(Debug, Deserialize, Serialize)]
pub struct SpecimenLookup {
    /// The name of the specimen.
    pub specimen: String,
}

/// What a specimen measures, its fields declared out of alphabetical order.
#[model_schema(enable = ["jsonschema"])]
#[derive(Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Measurements {
    /// Its weight.
    pub weight: f32,
    /// Its density.
    pub density: f64,
    /// Every weight taken of it, by the scale that took it.
    pub weights: BTreeMap<String, Vec<f32>>,
    /// The layers of it, one list for each cut.
    pub layers: Vec<Vec<u32>>,
    /// The samples of each grade.
    pub graded: BTreeMap<Grade, u32>,
    /// The samples of each number.
    pub counted: BTreeMap<i64, bool>,
    /// What the label says.
    pub label: String,
    /// What was not measured.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub also: Option<String>,
}

/// Why a specimen is not answered.
#[model_schema(enable = ["jsonschema"])]
#[derive(Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case", tag = "errorCode")]
pub enum SpecimenError {
    /// The specimen is out on loan.
    OnLoan {
        /// Who holds it.
        borrower: String,
        /// How many days are left.
        after: f32,
    },
}

/// Answers what is known of the specimens of a collection.
#[service_schema(transports = ["mcp"])]
pub trait SpecimenDesk<Ctx> {
    /// Measures one specimen.
    async fn measure(&self, ctx: &Ctx, req: SpecimenLookup) -> Result<Measurements, SpecimenError>;

    /// Answers the name one specimen goes by.
    async fn name_specimen(&self, ctx: &Ctx, req: SpecimenLookup) -> Result<String, SpecimenError>;

    /// Answers the remark on one specimen, if there is one.
    async fn remark(&self, ctx: &Ctx, req: SpecimenLookup)
    -> Result<Option<String>, SpecimenError>;

    /// Measures one specimen, and says which revision was measured and who signed it.
    #[service_schema_op(http(
        method = "POST",
        path = "/revisions",
        header_out("x-signed-by"),
        header_out("etag"),
    ))]
    async fn revise(
        &self,
        ctx: &Ctx,
        req: SpecimenLookup,
    ) -> Result<(Measurements, Option<String>, f32), SpecimenError>;
}

/// The `mcp` client of `SpecimenDesk`.
pub mod client {
    use crate::{Measurements, SpecimenError, SpecimenLookup};

    specimen_desk_mcp_client!();
}

/// The `mcp` dispatcher of `SpecimenDesk`.
pub mod dispatcher {
    specimen_desk_mcp_dispatcher!();
}

/// A collection that holds `amber`, `signed` and `burnt`, and lent every other specimen.
pub struct Collection;

/// The error of a specimen that is not in the collection.
fn on_loan() -> SpecimenError {
    SpecimenErrorDraft::OnLoan {
        borrower: "the \"north\" museum".to_owned(),
        after: 0.1,
    }
    .into()
}

/// What `specimen` measures. Two weights of `amber` are no number JSON writes, and one grade of
/// `burnt` is infinite, which no JSON key is.
fn measured(specimen: &str) -> Result<Measurements, SpecimenError> {
    let (grade, unnamed) = match specimen {
        "amber" => (0.1, vec![f32::INFINITY, f32::NAN]),
        "signed" => (0.1, vec![0.1]),
        "burnt" => (f32::INFINITY, Vec::new()),
        _ => return Err(on_loan()),
    };
    Ok(MeasurementsDraft {
        weight: 0.1,
        density: 0.1,
        weights: BTreeMap::from([
            ("under".to_owned(), vec![16_777_216.0, 1.0e-7]),
            ("a \"quoted\" {key}, [too]: \\ \n".to_owned(), Vec::new()),
            (String::new(), unnamed),
        ]),
        layers: vec![vec![3, 1], Vec::new(), vec![2]],
        graded: [(2.5, 7), (grade, 1)]
            .into_iter()
            .filter_map(|(graded, samples)| Some((Grade::new(graded).ok()?, samples)))
            .collect(),
        counted: BTreeMap::from([(-3, true), (10, false), (9, true)]),
        label: "}],\"{[ \\\" /\t".to_owned(),
        also: None,
    }
    .into())
}

impl<Ctx> SpecimenDesk<Ctx> for Collection
where
    Ctx: Sync,
{
    fn measure(
        &self,
        _ctx: &Ctx,
        req: SpecimenLookup,
    ) -> impl Future<Output = Result<Measurements, SpecimenError>> + Send {
        ready(measured(&req.specimen))
    }

    fn name_specimen(
        &self,
        _ctx: &Ctx,
        req: SpecimenLookup,
    ) -> impl Future<Output = Result<String, SpecimenError>> + Send {
        ready(Ok(format!("the \"{}\"", req.specimen)))
    }

    fn remark(
        &self,
        _ctx: &Ctx,
        req: SpecimenLookup,
    ) -> impl Future<Output = Result<Option<String>, SpecimenError>> + Send {
        ready(Ok((req.specimen == "signed").then(|| "chipped".to_owned())))
    }

    fn revise(
        &self,
        _ctx: &Ctx,
        req: SpecimenLookup,
    ) -> impl Future<Output = Result<(Measurements, Option<String>, f32), SpecimenError>> + Send
    {
        let signed = (req.specimen == "signed").then(|| "ana".to_owned());
        ready(measured(&req.specimen).map(|held| (held, signed, 0.1)))
    }
}
