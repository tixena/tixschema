//! A `Timestamp` of jiff 1 stored as a BSON date beside version 3 of the `bson` library, through
//! the hand-written hooks the guide shows: over a date, and over an `Option` of one.

#![cfg(all(feature = "jiff", feature = "mongodb"))]

extern crate jiff_1 as jiff;

tixschema::decode_with_foundation!();
tixschema::mongodb_foundation!();

#[cfg(test)]
#[path = "../../tests/mongodb_query_tests/jiff_date_hooks.rs"]
mod jiff_date_hooks;

#[cfg(test)]
mod tests {
    use bson::{Bson, Document, doc};
    use jiff::Timestamp;
    use serde::{Deserialize, Serialize};
    use shift_schema::DecodeWith as _;
    use tixschema::model_schema;

    use crate::jiff_date_hooks::{date_hook, optional_date_hook};

    #[model_schema(enable = ["decode_with", "mongodb"])]
    #[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
    #[serde(rename_all = "camelCase")]
    struct Shift {
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            with = "optional_date_hook"
        )]
        ended_at: Option<Timestamp>,
        #[serde(with = "date_hook")]
        started_at: Timestamp,
    }

    /// The instant the cases write: `2026-10-07T17:40:00Z`.
    fn now() -> Timestamp {
        "2026-10-07T17:40:00Z".parse().unwrap()
    }

    /// The BSON date of [`now`].
    fn stored_now() -> Bson {
        Bson::DateTime(bson::DateTime::from_millis(1_791_394_800_000))
    }

    fn stored(shift: &Shift) -> Document {
        bson::serialize_to_document(shift).unwrap()
    }

    /// The row read back, and how many times the callback was called.
    fn read(row: Document) -> (Shift, u32) {
        let mut calls = 0_u32;
        let shift = Shift::from_bson_with(row, |_raw, _found| {
            calls += 1;
            shift_schema::Verdict::Reject
        })
        .unwrap();
        (shift, calls)
    }

    #[test]
    fn both_hooked_fields_are_stored_as_bson_dates_and_read_back_clean() {
        let shift: Shift = ShiftDraft {
            ended_at: Some(now()),
            started_at: now(),
        }
        .into();
        let row = stored(&shift);
        assert_eq!(
            row,
            doc! { "endedAt": stored_now(), "startedAt": stored_now() }
        );
        assert_eq!(read(row), (shift, 0));
    }

    #[test]
    fn an_absent_optional_date_stores_no_key_and_reads_back_as_none() {
        let shift: Shift = ShiftDraft {
            ended_at: None,
            started_at: now(),
        }
        .into();
        let row = stored(&shift);
        assert_eq!(row, doc! { "startedAt": stored_now() });
        assert_eq!(read(row), (shift, 0));
    }

    #[test]
    fn an_instant_with_nanoseconds_reads_back_in_whole_milliseconds() {
        let fine: Timestamp = "2026-10-07T17:40:00.123456789Z".parse().unwrap();
        let whole: Timestamp = "2026-10-07T17:40:00.123Z".parse().unwrap();
        let shift: Shift = ShiftDraft {
            ended_at: Some(fine),
            started_at: fine,
        }
        .into();
        let kept: Shift = ShiftDraft {
            ended_at: Some(whole),
            started_at: whole,
        }
        .into();
        assert_eq!(read(stored(&shift)), (kept, 0));
    }

    #[test]
    fn a_typed_filter_and_a_typed_update_on_each_hooked_field_hold_a_bson_date() {
        let paths = Shift::MONGO_FIELDS;
        assert_eq!(
            paths.started_at().lt(now()).unwrap().into_document(),
            doc! { "startedAt": { "$lt": stored_now() } }
        );
        assert_eq!(
            paths.ended_at().lt(now()).unwrap().into_document(),
            doc! { "endedAt": { "$lt": stored_now() } }
        );
        assert_eq!(
            paths.started_at().set(now()).unwrap().into_document(),
            doc! { "$set": { "startedAt": stored_now() } }
        );
        assert_eq!(
            paths.ended_at().set(now()).unwrap().into_document(),
            doc! { "$set": { "endedAt": stored_now() } }
        );
    }
}
