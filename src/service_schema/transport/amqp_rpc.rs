//! The AMQP request-and-reply transport: three inert macros, `{service}_amqp_rpc_dispatcher!`,
//! `{service}_amqp_rpc_client!` and `{service}_amqp_rpc_server!`, and nothing compiled where the
//! service is declared.
//!
//! Three macros rather than one, because the halves of a service usually live in different crates:
//! a crate that calls the service can see the contract but has no business seeing the server's
//! backend, a server crate has no use for a client, and a crate that only wants `dispatch` — a
//! hand-rolled adapter, or a test with no broker in reach — has no business seeing `lapin`, `tokio`
//! or `futures` either. Each is invoked and placed by the half that wants it, none drags in
//! another, and a crate that wants more than one places more than one.
//!
//! # The server: what the dispatcher cannot grow into
//!
//! `{service}_amqp_rpc_server!` emits everything the dispatcher does, plus the pieces that turn a
//! real `lapin::Channel` delivery into a call on an implementation: `Context`, a `ReplyHandle` that
//! implements the dispatcher's own `Reply`, the wire framing a reply is built through,
//! `serve_until`, the consumer loop itself, and `serve_deliveries`, the loop it runs with the
//! broker taken out. [`dispatcher_items`] is the one emitter both the
//! dispatcher and the server macro build `dispatch` from, so the two can never answer one message
//! two different ways.
//!
//! A reply's body is the payload alone: the value, the declared error or the fault, exactly as
//! `dispatch` wrote it. Everything else is AMQP metadata — which of the three it is in the `type`
//! property, the correlation id in `correlation_id`, and `is_error` and every `header_out` value in
//! the headers table.
//!
//! A crate that places the server macro is the one crate on the bus: it names `lapin`, `tokio` and
//! `futures` in its own manifest, beside `serde`, `serde_json`, `serde_path_to_error` and
//! `tracing`, because the items below call all seven.
//!
//! # The dispatcher: what one arm does, and in what order
//!
//! Deserialize the payload into the operation's message, run *that message's own* `validate()`,
//! call the implementation behind a panic guard, answer. The order is the point: **an
//! implementation may assume its incoming message is valid, because an invalid one never reaches
//! it.** A payload that will not deserialize, a message that fails validation, an operation name
//! nothing recognises and a handler that panicked are all faults, and a fault goes through the
//! reply handle like any other answer rather than becoming a return value the transport has to
//! interpret.
//!
//! A request-and-reply arm calls exactly one of `send` and `fault`. A one-way arm calls neither
//! once its implementation has been entered, so nothing about replying appears on a path that
//! never replies. Acknowledgement is the transport's, not the handle's — `dispatch` returns
//! nothing, so the adapter that called it still holds the delivery and acknowledges once dispatch
//! is done. That placement is why the panic guard exists rather than being an extra: a panic
//! unwinding out of `dispatch` never reaches the acknowledgement, and the bus this was measured
//! against has no `nack`, no dead-letter exchange, no message TTL and no timeout to settle the
//! delivery in its place.
//!
//! # The headers channel: `header_in` and `header_out` over the AMQP headers table
//!
//! `#[service_schema_op(http(...))]`'s `header_in`/`header_out` bindings are not HTTP-only: every
//! transport carries them over whatever header-shaped channel it has, and AMQP's is the message's
//! own basic-properties headers table. [`Transport::notify`](super::Transport) and `::request`
//! carry a `headers: Vec<(String, String)>` beside the payload for exactly this — one JSON-encoded
//! entry per `header_in` binding outbound, and `request`'s answer carries the reply's own headers
//! back the same way. `IncomingMessage` carries the request leg's headers alongside its payload,
//! and `Reply::send` carries the reply leg's headers alongside its outcome.
//!
//! An arm reads each `header_in` value off the incoming headers before calling the implementation
//! — a value that will not decode as the bound argument's declared type is refused the same way an
//! invalid payload is, naming the header rather than a payload field — and passes it as the extra
//! argument the operation declared beside its message. A `header_out`-bound success type is a
//! tuple; the arm sends the response alone as the success and writes every element after it into the
//! reply's headers, JSON-encoded. The client mirrors both directions: it encodes each `header_in`
//! argument into `headers` before the call, and decodes `request`'s returned headers back into the
//! tuple `header_out` declared. An operation naming no `http(...)` group carries an empty
//! `headers` list either way — the channel exists, but nothing reads or writes it.
//!
//! # The client
//!
//! One method per operation, returning the operation's success type or a call error that is either
//! the operation's own error or a fault — one the remote produced, one this client raised against
//! its own outgoing message, or one the transport reported about a call that never landed.
//!
//! ## Three outcomes, two arms
//!
//! A call succeeds, returns the error the operation declared, or produces a fault. `Result` has
//! two arms, so the failure arm carries `CallError<E>`. A Rust service cannot *produce* a fault —
//! its signature admits only its own error type — but a Rust client can *receive* one, because the
//! remote it called produced it.
//!
//! ## Outbound validation comes before the transport, not after it
//!
//! The client runs the outgoing message's own validator first. A failure returns
//! `Err(CallError::Fault(…))` naming the field **without touching the transport**: the operation
//! never ran, so it is not a declared error, and a caller's code is identical whether the fault
//! came from its own validator or from the far end.
//!
//! ## A transport that could not carry the call has somewhere to say so
//!
//! Both transport methods answer a `Result`, the failure arm carrying whatever the transport wants
//! to say in words. Without one, a transport that knows its reply is never coming — a deadline it
//! imposed, a connection that went away — can only panic or hang, and the caller is left holding a
//! call that never completes and no fault to report. The client turns that arm into
//! `ServiceFaultKind::TransportFailure`, so a caller reads a call that did not travel the same way
//! it reads every other defect. Whether a deadline exists at all, and how long it is, stays the
//! transport's: this is where the answer is reported, not where it is decided.
//!
//! ## Reading a fault back
//!
//! `ServiceFault` derives `Serialize` and deliberately not `Deserialize`, so a fault never arrives
//! simply by having been written on the wire. The client deserializes into a private mirror that
//! does derive it and mints the fault through the constructors the service's module publishes. The
//! mirror is the seam; the seal on the fault survives it.
//!
//! ## A client takes no context
//!
//! The trait's context exists for the thing that answers: a logger, and later whatever else an
//! implementation reaches for that has no business being in a message. A caller has no
//! implementation to hand one to, so a client method takes the operation's arguments and nothing
//! else — which is what the generated TypeScript client has always taken.
//!
//! # Why the tokens sit inside a macro
//!
//! Everything below is a stored token sequence in the crate that declares the service, and is
//! compiled only in the crate that invokes the macro. That is what keeps `serde_json` and
//! `tracing` out of the declaring crate's manifest, and what lets a service decline this shape
//! entirely: `IncomingMessage`'s operation-name-over-opaque-bytes routing is one transport model,
//! and a service that asks for no transport is emitted none of it.
//!
//! # Where each macro is placed, and why the placement is the consumer's problem
//!
//! Each macro emits bare items and opens no module of its own, so the caller names the module and
//! two transports in one crate cannot collide. Which module, though, is not free: what a
//! `macro_rules!` body expands to is linted under the *invoking* crate's levels, and three of the
//! lints a strict consumer denies are decided by where they put the invocation rather than by
//! anything emitted here.
//!
//! Each invocation goes in a module of its own **file**, and the `mod` declarations go above the
//! crate's `use` items:
//!
//! ```text
//! // src/lib.rs
//! mod amqp_client;
//! mod amqp_transport;
//!
//! use crate::contract::BillingService;
//! ```
//!
//! ```text
//! // src/amqp_transport.rs
//! declaring_crate::billing_service_amqp_rpc_dispatcher!();
//! ```
//!
//! ```text
//! // src/amqp_client.rs
//! use declaring_crate::{OpenBalanceRequest, OpenBalanceResponse};
//!
//! declaring_crate::billing_service_amqp_rpc_client!();
//! ```
//!
//! An inline `mod amqp_transport { … }` earns `clippy::inline_modules`; a `mod` written below a
//! `use` earns `clippy::arbitrary_source_item_ordering`; and reaching the author's own types
//! through `use declaring_crate::*;` earns `clippy::wildcard_imports`. The client module names
//! them one by one instead — the messages, the successes and the errors a method signature
//! spells, which the expansion writes exactly as the author wrote them.
//!
//! A consumer is free to publish either module: what they publish is documented, and nothing in
//! it publishes a field or answers a `Result` without saying under `# Errors` what the failure arm
//! holds.
//!
//! # The declaring crate invokes by bare name, never by path
//!
//! A crate that declares a service *and* places one of its halves reaches the macro by its bare
//! name in textual scope — `billing_service_amqp_rpc_dispatcher!();` below the declaration, with
//! `#[macro_use] mod contract;` carrying it out of a submodule. Both `crate::…!()` and
//! `use crate::…;` are refused there, a proc macro having been what defined the macro:
//!
//! ```text
//! error: macro-expanded `macro_export` macros from the current crate cannot be referred to by absolute paths
//!    = note: `#[deny(macro_expanded_macro_exports_accessed_by_absolute_paths)]` (part of `#[deny(future_incompatible)]`) on by default
//! ```
//!
//! Any other crate reaches either macro by path, as above.
//!
//! # Where a path inside the macro resolves
//!
//! Paths in a `macro_rules!` body resolve at the *invocation* site, so the two kinds are spelled
//! apart. Everything tixschema generated is reached through `$crate::` — the trait at the scope the
//! author declared it in, and the fault, the envelope, the message aliases and the per-operation
//! validators inside `$crate::{service}_schema` — which resolves in the crate that *defined* the
//! macro. Every runtime crate is reached through a leading `::` and resolves in the invoking crate,
//! which is therefore the one that names it: `::serde`, `::serde_json`, `::serde_path_to_error`,
//! `::tracing`, `::core` and `::std` for the dispatcher, `::serde`, `::serde_json`,
//! `::serde_path_to_error` and `::core` for the client. The client
//! reaches no `::tracing` — nothing there catches a panic, so nothing there has anything to write
//! down, and a caller that only wants to make calls names one crate fewer than a crate that answers
//! them.
//!
//! What each macro writes itself is named bare: those items land in the module the caller supplied
//! and exist nowhere else. The dispatcher's are `IncomingMessage`, the `Reply` handle, the panic
//! guard and the reader that classifies a serde refusal; the client's are the `Transport` trait,
//! the fault mirror, the client type and the reader that turns one envelope into three outcomes.
//! The two sets do not overlap, so a crate that wants both can place them in one module.
//!
//! Four of those are emitted only where the service reaches them, `dead_code` being an error in
//! plenty of consumers' builds and unfixable from where they stand. The panic guard and the
//! refusal reader are an arm's, so a service declaring no operation is emitted neither, and its
//! `dispatch` binds neither an implementation nor a context. The fault mirror and the answer
//! reader read a reply, so a service declaring only one-way operations is emitted neither.
//!
//! Each macro's items are emitted types first, then `impl` blocks, then functions — the grouping
//! `clippy::arbitrary_source_item_ordering` asks for by default, which costs nothing to hold and
//! which a function emitted above a type would break for every consumer at once.
//!
//! A type the *author* wrote is the one thing spelled as they wrote it: `Vec<Slug>` and `String`
//! share no crate prefix that would be true of both. The module the client macro is invoked in
//! supplies them, exactly as the service's own module supplies them through its `use super::*` —
//! and a caller has them in scope regardless, having to build the messages it sends.
//!
//! `#[macro_export]` puts each macro at the declaring crate's root whatever module it was written
//! in, and `$crate` reads from that same root — so a service declared in a submodule is reached by
//! the names it hoists there. Two of them are the declaration's own and are checked where it is
//! written: the service's generated module, which everything below the dispatcher is reached
//! through, and the trait, which the dispatcher's `where` clause binds. `support::root_anchors`
//! resolves both at the declaration, so a crate that leaves either unreachable stops compiling
//! itself rather than breaking every crate that goes on to invoke a macro. The client adds no
//! class of its own: it builds each message the macro declared through that module's own
//! `{Operation}Message` alias, the same path the dispatcher reads one through, so the module is the
//! whole of what it reaches. A service declared at the crate root hoists nothing.

use super::Transport;
use crate::service_schema::parse::{
    HeaderIn, MultipartPart, OperationDef, OperationInputs, OperationOutcome, ServiceDef,
    argument_local, is_unit_type, option_inner, tuple_elements,
};
use crate::service_schema::support::{
    exhaustiveness, message_alias_ident, message_reader_ident, message_validator_ident,
    module_ident, unit_value,
};
use proc_macro2::TokenStream;
use quote::{format_ident, quote};
use syn::{Ident, Type};

/// The names the service's own module publishes that the client writes, each spelled so it resolves
/// from the crate the macro is invoked in.
///
/// `pub(super)`: a client answers a call the same three ways whatever the wire underneath it, so
/// `http_rest`'s own client builds this the same way rather than restating the three paths.
pub(super) struct Generated {
    pub call_error: TokenStream,
    pub fault: TokenStream,
    pub module: Ident,
}

impl Generated {
    pub(super) fn of(module: Ident) -> Self {
        Self {
            call_error: quote! { $crate::#module::CallError },
            fault: quote! { $crate::#module::ServiceFault },
            module,
        }
    }
}

pub fn emit(service: &ServiceDef, transport: Transport, non_exhaustive: bool) -> TokenStream {
    let dispatcher = dispatcher_macro(service, transport);
    let client = client_macro(service, transport);
    let server = server_macro(service, transport, non_exhaustive);
    quote! {
        #dispatcher
        #client
        #server
    }
}

/// The readers that turn one answer off the wire into the three outcomes a call has: the ordinary
/// one, for every success type but the unit type; and the unit-only one, `ok` alone answering it
/// since `()` needs nothing carried to exist. Each is emitted only where an operation reaches it —
/// `declares_an_ordinary_reply` and `declares_a_unit_reply` read the same [`takes_unit_answer`]
/// judgement [`client_answer`] branches on, so the two cannot drift apart into one reader emitted
/// dead or a branch calling one that was never written.
pub(super) fn answer_reader(service: &ServiceDef, generated: &Generated) -> TokenStream {
    let Generated {
        call_error,
        fault,
        module,
    } = generated;
    let ordinary = declares_an_ordinary_reply(service).then(|| {
        quote! {
            /// The three outcomes, read out of one envelope: the value, the error the operation
            /// declared, or a fault. An envelope that contradicts itself — `ok` with no value, or
            /// a failure with no error — is itself a defect and becomes a fault.
            fn read_answer<S, E>(operation: &str, encoded: &[u8]) -> ::core::result::Result<S, #call_error<E>>
            where
                S: ::serde::de::DeserializeOwned,
                E: ::serde::de::DeserializeOwned,
            {
                let answered = match read_reply::<
                    $crate::#module::Answered<S, ReportedError<E>>,
                >(encoded) {
                    ::core::result::Result::Ok(answered) => answered,
                    ::core::result::Result::Err(rejected) => {
                        return ::core::result::Result::Err(#call_error::Fault(#fault::undeserializable_payload(
                            operation,
                            &rejected,
                        )));
                    }
                };
                match answered.carried() {
                    ::core::result::Result::Ok(::core::option::Option::Some(value)) => ::core::result::Result::Ok(value),
                    ::core::result::Result::Ok(::core::option::Option::None) => ::core::result::Result::Err(#call_error::Fault(#fault::undeserializable_payload(
                        operation,
                        "the answer said `ok` and carried no value",
                    ))),
                    ::core::result::Result::Err(::core::option::Option::None) => ::core::result::Result::Err(#call_error::Fault(#fault::undeserializable_payload(
                        operation,
                        "the answer said it had failed and carried no error",
                    ))),
                    ::core::result::Result::Err(::core::option::Option::Some(ReportedError::Fault(tagged))) => {
                        ::core::result::Result::Err(#call_error::Fault(tagged.reported(operation)))
                    }
                    ::core::result::Result::Err(::core::option::Option::Some(ReportedError::Operation(declared))) => {
                        ::core::result::Result::Err(#call_error::Operation(declared))
                    }
                }
            }
        }
    });
    let unit = declares_a_unit_reply(service).then(|| {
        quote! {
            /// The unit-success outcome, read out of one envelope: `ok` alone, the error the
            /// operation declared, or a fault. `value` is never read, whatever it holds.
            fn read_unit_answer<E>(operation: &str, encoded: &[u8]) -> ::core::result::Result<(), #call_error<E>>
            where
                E: ::serde::de::DeserializeOwned,
            {
                let answered = match read_reply::<
                    $crate::#module::Answered<::serde::de::IgnoredAny, ReportedError<E>>,
                >(encoded) {
                    ::core::result::Result::Ok(answered) => answered,
                    ::core::result::Result::Err(rejected) => {
                        return ::core::result::Result::Err(#call_error::Fault(#fault::undeserializable_payload(
                            operation,
                            &rejected,
                        )));
                    }
                };
                match answered.carried_unit() {
                    ::core::result::Result::Ok(()) => ::core::result::Result::Ok(()),
                    ::core::result::Result::Err(::core::option::Option::None) => ::core::result::Result::Err(#call_error::Fault(#fault::undeserializable_payload(
                        operation,
                        "the answer said it had failed and carried no error",
                    ))),
                    ::core::result::Result::Err(::core::option::Option::Some(ReportedError::Fault(tagged))) => {
                        ::core::result::Result::Err(#call_error::Fault(tagged.reported(operation)))
                    }
                    ::core::result::Result::Err(::core::option::Option::Some(ReportedError::Operation(declared))) => {
                        ::core::result::Result::Err(#call_error::Operation(declared))
                    }
                }
            }
        }
    });
    let reading = (ordinary.is_some() || unit.is_some()).then(reply_reader);
    quote! {
        #ordinary
        #unit
        #reading
    }
}

/// Reads a reply as a `T`, naming the dotted path of the value serde refused ahead of serde's own
/// sentence.
pub(super) fn reply_reader() -> TokenStream {
    quote! {
        fn read_reply<T>(encoded: &[u8]) -> ::core::result::Result<T, ::std::string::String>
        where
            T: ::serde::de::DeserializeOwned,
        {
            let mut reader = ::serde_json::Deserializer::from_slice(encoded);
            match ::serde_path_to_error::deserialize::<_, T>(&mut reader) {
                ::core::result::Result::Ok(read) => reader
                    .end()
                    .map(|()| read)
                    .map_err(|rejected| rejected.to_string()),
                ::core::result::Result::Err(refused) => {
                    let steps: ::std::vec::Vec<::std::string::String> = refused
                        .path()
                        .iter()
                        .filter_map(|step| match step {
                            ::serde_path_to_error::Segment::Seq { index } => {
                                ::core::option::Option::Some(index.to_string())
                            }
                            ::serde_path_to_error::Segment::Map { key } => {
                                ::core::option::Option::Some(key.clone())
                            }
                            ::serde_path_to_error::Segment::Enum { variant } => {
                                ::core::option::Option::Some(variant.clone())
                            }
                            ::serde_path_to_error::Segment::Unknown => ::core::option::Option::None,
                        })
                        .collect();
                    let said = refused.inner().to_string();
                    ::core::result::Result::Err(if steps.is_empty() {
                        said
                    } else {
                        format!("'{}': {said}", steps.join("."))
                    })
                }
            }
        }
    }
}

/// What one operation's client method answers. `pub(super)`: the shape does not turn on the wire
/// underneath it, so `http_rest`'s client reads the same answer type off the same declaration.
pub(super) fn answers(operation: &OperationDef, generated: &Generated) -> TokenStream {
    let Generated {
        call_error,
        fault,
        module: _module,
    } = generated;
    match &operation.outcome {
        OperationOutcome::OneWay => quote! { ::core::result::Result<(), #fault> },
        OperationOutcome::Reply { error, success } => {
            quote! { ::core::result::Result<#success, #call_error<#error>> }
        }
    }
}

/// The `Reply` outcome's own `settled` arm: send on success, splitting the declared `header_out`
/// and `error_header_out` tuples back apart first where either is non-empty; fault on panic.
fn reply_settled_block(
    module: &Ident,
    wire: &str,
    called: &TokenStream,
    operation: &OperationDef,
    error: &Type,
    success: &Type,
) -> TokenStream {
    let success_names = header_out_names(operation);
    let error_names = error_header_out_names(operation);
    if success_names.is_empty() && error_names.is_empty() {
        return quote! {
            match #called {
                ::core::result::Result::Ok(answered) => {
                    reply
                        .send(answered, ::std::vec::Vec::new())
                        .await
                }
                ::core::result::Result::Err(panicked) => {
                    record_panic(#wire, &panicked);
                    reply
                        .fault($crate::#module::ServiceFault::handler_panic(#wire, &panicked))
                        .await
                }
            }
        };
    }
    let ok_arm = if success_names.is_empty() {
        quote! { ::core::result::Result::Ok(value) => ::core::result::Result::Ok(value), }
    } else {
        let idents = header_out_idents(success_names);
        let elements: Vec<&Type> = tuple_elements(success).into_iter().flatten().collect();
        let element_types: Vec<&Type> = elements.iter().skip(1).copied().collect();
        let pushed = header_pushed_stmts(success_names, &idents, &element_types);
        quote! {
            ::core::result::Result::Ok((value, #(#idents),*)) => {
                #(#pushed)*
                ::core::result::Result::Ok(value)
            }
        }
    };
    let err_arm = if error_names.is_empty() {
        quote! { ::core::result::Result::Err(declared) => ::core::result::Result::Err(declared), }
    } else {
        let idents = header_out_idents(error_names);
        let elements: Vec<&Type> = tuple_elements(error).into_iter().flatten().collect();
        let element_types: Vec<&Type> = elements.iter().skip(1).copied().collect();
        let pushed = header_pushed_stmts(error_names, &idents, &element_types);
        quote! {
            ::core::result::Result::Err((declared, #(#idents),*)) => {
                #(#pushed)*
                ::core::result::Result::Err(declared)
            }
        }
    };
    quote! {
        match #called {
            ::core::result::Result::Ok(answered) => {
                let mut headers: ::std::vec::Vec<(::std::string::String, ::std::string::String)> = ::std::vec::Vec::new();
                let answered = match answered {
                    #ok_arm
                    #err_arm
                };
                reply
                    .send(answered, headers)
                    .await
            }
            ::core::result::Result::Err(panicked) => {
                record_panic(#wire, &panicked);
                reply
                    .fault($crate::#module::ServiceFault::handler_panic(#wire, &panicked))
                    .await
            }
        }
    }
}

/// One arm: deserialize, validate, call behind the panic guard, record and answer. Every fault path
/// names the wire name rather than what arrived, this arm being the one that answered to it.
/// `framed` says the message sits under the `payload` key of the bytes held, as a WebSocket frame
/// carries it.
pub(super) fn arm(module: &Ident, operation: &OperationDef, framed: bool) -> TokenStream {
    let wire = &operation.wire_name;
    let reader = message_reader_ident(operation);
    let validator = message_validator_ident(operation);
    let call = call_arguments(operation);
    let method = &operation.ident;
    let header_reads = header_in_reads(module, operation);
    let called = quote! { caught(move || svc.#method(ctx #(, #call)*)).await };
    let held = held_bytes(framed);
    let (declared, read) = if framed {
        framed_payload_reader(module, operation)
    } else {
        (
            TokenStream::new(),
            quote! { read_tracked(&mut payload, |tracked| $crate::#module::#reader(tracked)) },
        )
    };
    let settled = match &operation.outcome {
        OperationOutcome::OneWay => quote! {
            if let ::core::result::Result::Err(panicked) = #called {
                record_panic(#wire, &panicked);
            }
        },
        OperationOutcome::Reply { error, success } => {
            reply_settled_block(module, wire, &called, operation, error, success)
        }
    };
    quote! {
        #wire => {
            #declared
            // The message is read with no judgement of its own, and the validator answers next.
            let mut payload = ::serde_json::Deserializer::from_slice(message.#held());
            let received = match #read
                .and_then(|read| payload.end().map(|()| read).map_err(|error| Refusal {
                    path: ::std::string::String::new(),
                    error,
                }))
            {
                ::core::result::Result::Ok(received) => received,
                ::core::result::Result::Err(rejected) => {
                    return reply.fault(refused_payload(#wire, &rejected)).await;
                }
            };
            if let ::core::result::Result::Err(violations) = $crate::#module::#validator(&received) {
                return reply
                    .fault($crate::#module::ServiceFault::failed_validation(
                        #wire,
                        $crate::#module::violation_issues(&violations),
                    ))
                    .await;
            }
            #header_reads
            #settled
        }
    }
}

/// The items and the expression an arm reads its message through where the bytes are a whole
/// frame: the frame's `payload` alone, and the read, whose refusal names its field from the message
/// down. A frame with no `payload` reads as one whose `payload` is `null`.
fn framed_payload_reader(module: &Ident, operation: &OperationDef) -> (TokenStream, TokenStream) {
    let message = message_alias_ident(operation);
    let reader = message_reader_ident(operation);
    (
        quote! {
            fn read_payload<'de, D>(deserializer: D) -> ::core::result::Result<::core::option::Option<$crate::#module::#message>, D::Error>
            where
                D: ::serde::Deserializer<'de>,
            {
                $crate::#module::#reader(deserializer).map(::core::option::Option::Some)
            }
            #[derive(::serde::Deserialize)]
            struct Framed {
                #[serde(default, deserialize_with = "read_payload")]
                payload: ::core::option::Option<$crate::#module::#message>,
            }
        },
        quote! {
            read_tracked(&mut payload, |tracked| <Framed as ::serde::Deserialize>::deserialize(tracked))
                .map_err(|refused| {
                    let inner = refused.path.strip_prefix("payload").unwrap_or(&refused.path);
                    Refusal {
                        path: inner.strip_prefix('.').unwrap_or(inner).to_owned(),
                        error: refused.error,
                    }
                })
                .and_then(|framed| match framed.payload {
                    ::core::option::Option::Some(carried) => ::core::result::Result::Ok(carried),
                    ::core::option::Option::None => read_tracked(::serde_json::Value::Null, |tracked| $crate::#module::#reader(tracked)),
                })
        },
    )
}

/// The field and the accessor `IncomingMessage` holds its bytes under: `frame` where they are a
/// whole WebSocket frame, `payload` where they are the message alone.
fn held_bytes(framed: bool) -> Ident {
    format_ident!("{}", if framed { "frame" } else { "payload" })
}

/// What the implementation is handed after the context: the message itself where the operation
/// named one, and otherwise the fields of the message declared for it, unpacked into the arguments
/// the operation was written with, followed by one argument per `header_in` binding and one per
/// `part` binding.
pub(super) fn call_arguments(operation: &OperationDef) -> Vec<TokenStream> {
    let mut arguments: Vec<TokenStream> = match &operation.inputs {
        OperationInputs::Empty => Vec::new(),
        OperationInputs::Generated(arguments) => arguments
            .iter()
            .map(|(field, _)| quote! { received.#field })
            .collect(),
        OperationInputs::Named(_) => vec![quote! { received }],
    };
    arguments.extend(header_in_bindings(operation).iter().map(|header| {
        let held = argument_local(&header.parameter);
        quote! { #held }
    }));
    arguments.extend(multipart_part_bindings(operation).iter().map(|part| {
        let held = argument_local(&part.parameter);
        quote! { #held }
    }));
    arguments
}

/// Each header and part argument a client's method takes, moved into its own local before the
/// method writes a local of its own: an argument named `path` or `headers` would otherwise be
/// read as the method's.
fn held_arguments(operation: &OperationDef) -> TokenStream {
    let headers = header_in_bindings(operation)
        .iter()
        .map(|header| &header.parameter);
    let parts = multipart_part_bindings(operation)
        .iter()
        .map(|part| &part.parameter);
    let moved = headers.chain(parts).map(|parameter| {
        let held = argument_local(parameter);
        quote! { let #held = #parameter; }
    });
    quote! { #(#moved)* }
}

/// The arguments an operation's client method takes, and the message they are packed into before it
/// is sent.
pub(super) fn call_message(
    operation: &OperationDef,
    module: &Ident,
) -> (Vec<TokenStream>, TokenStream) {
    let held = held_arguments(operation);
    match &operation.inputs {
        OperationInputs::Empty => {
            let declared = message_alias_ident(operation);
            (
                Vec::new(),
                quote! { #held let sending = $crate::#module::#declared {}; },
            )
        }
        OperationInputs::Generated(arguments) => {
            let declared = message_alias_ident(operation);
            let taken = arguments
                .iter()
                .map(|(field, carried)| quote! { #field: #carried })
                .collect();
            let fields = arguments.iter().map(|(field, _)| field);
            (
                taken,
                quote! { #held let sending = $crate::#module::#declared { #(#fields,)* }; },
            )
        }
        OperationInputs::Named(declared) => (
            vec![quote! { req: #declared }],
            quote! { #held let sending = req; },
        ),
    }
}

/// The client half: the transport seam, the fault mirror, the client type and one method per
/// operation, held as tokens for whoever wants to make calls.
fn client_macro(service: &ServiceDef, transport: Transport) -> TokenStream {
    let contract = &service.ident;
    let client = format_ident!("{contract}Client", span = contract.span());
    let published = super::client_macro_ident(service, transport);
    let generated = Generated::of(module_ident(service));
    let methods = service
        .operations
        .iter()
        .map(|operation| method(operation, &generated));
    let placement = placement_doc(
        &published,
        "amqp_client",
        "use the_contract_crate::{OpenBalanceRequest, OpenBalanceResponse};\n\n\
         the_contract_crate::",
    );
    let macro_doc = format!(
        "The `{contract}` client for the `{}` transport, held as tokens rather than compiled \
         here.\n\n\
         It takes no arguments and emits bare items - the transport seam, the client type and one \
         method per operation - so the module they land in is the invoking crate's to name.\n\n\
         The invoking crate names `serde`, `serde_json` and `serde_path_to_error` in its own \
         manifest, the expansion calling all three. It names no `tracing`: nothing here catches a \
         panic, so nothing here has anything to write down.\n\n\
         {placement}\n\n\
         The `use` names the types the author declared one by one - the messages, the successes \
         and the errors a method signature spells, which this expansion writes exactly as they \
         were written there. `use the_contract_crate::*;` would resolve the same names and earn \
         the consumer a `clippy::wildcard_imports` they cannot fix from where they stand.",
        transport.name()
    );
    let client_doc = format!(
        "A `{contract}` caller, over any transport that can send an operation name beside a \
         payload.\n\n\
         Every operation on the trait has a method here, taking that operation's arguments and \
         nothing else: the context is the implementation's and never reaches a caller. A \
         request-and-reply operation answers `Result<Success, CallError<Error>>`; a one-way \
         operation answers nothing beyond the send, save for the fault it owes when the message it \
         was handed fails its own validation or the transport could not put it out."
    );
    let seam = transport_trait(contract);
    // A fault and an answer both arrive in a reply, so the mirror, its readers and the answer
    // reader are emitted only where an operation answers.
    let (mirror, minting, reader) = if declares_a_reply(service) {
        (
            fault_mirror(),
            fault_mirror_readers(&generated),
            answer_reader(service, &generated),
        )
    } else {
        (TokenStream::new(), TokenStream::new(), TokenStream::new())
    };
    // The decoder reads a `header_out` value off the reply's own headers, once the response has
    // come back.
    let header_decode = declares_header_out(service)
        .then(header_decoder)
        .unwrap_or_default();
    quote! {
        #[doc = #macro_doc]
        #[macro_export]
        macro_rules! #published {
            () => {
                #seam
                #mirror

                #[doc = #client_doc]
                pub struct #client<T: Transport> {
                    transport: T,
                }

                #minting

                impl<T: Transport> #client<T> {
                    /// Binds a client to a transport.
                    pub const fn new(transport: T) -> Self {
                        Self { transport }
                    }

                    /// The transport this client was bound to.
                    pub const fn transport(&self) -> &T {
                        &self.transport
                    }
                }

                // The operations sit apart, under the `Sync` a call's future needs: a borrow held
                // across an await is `Send` only where what it borrows is `Sync`.
                impl<T: Transport + ::core::marker::Sync> #client<T> {
                    #(#methods)*
                }

                #reader
                #header_decode
            };
        }
    }
}

/// The constants [`consumer_loop`]'s `serve_until` is built from.
fn consumer_loop_consts() -> TokenStream {
    quote! {
        /// Where the operation travels: beside the payload, never inside it.
        pub const OPERATION_NAME_HEADER: &str = "operation-name";
        const MAX_PRIORITY: i32 = 10;
    }
}

/// `Stopped`, the one type [`consumer_loop`]'s `serve_until` answers with.
fn consumer_loop_type(non_exhaustive: bool) -> TokenStream {
    let sealed = exhaustiveness(non_exhaustive);
    quote! {
        /// Why [`serve_until`] returned.
        #[derive(Clone, Copy, Debug, Eq, PartialEq)]
        #sealed
        pub enum Stopped {
            /// `shutdown` completed: the consumer was cancelled, no delivery was started after
            /// it, and every delivery already started was dispatched and acknowledged first.
            ShutdownRequested,
            /// The broker closed the consumer; every delivery already started was dispatched and
            /// acknowledged first.
            ConsumerClosed,
        }
    }
}

/// The consumer loop: `serve_until`, and `serve_delivery`, the one delivery's worth of work it
/// hands [`consumer_loop_driver`]'s `serve_deliveries`. [`consumer_loop_helpers`] is the private
/// helpers a delivery passes through on its way to [`dispatch`](dispatcher_items) and back — split
/// out only so that no function runs long.
fn consumer_loop(contract: &Ident) -> TokenStream {
    quote! {
        /// Serves `service` on `queue` until `shutdown` completes or the broker closes the
        /// consumer, dispatching up to `prefetch` deliveries at once.
        ///
        /// `prefetch` is both how many unacknowledged deliveries the broker hands this consumer
        /// and how many are dispatched at the same time, so none waits behind another. They run
        /// concurrently on the task awaiting this future, not in parallel: a handler that blocks
        /// its thread holds up every other one.
        ///
        /// # Errors
        ///
        /// When the queue cannot be declared or consumed. A delivery that cannot be read or
        /// acknowledged is logged and the loop carries on.
        pub async fn serve_until<S, F>(
            channel: &::lapin::Channel,
            queue: &str,
            service: &S,
            prefetch: ::core::num::NonZeroU16,
            shutdown: F,
        ) -> ::core::result::Result<Stopped, ::lapin::Error>
        where
            S: $crate::#contract<Context> + ::core::marker::Sync,
            F: ::core::future::Future<Output = ()> + ::core::marker::Send,
        {
            declare(channel, queue).await?;
            channel
                .basic_qos(prefetch.get(), ::lapin::options::BasicQosOptions::default())
                .await?;
            let deliveries = channel
                .basic_consume(
                    ::lapin::types::ShortString::from(queue),
                    ::lapin::types::ShortString::from(""),
                    ::lapin::options::BasicConsumeOptions::default(),
                    ::lapin::types::FieldTable::default(),
                )
                .await?;
            ::tracing::info!(queue, prefetch = prefetch.get(), "serving");

            let consumer_tag = deliveries.tag();
            ::core::result::Result::Ok(serve_deliveries(
                deliveries,
                prefetch,
                shutdown,
                stop_consuming(channel, consumer_tag, queue),
                |delivered| serve_delivery(channel, queue, service, delivered),
            )
            .await)
        }

        /// Dispatches one delivery and acknowledges it once dispatch is done with it.
        async fn serve_delivery<S>(
            channel: &::lapin::Channel,
            queue: &str,
            service: &S,
            delivered: ::core::result::Result<::lapin::message::Delivery, ::lapin::Error>,
        ) where
            S: $crate::#contract<Context> + ::core::marker::Sync,
        {
            match delivered {
                ::core::result::Result::Ok(mut delivery) => {
                    let payload = ::core::mem::take(&mut delivery.data);
                    let ::core::option::Option::Some(operation) = operation_name(&delivery) else {
                        reject_unaddressed(&delivery).await;
                        return;
                    };
                    let reply = ReplyHandle {
                        channel,
                        correlation_id: delivery.properties.correlation_id().clone(),
                        reply_to: delivery.properties.reply_to().clone(),
                    };
                    let ctx = Context {
                        logger: ::tracing::info_span!(
                            "amqp_service",
                            queue,
                            operation = operation.as_str()
                        ),
                    };
                    let headers = incoming_headers(&delivery);
                    let message = IncomingMessage::new(operation, payload, headers);
                    dispatch(service, &ctx, &message, &reply).await;
                    acknowledge(&delivery).await;
                }
                ::core::result::Result::Err(lost) => {
                    ::tracing::error!(error = %lost, queue, "a delivery could not be read");
                }
            }
        }
    }
}

/// `serve_deliveries`, the loop [`consumer_loop`]'s `serve_until` runs, generic over everything a
/// broker would supply so that a test drives it with no broker at all.
fn consumer_loop_driver() -> TokenStream {
    quote! {
        /// The loop [`serve_until`] runs, with the broker taken out: handles up to `limit` items
        /// of `deliveries` at once, each finishing in its own time, until `shutdown` completes or
        /// `deliveries` ends. Once `shutdown` completes no item is started and `stop` runs beside
        /// the drain; either way, every item already started finishes before this returns.
        pub async fn serve_deliveries<Delivered, Shutdown, Stop, Handle, Handled>(
            deliveries: Delivered,
            limit: ::core::num::NonZeroU16,
            shutdown: Shutdown,
            stop: Stop,
            mut handle: Handle,
        ) -> Stopped
        where
            Delivered: ::futures::Stream,
            Shutdown: ::core::future::Future<Output = ()>,
            Stop: ::core::future::Future<Output = ()>,
            Handle: ::core::ops::FnMut(Delivered::Item) -> Handled,
            Handled: ::core::future::Future<Output = ()>,
        {
            let mut deliveries = ::core::pin::pin!(deliveries);
            let mut shutdown = ::core::pin::pin!(shutdown);
            let mut started = ::futures::stream::FuturesUnordered::new();
            // Shutdown is read first on every turn, so it is noticed even while every slot is
            // busy and the deliveries are not being read at all.
            let stopped = loop {
                let room = started.len() < usize::from(limit.get());
                ::tokio::select! {
                    biased;
                    () = &mut shutdown => break Stopped::ShutdownRequested,
                    ::core::option::Option::Some(()) = ::futures::StreamExt::next(&mut started) => {}
                    delivered = ::futures::StreamExt::next(&mut deliveries), if room => {
                        match delivered {
                            ::core::option::Option::Some(delivered) => started.push(handle(delivered)),
                            ::core::option::Option::None => break Stopped::ConsumerClosed,
                        }
                    }
                }
            };

            let finishing = async {
                while ::futures::StreamExt::next(&mut started).await.is_some() {}
            };
            if stopped == Stopped::ShutdownRequested {
                ::futures::future::join(stop, finishing).await;
            } else {
                finishing.await;
            }
            stopped
        }
    }
}

/// The private helpers [`consumer_loop`]'s `serve_until` passes a delivery through: declaring the
/// queue, settling a delivery once dispatch is done with it, and reading the operation off a
/// delivery's headers.
fn consumer_loop_helpers() -> TokenStream {
    quote! {
        /// The declaration every service on this bus makes for its own queue: durable, with a
        /// priority ceiling.
        async fn declare(
            channel: &::lapin::Channel,
            queue: &str,
        ) -> ::core::result::Result<::lapin::Queue, ::lapin::Error> {
            let mut arguments = ::lapin::types::FieldTable::default();
            arguments.insert(
                ::lapin::types::ShortString::from("x-max-priority"),
                ::lapin::types::AMQPValue::LongInt(MAX_PRIORITY),
            );

            channel
                .queue_declare(
                    ::lapin::types::ShortString::from(queue),
                    ::lapin::options::QueueDeclareOptions {
                        durable: true,
                        ..::lapin::options::QueueDeclareOptions::default()
                    },
                    arguments,
                )
                .await
        }

        /// Tells the broker to stop pushing, so what is still queued stays there.
        async fn stop_consuming(
            channel: &::lapin::Channel,
            consumer_tag: ::lapin::types::ShortString,
            queue: &str,
        ) {
            if let ::core::result::Result::Err(refused) = channel
                .basic_cancel(consumer_tag, ::lapin::options::BasicCancelOptions::default())
                .await
            {
                ::tracing::error!(error = %refused, queue, "the consumer could not be cancelled");
            }
        }

        /// Settles the delivery, dispatch being done with it.
        async fn acknowledge(delivery: &::lapin::message::Delivery) {
            if let ::core::result::Result::Err(refused) = delivery
                .acker
                .ack(::lapin::options::BasicAckOptions::default())
                .await
            {
                ::tracing::error!(
                    error = %refused,
                    delivery_tag = delivery.delivery_tag,
                    "a delivery could not be acknowledged and will be redelivered when the \
                     channel closes",
                );
            }
        }

        /// Drops a delivery that named no operation. It is a defect at the publisher — every
        /// publisher on this bus sets the header — so it is logged at error level and meant to be
        /// seen.
        async fn reject_unaddressed(delivery: &::lapin::message::Delivery) {
            ::tracing::error!(
                delivery_tag = delivery.delivery_tag,
                correlation_id = delivery
                    .properties
                    .correlation_id()
                    .as_ref()
                    .map(::lapin::types::ShortString::as_str)
                    .unwrap_or_default(),
                header = OPERATION_NAME_HEADER,
                "a delivery carried no operation-name header and was rejected without being \
                 dispatched",
            );
            if let ::core::result::Result::Err(refused) = delivery
                .acker
                .reject(::lapin::options::BasicRejectOptions { requeue: false })
                .await
            {
                ::tracing::error!(error = %refused, "an unaddressed delivery could not be rejected");
            }
        }

        /// The operation this delivery names, read from its header and from nowhere else.
        ///
        /// Both string encodings are accepted because a publisher chooses one and the choice is
        /// invisible to it.
        fn operation_name(delivery: &::lapin::message::Delivery) -> ::core::option::Option<::std::string::String> {
            let headers = delivery.properties.headers().as_ref()?;

            match headers.inner().get(OPERATION_NAME_HEADER)? {
                ::lapin::types::AMQPValue::LongString(named) => ::core::option::Option::Some(named.to_string()),
                ::lapin::types::AMQPValue::ShortString(named) => ::core::option::Option::Some(named.to_string()),
                _ => ::core::option::Option::None,
            }
        }

        /// Every header this delivery carried, as `(name, value)` text pairs — what a `header_in`
        /// binding reads from. A value not carried as text is left out rather than guessed at,
        /// there being no header binding this bus writes any other way.
        fn incoming_headers(delivery: &::lapin::message::Delivery) -> ::std::vec::Vec<(::std::string::String, ::std::string::String)> {
            let ::core::option::Option::Some(headers) = delivery.properties.headers().as_ref() else {
                return ::std::vec::Vec::new();
            };
            headers
                .inner()
                .iter()
                .filter_map(|(name, value)| {
                    let text = match value {
                        ::lapin::types::AMQPValue::LongString(text) => text.to_string(),
                        ::lapin::types::AMQPValue::ShortString(text) => text.to_string(),
                        _ => return ::core::option::Option::None,
                    };
                    ::core::option::Option::Some((name.to_string(), text))
                })
                .collect()
        }
    }
}

/// Whether the service declares an operation that answers, which is what reads a reply back and
/// therefore the only thing that needs a fault mirror or an answer reader.
pub(super) fn declares_a_reply(service: &ServiceDef) -> bool {
    service.operations.iter().any(|operation| {
        matches!(
            &operation.outcome,
            OperationOutcome::Reply {
                error: _error,
                success: _success
            }
        )
    })
}

/// Whether a request-and-reply operation's success is a unit success (`()`, or a recorded unit
/// struct) and carries no `header_out` — the shape whose client answer reads `ok` alone.
fn takes_unit_answer(operation: &OperationDef) -> bool {
    matches!(
        &operation.outcome,
        OperationOutcome::Reply { success, error: _error } if is_unit_type(success)
    ) && header_out_shape(operation).is_none()
}

/// Whether the service declares an operation [`takes_unit_answer`] of, which is what needs the
/// client's unit-only answer reader.
pub(super) fn declares_a_unit_reply(service: &ServiceDef) -> bool {
    service.operations.iter().any(takes_unit_answer)
}

/// Whether the service declares a request-and-reply operation that does not
/// [`take a unit answer`](takes_unit_answer), which is what needs the ordinary answer reader.
pub(super) fn declares_an_ordinary_reply(service: &ServiceDef) -> bool {
    service.operations.iter().any(|operation| {
        matches!(
            &operation.outcome,
            OperationOutcome::Reply {
                error: _error,
                success: _success
            }
        ) && !takes_unit_answer(operation)
    })
}

/// Whether the service declares an operation whose `http(...)` group claims at least one
/// incoming header, which is what needs a decoder for it on whichever side reads one.
pub(super) fn declares_header_in(service: &ServiceDef) -> bool {
    service.operations.iter().any(|operation| {
        operation
            .http
            .as_ref()
            .is_some_and(|binding| !binding.header_in.is_empty())
    })
}

/// Whether the service declares an operation that writes at least one outgoing header - a
/// success-side `header_out` or an error-side `error_header_out` alike.
pub(super) fn declares_header_out(service: &ServiceDef) -> bool {
    service.operations.iter().any(|operation| {
        operation.http.as_ref().is_some_and(|binding| {
            !binding.header_out.is_empty() || !binding.error_header_out.is_empty()
        })
    })
}

/// Everything a dispatcher emits between its macro's opening brace and its closing one:
/// `IncomingMessage`, `Reply`, the readers an arm needs, and `dispatch` itself.
pub(super) fn dispatcher_items(service: &ServiceDef) -> TokenStream {
    let types = dispatcher_types(service);
    let impls = dispatcher_impls(service);
    let fns = dispatcher_fns(service, false);
    quote! {
        #types
        #impls
        #fns
    }
}

/// `IncomingMessage` and `Reply`, the two types [`dispatcher_fns`] and a placed transport read and
/// implement.
pub(super) fn dispatcher_types(service: &ServiceDef) -> TokenStream {
    let contract = &service.ident;
    let module = module_ident(service);
    let incoming = incoming_message(declares_header_in(service), false);
    // `send` always stands here: this dispatcher's own `ReplyHandle` and `http_rest`'s implement
    // `Reply` by hand, and neither is generated conditionally on the service's own operations.
    let reply = reply_trait(contract, &module, true);
    let refusal = if service.operations.is_empty() {
        TokenStream::new()
    } else {
        refusal_type()
    };
    quote! {
        #incoming
        #reply
        #refusal
    }
}

/// The one impl a dispatcher emits: the accessors `IncomingMessage`'s fields are read through.
///
/// The `headers` accessor travels with the field it reads, gated the same way: a service with no
/// `header_in` binding reads no header off an incoming message anywhere in its own dispatch, and
/// an unread accessor over an unread field is `dead_code` in plenty of consumers' builds.
pub(super) fn dispatcher_impls(service: &ServiceDef) -> TokenStream {
    incoming_message_accessors(declares_header_in(service), false)
}

/// The readers an arm needs, and `dispatch` itself.
pub(super) fn dispatcher_fns(service: &ServiceDef, framed: bool) -> TokenStream {
    let contract = &service.ident;
    let module = module_ident(service);
    let arms = service
        .operations
        .iter()
        .map(|operation| arm(&module, operation, framed));
    let dispatch_doc = format!(
        "Turns one incoming message into a call on a `{contract}` implementation, and settles \
         it.\n\n\
         It answers through `reply` rather than returning anything, so nothing has to represent \
         \"no reply\" and an answer cannot reach the wrong message. The operation is matched from \
         [`IncomingMessage::operation`], which the transport read off the wire beside the payload; \
         it is never read out of the payload itself.\n\n\
         Generic over the implementing type rather than taking `&dyn {contract}`: a trait whose \
         methods are `async` is not dyn compatible, so there is no such form to offer. The future \
         it hands back carries nothing but `()`, written in the same `-> impl Future + Send` \
         desugaring the trait itself is emitted in, so a consumer loop can spawn it."
    );
    // Both readers are an arm's: one classifies the refusal an arm's own deserialization earned,
    // the other is what an arm calls its implementation behind.
    let (reader, guard, implementation, context) = if service.operations.is_empty() {
        (TokenStream::new(), TokenStream::new(), quote!(_), quote!(_))
    } else {
        (
            refusal_reader(&module),
            panic_guard(),
            quote!(svc),
            quote!(ctx),
        )
    };
    // The decoder reads a `header_in` value off the incoming headers; the encoder writes a
    // `header_out` value into the reply's.
    let header_decode = declares_header_in(service)
        .then(header_decoder)
        .unwrap_or_default();
    let header_encode = declares_header_out(service)
        .then(header_encoder)
        .unwrap_or_default();
    quote! {
        #reader
        #guard
        #header_decode
        #header_encode

        #[doc = #dispatch_doc]
        pub fn dispatch<S, Ctx, R>(
            #implementation: &S,
            #context: &Ctx,
            message: &IncomingMessage,
            reply: &R,
        ) -> impl ::core::future::Future<Output = ()> + ::core::marker::Send
        where
            S: $crate::#contract<Ctx> + ::core::marker::Sync,
            Ctx: ::core::marker::Sync,
            R: Reply + ::core::marker::Sync,
        {
            async move {
                match message.operation() {
                    #(#arms)*
                    unrecognised => {
                        reply
                            .fault($crate::#module::ServiceFault::unknown_operation(
                                unrecognised,
                            ))
                            .await
                    }
                }
            }
        }
    }
}

/// The dispatcher half: everything that turns one delivery into a call on an implementation, held
/// as tokens for whoever answers the service.
fn dispatcher_macro(service: &ServiceDef, transport: Transport) -> TokenStream {
    let contract = &service.ident;
    let macro_name = super::dispatcher_macro_ident(service, transport);
    let placement = placement_doc(&macro_name, "amqp_transport", "the_contract_crate::");
    let macro_doc = format!(
        "The `{contract}` dispatcher for the `{}` transport, held as tokens rather than compiled \
         here.\n\n\
         It takes no arguments and emits bare items - `IncomingMessage`, `Reply` and `dispatch`, \
         beside the readers an arm needs - so the caller supplies the module they land in and two \
         transports in one crate cannot collide. The invoking crate names `serde`, `serde_json`, \
         `serde_path_to_error` and `tracing` in its own manifest, because the items below call \
         them.\n\n\
         {placement}",
        transport.name()
    );
    let items = dispatcher_items(service);
    quote! {
        #[doc = #macro_doc]
        #[macro_export]
        macro_rules! #macro_name {
            () => {
                #items
            };
        }
    }
}

/// The private mirror of `ServiceFault`, the only thing here that deserializes one, and the tagged
/// member the failure arm carries it in.
pub(super) fn fault_mirror() -> TokenStream {
    let wire = fault_wire_types();
    quote! {
        #wire

        /// What a failure arm holds: a fault, or the error the operation declared. The tagged
        /// member is tried first, which is what the tag is for.
        #[derive(::serde::Deserialize)]
        #[serde(untagged)]
        enum ReportedError<E> {
            Fault(TaggedFault),
            Operation(E),
        }
    }
}

/// The fault as it arrives and the tag it arrives under, without the arm that holds one or the
/// error the operation declared.
pub(super) fn fault_wire_types() -> TokenStream {
    quote! {
        /// A fault as it arrives, which is the one shape that reads one back. `ServiceFault`
        /// derives no `Deserialize` of its own, that being a public constructor by another name.
        #[derive(::serde::Deserialize)]
        #[serde(tag = "kind", rename_all = "kebab-case")]
        enum FaultOnTheWire {
            FailedValidation {
                issues: ::std::vec::Vec<IssueOnTheWire>,
                operation: ::std::string::String,
            },
            HandlerPanic {
                detail: ::std::string::String,
                operation: ::std::string::String,
            },
            TransportFailure {
                detail: ::std::string::String,
                operation: ::std::string::String,
            },
            UndeserializablePayload {
                detail: ::std::string::String,
                operation: ::std::string::String,
            },
            UnknownOperation {
                operation: ::std::string::String,
            },
        }

        /// One problem a fault lists, as it arrives.
        #[derive(::serde::Deserialize)]
        struct IssueOnTheWire {
            detail: ::std::string::String,
            field: ::core::option::Option<::std::string::String>,
        }

        /// What the failure arm carries when the failure was never declared, tagged so a caller in
        /// either language can tell it from the operation's own error.
        #[derive(::serde::Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct TaggedFault {
            fault: FaultOnTheWire,
            is_service_fault: bool,
        }
    }
}

/// What mints a `ServiceFault` from the mirror the wire filled.
///
/// A fault is minted through the constructors the service's module publishes rather than written as
/// a literal: the fields are private and this expands outside the module they are private to. Each
/// kind therefore carries exactly what its own constructor carries.
pub(super) fn fault_mirror_readers(generated: &Generated) -> TokenStream {
    let Generated {
        fault,
        call_error: _call_error,
        module,
    } = generated;
    let issue = quote! { $crate::#module::ServiceFaultIssue };
    quote! {
        impl FaultOnTheWire {
            /// The fault itself, minted through the constructors the service's own module
            /// publishes: its fields are private, and this reads a fault back from wherever the
            /// caller placed the client.
            fn into_fault(self) -> #fault {
                match self {
                    Self::FailedValidation { issues, operation } => #fault::failed_validation(
                        &operation,
                        issues
                            .iter()
                            .map(|issue| #issue::new(issue.field.as_deref(), &issue.detail))
                            .collect(),
                    ),
                    Self::HandlerPanic { detail, operation } => {
                        #fault::handler_panic(&operation, &detail)
                    }
                    Self::TransportFailure { detail, operation } => {
                        #fault::transport_failure(&operation, &detail)
                    }
                    Self::UndeserializablePayload { detail, operation } => {
                        #fault::undeserializable_payload(&operation, &detail)
                    }
                    Self::UnknownOperation { operation } => #fault::unknown_operation(&operation),
                }
            }
        }

        impl TaggedFault {
            /// The fault the remote reported. A failure arm that named the tag and then denied it
            /// is a contradiction, and a contradiction on the wire is itself a defect.
            fn reported(self, operation: &str) -> #fault {
                if self.is_service_fault {
                    self.fault.into_fault()
                } else {
                    #fault::undeserializable_payload(
                        operation,
                        "the failure arm tagged itself `isServiceFault: false`",
                    )
                }
            }
        }
    }
}

/// Reads and decodes one header a `header_in` or `header_out` binding claims. A header nothing
/// carried decodes as JSON `null`, which succeeds only where the declared type is an `Option` —
/// anything else surfaces as the decode failure a missing required header is.
pub(super) fn header_decoder() -> TokenStream {
    quote! {
        fn decoded_header<T>(headers: &[(::std::string::String, ::std::string::String)], name: &str) -> ::core::result::Result<T, ::std::string::String>
        where
            T: ::serde::de::DeserializeOwned,
        {
            let raw = headers
                .iter()
                .find(|(candidate, _)| candidate == name)
                .map_or("null", |(_, value)| value.as_str());
            ::serde_json::from_str(raw).map_err(|rejected| rejected.to_string())
        }
    }
}

/// Encodes one `header_out` value for the reply's headers table. `None` says the value could not
/// be represented as JSON at all — vanishingly rare for what a header carries — and is logged and
/// dropped rather than losing the whole reply over one field that would not encode.
pub(super) fn header_encoder() -> TokenStream {
    quote! {
        fn encoded_header<T>(name: &str, value: &T) -> ::core::option::Option<(::std::string::String, ::std::string::String)>
        where
            T: ::serde::Serialize,
        {
            match ::serde_json::to_string(value) {
                ::core::result::Result::Ok(encoded) => ::core::option::Option::Some((name.to_owned(), encoded)),
                ::core::result::Result::Err(unrepresentable) => {
                    ::tracing::error!(
                        error = %unrepresentable,
                        header = name,
                        "a reply header would not encode",
                    );
                    ::core::option::Option::None
                }
            }
        }
    }
}

/// The `header_in` bindings an operation declared, or none for an operation that named no `http`
/// group at all.
fn header_in_bindings(operation: &OperationDef) -> &[HeaderIn] {
    operation
        .http
        .as_ref()
        .map_or(&[], |binding| binding.header_in.as_slice())
}

/// The `part` bindings an operation declared, or none for an operation that named no `http` group
/// at all — mirrors [`header_in_bindings`].
fn multipart_part_bindings(operation: &OperationDef) -> &[MultipartPart] {
    operation
        .http
        .as_ref()
        .map_or(&[], |binding| binding.multipart_parts.as_slice())
}

/// Decodes each `header_in` binding off the incoming headers before the implementation is called,
/// into a local of the same name [`call_arguments`] then passes straight through. A value that
/// will not decode as the argument's declared type is the same class of failure a malformed
/// payload is, and is refused the same way, naming the header rather than a payload field.
fn header_in_reads(module: &Ident, operation: &OperationDef) -> TokenStream {
    let wire = &operation.wire_name;
    let reads = header_in_bindings(operation).iter().map(|header| {
        let HeaderIn {
            name,
            parameter,
            ty: _ty,
        } = header;
        // No `: #ty` here: the argument's own type is the author's, and this arm is never the
        // module it is nameable from.
        let held = argument_local(parameter);
        quote! {
            let #held = match decoded_header(message.headers(), #name) {
                ::core::result::Result::Ok(decoded) => decoded,
                ::core::result::Result::Err(detail) => {
                    return reply
                        .fault($crate::#module::ServiceFault::failed_validation(
                            #wire,
                            ::std::vec![$crate::#module::ServiceFaultIssue::new(
                                ::core::option::Option::Some(#name),
                                &detail,
                            )],
                        ))
                        .await;
                }
            };
        }
    });
    quote! { #(#reads)* }
}

/// Fresh local identifiers, one per `header_out` entry, in declaration order — the tuple pattern
/// an arm destructures a bound success into, and a client rebuilds one from.
fn header_out_idents(names: &[String]) -> Vec<Ident> {
    (0..names.len())
        .map(|position| format_ident!("header_out_{position}"))
        .collect()
}

/// One `encoded_header` push per declared name. An `Option<T>` entry pushes nothing for `None`,
/// rather than the JSON text `"null"` `encoded_header` would otherwise happily write.
fn header_pushed_stmts(
    names: &[String],
    idents: &[Ident],
    element_types: &[&Type],
) -> Vec<TokenStream> {
    names
        .iter()
        .zip(idents)
        .zip(element_types)
        .map(|((name, ident), ty)| {
            if option_inner(ty).is_some() {
                quote! {
                    if let ::core::option::Option::Some(value) = &#ident {
                        if let ::core::option::Option::Some(pair) = encoded_header(#name, value) {
                            headers.push(pair);
                        }
                    }
                }
            } else {
                quote! {
                    if let ::core::option::Option::Some(pair) = encoded_header(#name, &#ident) {
                        headers.push(pair);
                    }
                }
            }
        })
        .collect()
}

/// The `header_out` names an operation declared, or none for an operation that named no `http`
/// group, or that named one with no `header_out` entry.
fn header_out_names(operation: &OperationDef) -> &[String] {
    operation
        .http
        .as_ref()
        .map_or(&[], |binding| binding.header_out.as_slice())
}

/// [`header_out_names`]'s own twin on the error side.
fn error_header_out_names(operation: &OperationDef) -> &[String] {
    operation
        .http
        .as_ref()
        .map_or(&[], |binding| binding.error_header_out.as_slice())
}

/// The declared header names, the response type and the header types a `header_out`-bound success
/// type carries beyond it — `None` for every operation that declared no `header_out`. Read by the
/// client alone: the consumer that invokes the client macro already names the author's own types
/// (the same requirement every message argument carries), where the dispatcher never does.
fn header_out_shape(operation: &OperationDef) -> Option<(Vec<String>, Type, Vec<Type>)> {
    let binding = operation.http.as_ref()?;
    if binding.header_out.is_empty() {
        return None;
    }
    let OperationOutcome::Reply {
        success,
        error: _error,
    } = &operation.outcome
    else {
        return None;
    };
    let Type::Tuple(tuple) = success.as_ref() else {
        return None;
    };
    let mut elements = tuple.elems.iter().cloned();
    let response = elements.next()?;
    Some((binding.header_out.clone(), response, elements.collect()))
}

/// [`header_out_shape`]'s own twin on the error side: `None` where the operation declared no
/// `error_header_out`, else its names, the error's own head type, and its trailing header types.
fn error_header_out_shape(operation: &OperationDef) -> Option<(Vec<String>, Type, Vec<Type>)> {
    let binding = operation.http.as_ref()?;
    if binding.error_header_out.is_empty() {
        return None;
    }
    let OperationOutcome::Reply {
        error,
        success: _success,
    } = &operation.outcome
    else {
        return None;
    };
    let Type::Tuple(tuple) = error.as_ref() else {
        return None;
    };
    let mut elements = tuple.elems.iter().cloned();
    let head = elements.next()?;
    Some((binding.error_header_out.clone(), head, elements.collect()))
}

/// `IncomingMessage`: everything the dispatcher reads off the wire — the operation and the
/// payload, plus the headers table it arrived beside where a `header_in` binding reads one.
pub(super) fn incoming_message(declares_header_in: bool, framed: bool) -> TokenStream {
    let held = held_bytes(framed);
    let (bytes, read) = if framed {
        (
            "the whole frame, whose `payload` key holds the message",
            "[`frame`](IncomingMessage::frame)",
        )
    } else {
        (
            "the payload it carries",
            "[`payload`](IncomingMessage::payload)",
        )
    };
    let (carries, headers_read, accessors, headers_field) = if declares_header_in {
        (
            format!(
                "the operation it names, the headers it carried beside the payload, and {bytes}"
            ),
            " The headers are what a `header_in` binding reads from.",
            format!(
                "[`operation`](IncomingMessage::operation), {read} and \
                 [`headers`](IncomingMessage::headers)"
            ),
            quote! {
                headers: ::std::vec::Vec<(::std::string::String, ::std::string::String)>,
            },
        )
    } else {
        (
            format!("the operation it names, and {bytes}"),
            "",
            format!("[`operation`](IncomingMessage::operation) and {read}"),
            TokenStream::new(),
        )
    };
    let doc = format!(
        "One message as the transport read it: {carries}.\n\n\
         The operation travels beside the payload rather than inside it — the `operation-name` \
         header on AMQP, the method name on gRPC, the path on HTTP — so no message type has to \
         reserve a key for routing.{headers_read}\n\n\
         Built through [`new`](IncomingMessage::new) by whichever crate owns the bus, and read \
         through {accessors}."
    );
    let fields = if framed {
        quote! { #held: ::std::vec::Vec<u8>, #headers_field operation: ::std::string::String, }
    } else {
        quote! { #headers_field operation: ::std::string::String, #held: ::std::vec::Vec<u8>, }
    };
    quote! {
        #[doc = #doc]
        pub struct IncomingMessage {
            #fields
        }
    }
}

/// How one delivery is built and read: the constructor a transport adapter calls per delivery, and
/// the readers the arms go through.
pub(super) fn incoming_message_accessors(declares_header_in: bool, framed: bool) -> TokenStream {
    let held = held_bytes(framed);
    let held_accessor = if framed {
        quote! {
            /// The whole frame, whose `payload` key the dispatcher deserializes into the
            /// operation's own message type.
            pub fn frame(&self) -> &[u8] {
                &self.frame
            }
        }
    } else {
        quote! {
            /// The encoded message, which the dispatcher deserializes into the operation's own
            /// message type.
            pub fn payload(&self) -> &[u8] {
                &self.payload
            }
        }
    };
    let (before, after) = if framed {
        (held_accessor, TokenStream::new())
    } else {
        (TokenStream::new(), held_accessor)
    };
    // `headers` is moved into `Self` where the field exists, so `new` never drops it and stays
    // `const`.
    let (bound, stored, constness) = if declares_header_in {
        (quote! { headers }, quote! { headers, }, quote! { const })
    } else {
        (quote! { _headers }, TokenStream::new(), TokenStream::new())
    };
    let headers_accessor = declares_header_in.then(|| {
        quote! {
            /// The headers this message carried beside its payload, which is what a `header_in`
            /// binding reads from.
            pub fn headers(&self) -> &[(::std::string::String, ::std::string::String)] {
                &self.headers
            }
        }
    });
    quote! {
        impl IncomingMessage {
            #before
            #headers_accessor

            /// Binds the operation name and headers the transport read off the wire to the bytes
            /// beside them.
            pub #constness fn new(
                operation: ::std::string::String,
                #held: ::std::vec::Vec<u8>,
                #bound: ::std::vec::Vec<(::std::string::String, ::std::string::String)>,
            ) -> Self {
                Self { #stored operation, #held }
            }

            /// The wire name of the operation this message is for.
            pub fn operation(&self) -> &str {
                &self.operation
            }

            #after
        }
    }
}

/// One operation's client method: validate, then send. The transport is reached only once the
/// message has passed its own validator, which is what makes the never-called-transport case
/// observable.
pub(super) fn method(operation: &OperationDef, generated: &Generated) -> TokenStream {
    let Generated {
        module,
        call_error: _call_error,
        fault: _fault,
    } = generated;
    let named = &operation.ident;
    let check = message_validator_ident(operation);
    let (message_taken, packed) = call_message(operation, module);
    let header_taken = header_in_bindings(operation).iter().map(|header| {
        let HeaderIn {
            parameter,
            ty,
            name: _name,
        } = header;
        quote! { #parameter: #ty }
    });
    let taken: Vec<TokenStream> = message_taken.into_iter().chain(header_taken).collect();
    let refusal = outbound_refusal(operation, generated);
    let headers = outbound_headers(operation, generated);
    let answered = client_answer(operation, generated);
    let answers = answers(operation, generated);
    let doc = method_doc(operation);
    quote! {
        #[doc = #doc]
        pub fn #named(
            &self #(, #taken)*
        ) -> impl ::core::future::Future<Output = #answers> + ::core::marker::Send {
            async move {
                #packed
                if let ::core::result::Result::Err(violations) = $crate::#module::#check(&sending) {
                    #refusal
                }
                #headers
                #answered
            }
        }
    }
}

/// The headers an operation's client method sends beside its message: one JSON-encoded entry per
/// `header_in` binding. A value that will not encode as JSON is refused before the transport is
/// reached, exactly like a message that fails its own validator — the client has no `tracing` to
/// log it to instead, so it cannot merely drop the one header and carry on.
fn outbound_headers(operation: &OperationDef, generated: &Generated) -> TokenStream {
    let bindings = header_in_bindings(operation);
    if bindings.is_empty() {
        return quote! { let headers: ::std::vec::Vec<(::std::string::String, ::std::string::String)> = ::std::vec::Vec::new(); };
    }
    let pushes = bindings.iter().map(|header| {
        let HeaderIn {
            name,
            parameter,
            ty: _ty,
        } = header;
        let refusal = header_encode_refusal(operation, generated, name);
        let held = argument_local(parameter);
        quote! {
            match ::serde_json::to_string(&#held) {
                ::core::result::Result::Ok(encoded) => headers.push((#name.to_owned(), encoded)),
                ::core::result::Result::Err(unrepresentable) => {
                    let detail = unrepresentable.to_string();
                    #refusal
                }
            }
        }
    });
    quote! {
        let mut headers: ::std::vec::Vec<(::std::string::String, ::std::string::String)> = ::std::vec::Vec::new();
        #(#pushes)*
    }
}

/// What a `header_in` value failing to encode answers, which is a fault either way and never a
/// transport call — the mirror of [`outbound_refusal`] for one named header instead of the whole
/// message.
fn header_encode_refusal(
    operation: &OperationDef,
    generated: &Generated,
    name: &str,
) -> TokenStream {
    let Generated {
        call_error,
        fault,
        module,
    } = generated;
    let wire = &operation.wire_name;
    let built = quote! {
        #fault::failed_validation(
            #wire,
            ::std::vec![$crate::#module::ServiceFaultIssue::new(
                ::core::option::Option::Some(#name),
                &detail,
            )],
        )
    };
    match &operation.outcome {
        OperationOutcome::OneWay => quote! { return ::core::result::Result::Err(#built); },
        OperationOutcome::Reply {
            error: _error,
            success: _success,
        } => {
            quote! { return ::core::result::Result::Err(#call_error::Fault(#built)); }
        }
    }
}

/// One `decoded_header` read per declared name, bound to a local under `idents`' own spelling -
/// shared between the success-side and error-side splits.
fn header_value_decode_lets(
    wire: &str,
    call_error: &TokenStream,
    module: &Ident,
    names: &[String],
    header_types: &[Type],
    idents: &[Ident],
) -> TokenStream {
    names
        .iter()
        .zip(header_types.iter())
        .zip(idents)
        .map(|((name, ty), ident)| {
            quote! {
                let #ident: #ty = match decoded_header(&incoming, #name) {
                    ::core::result::Result::Ok(decoded) => decoded,
                    ::core::result::Result::Err(detail) => {
                        return ::core::result::Result::Err(#call_error::Fault(
                            $crate::#module::ServiceFault::failed_validation(
                                #wire,
                                ::std::vec![$crate::#module::ServiceFaultIssue::new(
                                    ::core::option::Option::Some(#name),
                                    &detail,
                                )],
                            ),
                        ));
                    }
                };
            }
        })
        .collect()
}

/// What one operation's client method answers, once the transport call itself has returned.
///
/// A `header_out`-bound success type carries its extra values beside the response rather than
/// inside it: the payload is decoded as the response alone, and each header value is decoded off
/// the reply's own headers and rejoined into the tuple the trait declared.
pub(super) fn client_answer(operation: &OperationDef, generated: &Generated) -> TokenStream {
    let Generated {
        call_error,
        fault,
        module,
    } = generated;
    let wire = &operation.wire_name;
    match &operation.outcome {
        OperationOutcome::OneWay => quote! {
            self.transport
                .notify(#wire, sending, headers)
                .await
                .map_err(|uncarried| #fault::transport_failure(#wire, &uncarried))
        },
        OperationOutcome::Reply { error, success } => error_header_out_shape(operation)
            .map_or_else(
                || client_answer_reply(wire, call_error, fault, module, operation, error, success),
                |error_shape| {
                    client_answer_reply_with_error_headers(
                        wire,
                        call_error,
                        fault,
                        module,
                        operation,
                        success,
                        &error_shape,
                    )
                },
            ),
    }
}

/// [`client_answer`]'s own `Reply` arm where the operation declared no `error_header_out` —
/// unchanged from before that entry existed.
fn client_answer_reply(
    wire: &str,
    call_error: &TokenStream,
    fault: &TokenStream,
    module: &Ident,
    operation: &OperationDef,
    error: &Type,
    success: &Type,
) -> TokenStream {
    match header_out_shape(operation) {
        None if is_unit_type(success) => {
            let unit = unit_value(success);
            quote! {
            match self.transport.request(#wire, sending, headers).await {
                ::core::result::Result::Ok((encoded, _headers)) => read_unit_answer(#wire, &encoded).map(|()| #unit),
                ::core::result::Result::Err(uncarried) => ::core::result::Result::Err(#call_error::Fault(#fault::transport_failure(
                    #wire,
                    &uncarried,
                ))),
            }
            }
        }
        None => quote! {
            match self.transport.request(#wire, sending, headers).await {
                ::core::result::Result::Ok((encoded, _headers)) => read_answer(#wire, &encoded),
                ::core::result::Result::Err(uncarried) => ::core::result::Result::Err(#call_error::Fault(#fault::transport_failure(
                    #wire,
                    &uncarried,
                ))),
            }
        },
        Some((names, response, header_types)) => {
            let idents = header_out_idents(&names);
            let decodes =
                header_value_decode_lets(wire, call_error, module, &names, &header_types, &idents);
            quote! {
                match self.transport.request(#wire, sending, headers).await {
                    ::core::result::Result::Ok((encoded, incoming)) => {
                        match read_answer::<#response, #error>(#wire, &encoded) {
                            ::core::result::Result::Ok(value) => {
                                #decodes
                                ::core::result::Result::Ok((value, #(#idents),*))
                            }
                            ::core::result::Result::Err(refused) => ::core::result::Result::Err(refused),
                        }
                    }
                    ::core::result::Result::Err(uncarried) => ::core::result::Result::Err(#call_error::Fault(#fault::transport_failure(
                        #wire,
                        &uncarried,
                    ))),
                }
            }
        }
    }
}

/// [`client_answer`]'s own `Reply` arm where the operation declared `error_header_out`:
/// [`client_answer_reply`]'s own three shapes, plus rejoining a declared error's extra headers.
fn client_answer_reply_with_error_headers(
    wire: &str,
    call_error: &TokenStream,
    fault: &TokenStream,
    module: &Ident,
    operation: &OperationDef,
    success: &Type,
    error_shape: &(Vec<String>, Type, Vec<Type>),
) -> TokenStream {
    let (error_names, error_head, error_header_types) = error_shape;
    let reconstruct = {
        let idents = header_out_idents(error_names);
        let decodes = header_value_decode_lets(
            wire,
            call_error,
            module,
            error_names,
            error_header_types,
            &idents,
        );
        quote! {
            match raw {
                ::core::result::Result::Ok(value) => ::core::result::Result::Ok(value),
                ::core::result::Result::Err(#call_error::Fault(reported)) => ::core::result::Result::Err(#call_error::Fault(reported)),
                ::core::result::Result::Err(#call_error::Operation(head)) => {
                    #decodes
                    ::core::result::Result::Err(#call_error::Operation((head, #(#idents),*)))
                }
            }
        }
    };
    match header_out_shape(operation) {
        None if is_unit_type(success) => quote! {
            match self.transport.request(#wire, sending, headers).await {
                ::core::result::Result::Ok((encoded, incoming)) => {
                    let raw = read_unit_answer::<#error_head>(#wire, &encoded);
                    #reconstruct
                }
                ::core::result::Result::Err(uncarried) => ::core::result::Result::Err(#call_error::Fault(#fault::transport_failure(
                    #wire,
                    &uncarried,
                ))),
            }
        },
        None => quote! {
            match self.transport.request(#wire, sending, headers).await {
                ::core::result::Result::Ok((encoded, incoming)) => {
                    let raw = read_answer::<#success, #error_head>(#wire, &encoded);
                    #reconstruct
                }
                ::core::result::Result::Err(uncarried) => ::core::result::Result::Err(#call_error::Fault(#fault::transport_failure(
                    #wire,
                    &uncarried,
                ))),
            }
        },
        Some((names, response, header_types)) => {
            let idents = header_out_idents(&names);
            let decodes =
                header_value_decode_lets(wire, call_error, module, &names, &header_types, &idents);
            quote! {
                match self.transport.request(#wire, sending, headers).await {
                    ::core::result::Result::Ok((encoded, incoming)) => {
                        let raw = match read_answer::<#response, #error_head>(#wire, &encoded) {
                            ::core::result::Result::Ok(value) => {
                                #decodes
                                ::core::result::Result::Ok((value, #(#idents),*))
                            }
                            ::core::result::Result::Err(refused) => ::core::result::Result::Err(refused),
                        };
                        #reconstruct
                    }
                    ::core::result::Result::Err(uncarried) => ::core::result::Result::Err(#call_error::Fault(#fault::transport_failure(
                        #wire,
                        &uncarried,
                    ))),
                }
            }
        }
    }
}

/// One method's documentation, whose failure prose sits under an `# Errors` heading.
///
/// Every method here answers a `Result`, and `clippy::missing_errors_doc` reaches a `pub fn`
/// answering one whether it answers it directly or through an `impl Future`. The consumer cannot
/// write that section - the doc comment is generated - so the heading is written where the prose
/// already was, with the context sentence moved above it to keep the heading last.
fn method_doc(operation: &OperationDef) -> String {
    let named = &operation.ident;
    let carried = &operation.wire_name;
    let context = " No context is taken. A context is what an implementation needs and a caller \
                    has nothing to hand one to, so a call carries the message and nothing else.";
    match &operation.outcome {
        OperationOutcome::OneWay => format!(
            " Sends `{carried}`, which expects no reply.\n\n\
             Nothing is awaited beyond the send, there being no reply to carry an error.\n\n\
            {context}\n\n\
             # Errors\n\n\
             The two failures it can report are both about the send itself: a message that fails \
             its own validator never reaches the transport, and the fault names the field; a \
             message the transport could not put out comes back as a `transport-failure` fault \
             carrying what the transport said."
        ),
        OperationOutcome::Reply {
            error: _error,
            success: _success,
        } => format!(
            " Calls `{carried}` and waits for the answer.\n\n\
            {context}\n\n\
             # Errors\n\n\
             `Err(CallError::Operation(…))` is the error `{named}` declared. \
             `Err(CallError::Fault(…))` is a defect: the remote produced one, this client refused \
             the message it was about to send, in which case the transport was never reached, or \
             the transport reported that the call never landed."
        ),
    }
}

/// What a message failing its own validation answers, which is a fault either way and never a
/// transport call.
///
/// `pub(super)`: a client refuses its own outgoing message before reaching the transport the same
/// way regardless of which transport that is, so `http_rest`'s client answers through this emitter
/// too.
pub(super) fn outbound_refusal(operation: &OperationDef, generated: &Generated) -> TokenStream {
    let Generated {
        call_error,
        fault,
        module,
    } = generated;
    let wire = &operation.wire_name;
    let built = quote! {
        #fault::failed_validation(#wire, $crate::#module::violation_issues(&violations))
    };
    match &operation.outcome {
        OperationOutcome::OneWay => quote! { return ::core::result::Result::Err(#built); },
        OperationOutcome::Reply {
            error: _error,
            success: _success,
        } => {
            quote! { return ::core::result::Result::Err(#call_error::Fault(#built)); }
        }
    }
}

/// The guard a handler is called behind, the record a caught panic leaves, and the reader that
/// turns one into a detail.
pub(super) fn panic_guard() -> TokenStream {
    quote! {
        /// Runs a handler, answering `Err` with what it said where it panicked rather than letting
        /// the panic unwind out through `dispatch`.
        ///
        /// The handler is taken as the closure that makes its future rather than as the future, so
        /// that a panic raised while the call is set up is caught beside one raised while it runs:
        /// the trait's `async fn` is emitted desugared, and an implementation may answer it with an
        /// ordinary `fn` that does work before handing back a future.
        ///
        /// Unwind safety is asserted rather than proved. What a caught panic leaves behind is the
        /// implementation's own state, which nothing here can examine; the alternative is a
        /// delivery that is never settled, and a caller owed an answer either way. Under
        /// `panic = "abort"` nothing is caught and the process ends, that being the profile's
        /// decision rather than this one's.
        async fn caught<Making, Running>(making: Making) -> ::core::result::Result<Running::Output, ::std::string::String>
        where
            Making: ::core::ops::FnOnce() -> Running,
            Running: ::core::future::Future,
        {
            let running =
                match ::std::panic::catch_unwind(::std::panic::AssertUnwindSafe(making)) {
                    ::core::result::Result::Ok(running) => running,
                    ::core::result::Result::Err(panicked) => return ::core::result::Result::Err(panic_detail(&*panicked)),
                };
            let mut running = ::core::pin::pin!(running);
            ::core::future::poll_fn(move |polling| {
                match ::std::panic::catch_unwind(::std::panic::AssertUnwindSafe(|| {
                    ::core::future::Future::poll(running.as_mut(), polling)
                })) {
                    ::core::result::Result::Ok(::core::task::Poll::Pending) => ::core::task::Poll::Pending,
                    ::core::result::Result::Ok(::core::task::Poll::Ready(answered)) => {
                        ::core::task::Poll::Ready(::core::result::Result::Ok(answered))
                    }
                    ::core::result::Result::Err(panicked) => ::core::task::Poll::Ready(::core::result::Result::Err(panic_detail(&*panicked))),
                }
            })
            .await
        }

        /// Writes down that a handler came apart, so that catching a panic is not the same as
        /// losing it.
        ///
        /// It runs on both outcomes. A one-way operation declared no reply and its delivery
        /// carries no queue for one to go to, so without this the panic is visible to nobody at
        /// all. A request-and-reply operation answers its caller a fault, and that is the
        /// *caller's* record rather than the operator's — the two are frequently not the same
        /// party, and a panic is a defect in this service whichever way its operation was
        /// declared. So both write the same event, and a service reads its handlers' failures off
        /// one place.
        ///
        /// `tracing` is named because the operator's subscriber is where a service's records
        /// already go. The default panic hook has printed the panic to stderr by the time this
        /// runs, but that line carries no operation name, is not structured, and is gone entirely
        /// under a hook the service replaced.
        fn record_panic(operation: &str, detail: &str) {
            ::tracing::error!(
                operation = operation,
                detail = detail,
                "the handler for this operation panicked"
            );
        }

        /// What a caught panic said, for the fault's detail. A panic payload is whatever reached
        /// `panic!` — a `&str` for a literal message and a `String` for a formatted one — and
        /// anything else carries nothing a reader could be shown.
        fn panic_detail(panicked: &(dyn ::core::any::Any + ::core::marker::Send)) -> ::std::string::String {
            if let ::core::option::Option::Some(said) = panicked.downcast_ref::<&str>() {
                return (*said).to_owned();
            }
            if let ::core::option::Option::Some(said) = panicked.downcast_ref::<::std::string::String>() {
                return said.clone();
            }
            "the handler panicked, and said nothing that reads back".to_owned()
        }
    }
}

/// The placement section both macros carry: where the invocation goes, and the one form the
/// declaring crate can reach it by.
pub(super) fn placement_doc(macro_name: &Ident, module: &str, placed: &str) -> String {
    format!(
        "# Where to put it\n\n\
         In a module of its own file, with the `mod` declaration above the crate's `use` \
         items:\n\n\
         ```text\n\
         // src/lib.rs\n\
         mod {module};\n\
         \n\
         // src/{module}.rs\n\
         {placed}{macro_name}!();\n\
         ```\n\n\
         An inline `mod {module} {{ ... }}` earns `clippy::inline_modules`, and a `mod` written \
         below a `use` earns `clippy::arbitrary_source_item_ordering`. Both land in the \
         consumer's build rather than in this one.\n\n\
         The crate that *declared* the service reaches this by its bare name in textual scope, \
         below the declaration, `#[macro_use] mod contract;` carrying it out of a submodule. \
         `crate::{macro_name}!()` and `use crate::{macro_name};` are both refused there, a proc \
         macro having been what defined the macro:\n\n\
         ```text\n\
         error: macro-expanded `macro_export` macros from the current crate cannot be referred \
         to by absolute paths\n   \
         = note: `#[deny(macro_expanded_macro_exports_accessed_by_absolute_paths)]` (part of \
         `#[deny(future_incompatible)]`) on by default\n\
         ```\n\n\
         Any other crate reaches it by path, as above."
    )
}

/// The type a refused read is carried in, which the reader of the refusal answers for.
pub(super) fn refusal_type() -> TokenStream {
    quote! {
        /// A refusal of a message's read and the path serde was at when it came.
        struct Refusal {
            path: ::std::string::String,
            error: ::serde_json::Error,
        }
    }
}

/// Which fault a `serde_json` refusal is, and the reader of the field serde names in its own words.
pub(super) fn refusal_reader(module: &Ident) -> TokenStream {
    quote! {
        /// The field serde names in its own words. It writes one into exactly two sentences —
        /// `missing field \u{60}invoiceCount\u{60}` and
        /// `unknown field \u{60}extra\u{60}, expected …` — and into both between backticks. A
        /// refusal that names none, a type mismatch saying what it expected and not where, leaves
        /// the fault's field empty.
        ///
        /// The name it carries is the key as the wire spells it, since that is the name serde was
        /// reading for; a validator's report names the Rust field, that being what it holds.
        fn serde_named_field(reported: &str) -> ::core::option::Option<&str> {
            let named = reported
                .strip_prefix("missing field ")
                .or_else(|| reported.strip_prefix("unknown field "))?;
            let (field, _rest) = named.strip_prefix('`')?.split_once('`')?;
            ::core::option::Option::Some(field)
        }

        /// Reads a message through `read` and, on a refusal, keeps the path of the value serde
        /// refused, in the dotted form `validate()` names a member by.
        fn read_tracked<'de, D, T, F>(deserializer: D, read: F) -> ::core::result::Result<T, Refusal>
        where
            D: ::serde::Deserializer<'de, Error = ::serde_json::Error>,
            F: ::core::ops::FnOnce(
                ::serde_path_to_error::Deserializer<'_, '_, D>,
            ) -> ::core::result::Result<T, ::serde_json::Error>,
        {
            let mut track = ::serde_path_to_error::Track::new();
            match read(::serde_path_to_error::Deserializer::new(deserializer, &mut track)) {
                ::core::result::Result::Ok(read) => ::core::result::Result::Ok(read),
                ::core::result::Result::Err(error) => {
                    let steps: ::std::vec::Vec<::std::string::String> = track
                        .path()
                        .iter()
                        .filter_map(|step| match step {
                            ::serde_path_to_error::Segment::Seq { index } => {
                                ::core::option::Option::Some(index.to_string())
                            }
                            ::serde_path_to_error::Segment::Map { key } => {
                                ::core::option::Option::Some(key.clone())
                            }
                            ::serde_path_to_error::Segment::Enum { variant } => {
                                ::core::option::Option::Some(variant.clone())
                            }
                            ::serde_path_to_error::Segment::Unknown => ::core::option::Option::None,
                        })
                        .collect();
                    ::core::result::Result::Err(Refusal {
                        path: steps.join("."),
                        error,
                    })
                }
            }
        }

        /// Which fault a serde refusal is, and what it says.
        ///
        /// serde_json classifies its own refusals, and that classification is the line between the
        /// two kinds. `Syntax` and `Eof` say the bytes are not a document at all, which is a
        /// sender whose serialization is broken. `Data` says the bytes read as a document and did
        /// not match the message — a value someone supplied that the message does not admit, which
        /// is the same failure the validator answers for and is answered under the same kind.
        ///
        /// A `Data` refusal is listed at the path serde was at, and the key serde says is missing
        /// or unknown below it, as a broken bound is: the field `entities.1.title`.
        ///
        /// The byte offset serde appends is dropped. It locates the failure inside an encoding the
        /// caller never saw, and it is removed by rebuilding it from the refusal's own line and
        /// column rather than by matching the sentence for it.
        fn refused_payload(
            operation: &str,
            refusal: &Refusal,
        ) -> $crate::#module::ServiceFault {
            let reported = refusal.error.to_string();
            let offset = format!(
                " at line {} column {}",
                refusal.error.line(),
                refusal.error.column()
            );
            let said = reported.strip_suffix(&offset).unwrap_or(reported.as_str());
            if matches!(refusal.error.classify(), ::serde_json::error::Category::Data) {
                if $crate::#module::named_field(said).is_some() {
                    return $crate::#module::ServiceFault::failed_validation(
                        operation,
                        $crate::#module::refused_at(&refusal.path, said),
                    );
                }
                let mut path = refusal.path.clone();
                if said.starts_with("missing field ") || said.starts_with("unknown field ") {
                    if let ::core::option::Option::Some(key) = serde_named_field(said) {
                        let named = path == key || path.ends_with(&format!(".{key}"));
                        if !named {
                            if !path.is_empty() {
                                path.push('.');
                            }
                            path.push_str(key);
                        }
                    }
                }
                return $crate::#module::ServiceFault::failed_validation(
                    operation,
                    ::std::vec![$crate::#module::ServiceFaultIssue::new(
                        (!path.is_empty()).then_some(path.as_str()),
                        said,
                    )],
                );
            }
            $crate::#module::ServiceFault::undeserializable_payload(operation, said)
        }
    }
}

/// `ReplyHandle`, the type the server macro's own consumer loop hands the dispatcher: one per
/// delivery, answering over the very `lapin::Channel` the delivery arrived on.
fn reply_handle_type() -> TokenStream {
    quote! {
        /// Everything answering one message needs.
        pub struct ReplyHandle<'reply> {
            channel: &'reply ::lapin::Channel,
            correlation_id: ::core::option::Option<::lapin::types::ShortString>,
            reply_to: ::core::option::Option<::lapin::types::ShortString>,
        }
    }
}

/// What `ReplyHandle` does with an answer: implements the dispatcher's own `Reply`, and publishes.
fn reply_handle_impls(module: &Ident) -> TokenStream {
    quote! {
        impl Reply for ReplyHandle<'_> {
            async fn fault(&self, fault: $crate::#module::ServiceFault) {
                self.publish(fault_reply(&fault), outgoing_headers(true, ::std::vec::Vec::new()))
                    .await;
            }

            async fn send<T, E>(
                &self,
                outcome: ::core::result::Result<T, E>,
                headers: ::std::vec::Vec<(::std::string::String, ::std::string::String)>,
            )
            where
                T: ::serde::Serialize + ::core::marker::Send,
                E: ::serde::Serialize + ::core::marker::Send,
            {
                let framed = reply(&outcome);
                let headers = outgoing_headers(outcome.is_err(), headers);
                drop(outcome);
                self.publish(framed, headers).await;
            }
        }

        impl ReplyHandle<'_> {
            /// Publishes the body `framed` holds to the reply queue, or to nowhere when the
            /// delivery named none, under the `type` property beside it, with `headers` as the
            /// basic-properties headers table. A reply that did not serialize is logged, and the
            /// caller is left without one.
            async fn publish(
                &self,
                framed: ::core::result::Result<(&'static str, ::std::vec::Vec<u8>), ::serde_json::Error>,
                headers: ::lapin::types::FieldTable,
            ) {
                let (kind, encoded) = match framed {
                    ::core::result::Result::Ok(framed) => framed,
                    ::core::result::Result::Err(unserializable) => {
                        ::tracing::error!(
                            error = %unserializable,
                            "an answer would not serialize; the caller is left without a reply",
                        );
                        return;
                    }
                };
                let ::core::option::Option::Some(reply_to) = self.reply_to.clone() else {
                    return;
                };
                let mut properties = ::lapin::BasicProperties::default()
                    .with_type(::lapin::types::ShortString::from(kind));
                if let ::core::option::Option::Some(correlation_id) = self.correlation_id.clone() {
                    properties = properties.with_correlation_id(correlation_id);
                }
                if !headers.inner().is_empty() {
                    properties = properties.with_headers(headers);
                }
                if let ::core::result::Result::Err(refused) = self
                    .channel
                    .basic_publish(
                        ::lapin::types::ShortString::from(""),
                        reply_to.clone(),
                        ::lapin::options::BasicPublishOptions::default(),
                        &encoded,
                        properties,
                    )
                    .await
                {
                    ::tracing::error!(
                        error = %refused,
                        reply_queue = reply_to.as_str(),
                        "the reply could not be published",
                    );
                }
            }
        }
    }
}

/// The `Reply` trait, which a transport implements once per dispatcher it places.
pub(super) fn reply_trait(contract: &Ident, module: &Ident, with_send: bool) -> TokenStream {
    let reply_doc = if with_send {
        format!(
            "The handle a transport gives the `{contract}` dispatcher so it can settle *this* \
             message.\n\n\
             A request-and-reply operation answers with [`send`](Reply::send) or \
             [`fault`](Reply::fault). A one-way operation calls neither, and the transport \
             acknowledges the delivery after dispatch returns. Encoding sits behind the trait, \
             which is what keeps the generator out of the wire format. `send`'s `headers` \
             carries every `header_out` value a bound operation declared, and is empty for every \
             other one."
        )
    } else {
        format!(
            "The handle a transport gives the `{contract}` dispatcher so it can settle *this* \
             message.\n\n\
             Every operation this service declares is one-way, so the only settlement is \
             [`fault`](Reply::fault) - for a payload that fails to decode or validate, or a \
             message naming an operation this dispatcher does not recognise. Encoding sits \
             behind the trait, which is what keeps the generator out of the wire format."
        )
    };
    let send = with_send.then(|| {
        quote! {
            /// Answer with the outcome the operation declared, and the headers a `header_out` or
            /// `error_header_out` binding wrote beside it. The transport writes it to the wire.
            fn send<T, E>(
                &self,
                outcome: ::core::result::Result<T, E>,
                headers: ::std::vec::Vec<(::std::string::String, ::std::string::String)>,
            ) -> impl ::core::future::Future<Output = ()> + ::core::marker::Send
            where
                T: ::serde::Serialize + ::core::marker::Send,
                E: ::serde::Serialize + ::core::marker::Send;
        }
    });
    quote! {
        #[doc = #reply_doc]
        pub trait Reply {
            /// Answer with a defect the operation never declared.
            fn fault(
                &self,
                fault: $crate::#module::ServiceFault,
            ) -> impl ::core::future::Future<Output = ()> + ::core::marker::Send;

            #send
        }
    }
}

/// What the service is handed beside every message the consumer loop reads.
fn server_context(non_exhaustive: bool) -> TokenStream {
    let sealed = exhaustiveness(non_exhaustive);
    quote! {
        /// What the service is handed beside every message.
        #sealed
        pub struct Context {
            /// The span every log line of the operation lands in.
            pub logger: ::tracing::Span,
        }
    }
}

/// `Context::new`, under `non_exhaustive` alone: the one way another crate builds a sealed
/// `Context`, as a call to `dispatch` made outside the consumer loop does.
fn server_context_impl(non_exhaustive: bool) -> TokenStream {
    if !non_exhaustive {
        return TokenStream::new();
    }
    quote! {
        impl Context {
            /// The context of a call made outside the consumer loop, its log lines landing in
            /// `logger`.
            #[must_use = "a context is read only by the call it is handed to"]
            pub const fn new(logger: ::tracing::Span) -> Self {
                Self { logger }
            }
        }
    }
}

/// The server half: everything the dispatcher emits, plus the wire framing, the reply handle, the
/// context and the consumer loop that turn a real `lapin::Channel` delivery into a call on an
/// implementation.
fn server_macro(service: &ServiceDef, transport: Transport, non_exhaustive: bool) -> TokenStream {
    let contract = &service.ident;
    let module = module_ident(service);
    let macro_name = super::server_macro_ident(service, transport);
    let macro_doc = format!(
        "The `{contract}` server for the `{}` transport, held as tokens rather than compiled \
         here.\n\n\
         It takes no arguments and emits every item the dispatcher does, plus `Context`, a \
         `ReplyHandle` that implements `Reply`, the wire framing a reply is built through, \
         `serve_until`, the consumer loop itself, and `serve_deliveries`, the loop it runs with the \
         broker taken out. The caller supplies the module they land in, and \
         two transports in one crate cannot collide. The invoking crate names `lapin`, `tokio`, \
         `futures`, `serde`, `serde_json`, `serde_path_to_error` and `tracing` in its own \
         manifest, because the items below call all seven.\n\n\
         # Where to place it\n\n\
         In a module of its own file, with the `mod` declaration above the crate's `use` \
         items:\n\n\
         ```text\n\
         // src/lib.rs\n\
         mod amqp;\n\
         \n\
         // src/amqp.rs\n\
         the_contract_crate::{macro_name}!();\n\
         ```\n\n\
         An inline `mod amqp {{ ... }}` earns `clippy::inline_modules`, and a `mod` written below a \
         `use` earns `clippy::arbitrary_source_item_ordering`. Both land in the consumer's build \
         rather than in this one.\n\n\
         The crate that *declared* the service reaches this by its bare name in textual scope, \
         below the declaration, the same way it reaches the dispatcher and client macros. Any \
         other crate reaches it by path, as above.",
        transport.name()
    );
    // Grouped types, then impls, then functions: `dispatcher_types` and `dispatcher_fns` are what
    // `dispatcher_items` calls too, interleaved here with the server's own.
    let framing_consts = wire_framing_consts();
    let loop_consts = consumer_loop_consts();
    let context = server_context(non_exhaustive);
    let dispatch_types = dispatcher_types(service);
    let reply_type = reply_handle_type();
    let loop_type = consumer_loop_type(non_exhaustive);
    let context_impl = server_context_impl(non_exhaustive);
    let dispatch_impls = dispatcher_impls(service);
    let reply_impls = reply_handle_impls(&module);
    let dispatch_fns = dispatcher_fns(service, false);
    let framing_fns = wire_framing_fns(&module);
    let loop_fn = consumer_loop(contract);
    let loop_driver = consumer_loop_driver();
    let loop_helpers = consumer_loop_helpers();
    quote! {
        #[doc = #macro_doc]
        #[macro_export]
        macro_rules! #macro_name {
            () => {
                #framing_consts
                #loop_consts

                #context
                #dispatch_types
                #reply_type
                #loop_type

                #context_impl
                #dispatch_impls
                #reply_impls

                #dispatch_fns
                #framing_fns
                #loop_fn
                #loop_driver
                #loop_helpers
            };
        }
    }
}

pub(super) fn transport_trait(contract: &Ident) -> TokenStream {
    let transport_doc = format!(
        "What binds a `{contract}` client to a bus.\n\n\
         The operation name travels beside the payload rather than inside it, so no message type \
         has to reserve a key for routing. The payload is handed over as a value rather than as \
         bytes, for the same reason `Reply::send` is handed one: the transport writes it to its own \
         wire. What the transport adds, a correlation id or an error flag, travels in the headers \
         or the properties of the message, never inside the payload. `headers` carries one JSON-encoded entry per \
         `header_in` binding a bound operation declared, and is empty for every other one — on \
         AMQP these ride the message's own basic-properties headers table, beside whatever the \
         transport merges in.\n\n\
         Both methods answer a `Result`. `Err` is for a call that did not travel — a deadline the \
         transport imposed, a connection that went away — and carries whatever the transport wants \
         to say about it in words; the client turns it into a fault of kind `transport-failure`. \
         Deadlines, retries and backpressure are the transport's own: this arm is where the answer \
         is reported, not where it is decided. `request`'s answer carries the reply's own headers \
         back beside its payload, which is where a `header_out` value is read from."
    );
    quote! {
        #[doc = #transport_doc]
        pub trait Transport {
            /// Sends a message no reply is expected for, answering `Err` with what stopped it in
            /// words if the message never went out.
            fn notify<T>(
                &self,
                operation: &str,
                payload: T,
                headers: ::std::vec::Vec<(::std::string::String, ::std::string::String)>,
            ) -> impl ::core::future::Future<Output = ::core::result::Result<(), ::std::string::String>> + ::core::marker::Send
            where
                T: ::serde::Serialize + ::core::marker::Send;

            /// Sends a message and answers with the encoded reply and the headers it carried, or
            /// `Err` with what stopped it in words if the call never landed and no reply is
            /// coming.
            fn request<T>(
                &self,
                operation: &str,
                payload: T,
                headers: ::std::vec::Vec<(::std::string::String, ::std::string::String)>,
            ) -> impl ::core::future::Future<Output = ::core::result::Result<(::std::vec::Vec<u8>, ::std::vec::Vec<(::std::string::String, ::std::string::String)>), ::std::string::String>>
            + ::core::marker::Send
            where
                T: ::serde::Serialize + ::core::marker::Send;
        }
    }
}

/// The constants the wire framing is built from.
fn wire_framing_consts() -> TokenStream {
    quote! {
        /// The `type` a reply carries when the operation answered with the value it declared.
        const RESPONSE: &str = "response";
        /// The `type` a reply carries when the operation answered with the error it declared.
        const ERROR: &str = "error";
        /// The `type` a reply carries when the answer is a fault: a defect the operation never
        /// declared.
        const FAULT: &str = "fault";
        /// The header name [`ReplyHandle`](reply_handle_impls) writes the boolean `true` under on a
        /// failed reply — reserved, and refused as a `header_out` name, so a bound value never
        /// collides with it.
        const IS_ERROR_HEADER: &str = "is_error";
    }
}

/// The wire framing a reply and a fault are built through. A reply's body is the payload alone —
/// the value, the declared error or the fault, exactly as the generated `dispatch` wrote it — and
/// everything else rides beside it: which of the three it is in the AMQP `type` property, the
/// correlation id in `correlation_id`, and `is_error` and every `header_out` value in the headers
/// table.
fn wire_framing_fns(module: &Ident) -> TokenStream {
    quote! {
        /// One fault, as the reply that carries it: the `type` property and the body.
        ///
        /// # Errors
        ///
        /// Why the fault does not serialize.
        pub fn fault_reply(
            fault: &$crate::#module::ServiceFault,
        ) -> ::core::result::Result<(&'static str, ::std::vec::Vec<u8>), ::serde_json::Error> {
            ::serde_json::to_vec(fault).map(|body| (FAULT, body))
        }

        /// One answer, as the reply that carries it: the `type` property naming which of the two it
        /// is, and the body.
        ///
        /// # Errors
        ///
        /// Why the answer does not serialize.
        pub fn reply<T, E>(
            outcome: &::core::result::Result<T, E>,
        ) -> ::core::result::Result<(&'static str, ::std::vec::Vec<u8>), ::serde_json::Error>
        where
            T: ::serde::Serialize,
            E: ::serde::Serialize,
        {
            match outcome {
                ::core::result::Result::Ok(value) => ::serde_json::to_vec(value).map(|body| (RESPONSE, body)),
                ::core::result::Result::Err(declared) => ::serde_json::to_vec(declared).map(|body| (ERROR, body)),
            }
        }

        /// The headers table [`ReplyHandle`](reply_handle_impls)'s `fault` and `send` publish:
        /// each `header_out` value as JSON text, plus `is_error` as the boolean `true` when the
        /// reply `failed`.
        pub fn outgoing_headers(
            failed: bool,
            headers: ::std::vec::Vec<(::std::string::String, ::std::string::String)>,
        ) -> ::lapin::types::FieldTable {
            let mut table = ::lapin::types::FieldTable::default();
            for (name, value) in headers {
                table.insert(
                    ::lapin::types::ShortString::from(name),
                    ::lapin::types::AMQPValue::LongString(::lapin::types::LongString::from(value)),
                );
            }
            if failed {
                table.insert(
                    ::lapin::types::ShortString::from(IS_ERROR_HEADER),
                    ::lapin::types::AMQPValue::Boolean(true),
                );
            }
            table
        }
    }
}
