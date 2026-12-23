//! The query types `#[model_schema(enable = ["decode_with", "mongodb"])]` adds under the
//! `mongodb` feature: `Filter`, `Update`, and the typed paths that build them, built against
//! version 2 of the `bson` library.

extern crate bson2 as bson;

tixschema::decode_with_foundation!();
tixschema::mongodb_foundation!();

#[cfg(test)]
#[cfg(all(any(feature = "chrono", feature = "jiff"), feature = "mongodb"))]
#[path = "mongodb_query_tests/tests.rs"]
mod tests;

// Outside `cfg(test)`, where clippy's `large_stack_frames` reports what a type generates.
#[cfg(all(any(feature = "chrono", feature = "jiff"), feature = "mongodb"))]
#[path = "mongodb_query_tests/wide.rs"]
mod wide;

// Version 2's hooks that store a chrono date as a BSON date, over a date and over an `Option` of
// one, under the names the shared sources write as a field's `with`.
#[cfg(test)]
#[cfg(all(feature = "chrono", feature = "mongodb"))]
use bson::serde_helpers::{
    chrono_datetime_as_bson_datetime as date_hook,
    chrono_datetime_as_bson_datetime_optional as optional_date_hook,
};

// The hooks that store a jiff `Timestamp` as a BSON date, which version 2 has none of.
#[cfg(test)]
#[cfg(all(feature = "jiff", feature = "mongodb"))]
#[path = "mongodb_query_tests/jiff_date_hooks.rs"]
mod jiff_date_hooks;

#[cfg(test)]
#[cfg(all(feature = "jiff", feature = "mongodb"))]
use jiff_date_hooks::{date_hook, optional_date_hook};
