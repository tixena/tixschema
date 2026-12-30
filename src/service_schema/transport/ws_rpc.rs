//! The `ws_rpc` transport: the `amqp_rpc` request, notify and reply terms over one WebSocket as
//! JSON text frames.

use super::Transport;
use super::amqp_rpc::{
    Generated, answer_reader, declares_a_reply, declares_header_in, declares_header_out,
    dispatcher_fns, fault_mirror, fault_mirror_readers, header_decoder, incoming_message,
    incoming_message_accessors, method, placement_doc, refusal_type, reply_trait, transport_trait,
};
use crate::service_schema::parse::ServiceDef;
use crate::service_schema::support::{exhaustiveness, module_ident};
use proc_macro2::TokenStream;
use quote::{format_ident, quote};
use syn::Ident;

/// Which half of the wire a `Frame` codec belongs to. A frame naming a `kind` the other side
/// reads decodes to `Frame::Ignored` rather than a refusal, so each side's own `_ => None` /
/// `_ => {}` arm still covers it.
#[derive(Clone, Copy)]
enum Side {
    Client,
    Dispatcher,
}

pub fn emit(service: &ServiceDef, transport: Transport, non_exhaustive: bool) -> TokenStream {
    let dispatcher = dispatcher_macro(service, transport, non_exhaustive);
    let client = client_macro(service, transport, non_exhaustive);
    quote! {
        #dispatcher
        #client
    }
}

/// The dispatcher half: everything that turns one inbound text frame into a call on an
/// implementation and a reply frame to send, held as tokens for whoever answers the service.
fn dispatcher_macro(
    service: &ServiceDef,
    transport: Transport,
    non_exhaustive: bool,
) -> TokenStream {
    let contract = &service.ident;
    let module = module_ident(service);
    let macro_name = super::dispatcher_macro_ident(service, transport);
    let placement = placement_doc(&macro_name, "ws_transport", "the_contract_crate::");
    let macro_doc = format!(
        "The `{contract}` dispatcher for the `{}` transport, held as tokens rather than compiled \
         here.\n\n\
         It takes no arguments and emits bare items - `IncomingMessage`, `Reply` and `dispatch`, \
         beside the readers an arm needs, plus this transport's own frame codec, `FrameReply` and \
         `answer` - so the caller supplies the module they land in and two transports in one \
         crate cannot collide. The invoking crate names `serde`, `serde_json`, \
         `serde_path_to_error` and `tracing` in its own manifest, because the items below call \
         them.\n\n\
         {placement}",
        transport.name()
    );
    let claims_headers = declares_header_in(service);
    let with_send = declares_a_reply(service);
    let service_const = frame_codec_const(&contract.to_string());
    let frame_type = frame_codec_type(Side::Dispatcher, non_exhaustive);
    let reply_struct_type = frame_reply_type(&module);
    let incoming_type = incoming_message(claims_headers, true);
    let reply_trait_type = reply_trait(contract, &module, with_send);
    let refusal_type = if service.operations.is_empty() {
        TokenStream::new()
    } else {
        refusal_type()
    };
    let head_type = frame_head_type(Side::Dispatcher);
    let frame_impl = frame_codec_impl(Side::Dispatcher);
    let reply_struct_impl = frame_reply_impl(&module);
    let reply_trait_impl = frame_reply_trait_impl(&module, with_send);
    let incoming_impl = incoming_message_accessors(claims_headers, true);
    let dispatch_fns = dispatcher_fns(service, true);
    let codec_fns = frame_codec_fns();
    let answer_doc = format!(
        "Answers one text frame on this `{contract}`'s behalf: a request naming this service is \
         dispatched and its reply frame returned; a notify naming this service is dispatched and \
         nothing returned; a ping is answered with a pong. Anything else - another service's \
         frame, a reply, text this transport does not recognise - answers `None`."
    );
    quote! {
        #[doc = #macro_doc]
        #[macro_export]
        macro_rules! #macro_name {
            () => {
                #service_const

                #frame_type
                #head_type
                #reply_struct_type
                #incoming_type
                #reply_trait_type
                #refusal_type

                #frame_impl
                #reply_struct_impl
                #reply_trait_impl
                #incoming_impl

                #dispatch_fns
                #codec_fns

                #[doc = #answer_doc]
                pub async fn answer<S, Ctx>(text: &str, svc: &S, ctx: &Ctx) -> ::core::option::Option<::std::string::String>
                where
                    S: $crate::#contract<Ctx> + ::core::marker::Sync,
                    Ctx: ::core::marker::Sync,
                {
                    match Frame::decode(text) {
                        ::core::result::Result::Ok(Frame::Request { id, service, message }) if service == SERVICE => {
                            let reply = FrameReply::new(&id);
                            dispatch(svc, ctx, &message, &reply).await;
                            ::core::option::Option::Some(reply.into_text())
                        }
                        ::core::result::Result::Ok(Frame::Notify { service, message }) if service == SERVICE => {
                            dispatch(svc, ctx, &message, &FrameReply::new("")).await;
                            ::core::option::Option::None
                        }
                        ::core::result::Result::Ok(Frame::Ping) => ::core::option::Option::Some(pong_frame()),
                        _ => ::core::option::Option::None,
                    }
                }
            };
        }
    }
}

/// `SERVICE`, the name `Frame::decode`, `FrameReply` and `answer` all match a frame's own
/// `service` field against.
fn frame_codec_const(contract_name: &str) -> TokenStream {
    quote! {
        /// The name every frame for this service carries in its own `service` field.
        pub const SERVICE: &str = #contract_name;
    }
}

/// `Frame`, the one type a frame off the socket reads into — the dispatcher's own reads request,
/// notify and ping; the client's own reads reply, ping and pong. Either carries `Ignored` for a
/// frame belonging to the other side.
fn frame_codec_type(side: Side, non_exhaustive: bool) -> TokenStream {
    let sealed = exhaustiveness(non_exhaustive);
    match side {
        Side::Dispatcher => quote! {
            /// One frame as read off the socket: a call this service is asked to make and must
            /// answer, a call it is told about and owes no reply, a liveness probe, or a frame
            /// this side has nothing to do with.
            #sealed
            pub enum Frame {
                /// A call this service is asked to make and must answer.
                Request {
                    id: ::std::string::String,
                    service: ::std::string::String,
                    message: IncomingMessage,
                },
                /// A call this service is told about and owes no reply.
                Notify { service: ::std::string::String, message: IncomingMessage },
                /// A liveness probe this side answers with a pong.
                Ping,
                /// A reply or a pong: read by the client macro instead.
                Ignored,
            }
        },
        Side::Client => quote! {
            /// One frame as read off the socket: an answer to a call this side made, a liveness
            /// probe or its answer, or a frame this side has nothing to do with.
            #sealed
            pub enum Frame {
                /// An answer to a call this side made.
                Reply {
                    id: ::std::string::String,
                    service: ::std::string::String,
                    headers: ::std::vec::Vec<(::std::string::String, ::std::string::String)>,
                },
                /// A liveness probe this side answers with a pong.
                Ping,
                /// A liveness answer to a ping this side sent.
                Pong,
                /// A request or a notify: read by the dispatcher macro instead.
                Ignored,
            }
        },
    }
}

/// `FrameHead`, the labels `Frame::decode` routes a frame by.
fn frame_head_type(side: Side) -> TokenStream {
    let operation = matches!(side, Side::Dispatcher)
        .then(|| quote! { operation: ::core::option::Option<::std::string::String>, });
    let own_keys = match side {
        Side::Dispatcher => quote! {
            #[serde(default, rename = "payload")]
            _payload: ::serde::de::IgnoredAny,
        },
        Side::Client => quote! {
            #[serde(default, rename = "error")]
            _error: ::serde::de::IgnoredAny,
            #[serde(default, rename = "ok")]
            _ok: ::serde::de::IgnoredAny,
            #[serde(default, rename = "value")]
            _value: ::serde::de::IgnoredAny,
        },
    };
    quote! {
        /// The labels a frame is routed by, and the frame's other keys, named so that one there
        /// twice is refused. `headers` stays untyped: which operation its entries belong to is
        /// not known here.
        #[derive(::serde::Deserialize)]
        struct FrameHead {
            #own_keys
            headers: ::core::option::Option<::serde_json::Value>,
            id: ::core::option::Option<::std::string::String>,
            kind: ::core::option::Option<::std::string::String>,
            #operation
            service: ::core::option::Option<::std::string::String>,
        }
    }
}

/// `reads_whole`, asked of a JSON text that `IgnoredAny` read past.
pub(super) fn whole_reader() -> TokenStream {
    quote! {
        /// Whether serde reads every number and every string of `text`, which is JSON.
        /// `IgnoredAny` reads past a number beyond an `f64` and past half a surrogate pair.
        fn reads_whole(text: &str) -> bool {
            let mut rest = text;
            while let ::core::option::Option::Some(at) = rest.find(|held: char| held == '"' || held == '-' || held.is_ascii_digit()) {
                let token = &rest[at..];
                let mut escaped = false;
                let length = if token.starts_with('"') {
                    token
                        .char_indices()
                        .skip(1)
                        .find(|&(_, held)| {
                            let closes = held == '"' && !escaped;
                            escaped = held == '\\' && !escaped;
                            closes
                        })
                        .map_or(token.len(), |(end, _)| end + 1)
                } else {
                    token
                        .find(|held: char| !matches!(held, '0'..='9' | '+' | '-' | '.' | 'E' | 'e'))
                        .unwrap_or(token.len())
                };
                let (held, after) = token.split_at(length);
                let read = if held.starts_with('"') {
                    !held.contains("\\u") || ::serde_json::from_str::<::std::string::String>(held).is_ok()
                } else {
                    ::serde_json::from_str::<::serde_json::Number>(held).is_ok()
                };
                if !read {
                    return false;
                }
                rest = after;
            }
            true
        }
    }
}

/// `Frame::decode`, the one reader every frame kind above is read through.
fn frame_codec_impl(side: Side) -> TokenStream {
    let arms = match side {
        Side::Dispatcher => quote! {
            let kind = named(head.kind, "kind")?;
            let read_message = |operation: ::core::option::Option<::std::string::String>,
                                headers: ::core::option::Option<::serde_json::Value>|
             -> ::core::result::Result<IncomingMessage, ::std::string::String> {
                ::core::result::Result::Ok(IncomingMessage::new(
                    named(operation, "operation")?,
                    text.as_bytes().to_vec(),
                    headers_of(headers),
                ))
            };
            match kind.as_str() {
                "request" => ::core::result::Result::Ok(Frame::Request {
                    id: named(head.id, "id")?,
                    service: named(head.service, "service")?,
                    message: read_message(head.operation, head.headers)?,
                }),
                "notify" => ::core::result::Result::Ok(Frame::Notify {
                    service: named(head.service, "service")?,
                    message: read_message(head.operation, head.headers)?,
                }),
                "ping" => ::core::result::Result::Ok(Frame::Ping),
                "reply" | "pong" => ::core::result::Result::Ok(Frame::Ignored),
                other => ::core::result::Result::Err(format!("unknown frame kind `{other}`")),
            }
        },
        Side::Client => quote! {
            match named(head.kind, "kind")?.as_str() {
                "reply" => ::core::result::Result::Ok(Frame::Reply {
                    id: named(head.id, "id")?,
                    service: named(head.service, "service")?,
                    headers: headers_of(head.headers),
                }),
                "ping" => ::core::result::Result::Ok(Frame::Ping),
                "pong" => ::core::result::Result::Ok(Frame::Pong),
                "request" | "notify" => ::core::result::Result::Ok(Frame::Ignored),
                other => ::core::result::Result::Err(format!("unknown frame kind `{other}`")),
            }
        },
    };
    quote! {
        impl Frame {
            /// Reads one frame off the wire. Text that is not JSON, is not a JSON object, names no
            /// `kind` this transport recognises, or holds a label twice or one that is no text, is
            /// refused, naming why. A frame naming a `kind` the other side reads decodes to
            /// `Frame::Ignored` instead.
            ///
            /// # Errors
            ///
            /// The text of why `text` did not read as a frame.
            pub fn decode(text: &str) -> ::core::result::Result<Frame, ::std::string::String> {
                // serde reads a struct out of an array too, which is no frame.
                if !text.trim_start().starts_with('{') {
                    return ::core::result::Result::Err(match ::serde_json::from_str::<::serde::de::IgnoredAny>(text) {
                        ::core::result::Result::Ok(_) => "frame is not an object".to_owned(),
                        ::core::result::Result::Err(refused) => format!("not JSON: {refused}"),
                    });
                }
                let head: FrameHead = ::serde_json::from_str(text).map_err(|refused| {
                    if refused.is_data() {
                        format!("not a frame: {refused}")
                    } else {
                        format!("not JSON: {refused}")
                    }
                })?;
                if !reads_whole(text) {
                    return ::core::result::Result::Err(
                        "not JSON: it holds a number beyond an `f64`, or half a surrogate pair".to_owned(),
                    );
                }
                #arms
            }
        }
    }
}

/// `pong_frame`, emitted on both sides, and the private helpers `Frame::decode` and
/// `FrameReply::write` read a frame's fields and its headers through.
fn frame_codec_fns() -> TokenStream {
    let whole_reader = whole_reader();
    quote! {
        #whole_reader

        /// The text frame a liveness probe is answered with.
        pub fn pong_frame() -> ::std::string::String {
            ::serde_json::json!({ "kind": "pong" }).to_string()
        }

        /// One required string key off a frame, or `Err` naming it.
        fn named(
            read: ::core::option::Option<::std::string::String>,
            key: &str,
        ) -> ::core::result::Result<::std::string::String, ::std::string::String> {
            read.ok_or_else(|| format!("frame carries no string `{key}`"))
        }

        /// The headers a frame carried beside its payload, read into the `(name, text)` pairs
        /// `IncomingMessage` stores and a `header_in` binding decodes — each value JSON-encoded,
        /// which is what lets it decode into whatever type a binding declared. `headers_table` is
        /// the inverse.
        fn headers_of(
            headers: ::core::option::Option<::serde_json::Value>,
        ) -> ::std::vec::Vec<(::std::string::String, ::std::string::String)> {
            let ::core::option::Option::Some(::serde_json::Value::Object(headers)) = headers else {
                return ::std::vec::Vec::new();
            };
            headers
                .into_iter()
                .map(|(name, value)| (name, value.to_string()))
                .collect()
        }

        /// The inverse of `headers_of`: a header list, decoded back off its JSON encoding into one
        /// object a frame carries under `headers` — a reply's own `header_out` values, or a
        /// request's or notify's own `header_in` values. `None` for an empty list, so the key is
        /// left off entirely rather than sent empty.
        fn headers_table(headers: ::std::vec::Vec<(::std::string::String, ::std::string::String)>) -> ::core::option::Option<::serde_json::Value> {
            if headers.is_empty() {
                return ::core::option::Option::None;
            }
            let mut table = ::serde_json::Map::new();
            for (name, encoded) in headers {
                let value = ::serde_json::from_str(&encoded)
                    .unwrap_or_else(|_| ::serde_json::Value::String(encoded));
                table.insert(name, value);
            }
            ::core::option::Option::Some(::serde_json::Value::Object(table))
        }
    }
}

/// `FrameReply`, the one type a request frame is answered through.
fn frame_reply_type(module: &Ident) -> TokenStream {
    quote! {
        /// The `Reply` a request frame is answered through: renders the reply frame the adapter
        /// sends, and the empty success a `request` naming a one-way operation is left unwritten.
        pub struct FrameReply {
            faulted: ::std::sync::Mutex<::core::option::Option<$crate::#module::ServiceFault>>,
            id: ::std::string::String,
            written: ::std::sync::Mutex<::core::option::Option<::std::string::String>>,
        }

        /// The reply frame as it is written, the answer in it borrowed.
        #[derive(::serde::Serialize)]
        struct ReplyFrame<'reply, T, E> {
            #[serde(skip_serializing_if = "::core::option::Option::is_none")]
            error: ::core::option::Option<&'reply E>,
            #[serde(skip_serializing_if = "::core::option::Option::is_none")]
            headers: ::core::option::Option<::serde_json::Value>,
            id: &'reply str,
            kind: &'reply str,
            ok: bool,
            service: &'reply str,
            #[serde(skip_serializing_if = "::core::option::Option::is_none")]
            value: ::core::option::Option<&'reply T>,
        }
    }
}

/// `FrameReply`'s own inherent methods: `faulted`, `into_text`, `new` and the private `write` an
/// outcome and a fault are both framed through, in that alphabetical order. `into_text` frames the
/// fault out of `faulted`, so a consumer that never asks for it still uses the method.
fn frame_reply_impl(module: &Ident) -> TokenStream {
    quote! {
        impl FrameReply {
            /// The fault the request was answered with, or `None` where it was answered with a
            /// success or a declared error, or not at all. Asked before `into_text`, which
            /// consumes the reply.
            pub fn faulted(&self) -> ::core::option::Option<$crate::#module::ServiceFault> {
                self.faulted.lock().unwrap().clone()
            }

            /// The reply frame, or the empty success a `request` naming a one-way operation is
            /// answered with — a requester is never left waiting on a reply that never comes.
            pub fn into_text(self) -> ::std::string::String {
                if let ::core::option::Option::Some(fault) = self.faulted() {
                    self.write::<(), _>(
                        &::core::result::Result::Err(::serde_json::json!({ "isServiceFault": true, "fault": fault })),
                        ::std::vec::Vec::new(),
                    );
                }
                self.written.into_inner().unwrap().unwrap_or_else(|| {
                    ::serde_json::json!({
                        "kind": "reply",
                        "id": self.id,
                        "service": SERVICE,
                        "ok": true,
                        "value": null,
                    })
                    .to_string()
                })
            }

            pub fn new(id: &str) -> Self {
                Self {
                    faulted: ::std::sync::Mutex::new(::core::option::Option::None),
                    id: id.to_owned(),
                    written: ::std::sync::Mutex::new(::core::option::Option::None),
                }
            }

            /// Writes the reply frame for `into_text` to return.
            fn write<T, E>(
                &self,
                outcome: &::core::result::Result<T, E>,
                headers: ::std::vec::Vec<(::std::string::String, ::std::string::String)>,
            )
            where
                T: ::serde::Serialize,
                E: ::serde::Serialize,
            {
                match ::serde_json::to_string(&ReplyFrame {
                    error: outcome.as_ref().err(),
                    headers: headers_table(headers),
                    id: &self.id,
                    kind: "reply",
                    ok: outcome.is_ok(),
                    service: SERVICE,
                    value: outcome.as_ref().ok(),
                }) {
                    ::core::result::Result::Ok(text) => {
                        *self.written.lock().unwrap() = ::core::option::Option::Some(text);
                    }
                    ::core::result::Result::Err(unserializable) => ::tracing::error!(
                        error = %unserializable,
                        "an answer would not serialize; the caller is left without a reply",
                    ),
                }
            }
        }
    }
}

/// `impl Reply for FrameReply`: `fault` always, and `send` only where the service declares a
/// reply-shaped operation — alphabetical where both are present. Both settle the reply
/// synchronously and awake nothing — a `Future` this trait needs only for the seam every
/// transport's `Reply` shares, not for any wait `FrameReply` itself has to do.
fn frame_reply_trait_impl(module: &Ident, with_send: bool) -> TokenStream {
    let send = with_send.then(|| {
        quote! {
            fn send<T, E>(
                &self,
                outcome: ::core::result::Result<T, E>,
                headers: ::std::vec::Vec<(::std::string::String, ::std::string::String)>,
            ) -> impl ::core::future::Future<Output = ()> + ::core::marker::Send
            where
                T: ::serde::Serialize + ::core::marker::Send,
                E: ::serde::Serialize + ::core::marker::Send,
            {
                self.write(&outcome, headers);
                ::core::future::ready(())
            }
        }
    });
    quote! {
        impl Reply for FrameReply {
            fn fault(
                &self,
                fault: $crate::#module::ServiceFault,
            ) -> impl ::core::future::Future<Output = ()> + ::core::marker::Send {
                *self.faulted.lock().unwrap() = ::core::option::Option::Some(fault);
                ::core::future::ready(())
            }

            #send
        }
    }
}

/// The macro-level doc and the client type's own doc, split out of [`client_macro`] to keep that
/// function under clippy's line count.
fn client_macro_docs(
    contract: &Ident,
    transport: Transport,
    published: &Ident,
) -> (String, String) {
    let placement = placement_doc(
        published,
        "ws_client",
        "use the_contract_crate::{OpenBalanceRequest, OpenBalanceResponse};\n\n\
         the_contract_crate::",
    );
    let macro_doc = format!(
        "The `{contract}` client for the `{}` transport, held as tokens rather than compiled \
         here.\n\n\
         It takes no arguments and emits bare items - the seam, the client type and one method \
         per operation, plus this transport's own `SERVICE`, `Frame`, `request_frame`, \
         `notify_frame`, `FrameWriter` and `FrameSession` - so the caller supplies the module \
         they land in and two transports in one crate cannot collide.\n\n\
         The invoking crate names `serde`, `serde_json` and `serde_path_to_error` in its own \
         manifest, the expansion calling all three. It names no `tracing`: nothing here catches a \
         panic, so nothing here has anything to write down. `FrameSession`'s correlation map \
         names no runtime crate beyond those three either - `core` and `std` are enough for a \
         mutex and a waker.\n\n\
         {placement}\n\n\
         The `use` names the types the author declared one by one - the messages, the successes \
         and the errors a method signature spells, which this expansion writes exactly as they \
         were written there. `use the_contract_crate::*;` would resolve the same names and earn \
         the consumer a `clippy::wildcard_imports` they cannot fix from where they stand.",
        transport.name()
    );
    let client_doc = format!(
        "A `{contract}` caller, over any transport that can send an operation name beside a \
         payload - `FrameWriter` for a one-way push, `FrameSession` for a call that waits on its \
         own reply.\n\n\
         Every operation on the trait has a method here, taking that operation's arguments and \
         nothing else: the context is the implementation's and never reaches a caller. A \
         request-and-reply operation answers `Result<Success, CallError<Error>>`; a one-way \
         operation answers nothing beyond the send, save for the fault it owes when the message it \
         was handed fails its own validation or the transport could not put it out."
    );
    (macro_doc, client_doc)
}

/// The client half: the shared client items every transport composes (the `Transport` seam, the
/// fault mirror, the client type and one `method` per operation) plus this transport's own copy of
/// the frame codec, `request_frame`, `notify_frame`, `FrameWriter` and `FrameSession`, held as
/// tokens for whoever wants to make calls or push events.
fn client_macro(service: &ServiceDef, transport: Transport, non_exhaustive: bool) -> TokenStream {
    let contract = &service.ident;
    let client = format_ident!("{contract}Client", span = contract.span());
    let published = super::client_macro_ident(service, transport);
    let generated = Generated::of(module_ident(service));
    let methods = service
        .operations
        .iter()
        .map(|operation| method(operation, &generated));
    let (macro_doc, client_doc) = client_macro_docs(contract, transport, &published);
    let service_const = frame_codec_const(&contract.to_string());
    let seam = transport_trait(contract);
    let frame_type = frame_codec_type(Side::Client, non_exhaustive);
    let head_type = frame_head_type(Side::Client);
    let call_type = call_frame_type();
    let frame_impl = frame_codec_impl(Side::Client);
    let send_type = send_frame_type();
    let writer_type = frame_writer_type();
    let writer_impl = frame_writer_impl();
    let writer_transport_impl = frame_writer_transport_impl();
    let session_types = frame_session_types();
    let awaiting_impl = awaiting_future_impl();
    let session_impl = frame_session_impl();
    let session_transport_impl = frame_session_transport_impl();
    // A fault and an answer both arrive in a reply, so a service that declares none has nothing
    // for either to read — mirrors `client_macro` in `amqp_rpc`.
    let (mirror, minting, reader) = if declares_a_reply(service) {
        (
            fault_mirror(),
            fault_mirror_readers(&generated),
            answer_reader(service, &generated),
        )
    } else {
        (TokenStream::new(), TokenStream::new(), TokenStream::new())
    };
    let header_decode = declares_header_out(service)
        .then(header_decoder)
        .unwrap_or_default();
    let codec_fns = frame_codec_fns();
    let encoders = frame_encoders();
    let boxed_send = boxed_send_fn();
    quote! {
        #[doc = #macro_doc]
        #[macro_export]
        macro_rules! #published {
            () => {
                #service_const
                #seam
                #mirror
                #frame_type
                #head_type
                #call_type
                #send_type
                #writer_type
                #session_types

                #[doc = #client_doc]
                pub struct #client<T: Transport> {
                    transport: T,
                }

                #minting
                #frame_impl
                #writer_impl
                #writer_transport_impl
                #awaiting_impl
                #session_impl
                #session_transport_impl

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
                #codec_fns
                #encoders
                #boxed_send
            };
        }
    }
}

/// The boxed send function both `FrameWriter` and `FrameSession` carry: a text frame in, `Ok(())`
/// once it is on the wire or `Err` in words if it never went out. Boxed rather than a type
/// parameter, so `FrameWriter` and `FrameSession` are nameable non-generic types and a struct field
/// can hold one - `LedgerClient<FrameSession>` needs a concrete second argument to name.
fn send_frame_type() -> TokenStream {
    quote! {
        type SendFrame = ::std::boxed::Box<
            dyn ::core::ops::Fn(::std::string::String) -> ::core::pin::Pin<
                    ::std::boxed::Box<dyn ::core::future::Future<Output = ::core::result::Result<(), ::std::string::String>> + ::core::marker::Send>,
                > + ::core::marker::Send
                + ::core::marker::Sync,
        >;
    }
}

/// Boxes a send closure into a [`SendFrame`](send_frame_type), pinning the future it returns.
fn boxed_send_fn() -> TokenStream {
    quote! {
        fn boxed_send<F, Fut>(send: F) -> SendFrame
        where
            F: ::core::ops::Fn(::std::string::String) -> Fut + ::core::marker::Send + ::core::marker::Sync + 'static,
            Fut: ::core::future::Future<Output = ::core::result::Result<(), ::std::string::String>> + ::core::marker::Send + 'static,
        {
            ::std::boxed::Box::new(move |text| {
                let sending: ::core::pin::Pin<::std::boxed::Box<dyn ::core::future::Future<Output = _> + ::core::marker::Send>> =
                    ::std::boxed::Box::pin(send(text));
                sending
            })
        }
    }
}

/// `FrameWriter`, the one-way `Transport` a server holds to push to a browser.
fn frame_writer_type() -> TokenStream {
    quote! {
        /// A one-way `Transport` over any function that puts a text frame on the wire. `request`
        /// answers `Err`: a writer keeps no correlation map to resolve one against, so a call that
        /// wants an answer needs a `FrameSession` instead.
        pub struct FrameWriter(SendFrame);
    }
}

/// `FrameWriter::new`, the one constructor a `FrameWriter` is built through.
fn frame_writer_impl() -> TokenStream {
    quote! {
        impl FrameWriter {
            /// Binds a writer to the function that puts a text frame on the wire.
            pub fn new<F, Fut>(send: F) -> Self
            where
                F: ::core::ops::Fn(::std::string::String) -> Fut + ::core::marker::Send + ::core::marker::Sync + 'static,
                Fut: ::core::future::Future<Output = ::core::result::Result<(), ::std::string::String>> + ::core::marker::Send + 'static,
            {
                Self(boxed_send(send))
            }
        }
    }
}

/// `impl Transport for FrameWriter`: `notify` writes a notify frame through the send function;
/// `request` answers `Err` naming the operation, in that alphabetical order - the same order the
/// trait declares them in.
fn frame_writer_transport_impl() -> TokenStream {
    quote! {
        impl Transport for FrameWriter {
            async fn notify<T>(
                &self,
                operation: &str,
                payload: T,
                headers: ::std::vec::Vec<(::std::string::String, ::std::string::String)>,
            ) -> ::core::result::Result<(), ::std::string::String>
            where
                T: ::serde::Serialize + ::core::marker::Send,
            {
                (self.0)(notify_frame(operation, &payload, headers)?).await
            }

            fn request<T>(
                &self,
                operation: &str,
                _: T,
                _: ::std::vec::Vec<(::std::string::String, ::std::string::String)>,
            ) -> impl ::core::future::Future<Output = ::core::result::Result<(::std::vec::Vec<u8>, ::std::vec::Vec<(::std::string::String, ::std::string::String)>), ::std::string::String>> + ::core::marker::Send
            where
                T: ::serde::Serialize + ::core::marker::Send,
            {
                // No `.await` in this body: a writer answers a call for an answer it cannot wait
                // on immediately, rather than as `async fn` sugar over nothing that ever yields.
                ::core::future::ready(::core::result::Result::Err(format!(
                    "`{operation}` expects an answer; a one-way writer carries no correlation \
                     map, use a session"
                )))
            }
        }
    }
}

/// `Slot`, `Awaiting`, `SessionInner` and `FrameSession` itself: the correlation map a
/// request-and-reply call over one socket is settled through, in `core` and `std` alone.
fn frame_session_types() -> TokenStream {
    quote! {
        /// One outstanding request's own answer: empty until `deliver` or `close` fills it, and
        /// the waker whoever is polling [`Awaiting`] for it parked there meanwhile.
        struct Slot {
            answer: ::core::option::Option<::core::result::Result<(::std::vec::Vec<u8>, ::std::vec::Vec<(::std::string::String, ::std::string::String)>), ::std::string::String>>,
            waker: ::core::option::Option<::core::task::Waker>,
        }

        /// The `Future` one `request` call awaits: ready once `deliver` or `close` filled its
        /// slot, parking its waker there otherwise. Dropped, it takes its id out of the map, so
        /// a call its caller drops leaves nothing waiting for the reply.
        struct Awaiting<'session> {
            id: ::std::string::String,
            pending: &'session ::std::sync::Mutex<::std::collections::HashMap<::std::string::String, ::std::sync::Arc<::std::sync::Mutex<Slot>>>>,
            slot: ::std::sync::Arc<::std::sync::Mutex<Slot>>,
        }

        /// What every clone of a [`FrameSession`] shares: the send function, the id counter every
        /// request draws its own id from, and the slot each outstanding request is waiting on,
        /// keyed by the id it was sent under.
        struct SessionInner {
            next: ::std::sync::atomic::AtomicU64,
            pending: ::std::sync::Mutex<::std::collections::HashMap<::std::string::String, ::std::sync::Arc<::std::sync::Mutex<Slot>>>>,
            send: SendFrame,
        }

        /// A request-and-reply `Transport` over one socket, in `core` and `std` alone. Cloning
        /// shares the session, so one clone drives the client while another feeds `deliver` every
        /// frame the socket reads.
        #[derive(Clone)]
        pub struct FrameSession {
            inner: ::std::sync::Arc<SessionInner>,
        }
    }
}

/// `impl Drop for Awaiting`, which takes the request's id out of the map, and `impl Future for
/// Awaiting`: ready with whatever `deliver` or `close` left in the slot, or pending with this
/// poll's own waker parked there to be woken by whichever reaches it first.
fn awaiting_future_impl() -> TokenStream {
    quote! {
        impl ::core::ops::Drop for Awaiting<'_> {
            fn drop(&mut self) {
                self.pending
                    .lock()
                    .unwrap_or_else(::std::sync::PoisonError::into_inner)
                    .remove(&self.id);
            }
        }

        impl ::core::future::Future for Awaiting<'_> {
            type Output = ::core::result::Result<(::std::vec::Vec<u8>, ::std::vec::Vec<(::std::string::String, ::std::string::String)>), ::std::string::String>;

            fn poll(
                self: ::core::pin::Pin<&mut Self>,
                context: &mut ::core::task::Context<'_>,
            ) -> ::core::task::Poll<Self::Output> {
                let mut slot = self.slot.lock().unwrap();
                match slot.answer.take() {
                    ::core::option::Option::Some(answer) => ::core::task::Poll::Ready(answer),
                    ::core::option::Option::None => {
                        slot.waker = ::core::option::Option::Some(context.waker().clone());
                        ::core::task::Poll::Pending
                    }
                }
            }
        }
    }
}

/// `FrameSession`'s own inherent methods: `close`, `deliver` and `new`, in that alphabetical
/// order.
fn frame_session_impl() -> TokenStream {
    quote! {
        impl FrameSession {
            /// Fails every request still waiting with `detail`, in words, and wakes each one -
            /// what a closed socket owes every call it will now never answer.
            pub fn close(&self, detail: &str) {
                let waiting = ::core::mem::take(&mut *self.inner.pending.lock().unwrap());
                for slot in waiting.into_values() {
                    let mut slot = slot.lock().unwrap();
                    slot.answer = ::core::option::Option::Some(::core::result::Result::Err(detail.to_owned()));
                    if let ::core::option::Option::Some(waker) = slot.waker.take() {
                        waker.wake();
                    }
                }
            }

            /// Reads one frame off the socket: a reply naming this service fills the slot its id
            /// is waiting on and wakes it; a ping is answered with a pong; a request, a notify or
            /// a reply for another service is ignored - this side never receives the first two,
            /// and has nothing to do with the third.
            pub async fn deliver(&self, text: &str) {
                match Frame::decode(text) {
                    ::core::result::Result::Ok(Frame::Reply {
                        id,
                        service,
                        headers,
                    }) if service == SERVICE => {
                        let ::core::option::Option::Some(slot) = self.inner.pending.lock().unwrap().remove(&id) else {
                            return;
                        };
                        let encoded = text.as_bytes().to_vec();
                        let mut slot = slot.lock().unwrap();
                        slot.answer = ::core::option::Option::Some(::core::result::Result::Ok((encoded, headers)));
                        if let ::core::option::Option::Some(waker) = slot.waker.take() {
                            waker.wake();
                        }
                    }
                    ::core::result::Result::Ok(Frame::Ping) => {
                        let _ = (self.inner.send)(pong_frame()).await;
                    }
                    _ => {}
                }
            }

            /// Binds a session to the function that puts a text frame on the wire.
            pub fn new<F, Fut>(send: F) -> Self
            where
                F: ::core::ops::Fn(::std::string::String) -> Fut + ::core::marker::Send + ::core::marker::Sync + 'static,
                Fut: ::core::future::Future<Output = ::core::result::Result<(), ::std::string::String>> + ::core::marker::Send + 'static,
            {
                Self {
                    inner: ::std::sync::Arc::new(SessionInner {
                        next: ::std::sync::atomic::AtomicU64::new(0),
                        pending: ::std::sync::Mutex::new(::std::collections::HashMap::new()),
                        send: boxed_send(send),
                    }),
                }
            }
        }
    }
}

/// `impl Transport for FrameSession`: `notify` writes a notify frame through the send function;
/// `request` allocates the next id, encodes the request frame, registers a slot, sends the frame
/// and awaits it. The slot goes back out with the `Awaiting` that holds it, where the send fails
/// and where the caller drops the call. The two are in alphabetical order, the same order the
/// trait declares them in.
fn frame_session_transport_impl() -> TokenStream {
    quote! {
        impl Transport for FrameSession {
            async fn notify<T>(
                &self,
                operation: &str,
                payload: T,
                headers: ::std::vec::Vec<(::std::string::String, ::std::string::String)>,
            ) -> ::core::result::Result<(), ::std::string::String>
            where
                T: ::serde::Serialize + ::core::marker::Send,
            {
                (self.inner.send)(notify_frame(operation, &payload, headers)?).await
            }

            async fn request<T>(
                &self,
                operation: &str,
                payload: T,
                headers: ::std::vec::Vec<(::std::string::String, ::std::string::String)>,
            ) -> ::core::result::Result<(::std::vec::Vec<u8>, ::std::vec::Vec<(::std::string::String, ::std::string::String)>), ::std::string::String>
            where
                T: ::serde::Serialize + ::core::marker::Send,
            {
                let id =
                    (self.inner.next.fetch_add(1, ::std::sync::atomic::Ordering::Relaxed) + 1)
                        .to_string();
                let frame = request_frame(&id, operation, &payload, headers)?;
                let slot = ::std::sync::Arc::new(::std::sync::Mutex::new(Slot {
                    answer: ::core::option::Option::None,
                    waker: ::core::option::Option::None,
                }));
                self.inner
                    .pending
                    .lock()
                    .unwrap()
                    .insert(id.clone(), ::std::sync::Arc::clone(&slot));
                let awaiting = Awaiting {
                    id,
                    pending: &self.inner.pending,
                    slot,
                };
                (self.inner.send)(frame).await?;
                awaiting.await
            }
        }
    }
}

/// `CallFrame`, what `encoded_frame` writes.
fn call_frame_type() -> TokenStream {
    quote! {
        /// A request or a notify frame as it is written, the message in it borrowed.
        #[derive(::serde::Serialize)]
        struct CallFrame<'call, T> {
            #[serde(skip_serializing_if = "::core::option::Option::is_none")]
            headers: ::core::option::Option<::serde_json::Value>,
            #[serde(skip_serializing_if = "::core::option::Option::is_none")]
            id: ::core::option::Option<&'call str>,
            kind: &'call str,
            operation: &'call str,
            payload: &'call T,
            service: &'call str,
        }
    }
}

/// `ping_frame`, `request_frame`, `notify_frame` and the private helper both build a frame
/// through. `ping_frame` is the client's alone to call — a dispatcher answers a ping, it never
/// originates one.
fn frame_encoders() -> TokenStream {
    quote! {
        /// The text frame a liveness probe is sent as.
        pub fn ping_frame() -> ::std::string::String {
            ::serde_json::json!({ "kind": "ping" }).to_string()
        }

        /// The text frame one request-and-reply call sends: this call's own id, the operation and
        /// payload, and, where the operation claimed any, the outgoing `header_in` values.
        ///
        /// # Errors
        ///
        /// The text of why `payload` did not serialize to JSON.
        pub fn request_frame<T>(
            id: &str,
            operation: &str,
            payload: &T,
            headers: ::std::vec::Vec<(::std::string::String, ::std::string::String)>,
        ) -> ::core::result::Result<::std::string::String, ::std::string::String>
        where
            T: ::serde::Serialize,
        {
            encoded_frame("request", ::core::option::Option::Some(id), operation, payload, headers)
        }

        /// The text frame one one-way call sends: the operation and payload, and, where the
        /// operation claimed any, the outgoing `header_in` values.
        ///
        /// # Errors
        ///
        /// The text of why `payload` did not serialize to JSON.
        pub fn notify_frame<T>(
            operation: &str,
            payload: &T,
            headers: ::std::vec::Vec<(::std::string::String, ::std::string::String)>,
        ) -> ::core::result::Result<::std::string::String, ::std::string::String>
        where
            T: ::serde::Serialize,
        {
            encoded_frame("notify", ::core::option::Option::None, operation, payload, headers)
        }

        /// What `request_frame` and `notify_frame` both build: `kind`, `id` where the call
        /// expects an answer, `service`, `operation`, `payload` and, where the caller wrote any,
        /// `headers`.
        fn encoded_frame<T>(
            kind: &str,
            id: ::core::option::Option<&str>,
            operation: &str,
            payload: &T,
            headers: ::std::vec::Vec<(::std::string::String, ::std::string::String)>,
        ) -> ::core::result::Result<::std::string::String, ::std::string::String>
        where
            T: ::serde::Serialize,
        {
            ::serde_json::to_string(&CallFrame {
                headers: headers_table(headers),
                id,
                kind,
                operation,
                payload,
                service: SERVICE,
            })
            .map_err(|unrepresentable| unrepresentable.to_string())
        }
    }
}
