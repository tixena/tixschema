//! The emitted clients put through a real runtime, with a real message object.

#![cfg(all(feature = "zod", feature = "typescript"))]

extern crate alloc;

#[cfg(test)]
#[macro_use]
#[path = "service_schema_emitted_client_tests/tests.rs"]
mod tests;

/// The `http_rest` dispatcher for `ThumbnailClientService`, the Rust twin the `bytes` body kind
/// is measured against — in a module of its own, the placement every dispatcher macro needs.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/thumbnail_http_rest_transport.rs"]
mod thumbnail_http_rest_transport;

/// The `http_rest` dispatcher for `ContentClientService`, the Rust twin the `stream` body kind
/// is measured against.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/content_http_rest_transport.rs"]
mod content_http_rest_transport;

/// The `http_rest` dispatcher for `UploadDocumentClientService`, the Rust twin the `multipart`
/// body kind is measured against.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/upload_document_http_rest_transport.rs"]
mod upload_document_http_rest_transport;

/// The `http_rest` dispatcher for `EchoClientService`, the Rust twin the `header_in` echo group
/// is measured against.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/echo_http_rest_transport.rs"]
mod echo_http_rest_transport;

/// The `http_rest` dispatcher for `PulseClientService`, the Rust twin the bodyless-empty-message
/// group is measured against.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/pulse_http_rest_transport.rs"]
mod pulse_http_rest_transport;

/// The `http_rest` dispatcher for `LookupClientService`, the Rust twin the reserved-word group's
/// requests are read by.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/lookup_http_rest_transport.rs"]
mod lookup_http_rest_transport;

/// The `http_rest` dispatcher for `TallyClientService`, the Rust twin the core-named arguments
/// group's requests are read by.
#[cfg(all(test, feature = "dart"))]
#[path = "service_schema_emitted_client_tests/tally_http_rest_transport.rs"]
mod tally_http_rest_transport;

/// The `ws_rpc` dispatcher and client for `StampClientService`, the Rust twins the headers groups
/// are measured against.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/stamp_ws_rpc_transport.rs"]
mod stamp_ws_rpc_transport;

#[cfg(test)]
#[path = "service_schema_emitted_client_tests/stamp_ws_rpc_client.rs"]
mod stamp_ws_rpc_client;

#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_node.rs"]
mod run_node;

#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_node_whole_output.rs"]
mod run_node_whole_output;

#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_node_ws_headers.rs"]
mod run_node_ws_headers;

#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_node_ws_server.rs"]
mod run_node_ws_server;

/// Each TypeScript client handed a message in a wider form than serde reads, over each transport.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_node_wire_forms.rs"]
mod run_node_wire_forms;

/// An `i64` through each TypeScript client and dispatcher, as a JSON number read exactly.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_node_wide_integers.rs"]
mod run_node_wide_integers;

/// A `Vec<u8>` through each TypeScript client and dispatcher, as a `Uint8Array` and a JSON array.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_node_bytes.rs"]
mod run_node_bytes;

/// An `i64` and a `u64` in an example and in a default, read back as bigints by node.
#[cfg(test)]
#[cfg(feature = "zod")]
#[path = "service_schema_emitted_client_tests/run_node_bigint_literals.rs"]
mod run_node_bigint_literals;

/// The emitted `http_rest` server: the seven design requests, the reader forms, the query-read
/// message, the three body kinds compared against the Rust twins above, and the `OpenAPI`
/// document.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_node_http_service.rs"]
mod run_node_http_service;

#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_dart.rs"]
mod run_dart;

#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_dart_ws.rs"]
mod run_dart_ws;

#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_dart_ws_headers.rs"]
mod run_dart_ws_headers;

#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_dart_declared_errors.rs"]
mod run_dart_declared_errors;

#[cfg(all(test, feature = "dart"))]
use run_dart_declared_errors::{SpoolService, spool_service_schema};

/// The `validate()` of each emitted Dart type, run beside Rust's own.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_dart_validate.rs"]
mod run_dart_validate;

#[cfg(test)]
#[cfg(feature = "dart")]
#[path = "service_schema_emitted_client_tests/run_dart_sealed_brands.rs"]
mod run_dart_sealed_brands;

/// A valid Dart type, which a second library builds through its draft alone.
#[cfg(test)]
#[cfg(feature = "dart")]
#[path = "service_schema_emitted_client_tests/run_dart_valid_types.rs"]
mod run_dart_valid_types;

/// The `of` factory of a valid Dart type.
#[cfg(test)]
#[cfg(feature = "dart")]
#[path = "service_schema_emitted_client_tests/run_dart_of.rs"]
mod run_dart_of;

/// The models the refusal class of each Dart, Swift and Kotlin type is held to.
#[cfg(test)]
#[cfg(any(feature = "dart", feature = "swift", feature = "kotlin"))]
#[path = "service_schema_emitted_client_tests/refusal_class_models.rs"]
mod refusal_class_models;

/// The refusal class each Dart type declares in its own text.
#[cfg(test)]
#[cfg(feature = "dart")]
#[path = "service_schema_emitted_client_tests/run_dart_refusal_classes.rs"]
mod run_dart_refusal_classes;

/// `HoistService`, whose messages are declared above it, below it and in another crate.
#[cfg(test)]
#[cfg(any(feature = "dart", feature = "swift", feature = "kotlin"))]
#[path = "service_schema_emitted_client_tests/refusal_order_service.rs"]
mod refusal_order_service;
#[cfg(test)]
#[cfg(any(feature = "dart", feature = "swift", feature = "kotlin"))]
use refusal_order_service::{HoistService, hoist_service_schema};

/// The Dart surfaces of `HoistService` list one issue per broken rule, whichever place declares the
/// message.
#[cfg(test)]
#[cfg(feature = "dart")]
#[path = "service_schema_emitted_client_tests/run_dart_refusal_order.rs"]
mod run_dart_refusal_order;

/// The Kotlin surfaces of `HoistService` list one issue per broken rule, whichever place declares
/// the message.
#[cfg(test)]
#[cfg(feature = "kotlin")]
#[path = "service_schema_emitted_client_tests/run_kotlin_refusal_order.rs"]
mod run_kotlin_refusal_order;

/// The Swift client of `HoistService` lists one issue per broken rule, whichever place declares
/// the value it reads.
#[cfg(test)]
#[cfg(feature = "swift")]
#[path = "service_schema_emitted_client_tests/run_swift_refusal_order.rs"]
mod run_swift_refusal_order;

/// The constants of a valid Dart enum and the `toValid()` of a draft with no rule.
#[cfg(test)]
#[cfg(feature = "dart")]
#[path = "service_schema_emitted_client_tests/run_dart_valid_constants.rs"]
mod run_dart_valid_constants;

/// The read of each emitted Dart type, which refuses what its `validate()` refuses.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_dart_read.rs"]
mod run_dart_read;

/// A service named after reserved words, called through each mobile client and read by the Rust
/// dispatcher.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_reserved.rs"]
mod run_reserved;

/// A service whose header names, part names, message names and paths hold a character a mobile
/// client's string literal reads apart from text, or a line break, called through each mobile
/// client.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_quoted_service.rs"]
mod run_quoted_service;

/// A service with operations only `http_rest` carries: no `ws_rpc` client or dispatcher holds them.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_http_alone.rs"]
mod run_http_alone;

#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_swift.rs"]
mod run_swift;

#[cfg(test)]
#[cfg(slow_tests)]
#[path = "service_schema_emitted_client_tests/run_swift_ws_headers.rs"]
mod run_swift_ws_headers;

/// The emitted `validate()` of each shape, run and compared with the Rust one.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_swift_validate.rs"]
mod run_swift_validate;

#[cfg(all(test, feature = "swift"))]
#[path = "service_schema_emitted_client_tests/swift_validate_models.rs"]
mod swift_validate_models;

/// The emitted read of each shape, run and compared with the Rust `validate()` and the Rust read.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_swift_read.rs"]
mod run_swift_read;

#[cfg(all(test, feature = "swift"))]
#[path = "service_schema_emitted_client_tests/swift_read_models.rs"]
mod swift_read_models;

#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_kotlin.rs"]
mod run_kotlin;

/// The Kotlin of this crate and of a crate apart, compiled into one package.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_kotlin_crates_apart.rs"]
mod run_kotlin_crates_apart;

#[cfg(test)]
#[cfg(slow_tests)]
#[path = "service_schema_emitted_client_tests/run_kotlin_ws_headers.rs"]
mod run_kotlin_ws_headers;

/// `validate()` of the emitted Kotlin types, run and held to what Rust's answers.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_kotlin_validate.rs"]
mod run_kotlin_validate;

/// The read of the emitted Kotlin types, which refuses what `validate()` refuses, and the fault
/// each client answers for such a reply.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_kotlin_read.rs"]
mod run_kotlin_read;

#[cfg(test)]
#[path = "service_schema_emitted_client_tests/runtime.rs"]
mod runtime;

/// The models of the `preprocess` tests: the table the Rust read and the Zod schemas are held to.
#[cfg(all(test, any(feature = "dart", feature = "swift")))]
#[path = "pattern_preprocess_tests/models.rs"]
mod preprocess_models;

#[cfg(all(test, feature = "swift"))]
#[path = "service_schema_emitted_client_tests/swift_preprocess_models.rs"]
mod swift_preprocess_models;

/// The emitted read of a type that names a `preprocess`, run and held to that table.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_swift_preprocess.rs"]
mod run_swift_preprocess;

/// The read of each emitted Dart type that names a `preprocess`. Declared last: its models take
/// names the modules above declare, and an expansion reads a type by its name.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_dart_preprocess.rs"]
mod run_dart_preprocess;

/// `preprocess` in the emitted Kotlin types: the functions a type and its members name, called
/// by the read ahead of what it reads. Its models take names no other module of this binary
/// declares.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_kotlin_preprocess.rs"]
mod run_kotlin_preprocess;

/// The models a key under `#[serde(default)]` is written on, and what a serde read prints for
/// each payload of the table every surface is held to.
#[cfg(all(test, any(feature = "dart", feature = "swift", feature = "kotlin")))]
#[path = "serde_default_tests/models.rs"]
mod serde_default_models;

/// The models a nullable member is read on, and what a serde read prints for each payload.
#[cfg(all(test, any(feature = "dart", feature = "kotlin")))]
#[path = "service_schema_emitted_client_tests/nullable_member_models.rs"]
mod nullable_member_models;

/// An absent key of a nullable member, read by the emitted Dart types.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_dart_nullable_members.rs"]
mod run_dart_nullable_members;

/// An absent key of a nullable member, read by the emitted Kotlin types.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_kotlin_nullable_members.rs"]
mod run_kotlin_nullable_members;

/// A key under `#[serde(default)]` the payload leaves out, read by the emitted Dart types.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_dart_serde_default.rs"]
mod run_dart_serde_default;

/// A key under `#[serde(default)]` the payload leaves out, read by the emitted Swift types.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_swift_serde_default.rs"]
mod run_swift_serde_default;

/// The models of a list under `#[serde(default)]` that serde leaves out of what it writes, and
/// what every client prints for each payload.
#[cfg(all(
    test,
    any(
        feature = "dart",
        feature = "swift",
        feature = "kotlin",
        feature = "zod"
    )
))]
#[path = "serde_default_tests/omitted.rs"]
mod omitted_models;

/// A list under `#[serde(default)]` that serde leaves out of what it writes, read by the Zod
/// schema under node.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_node_serde_default.rs"]
mod run_node_serde_default;

/// A length on a string, read by the Zod schema under node as Rust's `validate()` reads it.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_node_character_lengths.rs"]
mod run_node_character_lengths;

/// A std sequence other than `Vec`, read and written by the emitted Swift types.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_swift_sequences.rs"]
mod run_swift_sequences;

/// A key under `#[serde(default)]` the payload leaves out, read by the emitted Kotlin types.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_kotlin_serde_default.rs"]
mod run_kotlin_serde_default;

/// A tuple and a map under a key Swift wraps, held by a type that declares a parameter, read and
/// written by the emitted Swift types.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_swift_generic_helpers.rs"]
mod run_swift_generic_helpers;

/// A date held by a type that declares a parameter, read and written by the emitted Swift types.
#[cfg(test)]
#[cfg(feature = "chrono")]
#[path = "service_schema_emitted_client_tests/run_swift_generic_dates.rs"]
mod run_swift_generic_dates;

/// A date held by a type that declares a parameter, read and written by the emitted Swift types.
#[cfg(test)]
#[cfg(feature = "jiff")]
#[path = "service_schema_emitted_client_tests/jiff_run_swift_generic_dates.rs"]
mod run_swift_generic_dates;

/// A brand whose value Swift converts, a map under a key Swift wraps or a date, read and written by
/// the emitted Swift types.
#[cfg(test)]
#[cfg(feature = "chrono")]
#[path = "service_schema_emitted_client_tests/run_swift_brand_reads.rs"]
mod run_swift_brand_reads;

/// A brand whose value Swift converts, a map under a key Swift wraps or a date, read and written by
/// the emitted Swift types.
#[cfg(test)]
#[cfg(feature = "jiff")]
#[path = "service_schema_emitted_client_tests/jiff_run_swift_brand_reads.rs"]
mod run_swift_brand_reads;

/// A Swift brand is built through `init(validating:)` alone, and a second file of the module reaches
/// neither its `init(value:)` nor its unjudged read.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_swift_sealed_brands.rs"]
mod run_swift_sealed_brands;

/// A Swift model type is a draft and a valid type, which a second file of the module builds only
/// through the draft's `validate()` or a read.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_swift_valid_types.rs"]
mod run_swift_valid_types;

/// The `of` function of a valid Swift type.
#[cfg(test)]
#[cfg(feature = "swift")]
#[path = "service_schema_emitted_client_tests/run_swift_of.rs"]
mod run_swift_of;

/// The refusal struct each Swift type declares in its own text.
#[cfg(test)]
#[cfg(feature = "swift")]
#[path = "service_schema_emitted_client_tests/run_swift_refusal_classes.rs"]
mod run_swift_refusal_classes;

/// The constants of a valid Swift enum and the `valid` of a draft with no rule.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_swift_valid_constants.rs"]
mod run_swift_valid_constants;

/// The models a map under a key Swift holds as its text is written on.
#[cfg(all(test, feature = "swift", feature = "chrono"))]
#[path = "swift_tests/text_map_keys_models.rs"]
mod text_map_keys_models;

/// The models a map under a key Swift holds as its text is written on.
#[cfg(all(test, feature = "swift", feature = "jiff"))]
#[path = "swift_tests/jiff_text_map_keys_models.rs"]
mod text_map_keys_models;

/// A map under a key Swift holds as the text serde writes for it, read and written by the emitted
/// Swift types.
#[cfg(test)]
#[cfg(feature = "chrono")]
#[path = "service_schema_emitted_client_tests/run_swift_text_map_keys.rs"]
mod run_swift_text_map_keys;

/// A map under a key Swift holds as the text serde writes for it, read and written by the emitted
/// Swift types.
#[cfg(test)]
#[cfg(feature = "jiff")]
#[path = "service_schema_emitted_client_tests/jiff_run_swift_text_map_keys.rs"]
mod run_swift_text_map_keys;

/// The models a map keyed by a date is written on.
#[cfg(all(test, feature = "swift", feature = "chrono"))]
#[path = "swift_tests/date_map_keys_models.rs"]
mod date_map_keys_models;

/// The models a map keyed by a date is written on.
#[cfg(all(test, feature = "swift", feature = "jiff"))]
#[path = "swift_tests/jiff_date_map_keys_models.rs"]
mod date_map_keys_models;

/// A map keyed by a date, read and written by the emitted Swift types.
#[cfg(test)]
#[cfg(feature = "chrono")]
#[path = "service_schema_emitted_client_tests/run_swift_date_map_keys.rs"]
mod run_swift_date_map_keys;

/// A map keyed by a date, read and written by the emitted Swift types.
#[cfg(test)]
#[cfg(feature = "jiff")]
#[path = "service_schema_emitted_client_tests/jiff_run_swift_date_map_keys.rs"]
mod run_swift_date_map_keys;

/// The models a date held in a slot, as a map's value and as a type argument is written on.
#[cfg(all(test, feature = "swift", feature = "chrono"))]
#[path = "swift_tests/held_dates_models.rs"]
mod held_dates_models;

/// The models a date held in a slot, as a map's value and as a type argument is written on.
#[cfg(all(test, feature = "swift", feature = "jiff"))]
#[path = "swift_tests/jiff_held_dates_models.rs"]
mod held_dates_models;

/// A date held in a slot, as a map's value and as a type argument, read and written by the emitted
/// Swift types.
#[cfg(test)]
#[cfg(any(feature = "chrono", feature = "jiff"))]
#[path = "service_schema_emitted_client_tests/run_swift_held_dates.rs"]
mod run_swift_held_dates;

/// The models a map under a key Swift wraps, held in a slot and as a map's value, is written on.
#[cfg(all(test, feature = "swift"))]
#[path = "swift_tests/wrapped_maps_models.rs"]
mod wrapped_maps_models;

/// A map under a key Swift wraps, held in a slot and as a map's value, read and written by the
/// emitted Swift types.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_swift_wrapped_maps.rs"]
mod run_swift_wrapped_maps;

/// The models a map keyed by a brand or an alias is written on.
#[cfg(all(test, feature = "swift"))]
#[path = "swift_tests/wrapped_keys_models.rs"]
mod wrapped_keys_models;

/// What the Swift backend writes for a map keyed by a brand or an alias.
#[cfg(test)]
#[cfg(feature = "swift")]
#[path = "swift_tests/wrapped_keys.rs"]
mod wrapped_keys;

/// A map keyed by a brand or an alias, read and written by the emitted Swift types.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_swift_wrapped_keys.rs"]
mod run_swift_wrapped_keys;

/// The models a map under a key Swift wraps, held as a type argument or named by an alias, is
/// written on.
#[cfg(all(test, feature = "swift"))]
#[path = "swift_tests/held_maps_models.rs"]
mod held_maps_models;

/// What the Swift backend writes for a map under a key Swift wraps held as a type argument or
/// named by an alias.
#[cfg(test)]
#[cfg(feature = "swift")]
#[path = "swift_tests/held_maps.rs"]
mod held_maps;

/// A map under a key Swift wraps, held as a type argument or named by an alias, read and written
/// by the emitted Swift types.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_swift_held_maps.rs"]
mod run_swift_held_maps;

/// The models a type parameter is read on, filled with a fixed-width integer, a wide integer and a
/// model, in each place a type holds one.
#[cfg(all(test, feature = "swift"))]
#[path = "swift_tests/fitted_parameters_models.rs"]
mod fitted_parameters_models;

/// What the Swift emitter writes into a type whose reads read a fixed-width integer.
#[cfg(all(test, feature = "swift"))]
#[path = "support/swift_fitted.rs"]
mod swift_fitted;

/// What the Swift backend reads a type parameter through.
#[cfg(test)]
#[cfg(feature = "swift")]
#[path = "swift_tests/fitted_parameters.rs"]
mod fitted_parameters;

/// A type parameter filled with a fixed-width integer that does not fit, refused by the emitted
/// Swift types where serde refuses it.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_swift_fitted_parameters.rs"]
mod run_swift_fitted_parameters;

/// An `f32` beyond its range read by the emitted Swift types as an infinity, as serde reads it.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_swift_float_reads.rs"]
mod run_swift_float_reads;

/// The models a number written with a fraction or an exponent is read on for an integer.
#[cfg(all(test, any(feature = "dart", feature = "swift")))]
#[path = "service_schema_emitted_client_tests/integral_float_models.rs"]
mod integral_float_models;

/// The text the Dart emitter reads an integer with.
#[cfg(test)]
#[cfg(feature = "dart")]
#[path = "support/dart_integer_read.rs"]
mod dart_integer_read;

/// A number written with a fraction or an exponent, refused for an integer by the emitted Dart
/// types where serde refuses it.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_dart_integral_floats.rs"]
mod run_dart_integral_floats;

/// A number written with a fraction or an exponent, refused for an integer by the emitted Swift
/// types where serde refuses it.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_swift_integral_floats.rs"]
mod run_swift_integral_floats;

/// The models a number written as a float is read on through the payload of a `preprocess` and a
/// flattened member.
#[cfg(all(test, feature = "swift"))]
#[path = "service_schema_emitted_client_tests/payload_float_models.rs"]
mod payload_float_models;

/// A number written as a float, refused for an integer by the emitted Swift types that read it
/// through a payload where serde refuses it.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_swift_payload_floats.rs"]
mod run_swift_payload_floats;

/// A fixed-width integer through an alias, refused by the emitted Swift types where serde refuses
/// it.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_swift_aliased_integers.rs"]
mod run_swift_aliased_integers;

/// The models a tuple struct that declares one slot is written on.
#[cfg(test)]
#[path = "swift_tests/lone_slots_models.rs"]
mod lone_slots_models;

/// The payloads of those models the Zod schema and each client are held to.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/lone_slot_rows.rs"]
mod lone_slot_rows;

/// A tuple struct that declares one slot, which serde writes as the slot's value, read and written
/// by the emitted Swift types wherever it is held.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_swift_lone_slots.rs"]
mod run_swift_lone_slots;

/// The same, read and written by the emitted Dart types.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_dart_lone_slots.rs"]
mod run_dart_lone_slots;

/// The same, read and written by the emitted Kotlin types.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_kotlin_lone_slots.rs"]
mod run_kotlin_lone_slots;

/// A generic enum's tuple variants and a nested tuple that reach its parameter, read and written by
/// the emitted Kotlin types.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_kotlin_generic_tuples.rs"]
mod run_kotlin_generic_tuples;

/// The same, read by the generated Zod schema under node.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_node_lone_slots.rs"]
mod run_node_lone_slots;

/// The models a type that declares a parameter and publishes under another name is written on.
#[cfg(all(test, feature = "swift"))]
#[path = "swift_tests/renamed_generics_models.rs"]
mod renamed_generics_models;

/// A type that declares a parameter and publishes under another name, read and written by the
/// emitted Swift types through each of its names.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_swift_renamed_generics.rs"]
mod run_swift_renamed_generics;

/// The models a map under a key Swift wraps, in a list, in a list of optionals, in an optional list
/// and in an optional, is written on.
#[cfg(all(test, feature = "swift"))]
#[path = "swift_tests/listed_maps_models.rs"]
mod listed_maps_models;

/// A map under a key Swift wraps, in a list, in a list of optionals, in an optional list and in an
/// optional, read and written by the emitted Swift types wherever it is held.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_swift_listed_maps.rs"]
mod run_swift_listed_maps;

/// The models a `literal` is written on, and what each payload of their table reads as.
#[cfg(all(test, any(feature = "dart", feature = "swift", feature = "kotlin")))]
#[path = "model_schema_prop_tests/literal_models.rs"]
mod literal_models;

/// A `literal` read by the emitted Dart types, against serde.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_dart_literals.rs"]
mod run_dart_literals;

/// A `literal` read by the emitted Swift types, against serde.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_swift_literals.rs"]
mod run_swift_literals;

/// A `literal` read by the emitted Kotlin types, against serde.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_kotlin_literals.rs"]
mod run_kotlin_literals;

/// The models the emitted types are named from as Rust names them.
#[cfg(all(test, any(feature = "dart", feature = "swift", feature = "kotlin")))]
#[path = "service_schema_emitted_client_tests/named_by_rust_models.rs"]
mod named_by_rust_models;

/// The payloads each client reads the models named as Rust names them from.
#[cfg(all(test, any(feature = "dart", feature = "swift", feature = "kotlin")))]
#[path = "service_schema_emitted_client_tests/named_by_rust_rows.rs"]
mod named_by_rust_rows;

/// Names as Rust names them, read by the emitted Dart types.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_dart_named_by_rust.rs"]
mod run_dart_named_by_rust;

/// Names as Rust names them, read by the emitted Swift types.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_swift_named_by_rust.rs"]
mod run_swift_named_by_rust;

/// Names as Rust names them, read by the emitted Kotlin types.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_kotlin_named_by_rust.rs"]
mod run_kotlin_named_by_rust;

/// The models the four std ranges are written on, and the payloads serde writes and refuses.
#[cfg(all(test, any(feature = "dart", feature = "swift", feature = "kotlin")))]
#[path = "std_range_tests/models.rs"]
mod range_models;

/// The payloads each client reads a range from, and what the serde read prints of each.
#[cfg(all(test, any(feature = "dart", feature = "swift", feature = "kotlin")))]
#[path = "service_schema_emitted_client_tests/range_rows.rs"]
mod range_rows;

/// The four std ranges, read and written by the emitted Dart types.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_dart_ranges.rs"]
mod run_dart_ranges;

/// The four std ranges, read and written by the emitted Swift types.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_swift_ranges.rs"]
mod run_swift_ranges;

/// The four std ranges, read and written by the emitted Kotlin types.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_kotlin_ranges.rs"]
mod run_kotlin_ranges;

/// The models a std `Result` is written on, and the payloads serde writes and refuses.
#[cfg(all(test, any(feature = "dart", feature = "swift", feature = "kotlin")))]
#[path = "std_result_tests/models.rs"]
mod result_models;

/// The payloads each client reads a `Result` from, and what the serde read prints of each.
#[cfg(all(test, any(feature = "dart", feature = "swift", feature = "kotlin")))]
#[path = "service_schema_emitted_client_tests/result_rows.rs"]
mod result_rows;

/// The std `Result`, read and written by the emitted Dart types.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_dart_results.rs"]
mod run_dart_results;

/// The std `Result`, read and written by the emitted Swift types.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_swift_results.rs"]
mod run_swift_results;

/// The std `Result`, read and written by the emitted Kotlin types.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_kotlin_results.rs"]
mod run_kotlin_results;

/// The models a set is written on, and the payloads that repeat an item of one.
#[cfg(all(test, any(feature = "dart", feature = "swift", feature = "kotlin")))]
#[path = "set_tests/models.rs"]
mod set_models;

/// The models a set is written on, read and written back at one list level.
#[cfg(all(test, any(feature = "dart", feature = "swift", feature = "kotlin")))]
#[path = "set_level_tests/models.rs"]
mod set_level_models;

/// A set read and written by the emitted Dart types at one list level.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_dart_set_levels.rs"]
mod run_dart_set_levels;

/// A set read and written by the emitted Swift types at one list level.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_swift_set_levels.rs"]
mod run_swift_set_levels;

/// A set read and written by the emitted Kotlin types at one list level.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_kotlin_set_levels.rs"]
mod run_kotlin_set_levels;

/// The models of the `Vec<u8>` held as bytes.
#[cfg(all(test, feature = "dart"))]
#[path = "bytes_tests/models.rs"]
mod bytes_models;

/// A `Vec<u8>` read and written by the emitted Dart types as a `Uint8List`.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_dart_bytes.rs"]
mod run_dart_bytes;

/// A set that repeats an item, refused by the read of the emitted Dart types.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_dart_sets.rs"]
mod run_dart_sets;

/// The models a map keyed by a `bool` is held in, and the payloads each client is held to.
#[cfg(all(test, any(feature = "dart", feature = "kotlin")))]
#[path = "service_schema_emitted_client_tests/bool_key_rows.rs"]
mod bool_key_rows;

/// A map keyed by a `bool` in each place a member holds one, read and written back by the
/// emitted Dart types against serde, and passed by the analyzer.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_dart_bool_keys.rs"]
mod run_dart_bool_keys;

/// The same, read and written back by the emitted Kotlin types.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_kotlin_bool_keys.rs"]
mod run_kotlin_bool_keys;

/// The models of a flattened choice and of an internally tagged struct variant, and the payloads
/// each client is held to.
#[cfg(test)]
#[path = "generic_types_tests/flattened_zod_models.rs"]
mod flattened_zod_models;

/// What serde and `validate()` answer of the rows of [`flattened_zod_models`], whichever client
/// runs them.
#[cfg(test)]
mod flattened_zod_rows {
    use super::flattened_zod_models::{
        Booking, CHECKED_REPORT, READ_REPORT, ROWS, Tenancy, checked_cases, checked_report,
        read_report, serde_report,
    };

    #[test]
    fn serde_and_validate_answer_what_the_tables_state() {
        assert_eq!(read_report(), READ_REPORT);
        assert_eq!(checked_report(&checked_cases()), CHECKED_REPORT);
        let (serde_lines, zod_lines) = (serde_report(), read_report());
        let divergent: Vec<&str> = ROWS
            .iter()
            .zip(serde_lines.lines().zip(zod_lines.lines()))
            .filter(|(_row, (serde, zod))| serde != zod)
            .map(|(row, _lines)| row.name)
            .collect();
        assert_eq!(
            divergent,
            Vec::<&str>::new(),
            "serde refuses a key no member reads, as Zod does, beside the unit variant of an enum \
             under a tag alone among them"
        );
    }

    #[test]
    fn a_checked_payload_is_read_back_as_its_schema_and_refused_when_validate_refuses() {
        for case in checked_cases() {
            let read_back = if case.schema == "Booking" {
                serde_json::from_str::<Booking>(&case.payload).is_ok()
            } else {
                assert_eq!(case.schema, "Tenancy", "{}", case.name);
                serde_json::from_str::<Tenancy>(&case.payload).is_ok()
            };
            assert_eq!(read_back, case.answered.is_ok(), "{}", case.name);
        }
    }
}

/// A flattened choice and an internally tagged struct variant read by the emitted Dart types
/// against serde and Rust's `validate()`.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_dart_flattened_zod.rs"]
mod run_dart_flattened_zod;

/// The same, read by the emitted Kotlin types.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_kotlin_flattened_zod.rs"]
mod run_kotlin_flattened_zod;

/// The same, read by the emitted Swift types.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_swift_flattened_zod.rs"]
mod run_swift_flattened_zod;

/// The models a map keyed by a brand over a number or a flag, or by an alias of a number, is held
/// in, and the payloads each client is held to.
#[cfg(all(test, any(feature = "dart", feature = "swift", feature = "kotlin")))]
#[path = "service_schema_emitted_client_tests/number_key_rows.rs"]
mod number_key_rows;

/// A map keyed by a brand over a number or a flag, or by an alias of a number, read and written
/// back by the emitted Dart types against serde, and passed by the analyzer.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_dart_number_keys.rs"]
mod run_dart_number_keys;

/// The same, read and written back by the emitted Kotlin types.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_kotlin_number_keys.rs"]
mod run_kotlin_number_keys;

/// A value refused in a map keyed by a brand over a text, a number or a date, refused by the
/// emitted Kotlin types at the path serde names.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_kotlin_brand_key_paths.rs"]
mod run_kotlin_brand_key_paths;

/// The same, read and written back by the emitted Swift types.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_swift_number_keys.rs"]
mod run_swift_number_keys;

/// A map keyed by a `String` in each place a member holds one, read and written back by the
/// emitted Dart types against serde, and passed by the analyzer.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_dart_text_keys.rs"]
mod run_dart_text_keys;

/// A map alias, a tuple alias and a tagged enum of newtype variants over structs, passed by the
/// Dart analyzer and written back as serde writes them.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_dart_no_needless_casts.rs"]
mod run_dart_no_needless_casts;

/// The models of the date runs of the emitted Dart, Kotlin and Swift types.
#[cfg(all(
    test,
    feature = "chrono",
    any(feature = "dart", feature = "swift", feature = "kotlin")
))]
#[path = "service_schema_emitted_client_tests/dates_models.rs"]
mod dates_models;

/// The models of the date runs of the emitted Dart, Kotlin and Swift types.
#[cfg(all(
    test,
    feature = "jiff",
    any(feature = "dart", feature = "swift", feature = "kotlin")
))]
#[path = "service_schema_emitted_client_tests/jiff_dates_models.rs"]
mod dates_models;

/// A date read and written back by the emitted Dart types against serde, at each precision.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_dart_dates.rs"]
mod run_dart_dates;

/// A date read and written back by the emitted Kotlin types against serde.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_kotlin_dates.rs"]
mod run_kotlin_dates;

/// A `DateTime<Utc>` and a `DateTime<FixedOffset>` written by the emitted Kotlin types as chrono
/// writes them.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_kotlin_offset_instants.rs"]
mod run_kotlin_offset_instants;

/// A date read and written back by the emitted Swift types against serde, in every position.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_swift_dates.rs"]
mod run_swift_dates;

/// A set that repeats an item, refused by the read of the emitted Swift types.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_swift_sets.rs"]
mod run_swift_sets;

/// A set that repeats an item, refused by the read of the emitted Kotlin types.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_kotlin_sets.rs"]
mod run_kotlin_sets;

/// The models an enum with a variant of several slots is written on, under each tagging, and a
/// tuple in each place a writer names its wrapper more than once.
#[cfg(all(test, feature = "kotlin"))]
#[path = "kotlin_tests/tuple_variants_models.rs"]
mod tuple_variants_models;

/// An enum with a variant of several slots, and a tuple in each place a writer names its wrapper
/// more than once, read and written by the emitted Kotlin types.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_kotlin_tuple_variants.rs"]
mod run_kotlin_tuple_variants;

#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_kotlin_wrong_kinds.rs"]
mod run_kotlin_wrong_kinds;

#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_kotlin_generic_bounds.rs"]
mod run_kotlin_generic_bounds;

#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_kotlin_sealed_brands.rs"]
mod run_kotlin_sealed_brands;

#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_kotlin_valid_types.rs"]
mod run_kotlin_valid_types;

/// The `of` function of a valid Kotlin type.
#[cfg(test)]
#[cfg(feature = "kotlin")]
#[path = "service_schema_emitted_client_tests/run_kotlin_of.rs"]
mod run_kotlin_of;

/// The refusal class each Kotlin type declares in its own text.
#[cfg(test)]
#[cfg(feature = "kotlin")]
#[path = "service_schema_emitted_client_tests/run_kotlin_refusal_classes.rs"]
mod run_kotlin_refusal_classes;

/// The constants of a valid Kotlin enum and the `toValid()` of a draft with no rule.
#[cfg(test)]
#[cfg(feature = "kotlin")]
#[path = "service_schema_emitted_client_tests/run_kotlin_valid_constants.rs"]
mod run_kotlin_valid_constants;

/// A map flattened as the one member of its struct, optional or not and keyed by a plain enum, a
/// flattened struct beside a member of its own, an optional member beside a flattened one with its
/// twin under `nullable`, and a member flattened after a struct or beside a member of its holder's
/// own. Declared after the module that declares the member they flatten. The Swift run reads its
/// externally tagged enums flattened where both clients are built.
#[cfg(all(test, feature = "kotlin"))]
#[path = "kotlin_tests/flattened_models.rs"]
mod flattened_models;

/// An optional flattened member whose type the Kotlin emitter recorded no keys for: a struct
/// declared below its holder with a flattened member of its own, and an enum under each tagging
/// but serde's own, read by the Kotlin run, and beside a `nonstrict` holder by the Swift and the
/// Dart run.
#[cfg(test)]
#[cfg(any(feature = "dart", feature = "kotlin", feature = "swift"))]
#[path = "kotlin_tests/unrecorded_options_models.rs"]
mod unrecorded_options_models;

/// An optional flattened member that names a function: a struct the Kotlin emitter recorded keys
/// for, under a function that answers the payload as it was handed and under one that answers
/// `null`, and an enum under a tag alone, read by the Kotlin, the Swift and the Dart run.
#[cfg(test)]
#[cfg(any(feature = "dart", feature = "kotlin", feature = "swift"))]
#[path = "kotlin_tests/corrected_options_models.rs"]
mod corrected_options_models;

/// A map flattened as the one member of its struct, optional or not and keyed by a plain enum, a
/// flattened struct beside a member of its own, an optional member beside a flattened one, and a
/// member flattened after a struct or beside a member of its holder's own, read and written by
/// the emitted Kotlin types.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_kotlin_flattened.rs"]
mod run_kotlin_flattened;

/// A fixed array held in each place a read reads it, and what serde reads of a payload of each.
#[cfg(test)]
#[cfg(feature = "kotlin")]
#[path = "kotlin_tests/fixed_arrays_models.rs"]
mod fixed_arrays_models;

/// A payload serde or Zod refuses, refused by a serializer the Kotlin emitter writes with
/// `SerializationException`.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_kotlin_refusals.rs"]
mod run_kotlin_refusals;

/// A `char` and a chrono date, time and date and time held in each place, and what serde, Zod and
/// each client's read answer of each payload.
#[cfg(test)]
#[cfg(all(
    feature = "chrono",
    any(feature = "dart", feature = "kotlin", feature = "swift")
))]
#[path = "kotlin_tests/text_forms_models.rs"]
mod text_forms_models;

/// A `char` and a jiff date, time and date and time held in each place, and what serde, Zod and
/// each client's read answer of each payload.
#[cfg(test)]
#[cfg(all(
    feature = "jiff",
    any(feature = "dart", feature = "kotlin", feature = "swift")
))]
#[path = "kotlin_tests/jiff_text_forms_models.rs"]
mod text_forms_models;

/// Those payloads, read by the emitted Kotlin types where the table states.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_kotlin_text_forms.rs"]
mod run_kotlin_text_forms;

/// Those payloads, read by the emitted Dart types where the table states.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_dart_text_forms.rs"]
mod run_dart_text_forms;

/// Those payloads, read by the emitted Swift types where the table states.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_swift_text_forms.rs"]
mod run_swift_text_forms;

/// A model per type the wire holds as a text, a number or a `bool`, and what each client sends of
/// each value a caller hands it.
#[cfg(test)]
#[cfg(all(
    any(feature = "chrono", feature = "jiff"),
    any(feature = "dart", feature = "kotlin", feature = "swift")
))]
#[path = "wire_forms_tests/models.rs"]
mod wire_forms_models;

/// What each client is handed of those values, and what it prints of them.
#[cfg(test)]
#[cfg(all(
    any(any(feature = "chrono", feature = "jiff"), feature = "jiff"),
    any(feature = "dart", feature = "kotlin", feature = "swift")
))]
#[path = "service_schema_emitted_client_tests/wire_form_rows.rs"]
mod wire_form_rows;

/// Those values, sent by the emitted Kotlin types.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_kotlin_wire_forms.rs"]
mod run_kotlin_wire_forms;

/// Those values, sent by the emitted Dart types.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_dart_wire_forms.rs"]
mod run_dart_wire_forms;

/// Those values, sent by the emitted Swift types.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_swift_wire_forms.rs"]
mod run_swift_wire_forms;

/// A service that takes each type of the table in a path, a query, a header and a part, and what
/// each client is held to of each row handed there.
#[cfg(test)]
#[cfg(all(
    feature = "chrono",
    any(feature = "dart", feature = "kotlin", feature = "swift")
))]
#[macro_use]
#[path = "service_schema_emitted_client_tests/text_position_rows.rs"]
mod text_position_rows;

/// A service that takes each type of the table in a path, a query, a header and a part, and what
/// each client is held to of each row handed there.
#[cfg(test)]
#[cfg(all(
    feature = "jiff",
    any(feature = "dart", feature = "kotlin", feature = "swift")
))]
#[macro_use]
#[path = "service_schema_emitted_client_tests/jiff_text_position_rows.rs"]
mod text_position_rows;

/// The `http_rest` dispatcher for `TextPlacingClientService`, which reads each request the runs
/// below record.
#[cfg(test)]
#[cfg(all(
    feature = "chrono",
    any(feature = "dart", feature = "kotlin", feature = "swift")
))]
#[path = "service_schema_emitted_client_tests/text_placing_http_rest_transport.rs"]
mod text_placing_http_rest_transport;

/// The `http_rest` dispatcher for `TextPlacingClientService`, which reads each request the runs
/// below record.
#[cfg(test)]
#[cfg(all(
    feature = "jiff",
    any(feature = "dart", feature = "kotlin", feature = "swift")
))]
#[path = "service_schema_emitted_client_tests/jiff_text_placing_http_rest_transport.rs"]
mod text_placing_http_rest_transport;

/// A service of a date message, a `char` and a date header in, and a date reply and header out.
#[cfg(test)]
#[cfg(all(
    feature = "chrono",
    any(
        all(feature = "typescript", feature = "zod"),
        feature = "dart",
        feature = "swift",
        feature = "kotlin"
    )
))]
#[macro_use]
#[path = "service_schema_emitted_client_tests/sundial_service.rs"]
mod sundial_service;

/// A service of a date message, a `char` and a date header in, and a date reply and header out.
#[cfg(test)]
#[cfg(all(
    feature = "jiff",
    any(
        all(feature = "typescript", feature = "zod"),
        feature = "dart",
        feature = "swift",
        feature = "kotlin"
    )
))]
#[macro_use]
#[path = "service_schema_emitted_client_tests/jiff_sundial_service.rs"]
mod sundial_service;

/// The `http_rest` dispatcher for `SundialClientService`.
#[cfg(test)]
#[cfg(all(
    feature = "chrono",
    any(
        all(feature = "typescript", feature = "zod"),
        feature = "dart",
        feature = "swift",
        feature = "kotlin"
    )
))]
#[path = "service_schema_emitted_client_tests/sundial_http_rest_transport.rs"]
mod sundial_http_rest_transport;

/// The `http_rest` dispatcher for `SundialClientService`.
#[cfg(test)]
#[cfg(all(
    feature = "jiff",
    any(
        all(feature = "typescript", feature = "zod"),
        feature = "dart",
        feature = "swift",
        feature = "kotlin"
    )
))]
#[path = "service_schema_emitted_client_tests/jiff_sundial_http_rest_transport.rs"]
mod sundial_http_rest_transport;

/// The `ws_rpc` dispatcher for `SundialClientService`.
#[cfg(test)]
#[cfg(all(
    any(feature = "chrono", feature = "jiff"),
    any(
        all(feature = "typescript", feature = "zod"),
        feature = "dart",
        feature = "swift",
        feature = "kotlin"
    )
))]
#[path = "service_schema_emitted_client_tests/sundial_ws_rpc_transport.rs"]
mod sundial_ws_rpc_transport;

/// `SundialClientService` called through the clients of each language, against those dispatchers.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_sundial.rs"]
mod run_sundial;

/// Each value of the table, written in a path, a query, a header and a part by the emitted
/// TypeScript client, beside the real `zod`.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_node_text_positions.rs"]
mod run_node_text_positions;

/// Those values, written by the emitted Dart client.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_dart_text_positions.rs"]
mod run_dart_text_positions;

/// Those values, written by the emitted Swift client.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_swift_text_positions.rs"]
mod run_swift_text_positions;

/// Those values, written by the emitted Kotlin client.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_kotlin_text_positions.rs"]
mod run_kotlin_text_positions;

/// A bare date reply and a `char` header, read in their one form by the emitted Kotlin clients and
/// dispatcher.
#[cfg(test)]
#[cfg(feature = "chrono")]
#[path = "service_schema_emitted_client_tests/run_kotlin_service_forms.rs"]
mod run_kotlin_service_forms;

/// A bare jiff date reply and a `char` header, read in their one form by the emitted Kotlin clients
/// and dispatcher.
#[cfg(test)]
#[cfg(feature = "jiff")]
#[path = "service_schema_emitted_client_tests/jiff_run_kotlin_service_forms.rs"]
mod run_kotlin_service_forms;

/// The models a name serde reads beside the one it writes is read under.
#[cfg(test)]
#[cfg(any(feature = "dart", feature = "kotlin", feature = "swift"))]
#[path = "kotlin_tests/aliased_models.rs"]
mod aliased_models;

/// A variant and a member under the `alias` serde reads them under, read by the emitted Kotlin
/// types.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_kotlin_aliased.rs"]
mod run_kotlin_aliased;

/// A map that is the one member of its object, and a member that names a function flattened at
/// each place a member can be handed fewer keys than its object holds.
#[cfg(test)]
#[cfg(feature = "dart")]
#[path = "dart_tests/flattened_models.rs"]
mod dart_flattened_models;

/// Those members, read and written back by the emitted Dart types.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_dart_flattened.rs"]
mod run_dart_flattened;

/// The enums of the models a name serde reads beside the one it writes is read under, flattened,
/// each beside a member of its holder's own. Declared after the module that declares the enums.
#[cfg(test)]
#[cfg(any(feature = "dart", feature = "swift"))]
#[path = "dart_tests/flattened_aliased_models.rs"]
mod dart_flattened_aliased_models;

/// A variant and a member under the `alias` serde reads them under, read by the emitted Dart
/// types.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_dart_aliased.rs"]
mod run_dart_aliased;

/// A member under an alias in each way the Swift read reads a member under its key.
#[cfg(test)]
#[cfg(feature = "swift")]
#[path = "swift_tests/aliased_members_models.rs"]
mod aliased_members_models;

/// A variant and a member under the `alias` serde reads them under, read by the emitted Swift
/// types.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_swift_aliased.rs"]
mod run_swift_aliased;

/// An externally tagged enum flattened beside a member, each variant read and written back by the
/// emitted Dart types, a unit variant as an entry of its name over `null`, and a unit variant
/// under a content key read from an object with no content key.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_dart_unit_entries.rs"]
mod run_dart_unit_entries;

/// A struct under its own tag, alone, with a parameter, with a member under its alias, with a
/// flattened member and flattened into a holder, read by the emitted Dart types under its name
/// alone, as TypeScript and Zod read it.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_dart_own_tags.rs"]
mod run_dart_own_tags;

/// A payload serde refuses, refused by the emitted Dart types with a `FormatException`: a tag no
/// variant has under every tagging, a unit variant's value, an externally tagged object of no key
/// or of several, a payload no variant of an untagged enum reads, a range of a key it does not
/// write, a `Result` of both keys, and a tuple and a fixed array of another length.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_dart_refusals.rs"]
mod run_dart_refusals;

/// Models whose names on the wire hold a `$`, a quote, a double quote and a backslash.
#[cfg(all(test, feature = "dart"))]
#[path = "dart_tests/quoted_models.rs"]
mod quoted_models;

/// Those models, read and written back by the emitted Dart types.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_dart_quoted.rs"]
mod run_dart_quoted;

/// Those models, read and written back by the emitted Swift types. The models are declared where
/// the Dart client is built.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_swift_quoted.rs"]
mod run_swift_quoted;

/// Those models, read and written back by the emitted Kotlin types. The models are declared where
/// the Dart client is built.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_kotlin_quoted.rs"]
mod run_kotlin_quoted;

/// `()` held in each place a value is, and a tuple struct of no slot beside it.
#[cfg(test)]
#[cfg(any(feature = "dart", feature = "swift", feature = "kotlin"))]
#[path = "service_schema_emitted_client_tests/unit_models.rs"]
mod unit_models;

/// `()`, read and written back by the emitted Dart types.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_dart_units.rs"]
mod run_dart_units;

/// `()`, read and written back by the emitted Swift types.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_swift_units.rs"]
mod run_swift_units;

/// `()`, read and written back by the emitted Kotlin types.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_kotlin_units.rs"]
mod run_kotlin_units;

/// A limit past what an `f64` holds, in each written form, and past what an `i32` holds on a
/// float, for each emitted surface.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/integer_limit_models.rs"]
mod integer_limit_models;

/// The limits, held by the emitted Zod schemas under node.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_node_integer_limits.rs"]
mod run_node_integer_limits;

/// The limits, held by the emitted Dart types.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_dart_integer_limits.rs"]
mod run_dart_integer_limits;

/// The limits, held by the emitted Swift types.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_swift_integer_limits.rs"]
mod run_swift_integer_limits;

/// A float quoted back by the Swift `validate()`, written as Rust writes it.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_swift_float_text.rs"]
mod run_swift_float_text;

/// The limits, held by the emitted Kotlin types.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_kotlin_integer_limits.rs"]
mod run_kotlin_integer_limits;

/// An `i64` held in each place a member holds one, written as a JSON number.
#[cfg(test)]
#[cfg(any(feature = "dart", feature = "swift", feature = "kotlin"))]
#[path = "service_schema_emitted_client_tests/wide_integer_models.rs"]
mod wide_integer_models;

/// An `i64`, read and written as a JSON number by the emitted Dart types.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_dart_wide_integers.rs"]
mod run_dart_wide_integers;

/// An `i64`, read and written as a JSON number by the emitted Swift types.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_swift_wide_integers.rs"]
mod run_swift_wide_integers;

/// An `i64`, read and written as a JSON number by the emitted Kotlin types.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_kotlin_wide_integers.rs"]
mod run_kotlin_wide_integers;

/// A `usize` in each place a member holds one.
#[cfg(test)]
#[cfg(any(feature = "swift", feature = "kotlin"))]
#[path = "kotlin_tests/usize_positions_models.rs"]
mod usize_positions_models;

/// A `usize` held as a member, under a bound, as a map's key and as a range's bound.
#[cfg(test)]
#[cfg(any(feature = "swift", feature = "kotlin"))]
#[path = "service_schema_emitted_client_tests/usize_models.rs"]
mod usize_models;

/// Each integer width below 64 bits as a member.
#[cfg(test)]
#[cfg(feature = "kotlin")]
#[path = "service_schema_emitted_client_tests/narrow_integer_models.rs"]
mod narrow_integer_models;

/// Each integer width below 64 bits, read by the emitted Kotlin type.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_kotlin_narrow_integers.rs"]
mod run_kotlin_narrow_integers;

/// A `usize`, read and written as a `UInt64` by the emitted Swift type.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_swift_usize.rs"]
mod run_swift_usize;

/// A `usize`, read and written as a `ULong` by the emitted Kotlin type.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_kotlin_usize.rs"]
mod run_kotlin_usize;

/// A brand over a `usize`, answered in a reply header.
#[cfg(test)]
#[cfg(any(feature = "swift", feature = "kotlin"))]
#[path = "service_schema_emitted_client_tests/usize_header_service.rs"]
mod usize_header_service;

/// A brand over a `usize` in a reply header, read by the emitted Swift and Kotlin clients.
#[cfg(test)]
#[cfg(any(feature = "swift", feature = "kotlin"))]
#[path = "service_schema_emitted_client_tests/run_usize_header.rs"]
mod run_usize_header;

/// What each `http_rest` client sends and reads of a bare `i64`.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/bare_wide_integer_rows.rs"]
mod bare_wide_integer_rows;

/// A bare `i64`, sent and read as a JSON number by the emitted Dart client.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_dart_bare_wide_integers.rs"]
mod run_dart_bare_wide_integers;

/// A bare `i64`, sent and read as a JSON number by the emitted Swift client.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_swift_bare_wide_integers.rs"]
mod run_swift_bare_wide_integers;

/// A bare `i64`, sent and read as a JSON number by the emitted Kotlin client.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_kotlin_bare_wide_integers.rs"]
mod run_kotlin_bare_wide_integers;

/// A fixed array and a tuple of another length, refused by the emitted Swift types in serde's
/// words, in each place a value is held, and read from an array of their length as serde reads
/// them. The fixed arrays and the tuples of `run_dart_refusals.rs` are declared where the Dart
/// client is built.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_swift_refusals.rs"]
mod run_swift_refusals;

/// A struct under its own tag, alone, with a parameter, with a member under its alias, naming a
/// function on itself, with a flattened member and flattened into a holder, read by the emitted
/// Swift types under its name alone, as TypeScript and Zod read it.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_swift_own_tags.rs"]
mod run_swift_own_tags;

/// A map that is the one member of its object, under a key Swift wraps, of models, of dates and
/// naming a function, and a member that names a function at each place a member can be handed
/// fewer keys than its object holds.
#[cfg(test)]
#[cfg(feature = "swift")]
#[path = "swift_tests/flattened_models.rs"]
mod swift_flattened_models;

/// Those members, and the structs with a flattened member of their own that read a key taken
/// around them, read and written back by the emitted Swift types.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_swift_flattened.rs"]
mod run_swift_flattened;

/// An externally tagged enum flattened beside a member of its holder's own, ahead of a function
/// and of a struct, optional, and with a model its holder judges, read by the emitted Swift types
/// from the one entry under a variant's name and written as serde writes it, a unit variant as an
/// entry of its name over `null`, and read alone from an object of one key; and a unit variant
/// under a content key read from an object with no content key.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_swift_flattened_enums.rs"]
mod run_swift_flattened_enums;

/// A flattened `Option` beside a member of its holder's own, alone in its holder and in a variant
/// under a tag key, of a struct of two keys, of a struct declared below its holder, of a model
/// `validate()` walks, of a struct that reads the keys no member around it took, read from what a
/// function answers, and of an enum of each tagging and one declared below its holder, and a
/// struct flattened bare beside a member of its holder's own. The Kotlin run reads the struct
/// flattened bare, the one that reads the keys no member around it took and the enums but the
/// externally tagged one declared above its holder as well, and the Dart run all but the map.
#[cfg(test)]
#[cfg(any(feature = "dart", feature = "swift", feature = "kotlin"))]
#[path = "swift_tests/flattened_options_models.rs"]
mod swift_flattened_options_models;

/// Those members, held, absent and held with a key their type does not read, read and written
/// back by the emitted Swift types, and the optional members that name a function, read as Zod
/// reads them.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_swift_flattened_options.rs"]
mod run_swift_flattened_options;

/// Those members, and an enum under a tag key that names a function on itself, read and written
/// back by the emitted Dart types.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_dart_flattened_options.rs"]
mod run_dart_flattened_options;

/// The holders `run_late_flattened.rs` runs, each with the types it flattens declared above it,
/// below it and in another crate.
#[cfg(test)]
#[cfg(all(feature = "dart", feature = "swift"))]
#[path = "service_schema_emitted_client_tests/late_flattened_models.rs"]
mod late_flattened_models;

/// A flattened struct and externally tagged enum, and an `Option` of each, read and written back
/// by the emitted Dart and Swift types alike whether their types are declared above their holder,
/// below it or in another crate.
#[cfg(test)]
#[cfg(all(feature = "dart", feature = "swift"))]
#[path = "service_schema_emitted_client_tests/run_late_flattened.rs"]
mod run_late_flattened;

/// A member serde reads and never writes, in a struct of its own, beside a flattened member and in
/// an enum's variant under each tagging that writes a variant's named members.
#[cfg(test)]
#[cfg(any(feature = "dart", feature = "swift", feature = "kotlin"))]
#[path = "service_schema_emitted_client_tests/unwritten_models.rs"]
mod unwritten_models;

/// A member serde never writes, read and written back by the emitted Dart types.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_dart_unwritten.rs"]
mod run_dart_unwritten;

/// A member serde never writes, read and written back by the emitted Swift types.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_swift_unwritten.rs"]
mod run_swift_unwritten;

/// A member serde never writes, read and written back by the emitted Kotlin types.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_kotlin_unwritten.rs"]
mod run_kotlin_unwritten;

/// Enums with a variant serde neither writes nor reads, under every tagging, and with a variant
/// serde drops in one direction alone.
#[cfg(test)]
#[cfg(any(feature = "dart", feature = "swift", feature = "kotlin"))]
#[path = "skipped_variant_tests/models.rs"]
mod skipped_variant_models;

/// Those enums read and written back by the emitted Dart types.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_dart_skipped_variants.rs"]
mod run_dart_skipped_variants;

/// Those enums read and written back by the emitted Swift types.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_swift_skipped_variants.rs"]
mod run_swift_skipped_variants;

/// Those enums read and written back by the emitted Kotlin types.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_kotlin_skipped_variants.rs"]
mod run_kotlin_skipped_variants;

/// One holder of each class of flattened members the macro accepts.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/flatten_order_models.rs"]
mod flatten_order_models;

/// Those holders written by serde and read back by JSON Schema, Zod, Dart, Kotlin and Swift.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_flatten_order.rs"]
mod run_flatten_order;

/// Holders of a flattened member of each kind serde reads a stray key through.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/flattened_stray_models.rs"]
mod flattened_stray_models;

/// Those holders read by serde, Dart, Kotlin and Swift, with and without a stray key.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_flattened_strays.rs"]
mod run_flattened_strays;

/// `nonstrict` holders of a member that reads every key, a strict holder of one that refuses a key
/// it does not declare, and enums whose variants hold each.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/read_past_models.rs"]
mod read_past_models;

/// Those holders read with a stray key by serde, the JSON Schema, Zod, Dart, Kotlin and Swift.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_read_past.rs"]
mod run_read_past;

/// A key no member reads, refused by the emitted Kotlin types under the default `Json` as Zod
/// refuses it. Declared after the modules that declare the members its models flatten.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_kotlin_unknown_keys.rs"]
mod run_kotlin_unknown_keys;

/// Services whose message names, paths, part name and header names hold a quote, called through
/// the emitted TypeScript clients and dispatchers under node, beside the Rust dispatchers.
#[cfg(test)]
#[macro_use]
#[path = "service_schema_emitted_client_tests/run_node_quoted.rs"]
mod run_node_quoted;

/// Services that take a brand over a number, called through the emitted TypeScript `http_rest`
/// clients and dispatchers under node.
#[cfg(test)]
#[macro_use]
#[path = "service_schema_emitted_client_tests/run_node_number_brands.rs"]
mod run_node_number_brands;

/// The `http_rest` dispatchers for `WharfClientService` and `WharfFilingClientService`, the Rust
/// twins each request the node run writes is read by.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/wharf_http_rest_transport.rs"]
mod wharf_http_rest_transport;

#[cfg(test)]
#[path = "service_schema_emitted_client_tests/wharf_filing_http_rest_transport.rs"]
mod wharf_filing_http_rest_transport;

/// A service whose paths bind a field serde names apart from Rust, called through each emitted
/// `http_rest` client, with each request read by the Rust dispatcher.
#[cfg(test)]
#[macro_use]
#[path = "service_schema_emitted_client_tests/run_renamed_paths.rs"]
mod run_renamed_paths;

/// The `http_rest` dispatcher for `KeyedPathClientService`.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/keyed_path_http_rest_transport.rs"]
mod keyed_path_http_rest_transport;

/// The `http_rest` dispatcher for `ImpostClientService`, the Rust twin each request the node run
/// writes is read by.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/impost_http_rest_transport.rs"]
mod impost_http_rest_transport;

/// The `http_rest` dispatcher for `ImpostFilingClientService`.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/impost_filing_http_rest_transport.rs"]
mod impost_filing_http_rest_transport;

/// An `ObjectId` in each position serde writes one, and whether each side takes each payload.
#[cfg(test)]
#[cfg(all(
    feature = "mongodb",
    any(feature = "dart", feature = "swift", feature = "kotlin")
))]
#[path = "service_schema_emitted_client_tests/object_id_models.rs"]
mod object_id_models;

/// The `ObjectId` the README has the consumer declare in each client's language, and what a run
/// prints of each payload.
#[cfg(test)]
#[cfg(all(
    feature = "mongodb",
    any(feature = "dart", feature = "swift", feature = "kotlin")
))]
#[path = "service_schema_emitted_client_tests/object_id_runs.rs"]
mod object_id_runs;

/// Those payloads, read and written back by the emitted Dart types beside the README's `ObjectId`.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_dart_object_ids.rs"]
mod run_dart_object_ids;

/// Those payloads, read and written back by the emitted Swift types beside the README's
/// `ObjectId`.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_swift_object_ids.rs"]
mod run_swift_object_ids;

/// Those payloads, read and written back by the emitted Kotlin types beside the README's
/// `ObjectId`.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_kotlin_object_ids.rs"]
mod run_kotlin_object_ids;

/// The lone slot of a newtype variant under a tag alone, in each shape serde writes beside the
/// tag.
#[cfg(test)]
#[cfg(any(feature = "dart", feature = "swift", feature = "kotlin"))]
#[path = "service_schema_emitted_client_tests/tagged_slot_models.rs"]
mod tagged_slot_models;

/// Those slots, read and written back by the emitted Kotlin types beside serde and Zod.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_kotlin_tagged_slots.rs"]
mod run_kotlin_tagged_slots;

/// Those slots, read and written back by the emitted Dart types.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_dart_tagged_slots.rs"]
mod run_dart_tagged_slots;

/// Those slots, read and written back by the emitted Swift types.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_swift_tagged_slots.rs"]
mod run_swift_tagged_slots;

/// An untagged enum over a bounded brand declared below it.
#[cfg(test)]
#[cfg(any(feature = "dart", feature = "swift", feature = "kotlin"))]
#[path = "service_schema_emitted_client_tests/below_brand_models.rs"]
mod below_brand_models;

/// That enum, read by each emitted client as serde reads it.
#[cfg(test)]
#[cfg(any(feature = "dart", feature = "swift", feature = "kotlin"))]
#[path = "service_schema_emitted_client_tests/run_below_brands.rs"]
mod run_below_brands;

/// Untagged enums over an alias of a string declared above and below them.
#[cfg(test)]
#[cfg(any(feature = "dart", feature = "swift", feature = "kotlin"))]
#[path = "service_schema_emitted_client_tests/alias_order_models.rs"]
mod alias_order_models;

/// That enum, read by each emitted client as serde reads it.
#[cfg(test)]
#[cfg(any(feature = "dart", feature = "swift", feature = "kotlin"))]
#[path = "service_schema_emitted_client_tests/run_alias_order.rs"]
mod run_alias_order;

/// Tuple variants with a slot serde neither writes nor reads.
#[cfg(test)]
#[cfg(any(feature = "dart", feature = "swift", feature = "kotlin"))]
#[path = "service_schema_emitted_client_tests/skipped_slot_models.rs"]
mod skipped_slot_models;

/// Those variants, read and written back by each client beside serde and Zod.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_skipped_slots.rs"]
mod run_skipped_slots;

/// A date under `as_number` in a member of an untagged enum.
#[cfg(test)]
#[cfg(all(
    feature = "chrono",
    any(feature = "dart", feature = "swift", feature = "kotlin")
))]
#[path = "chrono_tests/untagged_millis_models.rs"]
mod untagged_millis_models;

/// A date under `as_number` in a member of an untagged enum.
#[cfg(test)]
#[cfg(all(
    feature = "jiff",
    any(feature = "dart", feature = "swift", feature = "kotlin")
))]
#[path = "jiff_tests/untagged_millis_models.rs"]
mod untagged_millis_models;

/// That date, read and written back by each client beside serde.
#[cfg(test)]
#[cfg(any(feature = "chrono", feature = "jiff"))]
#[path = "service_schema_emitted_client_tests/run_untagged_millis.rs"]
mod run_untagged_millis;

/// Untagged enums with a newtype variant over an `Option`.
#[cfg(test)]
#[cfg(any(
    all(feature = "zod", feature = "typescript"),
    feature = "dart",
    feature = "swift",
    feature = "kotlin"
))]
#[path = "untagged_tests/null_models.rs"]
mod null_models;

/// Those enums, read and written back by Zod and each client beside serde.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_untagged_nulls.rs"]
mod run_untagged_nulls;

/// An alias of an `Option` held outside a field.
#[cfg(test)]
#[cfg(any(feature = "dart", feature = "swift", feature = "kotlin"))]
#[path = "semantic_types_tests/option_alias_models.rs"]
mod option_alias_models;

/// Those aliases, read and written back by each client beside serde.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_option_aliases.rs"]
mod run_option_aliases;

/// A plain enum that names a check, read on its own and held by another type: its models and the
/// payloads each emitted client is held to.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/plain_enum_check_rows.rs"]
mod plain_enum_check_rows;

/// A plain enum that names a check, read on its own by the emitted Dart types.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_dart_plain_enum_reads.rs"]
mod run_dart_plain_enum_reads;

/// A plain enum that names a check, read on its own by the emitted Swift types.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_swift_plain_enum_reads.rs"]
mod run_swift_plain_enum_reads;

/// A plain enum that names a check, read on its own by the emitted Kotlin types.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_kotlin_plain_enum_reads.rs"]
mod run_kotlin_plain_enum_reads;

/// A check a member names, called with the same Kotlin whatever the order the member's type is
/// declared in, and in whatever crate.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_kotlin_check_order.rs"]
mod run_kotlin_check_order;

/// A holder that reads each model it holds unjudged, whatever the order the model is declared in,
/// and in whatever crate.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_kotlin_held_models.rs"]
mod run_kotlin_held_models;

/// A holder that judges what fills a type parameter of a generic model it holds, in Dart, Kotlin
/// and Swift as in Rust.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_parameter_holders.rs"]
mod run_parameter_holders;

/// A holder that judges what fills a type parameter of a generic model it holds, for every shape of
/// the generic model and of what fills it, in Swift as in Rust.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_parameter_shapes.rs"]
mod run_parameter_shapes;

/// An enum published under another name, read and written by the emitted Kotlin types through each
/// of its names.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_kotlin_renamed_enums.rs"]
mod run_kotlin_renamed_enums;

/// A reply typed with a plain enum that names a check, handed to the emitted Kotlin clients.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_kotlin_plain_enum_replies.rs"]
mod run_kotlin_plain_enum_replies;

/// A reply typed with a plain enum that names a check, handed to the emitted Dart clients.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_dart_plain_enum_replies.rs"]
mod run_dart_plain_enum_replies;

/// A reply typed with a plain enum that names a check, handed to the emitted Swift client.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_swift_plain_enum_replies.rs"]
mod run_swift_plain_enum_replies;

/// A reply typed with a plain enum that names a check, handed to the emitted TypeScript clients.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_node_plain_enum_replies.rs"]
mod run_node_plain_enum_replies;

// The transport's expansion reaches each service through `$crate`, which is this binary's root:
// every trait and its schema module are named here for it to resolve.
#[cfg(all(test, feature = "dart"))]
use run_dart_preprocess::{
    IntakeClientService, StickerClientService, intake_client_service_schema,
    sticker_client_service_schema,
};
#[cfg(all(test, feature = "dart"))]
use run_dart_read::{ParcelClientService, parcel_client_service_schema};
#[cfg(test)]
use run_node_http_service::{
    CatalogClientService, CatalogClientServiceSchema, ScaleClientService, ScaleClientServiceSchema,
    catalog_client_service_schema, scale_client_service_schema,
};
#[cfg(test)]
use run_node_mcp::{
    ArchiveService, BillingService, DocumentService, DocumentServiceSchema, archive_service_schema,
    billing_service_schema, document_service_schema,
};
#[cfg(test)]
use run_node_number_brands::{
    WharfClientService, WharfFilingClientService, wharf_client_service_schema,
    wharf_filing_client_service_schema,
};
#[cfg(test)]
use run_node_quoted::{
    ImpostClientService, ImpostFilingClientService, impost_client_service_schema,
    impost_filing_client_service_schema,
};
#[cfg(all(test, any(feature = "dart", feature = "swift", feature = "kotlin")))]
use run_quoted_service::{
    TollingClientService, TollingUploadClientService, tolling_client_service_schema,
    tolling_upload_client_service_schema,
};
#[cfg(test)]
use run_renamed_paths::{KeyedPathClientService, keyed_path_client_service_schema};
#[cfg(all(
    test,
    any(feature = "chrono", feature = "jiff"),
    any(
        all(feature = "typescript", feature = "zod"),
        feature = "dart",
        feature = "swift",
        feature = "kotlin"
    )
))]
use sundial_service::{SundialClientService, sundial_client_service_schema};
#[cfg(test)]
use tests::{
    ArchiveClientService, ContentClientService, ConversationClientService, EchoClientService,
    GateClientService, LabelClientService, LookupClientService, MediaClientService,
    PulseClientService, SealClientService, SearchClientService, StampClientService,
    ThumbnailClientService, UploadDocumentClientService, VaultClientService,
    archive_client_service_schema, content_client_service_schema,
    conversation_client_service_schema, echo_client_service_schema, gate_client_service_schema,
    label_client_service_schema, lookup_client_service_schema, media_client_service_schema,
    pulse_client_service_schema, seal_client_service_schema, search_client_service_schema,
    stamp_client_service_schema, thumbnail_client_service_schema,
    upload_document_client_service_schema, vault_client_service_schema,
};
#[cfg(all(test, feature = "dart"))]
use tests::{
    ShelfClientService, TallyClientService, shelf_client_service_schema,
    tally_client_service_schema,
};
#[cfg(all(
    test,
    any(feature = "chrono", feature = "jiff"),
    any(feature = "dart", feature = "kotlin", feature = "swift")
))]
use text_position_rows::{TextPlacingClientService, text_placing_client_service_schema};
#[cfg(all(test, any(feature = "swift", feature = "kotlin")))]
use usize_header_service::{QuotaClientService, quota_client_service_schema};

/// A struct whose every member is flattened, and an enum whose variant holds only a flattened
/// member, under each tagging.
#[cfg(test)]
#[cfg(any(feature = "dart", feature = "swift", feature = "kotlin"))]
#[path = "service_schema_emitted_client_tests/all_flattened_models.rs"]
mod all_flattened_models;

/// Those models, read and written back by the emitted Dart types.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_dart_all_flattened.rs"]
mod run_dart_all_flattened;

/// Those models, read and written back by the emitted Swift types.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_swift_all_flattened.rs"]
mod run_swift_all_flattened;

/// Those models, read and written back by the emitted Kotlin types.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_kotlin_all_flattened.rs"]
mod run_kotlin_all_flattened;

#[cfg(test)]
#[cfg(any(feature = "dart", feature = "swift", feature = "kotlin"))]
#[path = "service_schema_emitted_client_tests/member_named_rows.rs"]
mod member_named_rows;

#[cfg(test)]
#[cfg(feature = "dart")]
#[path = "service_schema_emitted_client_tests/run_dart_core_named.rs"]
mod run_dart_core_named;

#[cfg(test)]
#[cfg(feature = "dart")]
#[path = "service_schema_emitted_client_tests/run_dart_core_named_arguments.rs"]
mod run_dart_core_named_arguments;

#[cfg(test)]
#[cfg(feature = "dart")]
#[path = "service_schema_emitted_client_tests/run_dart_member_named.rs"]
mod run_dart_member_named;

#[cfg(test)]
#[cfg(feature = "swift")]
#[path = "service_schema_emitted_client_tests/run_swift_member_named.rs"]
mod run_swift_member_named;

#[cfg(test)]
#[cfg(feature = "kotlin")]
#[path = "service_schema_emitted_client_tests/run_kotlin_member_named.rs"]
mod run_kotlin_member_named;

/// Where an HTTP host of an emitted `mcp` dispatcher streams to.
#[cfg(test)]
#[macro_use]
#[path = "service_schema_emitted_client_tests/mcp_streams.rs"]
mod mcp_streams;

/// The requests every emitted `mcp` server's authorization is measured with.
#[cfg(test)]
#[macro_use]
#[path = "service_schema_emitted_client_tests/mcp_auth_rows.rs"]
mod mcp_auth_rows;

#[cfg(test)]
#[path = "mcp_fault_cases/cases.rs"]
mod cases;

/// The emitted `mcp` server and client run by node: the requests of the design, every answer held
/// to the 2026-07-28 schema, and two services behind one endpoint.
#[cfg(test)]
#[macro_use]
#[path = "service_schema_emitted_client_tests/run_node_mcp.rs"]
mod run_node_mcp;

/// `LibraryService` and `DepotService`, which declare resources, templates, a listing and a
/// completion, and `BareService`, which declares none: the Rust twins the TypeScript, Dart and
/// Kotlin servers are measured against.
#[cfg(test)]
#[macro_use]
#[path = "service_schema_emitted_client_tests/mcp_library_service.rs"]
mod mcp_library_service;

#[cfg(test)]
#[path = "service_schema_emitted_client_tests/mcp_library_dispatcher.rs"]
mod mcp_library_dispatcher;

#[cfg(test)]
#[path = "service_schema_emitted_client_tests/mcp_depot_dispatcher.rs"]
mod mcp_depot_dispatcher;

#[cfg(test)]
#[path = "service_schema_emitted_client_tests/mcp_bare_dispatcher.rs"]
mod mcp_bare_dispatcher;

/// The requests the resource runs send, and the answers the Rust dispatcher gives them.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/mcp_library_rows.rs"]
mod mcp_library_rows;

#[cfg(test)]
use mcp_library_service::{
    BareService, BareServiceSchema, DepotService, DepotServiceSchema, LibraryService,
    LibraryServiceSchema, MirrorService, MirrorServiceSchema, bare_service_schema,
    depot_service_schema, library_service_schema, mirror_service_schema,
};

/// `StacksService`, whose resources, template, listing and completion declare scopes, and its
/// Rust dispatcher.
#[cfg(test)]
#[macro_use]
#[path = "service_schema_emitted_client_tests/mcp_stacks_service.rs"]
mod mcp_stacks_service;

#[cfg(test)]
#[path = "service_schema_emitted_client_tests/mcp_stacks_dispatcher.rs"]
mod mcp_stacks_dispatcher;

#[cfg(test)]
use mcp_stacks_service::{StacksService, StacksServiceSchema, stacks_service_schema};

/// `LessonService`, which ships a skills folder and writes two skills at run time, and its Rust
/// dispatcher.
#[cfg(test)]
#[macro_use]
#[path = "service_schema_emitted_client_tests/mcp_lesson_service.rs"]
mod mcp_lesson_service;

#[cfg(test)]
#[path = "service_schema_emitted_client_tests/mcp_lesson_dispatcher.rs"]
mod mcp_lesson_dispatcher;

#[cfg(test)]
use mcp_lesson_service::{LessonService, LessonServiceSchema, lesson_service_schema};

/// `TorqueService` and `BayService`, whose skills the application serves while the server runs,
/// the source every server is handed, and the Rust answers each server is held to.
#[cfg(test)]
#[macro_use]
#[path = "service_schema_emitted_client_tests/mcp_source_rows.rs"]
mod mcp_source_rows;

#[cfg(test)]
#[path = "service_schema_emitted_client_tests/mcp_torque_dispatcher.rs"]
mod mcp_torque_dispatcher;

#[cfg(test)]
#[path = "service_schema_emitted_client_tests/mcp_bay_dispatcher.rs"]
mod mcp_bay_dispatcher;

#[cfg(test)]
use mcp_source_rows::{
    BayService, BayServiceSchema, TorqueService, TorqueServiceSchema, bay_service_schema,
    torque_service_schema,
};

/// The requests `subscriptions/listen` is held to on every server, and the Rust dispatcher's
/// answers to them.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/mcp_listen_rows.rs"]
mod mcp_listen_rows;

/// The messages that are no request, and the Rust dispatcher's refusals of them.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/mcp_invalid_rows.rs"]
mod mcp_invalid_rows;

/// The emitted TypeScript `mcp` server run beside the Rust dispatcher over messages that are no request.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_node_mcp_invalid.rs"]
mod run_node_mcp_invalid;

/// The emitted Dart `mcp` server run beside the Rust dispatcher over messages that are no request.
#[cfg(test)]
#[cfg(feature = "dart")]
#[path = "service_schema_emitted_client_tests/run_dart_mcp_invalid.rs"]
mod run_dart_mcp_invalid;

/// The emitted Kotlin `mcp` server run beside the Rust dispatcher over messages that are no request.
#[cfg(test)]
#[cfg(feature = "kotlin")]
#[path = "service_schema_emitted_client_tests/run_kotlin_mcp_invalid.rs"]
mod run_kotlin_mcp_invalid;

/// The emitted TypeScript `mcp` server run beside the Rust dispatcher over `subscriptions/listen`.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_node_mcp_listen.rs"]
mod run_node_mcp_listen;

/// `AtlasService` and `ChartService`, which declare groups of tools and share the group `maps`,
/// `VaultService`, which declares none, and their Rust dispatchers.
#[cfg(test)]
#[macro_use]
#[path = "service_schema_emitted_client_tests/mcp_group_service.rs"]
mod mcp_group_service;

#[cfg(test)]
#[path = "service_schema_emitted_client_tests/mcp_atlas_dispatcher.rs"]
mod mcp_atlas_dispatcher;

#[cfg(test)]
#[path = "service_schema_emitted_client_tests/mcp_chart_dispatcher.rs"]
mod mcp_chart_dispatcher;

#[cfg(test)]
#[path = "service_schema_emitted_client_tests/mcp_vault_dispatcher.rs"]
mod mcp_vault_dispatcher;

#[cfg(test)]
use mcp_group_service::{
    AtlasService, AtlasServiceSchema, ChartService, ChartServiceSchema, VaultService,
    VaultServiceSchema, atlas_service_schema, chart_service_schema, vault_service_schema,
};

/// The requests groups of tools are held to on every server, and the Rust dispatchers' answers to
/// them.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/mcp_group_rows.rs"]
mod mcp_group_rows;

/// The emitted TypeScript `mcp` server run beside the Rust dispatchers over groups of tools.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_node_mcp_groups.rs"]
mod run_node_mcp_groups;

/// The emitted Dart `mcp` server run beside the Rust dispatchers over groups of tools.
#[cfg(test)]
#[cfg(feature = "dart")]
#[path = "service_schema_emitted_client_tests/run_dart_mcp_groups.rs"]
mod run_dart_mcp_groups;

/// The emitted Kotlin `mcp` server run beside the Rust dispatchers over groups of tools.
#[cfg(test)]
#[cfg(feature = "kotlin")]
#[path = "service_schema_emitted_client_tests/run_kotlin_mcp_groups.rs"]
mod run_kotlin_mcp_groups;

/// `ShelfService`, whose template and completion a request can fail to read or the validator can
/// refuse, and its Rust dispatcher.
#[cfg(test)]
#[macro_use]
#[path = "service_schema_emitted_client_tests/mcp_shelf_service.rs"]
mod mcp_shelf_service;

#[cfg(test)]
#[path = "service_schema_emitted_client_tests/mcp_shelf_dispatcher.rs"]
mod mcp_shelf_dispatcher;

#[cfg(test)]
use mcp_shelf_service::{ShelfService, ShelfServiceSchema, shelf_service_schema};

#[cfg(test)]
#[path = "mcp_fault_cases/resource_cases.rs"]
mod resource_cases;

/// The emitted TypeScript `mcp` server run beside the Rust dispatcher over resources, templates,
/// a listing and a completion.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_node_mcp_resources.rs"]
mod run_node_mcp_resources;

/// The emitted TypeScript `mcp` server run beside the Rust dispatcher over skills.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_node_mcp_skills.rs"]
mod run_node_mcp_skills;

/// The emitted TypeScript `mcp` servers handed a skill source, against the Rust dispatchers.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_node_mcp_skill_source.rs"]
mod run_node_mcp_skill_source;

/// The emitted TypeScript `mcp` server run beside the Rust dispatcher over resources, a template,
/// a listing and a completion that declare scopes.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_node_mcp_scopes.rs"]
mod run_node_mcp_scopes;

/// The emitted Dart `mcp` server run beside the Rust dispatcher over `subscriptions/listen`.
#[cfg(test)]
#[cfg(feature = "dart")]
#[path = "service_schema_emitted_client_tests/run_dart_mcp_listen.rs"]
mod run_dart_mcp_listen;

/// The emitted Dart `mcp` server run beside the Rust dispatcher over resources, templates, a
/// listing and a completion.
#[cfg(test)]
#[cfg(feature = "dart")]
#[path = "service_schema_emitted_client_tests/run_dart_mcp_resources.rs"]
mod run_dart_mcp_resources;

/// The emitted Dart `mcp` server run beside the Rust dispatcher over skills.
#[cfg(test)]
#[cfg(feature = "dart")]
#[path = "service_schema_emitted_client_tests/run_dart_mcp_skills.rs"]
mod run_dart_mcp_skills;

/// The emitted Dart `mcp` servers handed a skill source, against the Rust dispatchers.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_dart_mcp_skill_source.rs"]
mod run_dart_mcp_skill_source;

/// The emitted Dart `mcp` server run beside the Rust dispatcher over resources, a template, a
/// listing and a completion that declare scopes.
#[cfg(test)]
#[cfg(feature = "dart")]
#[path = "service_schema_emitted_client_tests/run_dart_mcp_scopes.rs"]
mod run_dart_mcp_scopes;

/// The emitted Kotlin `mcp` server run beside the Rust dispatcher over `subscriptions/listen`.
#[cfg(test)]
#[cfg(feature = "kotlin")]
#[path = "service_schema_emitted_client_tests/run_kotlin_mcp_listen.rs"]
mod run_kotlin_mcp_listen;

/// The emitted Kotlin `mcp` server run beside the Rust dispatcher over resources, templates, a
/// listing and a completion.
#[cfg(test)]
#[cfg(feature = "kotlin")]
#[path = "service_schema_emitted_client_tests/run_kotlin_mcp_resources.rs"]
mod run_kotlin_mcp_resources;

/// The emitted Kotlin `mcp` server run beside the Rust dispatcher over skills.
#[cfg(test)]
#[cfg(feature = "kotlin")]
#[path = "service_schema_emitted_client_tests/run_kotlin_mcp_skills.rs"]
mod run_kotlin_mcp_skills;

/// The emitted Kotlin `mcp` servers handed a skill source, against the Rust dispatchers.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_kotlin_mcp_skill_source.rs"]
mod run_kotlin_mcp_skill_source;

/// `WriterService`, whose handler reports progress, and the rows the emitted TypeScript, Dart and
/// Kotlin servers are measured against.
#[cfg(test)]
#[macro_use]
#[path = "service_schema_emitted_client_tests/mcp_writer_rows.rs"]
mod mcp_writer_rows;

/// The `WriterService` dispatcher the emitted servers are measured against.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/mcp_writer_dispatcher.rs"]
mod mcp_writer_dispatcher;

#[cfg(test)]
use mcp_writer_rows::{WriterService, WriterServiceSchema, writer_service_schema};

/// `AskingService`, whose operations ask the user and answer content blocks, and the rows the
/// emitted TypeScript, Dart and Kotlin servers are measured against.
#[cfg(test)]
#[macro_use]
#[path = "service_schema_emitted_client_tests/mcp_asking_rows.rs"]
mod mcp_asking_rows;

/// The `AskingService` dispatcher the emitted servers are measured against.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/mcp_asking_dispatcher.rs"]
mod mcp_asking_dispatcher;

/// The `PreviewService` dispatcher the emitted servers are measured against.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/mcp_preview_dispatcher.rs"]
mod mcp_preview_dispatcher;

#[cfg(test)]
use mcp_asking_rows::{
    AskingService, AskingServiceSchema, PreviewService, PreviewServiceSchema,
    asking_service_schema, preview_service_schema,
};

/// The emitted TypeScript `mcp` server and client run by node on the asking service.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_node_mcp_asking.rs"]
mod run_node_mcp_asking;

/// The emitted Dart `mcp` server and client run by the Dart VM on the asking service.
#[cfg(test)]
#[cfg(feature = "dart")]
#[path = "service_schema_emitted_client_tests/run_dart_mcp_asking.rs"]
mod run_dart_mcp_asking;

/// The emitted Kotlin `mcp` server and client run under a Kotlin toolchain on the asking service.
#[cfg(test)]
#[cfg(feature = "kotlin")]
#[path = "service_schema_emitted_client_tests/run_kotlin_mcp_asking.rs"]
mod run_kotlin_mcp_asking;

/// The emitted Swift `mcp` client run under a Swift toolchain on the asking service.
#[cfg(test)]
#[cfg(feature = "swift")]
#[path = "service_schema_emitted_client_tests/run_swift_mcp_asking.rs"]
mod run_swift_mcp_asking;

/// The `DocumentService` dispatcher the emitted TypeScript server is measured against.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/mcp_node_document.rs"]
mod mcp_node_document;

/// The emitted Kotlin `mcp` server run beside the Rust dispatcher over resources, a template, a
/// listing and a completion that declare scopes.
#[cfg(test)]
#[cfg(feature = "kotlin")]
#[path = "service_schema_emitted_client_tests/run_kotlin_mcp_scopes.rs"]
mod run_kotlin_mcp_scopes;

/// The services the Dart `mcp` server and client are run on.
#[cfg(test)]
#[cfg(feature = "dart")]
#[macro_use]
#[path = "service_schema_emitted_client_tests/mcp_dart_services.rs"]
mod mcp_dart_services;

/// The `DartDocumentService` dispatcher the emitted Dart server is measured against.
#[cfg(test)]
#[cfg(feature = "dart")]
#[path = "service_schema_emitted_client_tests/mcp_dart_document.rs"]
mod mcp_dart_document;

#[cfg(test)]
#[cfg(feature = "dart")]
#[path = "service_schema_emitted_client_tests/run_dart_mcp.rs"]
mod run_dart_mcp;

// What a service generates reaches the trait and its module through `$crate`, this binary's root.
#[cfg(all(test, feature = "dart"))]
use mcp_dart_services::{
    AuditService, DartBillingService, DartDocumentService, DartDocumentServiceSchema,
    TaggingService, audit_service_schema, dart_billing_service_schema,
    dart_document_service_schema, tagging_service_schema,
};

/// `MobileDocumentService` and `MobileBillingService`, both asking for `mcp`: the Rust twins the
/// emitted Kotlin server and the Kotlin and Swift clients are measured against.
#[cfg(test)]
#[cfg(any(feature = "kotlin", feature = "swift"))]
#[macro_use]
#[path = "service_schema_emitted_client_tests/mcp_mobile_service.rs"]
mod mcp_mobile_service;

#[cfg(test)]
#[cfg(any(feature = "kotlin", feature = "swift"))]
#[path = "service_schema_emitted_client_tests/mcp_mobile_document.rs"]
mod mcp_mobile_document;

#[cfg(test)]
#[cfg(any(feature = "kotlin", feature = "swift"))]
#[path = "service_schema_emitted_client_tests/mcp_mobile_billing.rs"]
mod mcp_mobile_billing;

/// The rows both `mcp` runs read: the requests a client sends, the answers the Rust dispatcher
/// gives them, and the check of every message against the official schema.
#[cfg(test)]
#[cfg(any(feature = "kotlin", feature = "swift"))]
#[path = "service_schema_emitted_client_tests/mcp_mobile_rows.rs"]
mod mcp_mobile_rows;

/// The requests the Kotlin `mcp` server is sent, and the answers the Rust dispatcher gives them.
#[cfg(test)]
#[cfg(feature = "kotlin")]
#[path = "service_schema_emitted_client_tests/mcp_mobile_server_rows.rs"]
mod mcp_mobile_server_rows;

#[cfg(test)]
#[cfg(any(feature = "kotlin", feature = "swift"))]
use mcp_mobile_service::{
    MobileBillingService, MobileBillingServiceSchema, MobileDocumentService,
    MobileDocumentServiceSchema, mobile_billing_service_schema, mobile_document_service_schema,
};

/// The emitted Kotlin `mcp` server and client, run beside the Rust dispatcher and client.
#[cfg(test)]
#[cfg(feature = "kotlin")]
#[path = "service_schema_emitted_client_tests/run_kotlin_mcp.rs"]
mod run_kotlin_mcp;

/// The emitted Swift `mcp` client, run beside the Rust dispatcher.
#[cfg(test)]
#[cfg(feature = "swift")]
#[path = "service_schema_emitted_client_tests/run_swift_mcp.rs"]
mod run_swift_mcp;

/// `JobService`, whose operations start a task and report, cancel and answer it, and the rows the
/// emitted TypeScript, Dart and Kotlin servers are measured against.
#[cfg(test)]
#[macro_use]
#[path = "service_schema_emitted_client_tests/mcp_task_rows.rs"]
mod mcp_task_rows;

/// The `JobService` dispatcher the emitted servers are measured against.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/mcp_task_dispatcher.rs"]
mod mcp_task_dispatcher;

#[cfg(test)]
use mcp_task_rows::{JobService, JobServiceSchema, job_service_schema};

/// The emitted TypeScript `mcp` server and client run by node on the task service.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_node_mcp_tasks.rs"]
mod run_node_mcp_tasks;

/// The emitted Dart `mcp` server and client run by the Dart VM on the task service.
#[cfg(test)]
#[cfg(feature = "dart")]
#[path = "service_schema_emitted_client_tests/run_dart_mcp_tasks.rs"]
mod run_dart_mcp_tasks;

/// The emitted Kotlin `mcp` server and client run under a Kotlin toolchain on the task service.
#[cfg(test)]
#[cfg(feature = "kotlin")]
#[path = "service_schema_emitted_client_tests/run_kotlin_mcp_tasks.rs"]
mod run_kotlin_mcp_tasks;

/// The emitted Swift `mcp` client run under a Swift toolchain on the task service.
#[cfg(test)]
#[cfg(feature = "swift")]
#[path = "service_schema_emitted_client_tests/run_swift_mcp_tasks.rs"]
mod run_swift_mcp_tasks;

/// `GuideService`, whose operations are prompts and the completion of a prompt's argument, and the
/// rows the emitted TypeScript, Dart and Kotlin servers are measured against.
#[cfg(test)]
#[macro_use]
#[path = "service_schema_emitted_client_tests/mcp_guide_rows.rs"]
mod mcp_guide_rows;

/// The `GuideService` dispatcher the emitted servers are measured against.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/mcp_guide_dispatcher.rs"]
mod mcp_guide_dispatcher;

#[cfg(test)]
use mcp_guide_rows::{GuideService, GuideServiceSchema, guide_service_schema};

/// The emitted TypeScript `mcp` server and client run by node on the guide service.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_node_mcp_guide.rs"]
mod run_node_mcp_guide;

/// The emitted Dart `mcp` server and client run by the Dart VM on the guide service.
#[cfg(test)]
#[cfg(feature = "dart")]
#[path = "service_schema_emitted_client_tests/run_dart_mcp_guide.rs"]
mod run_dart_mcp_guide;

/// The emitted Kotlin `mcp` server and client run under a Kotlin toolchain on the guide service.
#[cfg(test)]
#[cfg(feature = "kotlin")]
#[path = "service_schema_emitted_client_tests/run_kotlin_mcp_guide.rs"]
mod run_kotlin_mcp_guide;

/// The emitted Swift `mcp` client run under a Swift toolchain on the guide service.
#[cfg(test)]
#[cfg(feature = "swift")]
#[path = "service_schema_emitted_client_tests/run_swift_mcp_guide.rs"]
mod run_swift_mcp_guide;

/// `ShelfWireService`, which asks for `mcp` beside every other transport and answers content blocks
/// and prompt messages, and the stand-in that answers it.
#[cfg(test)]
#[macro_use]
#[path = "service_schema_emitted_client_tests/mcp_wire_service.rs"]
mod mcp_wire_service;

/// The `ShelfWireService` dispatchers and clients of every transport, each expanded out of its
/// macro into a module of its own.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/mcp_wire_amqp_client.rs"]
mod mcp_wire_amqp_client;

#[cfg(test)]
#[path = "service_schema_emitted_client_tests/mcp_wire_amqp_transport.rs"]
mod mcp_wire_amqp_transport;

#[cfg(test)]
#[path = "service_schema_emitted_client_tests/mcp_wire_http_rest_client.rs"]
mod mcp_wire_http_rest_client;

#[cfg(test)]
#[path = "service_schema_emitted_client_tests/mcp_wire_http_rest_transport.rs"]
mod mcp_wire_http_rest_transport;

#[cfg(test)]
#[path = "service_schema_emitted_client_tests/mcp_wire_ws_rpc_client.rs"]
mod mcp_wire_ws_rpc_client;

#[cfg(test)]
#[path = "service_schema_emitted_client_tests/mcp_wire_ws_rpc_transport.rs"]
mod mcp_wire_ws_rpc_transport;

#[cfg(test)]
#[path = "service_schema_emitted_client_tests/mcp_wire_mcp_transport.rs"]
mod mcp_wire_mcp_transport;

#[cfg(test)]
use mcp_wire_service::{ShelfWireService, ShelfWireServiceSchema, shelf_wire_service_schema};

/// What the Rust dispatchers and clients of `ShelfWireService` write and read on every transport.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/mcp_wire_rust.rs"]
mod mcp_wire_rust;

/// The emitted TypeScript clients and servers of the shelf service on `http_rest` and `ws_rpc`.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_node_mcp_wire.rs"]
mod run_node_mcp_wire;

/// The emitted Dart `http_rest` and `ws_rpc` clients and attachment of the shelf service.
#[cfg(test)]
#[cfg(feature = "dart")]
#[path = "service_schema_emitted_client_tests/run_dart_mcp_wire.rs"]
mod run_dart_mcp_wire;

/// The emitted Kotlin `http_rest` and `ws_rpc` clients and attachment of the shelf service.
#[cfg(test)]
#[cfg(feature = "kotlin")]
#[path = "service_schema_emitted_client_tests/run_kotlin_mcp_wire.rs"]
mod run_kotlin_mcp_wire;

/// The emitted Swift `http_rest` and `ws_rpc` clients of the shelf service.
#[cfg(test)]
#[cfg(feature = "swift")]
#[path = "service_schema_emitted_client_tests/run_swift_mcp_wire.rs"]
mod run_swift_mcp_wire;

/// The `mcp` clients of `LibraryService` hold a method for its tool and for nothing else.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/mcp_library_clients.rs"]
mod mcp_library_clients;

#[cfg(test)]
#[macro_use]
#[path = "mcp_dispatch_tests/published_structs.rs"]
mod published_structs;

#[cfg(test)]
mod published {
    built_and_read_back!(
        carillon_mcp_dispatcher,
        mcp_asking_dispatcher,
        mcp_bare_dispatcher,
        mcp_depot_dispatcher,
        mcp_guide_dispatcher,
        mcp_lesson_dispatcher,
        mcp_library_dispatcher,
        mcp_preview_dispatcher,
        mcp_shelf_dispatcher,
        mcp_stacks_dispatcher,
        mcp_task_dispatcher,
        mcp_wire_mcp_transport,
        mcp_writer_dispatcher,
    );
}

#[cfg(test)]
#[cfg(any(feature = "kotlin", feature = "swift"))]
mod published_mobile {
    built_and_read_back!(mcp_mobile_billing, mcp_mobile_document);
}

/// `BelfryService`, one operation of which takes no argument, and what its Rust dispatchers answer
/// to each message and to a key beside it.
#[cfg(test)]
#[macro_use]
#[path = "service_schema_emitted_client_tests/belfry_service.rs"]
mod belfry_service;

#[cfg(test)]
#[path = "service_schema_emitted_client_tests/belfry_ws_rpc_transport.rs"]
mod belfry_ws_rpc_transport;

#[cfg(test)]
#[path = "service_schema_emitted_client_tests/belfry_http_rest_transport.rs"]
mod belfry_http_rest_transport;

#[cfg(test)]
use belfry_service::{BelfryService, BelfryServiceSchema, belfry_service_schema};

/// The emitted TypeScript, Dart and Kotlin dispatchers of `BelfryService`, measured against them.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_belfry.rs"]
mod run_belfry;

/// `CarillonService`, whose message holds a struct in a list, a map and an enum under each
/// tagging, and the field its Rust dispatcher names for each payload it refuses.
#[cfg(test)]
#[macro_use]
#[path = "service_schema_emitted_client_tests/carillon_service.rs"]
mod carillon_service;

#[cfg(test)]
#[path = "service_schema_emitted_client_tests/carillon_ws_rpc_transport.rs"]
mod carillon_ws_rpc_transport;

#[cfg(test)]
use carillon_service::{CarillonService, carillon_service_schema};

#[cfg(all(test, feature = "dart"))]
use carillon_service::CarillonServiceSchema;

/// The emitted Dart and Kotlin attachments and the Dart, Kotlin and Swift clients of
/// `CarillonService`, measured against it.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_carillon.rs"]
mod run_carillon;

/// `SoundingService`, whose message holds an integer and a float of each width the reader tells
/// apart, and the TypeScript surfaces handed a number written with a fraction or an exponent in
/// each, measured against its Rust dispatcher.
#[cfg(test)]
#[macro_use]
#[path = "service_schema_emitted_client_tests/run_node_integral_floats.rs"]
mod run_node_integral_floats;

/// The Zod schemas of a holder that names an untagged enum declared above it, below it and in
/// another crate, each refusing a refrain no variant reads at the member that holds it.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_named_unions.rs"]
mod run_named_unions;

#[cfg(test)]
#[path = "service_schema_emitted_client_tests/sounding_ws_rpc_transport.rs"]
mod sounding_ws_rpc_transport;

#[cfg(test)]
use run_node_integral_floats::{SoundingService, sounding_service_schema};

/// `CarillonMcpService`, whose first tool takes the message of `CarillonService` and whose second
/// answers a bell beside a header, and what its Rust dispatcher and client answer to a value of
/// the wrong kind, to what is no document and to a header that holds no number.
#[cfg(test)]
#[macro_use]
#[path = "service_schema_emitted_client_tests/carillon_mcp_service.rs"]
mod carillon_mcp_service;

#[cfg(test)]
#[path = "service_schema_emitted_client_tests/carillon_mcp_dispatcher.rs"]
mod carillon_mcp_dispatcher;

#[cfg(test)]
#[path = "service_schema_emitted_client_tests/carillon_mcp_client.rs"]
mod carillon_mcp_client;

#[cfg(test)]
use carillon_mcp_service::{
    CarillonMcpService, CarillonMcpServiceSchema, carillon_mcp_service_schema,
};

/// The emitted TypeScript, Dart and Kotlin `mcp` servers and the TypeScript, Dart, Kotlin and
/// Swift `mcp` clients of `CarillonMcpService`, measured against it.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_carillon_mcp.rs"]
mod run_carillon_mcp;

/// The TypeScript of the belfry and carillon bundles, searched for casts.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_typescript_casts.rs"]
mod run_typescript_casts;

/// What finds every cast in generated TypeScript.
#[cfg(test)]
#[path = "support/typescript_casts.rs"]
mod typescript_casts;

/// `CarillonHttpService`, whose one operation takes the message of `CarillonService`, and what the
/// Rust `http_rest` client and the Rust `mcp` dispatcher and client answer to `-0` and the numbers
/// beside it.
#[cfg(test)]
#[macro_use]
#[path = "service_schema_emitted_client_tests/carillon_numbers.rs"]
mod carillon_numbers;

#[cfg(test)]
#[path = "service_schema_emitted_client_tests/carillon_http_rest_client.rs"]
mod carillon_http_rest_client;

#[cfg(test)]
use carillon_numbers::{CarillonHttpService, carillon_http_service_schema};

#[cfg(all(test, any(feature = "dart", feature = "kotlin", feature = "swift")))]
use carillon_numbers::CarillonHttpServiceSchema;

/// The emitted Dart, Kotlin and Swift `http_rest` clients, `mcp` servers and `mcp` clients read
/// `-0` and the numbers beside it, measured against them.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_carillon_numbers.rs"]
mod run_carillon_numbers;

/// `CarillonLedgerMcpService`, whose one tool takes a ledger that holds a `u64`, which a build
/// with `swift` or `kotlin` refuses, and what the emitted TypeScript `mcp` server writes of it.
#[cfg(test)]
#[cfg(not(any(feature = "swift", feature = "kotlin")))]
#[macro_use]
#[path = "service_schema_emitted_client_tests/carillon_ledger_mcp_service.rs"]
mod carillon_ledger_mcp_service;

#[cfg(test)]
#[cfg(not(any(feature = "swift", feature = "kotlin")))]
#[path = "service_schema_emitted_client_tests/carillon_ledger_mcp_dispatcher.rs"]
mod carillon_ledger_mcp_dispatcher;

#[cfg(all(test, not(any(feature = "swift", feature = "kotlin"))))]
use carillon_ledger_mcp_service::{
    CarillonLedgerMcpService, CarillonLedgerMcpServiceSchema, carillon_ledger_mcp_service_schema,
};

#[cfg(test)]
#[cfg(not(any(feature = "swift", feature = "kotlin")))]
mod published_ledger {
    built_and_read_back!(carillon_ledger_mcp_dispatcher);
}

/// Structs that hold no key on the wire, strict and `nonstrict`.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/empty_struct_models.rs"]
mod empty_struct_models;

/// Those structs read by Zod, Dart, Kotlin and Swift beside serde.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_empty_structs.rs"]
mod run_empty_structs;

/// Enums with a braced variant serde reads no member of, under each tagging, strict and
/// `nonstrict`.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/empty_variant_models.rs"]
mod empty_variant_models;

/// Those enums read by Zod, Dart, Kotlin and Swift beside serde.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/run_empty_variants.rs"]
mod run_empty_variants;

/// Five MCP services of one operation each, whose emitted servers and clients write each helper
/// only where something calls it.
#[cfg(test)]
#[path = "service_schema_emitted_client_tests/mcp_note_services.rs"]
mod mcp_note_services;

#[cfg(test)]
use mcp_note_services::{
    NoteBlocksService, NoteCountService, NoteGreetingService, NoteGroupedService,
    NotePreviewService, NoteReviewService, note_blocks_service_schema, note_count_service_schema,
    note_greeting_service_schema, note_grouped_service_schema, note_preview_service_schema,
    note_review_service_schema,
};

/// `dart analyze` over the Dart server and client of each of those services.
#[cfg(test)]
#[cfg(feature = "dart")]
#[path = "service_schema_emitted_client_tests/run_dart_mcp_notes.rs"]
mod run_dart_mcp_notes;

/// The Kotlin server and client and the Swift client of each of those services, read for a
/// declaration nothing calls.
#[cfg(test)]
#[cfg(any(feature = "kotlin", feature = "swift"))]
#[path = "service_schema_emitted_client_tests/mcp_note_declarations.rs"]
mod mcp_note_declarations;

/// What a draft's issues answer as a `validate()` that makes no value.
#[cfg(any(feature = "dart", feature = "kotlin", feature = "swift"))]
pub(crate) fn judged_issues(found: Vec<String>) -> Result<(), Vec<String>> {
    if found.is_empty() { Ok(()) } else { Err(found) }
}
