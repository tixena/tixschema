//! The hand-written hooks that store a jiff `Timestamp` as a BSON date, for the versions of jiff and
//! of the `bson` library that have no hook of their own. The guide shows everything below this
//! header.

/// A jiff `Timestamp` stored as a BSON date, in whole milliseconds.
pub mod date_hook {
    use jiff::Timestamp;
    use serde::de::Error as _;
    use serde::{Deserialize as _, Deserializer, Serialize as _, Serializer};

    pub fn deserialize<'de, D>(deserializer: D) -> Result<Timestamp, D::Error>
    where
        D: Deserializer<'de>,
    {
        let stored = bson::DateTime::deserialize(deserializer)?;
        Timestamp::from_millisecond(stored.timestamp_millis()).map_err(D::Error::custom)
    }

    pub fn serialize<S>(at: &Timestamp, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        bson::DateTime::from_millis(at.as_millisecond()).serialize(serializer)
    }
}

/// That hook over an `Option` of a `Timestamp`.
pub mod optional_date_hook {
    use jiff::Timestamp;
    use serde::de::Error as _;
    use serde::{Deserialize as _, Deserializer, Serializer};

    use super::date_hook;

    pub fn deserialize<'de, D>(deserializer: D) -> Result<Option<Timestamp>, D::Error>
    where
        D: Deserializer<'de>,
    {
        let stored = Option::<bson::DateTime>::deserialize(deserializer)?;
        stored
            .map(|at| Timestamp::from_millisecond(at.timestamp_millis()).map_err(D::Error::custom))
            .transpose()
    }

    /// serde hands a hook its field by reference, here an `Option`: read as the date it may hold.
    pub fn serialize<'held, S, T>(value: &'held T, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
        &'held T: Into<Option<&'held Timestamp>>,
    {
        let held: Option<&Timestamp> = value.into();
        match held {
            Some(at) => date_hook::serialize(at, serializer),
            None => serializer.serialize_none(),
        }
    }
}
