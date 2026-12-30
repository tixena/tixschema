//! The dispatcher half of the `mcp` transport: `serve` and `serve_http` around one `route` per
//! service, and the `answer` and `answer_http` of a service that stands alone.

use super::prompts;
use super::resources::{self, Resourced};
use super::{Carried, error_carried, success_carried, writer};
use super::{content, groups, interview, listen, mismatches, skill_source, skills, tasks};
use crate::features::service_schema::registry_ident;
use crate::service_schema::mcp_tools::read_apart;
use crate::service_schema::parse::{
    HttpShape, OperationDef, OperationOutcome, ServiceDef, argument_local, written,
};
use crate::service_schema::support::{message_reader_ident, message_validator_ident, module_ident};
use crate::service_schema::transport::amqp_rpc::{
    call_arguments, declares_a_reply, panic_guard, placement_doc, refusal_reader, refusal_type,
};
use crate::service_schema::transport::{Transport, dispatcher_macro_ident};
use proc_macro2::{Delimiter, TokenStream, TokenTree};
use quote::{format_ident, quote};
use syn::Ident;

pub(super) fn macro_tokens(service: &ServiceDef, transport: Transport) -> TokenStream {
    let contract = &service.ident;
    let module = module_ident(service);
    let schema = registry_ident(service);
    let macro_name = dispatcher_macro_ident(service, transport);
    let placement = placement_doc(&macro_name, "mcp_transport", "the_contract_crate::");
    let macro_doc = format!(
        "The `{contract}` dispatcher for the `{}` transport, held as tokens rather than compiled \
         here.\n\n\
         It takes no arguments and emits bare items - `SERVER_NAME`, `INSTRUCTIONS`, `catalog`, \
         `route`, `McpEndpoint`, `serve`, `answer`, `McpHttpRequest`, `McpHttpResponse`, \
         `serve_http`, `answer_http`, `serve_listening`, `answer_listening`, `serve_http_listening`, \
         `answer_http_listening`, `McpChange`, `McpServer`, `McpCall`, `McpInFlight`, `McpEventWriter` and `McpHttpStream` - so the caller supplies the module they land in and two \
         transports in one crate cannot collide. The invoking crate names `serde`, `serde_json`, \
         `serde_path_to_error` and `tracing` in its own manifest, because the items below call \
         them. The service's \
         `{schema}` is reached as `$crate::{schema}`, so a service declared in a submodule \
         re-exports it at the crate root.\n\n\
         {placement}",
        transport.name()
    );
    let contract_name = contract.to_string();
    let grouped = !service.groups.is_empty();
    let sourced = service.skill_source;
    let constants = constants(&schema, &contract_name, grouped);
    let types = types(grouped, sourced);
    let endpoint_fns = endpoint_fns(grouped, sourced);
    let held = Resourced::of(service);
    let catalog = catalog(service, &schema, &held, skills::any(service));
    let (formatter, route) = route(service, &module, &schema, contract, &held);
    let listing = resources::listing_fns();
    let protocol = protocol();
    let answers = answers();
    let discovery = discovery(sourced);
    let skill_listing = skill_listing(sourced);
    let serving = serving(&module, grouped, sourced);
    let routing = routing(grouped, sourced);
    let answer = answer(contract, grouped, sourced);
    let serve_stream = serve_fns(grouped, sourced);
    let answer_http = answer_http_fns(contract, grouped, sourced);
    let http = [http_fns(), http_rules(), http_authorization(), http_entry()];
    let http_serving = http_serving(grouped, sourced);
    let grouping_types = grouped.then(groups::types);
    let grouping_memory = grouped.then(groups::memory);
    let grouping_functions = grouped.then(|| groups::functions(&module));
    let digest =
        (grouped || sourced || !skills::dynamic(service).is_empty()).then(skills::digest_fn);
    let (sourcing_types, sourcing_functions) =
        skill_source::module_items(sourced, &module, grouped);
    let refusal_type = if service.operations.is_empty() {
        TokenStream::new()
    } else {
        refusal_type()
    };
    let writer_types = writer::types(grouped);
    let writer_functions = writer::functions();
    let listen_types = listen::types();
    let listen_functions = listen::functions(grouped);
    let listen_streaming = listen::streaming(grouped);
    quote! {
        #[doc = #macro_doc]
        #[macro_export]
        macro_rules! #macro_name {
            () => {
                #constants
                #types
                #refusal_type
                #grouping_types
                #sourcing_types
                #grouping_memory
                #writer_types
                #listen_types
                #formatter
                #catalog
                #route
                #endpoint_fns
                #protocol
                #listing
                #answers
                #discovery
                #skill_listing
                #serving
                #routing
                #serve_stream
                #answer
                #answer_http
                #(#http)*
                #http_serving
                #writer_functions
                #listen_functions
                #listen_streaming
                #grouping_functions
                #sourcing_functions
                #digest
            };
        }
    }
}

fn catalog(
    service: &ServiceDef,
    schema: &Ident,
    held: &Resourced<'_>,
    skilled: bool,
) -> TokenStream {
    let parts = resources::catalog_parts(held, skilled);
    let extensions: Vec<TokenStream> = skilled
        .then(|| quote! { "io.modelcontextprotocol/skills": {} })
        .into_iter()
        .chain(tasks::extension(service))
        .collect();
    let capabilities = parts.capabilities;
    let prompt_capability = prompts::capability(service);
    let listed_prompts = prompts::catalog_prompts(service);
    let (resources, templates) = (parts.resources, parts.templates);
    let grouping = groups::catalog_members(service);
    let tool_scopes = tool_scopes(service);
    quote! {
        /// Everything the list methods answer for this service, fixed at compile time.
        pub fn catalog() -> ::serde_json::Value {
            ::serde_json::json!({
                "capabilities": { "tools": {} #capabilities #prompt_capability },
                "extensions": { #(#extensions),* },
                "skills": $crate::#schema::mcp_skills(),
                "tools": $crate::#schema::mcp_tools(),
                #grouping
                #tool_scopes
                #listed_prompts
                "resources": [#(#resources),*],
                "resourceTemplates": [#(#templates),*],
            })
        }
    }
}

/// The `toolScopes` member a service whose tools declare scopes adds to its `catalog()`.
fn tool_scopes(service: &ServiceDef) -> TokenStream {
    let tools: Vec<TokenStream> = service
        .operations
        .iter()
        .filter(|operation| operation.is_mcp_tool() && !operation.mcp.scopes.is_empty())
        .map(|operation| {
            let name = operation.mcp_tool_name();
            let scopes = operation.mcp.scopes.iter().map(|(scope, _)| scope);
            quote! { #name: [#(#scopes),*] }
        })
        .collect();
    if tools.is_empty() {
        return TokenStream::new();
    }
    quote! { "toolScopes": { #(#tools),* }, }
}

/// The formatter a tool's value is written through, where `route` writes one, and the functions:
/// `route` and every helper it calls.
fn route(
    service: &ServiceDef,
    module: &Ident,
    schema: &Ident,
    contract: &Ident,
    held: &Resourced<'_>,
) -> (Option<TokenStream>, TokenStream) {
    let tools: Vec<&OperationDef> = service
        .operations
        .iter()
        .filter(|operation| operation.is_mcp_tool())
        .collect();
    let arms = tools
        .iter()
        .map(|operation| route_arm(module, schema, operation));
    let (implementation, context, guard) = if service.operations.is_empty() {
        (quote!(_), quote!(_), TokenStream::new())
    } else {
        (
            quote!(svc),
            quote!(ctx),
            [refusal_reader(module), panic_guard()]
                .into_iter()
                .collect(),
        )
    };
    let tool_results = (!tools.is_empty() || !service.groups.is_empty() || service.skill_source)
        .then(|| tool_results(module));
    let walks = mismatches::helpers(
        module,
        schema,
        &mismatches::Listing {
            prompts: prompts::lists(service),
            reads: !held.templates.is_empty(),
            tools: !tools.is_empty(),
        },
    );
    let asking = interview::any(service).then(interview::helpers);
    let blocks = (content::any(service) || content::prompt_messages(service))
        .then(|| content::helpers(service, module));
    let base64 = writes_base64(service, held).then(resources::base64_helper);
    let tool_call = (!tools.is_empty()).then(|| {
        quote! {
            "tools/call" => {
                let name = params.get("name")?.as_str()?;
                match name {
                    #(#arms)*
                    _ => ::core::option::Option::None,
                }
            }
        }
    });
    let resource_helpers = (held.any()
        || prompts::any(service)
        || tasks::any(service)
        || !skills::dynamic(service).is_empty())
    .then(|| resources::helpers(held));
    let task_helpers = tasks::any(service).then(tasks::helpers);
    let task_arms = tasks::arms(service, module);
    let skill_parts = skills::parts(service, module, schema, contract);
    let (skill_get, skill_list) = (skill_parts.get, skill_parts.list);
    let skill_functions = skill_parts.functions;
    let reads = resources::read_arm(held, module, &skill_parts.reads);
    let getting = prompts::get_arm(service, module);
    let listing = resources::list_arm(held, module);
    let completing = resources::complete_arm(held, service, module);
    let routed = quote! {
        #tool_results
        #walks
        #asking
        #base64
        #blocks
        #resource_helpers
        #task_helpers
        #skill_functions

        /// One request this service owns: `tools/call`, `resources/read`, `prompts/get`, its own
        /// page of `resources/list`, its own skills of `skills/list`, `skills/get` and
        /// `completion/complete`. `None` for a request it does not own,
        /// otherwise the `result` object of the answer (`Ok`) or its JSON-RPC `error` object
        /// (`Err`). The value a tool answered is text in its `result`, which the endpoint writes
        /// into `content` and `structuredContent`.
        pub async fn route<Svc, Ctx>(
            method: &str,
            params: &::serde_json::Value,
            #implementation: &Svc,
            #context: &Ctx,
        ) -> ::core::option::Option<::core::result::Result<::serde_json::Value, ::serde_json::Value>>
        where
            Svc: $crate::#contract<Ctx> + ::core::marker::Sync,
            Ctx: ::core::marker::Sync,
        {
            match method {
                #tool_call
                #reads
                #getting
                #task_arms
                #skill_get
                #skill_list
                #listing
                #completing
                _ => ::core::option::Option::None,
            }
        }
    };
    let replies = declares_a_reply(service).then(|| replying_helpers(module, &routed));
    let formatter = calls(&routed, "written").then(as_value_formatter);
    let functions = quote! {
        #guard
        #replies
        #routed
    };
    (formatter, functions)
}

/// Whether `tokens` hold a call of the emitted function `helper`, at any depth. A helper no emitted
/// code calls is dead code in the invoking crate.
fn calls(tokens: &TokenStream, helper: &str) -> bool {
    let mut named = false;
    let mut method = false;
    tokens.clone().into_iter().any(|token| {
        let called = named;
        named = false;
        match token {
            TokenTree::Group(group) => {
                (called && group.delimiter() == Delimiter::Parenthesis)
                    || calls(&group.stream(), helper)
            }
            TokenTree::Ident(ident) => {
                named = !method && ident == helper;
                method = false;
                false
            }
            TokenTree::Punct(punct) => {
                method = punct.as_char() == '.';
                false
            }
            TokenTree::Literal(_literal) => false,
        }
    })
}

/// Whether the module writes `base64_encoded`: a resource, a skill or a content block answers
/// bytes.
fn writes_base64(service: &ServiceDef, held: &Resourced<'_>) -> bool {
    resources::reads_bytes(held)
        || skills::reads_bytes(service)
        || service.skill_source
        || content::any(service)
        || content::prompt_messages(service)
}

/// The result of a tool call, and a fault as the text of a tool execution error.
fn tool_results(module: &Ident) -> TokenStream {
    quote! {
        /// The result of a tool call: its structured value, or the text of its failure.
        fn completed(structured: ::core::option::Option<::serde_json::Value>, failure: ::core::option::Option<::std::string::String>) -> ::serde_json::Value {
            let (content, is_error) = match failure {
                ::core::option::Option::Some(text) => (::std::vec![::serde_json::json!({ "type": "text", "text": text })], true),
                ::core::option::Option::None => match &structured {
                    ::core::option::Option::Some(value) => (::std::vec![::serde_json::json!({ "type": "text", "text": canonical(value) })], false),
                    ::core::option::Option::None => (::std::vec::Vec::new(), false),
                },
            };
            let mut result = ::serde_json::json!({
                "resultType": "complete",
                "content": content,
                "isError": is_error,
            });
            if let ::core::option::Option::Some(value) = structured {
                result["structuredContent"] = value;
            }
            result
        }

        /// A fault as the text of a tool execution error.
        fn fault_result(fault: $crate::#module::ServiceFault) -> ::serde_json::Value {
            completed(
                ::core::option::Option::None,
                ::core::option::Option::Some(canonical(&::serde_json::json!({ "isServiceFault": true, "fault": fault }))),
            )
        }
    }
}

/// What only an operation that answers writes: a JSON-RPC internal error, ending in the
/// `handler-panic` fault, and each writer of a value that `routed` calls.
fn replying_helpers(module: &Ident, routed: &TokenStream) -> TokenStream {
    let written = calls(routed, "written").then(written_fns);
    let joined = calls(routed, "joined").then(joined_fn);
    let completed_with = calls(routed, "completed_with").then(completed_with_fn);
    let encoded = calls(routed, "encoded").then(encoded_fn);
    quote! {
        /// The JSON-RPC `-32603` error of a handler that came apart.
        fn internal_error(tool: &str, detail: &str) -> ::serde_json::Value {
            ::serde_json::json!({
                "code": -32603_i64,
                "message": format!("{tool}: {detail}"),
                "data": {
                    "isServiceFault": true,
                    "fault": $crate::#module::ServiceFault::handler_panic(tool, detail),
                },
            })
        }

        #written
        #joined
        #completed_with
        #encoded
    }
}

/// `encoded`, for an answer that is read or changed as a `Value` before it is written.
fn encoded_fn() -> TokenStream {
    quote! {
        /// A value written as JSON, or the error of the call that could not write it.
        fn encoded<T>(tool: &str, value: &T) -> ::core::result::Result<::serde_json::Value, ::serde_json::Value>
        where
            T: ::serde::Serialize,
        {
            ::serde_json::to_value(value).map_err(|rejected| {
                internal_error(tool, &format!("the answer would not serialize: {rejected}"))
            })
        }
    }
}

/// `completed_with`, for a tool that answers a structured value.
fn completed_with_fn() -> TokenStream {
    quote! {
        /// The result of a tool call whose structured value is `text` already. `response_text`
        /// writes `text` in both places it goes, so nothing holds it twice before that.
        fn completed_with(text: ::std::string::String) -> ::serde_json::Value {
            let mut result = ::serde_json::json!({ "isError": false, "resultType": "complete" });
            result[WRITTEN_KEY] = ::serde_json::Value::String(text);
            result
        }
    }
}

/// `joined`, for an outcome that crosses as its value with the headers beside it.
fn joined_fn() -> TokenStream {
    quote! {
        /// The object of `members`, each already text, in key order.
        fn joined(mut members: ::std::vec::Vec<(&str, ::std::string::String)>) -> ::std::string::String {
            members.sort_by(|one, other| one.0.cmp(other.0));
            let mut text = ::std::string::String::from("{");
            for (at, (key, value)) in members.into_iter().enumerate() {
                if at > 0 {
                    text.push(',');
                }
                text.push_str(&::serde_json::Value::String(key.to_owned()).to_string());
                text.push(':');
                text.push_str(&value);
            }
            text.push('}');
            text
        }
    }
}

/// `written`, the text `canonical` answers for a value, made with no `Value` of it: serde's own
/// text first, then the members of each object put in key order.
fn written_fns() -> TokenStream {
    let ordering = key_order_fns();
    quote! {
        /// `value` as `canonical` writes it, from its own type and with no `Value` of it, or the
        /// error of the call that could not write it.
        fn written<T>(tool: &str, value: &T) -> ::core::result::Result<::std::string::String, ::serde_json::Value>
        where
            T: ::serde::Serialize,
        {
            let mut declared = ::std::vec::Vec::new();
            ::serde::Serialize::serialize(
                value,
                &mut ::serde_json::Serializer::with_formatter(&mut declared, AsValue { in_key: false }),
            )
            .map_err(|rejected| rejected.to_string())
            .and_then(|()| ::std::string::String::from_utf8(declared).map_err(|rejected| rejected.to_string()))
            .map(|declared| {
                let mut text = ::std::string::String::with_capacity(declared.len());
                write_in_key_order(&declared, &mut text);
                text
            })
            .map_err(|detail| internal_error(tool, &format!("the answer would not serialize: {detail}")))
        }

        #ordering
    }
}

/// `AsValue`, the formatter `written` writes a value through. It writes every method of the trait,
/// each but three passed on as it is, so that no method is left to its default.
fn as_value_formatter() -> TokenStream {
    let widened = quote! {
        if !self.in_key {
            return ::std::io::Write::write_all(writer, ::serde_json::Value::from(value).to_string().as_bytes());
        }
    };
    let methods = [
        formatter_method("begin_array", None, None),
        formatter_method("begin_array_value", Some(("first", quote! { bool })), None),
        formatter_method("begin_object", None, None),
        formatter_method(
            "begin_object_key",
            Some(("first", quote! { bool })),
            Some(&quote! { self.in_key = true; }),
        ),
        formatter_method("begin_object_value", None, None),
        formatter_method("begin_string", None, None),
        formatter_method("end_array", None, None),
        formatter_method("end_array_value", None, None),
        formatter_method("end_object", None, None),
        formatter_method(
            "end_object_key",
            None,
            Some(&quote! { self.in_key = false; }),
        ),
        formatter_method("end_object_value", None, None),
        formatter_method("end_string", None, None),
        formatter_method("write_bool", Some(("value", quote! { bool })), None),
        formatter_method("write_byte_array", Some(("value", quote! { &[u8] })), None),
        formatter_method(
            "write_char_escape",
            Some(("char_escape", quote! { ::serde_json::ser::CharEscape })),
            None,
        ),
        formatter_method("write_f32", Some(("value", quote! { f32 })), Some(&widened)),
        formatter_method("write_f64", Some(("value", quote! { f64 })), None),
        formatter_method("write_i128", Some(("value", quote! { i128 })), None),
        formatter_method("write_i16", Some(("value", quote! { i16 })), None),
        formatter_method("write_i32", Some(("value", quote! { i32 })), None),
        formatter_method("write_i64", Some(("value", quote! { i64 })), None),
        formatter_method("write_i8", Some(("value", quote! { i8 })), None),
        formatter_method("write_null", None, None),
        formatter_method("write_number_str", Some(("value", quote! { &str })), None),
        formatter_method(
            "write_raw_fragment",
            Some(("fragment", quote! { &str })),
            None,
        ),
        formatter_method(
            "write_string_fragment",
            Some(("fragment", quote! { &str })),
            None,
        ),
        formatter_method("write_u128", Some(("value", quote! { u128 })), None),
        formatter_method("write_u16", Some(("value", quote! { u16 })), None),
        formatter_method("write_u32", Some(("value", quote! { u32 })), None),
        formatter_method("write_u64", Some(("value", quote! { u64 })), None),
        formatter_method("write_u8", Some(("value", quote! { u8 })), None),
    ];
    quote! {
        /// Writes each number as a `Value` holds it. An `f32` is held as the `f64` it widens to,
        /// except as a key, which is text already.
        struct AsValue {
            in_key: bool,
        }

        impl ::serde_json::ser::Formatter for AsValue {
            #(#methods)*
        }
    }
}

/// One method of `AsValue`: `first`, and then what the compact formatter writes for it.
fn formatter_method(
    name: &str,
    argument: Option<(&str, TokenStream)>,
    first: Option<&TokenStream>,
) -> TokenStream {
    let method = format_ident!("{name}");
    let (declared, passed) = argument
        .map(|(spelled, ty)| {
            let named = format_ident!("{spelled}");
            (quote! { , #named: #ty }, quote! { , #named })
        })
        .unwrap_or_default();
    quote! {
        fn #method<W>(&mut self, writer: &mut W #declared) -> ::std::io::Result<()>
        where
            W: ?::core::marker::Sized + ::std::io::Write,
        {
            #first
            ::serde_json::ser::Formatter::#method(&mut ::serde_json::ser::CompactFormatter, writer #passed)
        }
    }
}

/// `write_in_key_order` and what it splits the text through.
fn key_order_fns() -> TokenStream {
    quote! {
        /// The value or the key compact JSON opens with, and the text after it. The value is empty
        /// where the object or the list around it ends.
        fn split_value(text: &str) -> (&str, &str) {
            let mut depth = 0_usize;
            let mut quoted = false;
            let mut escaped = false;
            for (at, byte) in text.bytes().enumerate() {
                match byte {
                    _ if escaped => escaped = false,
                    b'\\' if quoted => escaped = true,
                    b'"' => quoted = !quoted,
                    _ if quoted => {}
                    b'{' | b'[' => depth += 1,
                    b'}' | b']' | b',' | b':' if depth == 0 => return text.split_at(at),
                    b'}' | b']' => depth -= 1,
                    _ => {}
                }
            }
            (text, "")
        }

        /// Copies compact JSON with the members of every object in key order. Of two members under
        /// one key the last is kept, as a `Value` keeps it.
        fn write_in_key_order(text: &str, into: &mut ::std::string::String) {
            if let ::core::option::Option::Some(mut rest) = text.strip_prefix('{') {
                let mut members: ::std::vec::Vec<(::std::string::String, &str, &str)> = ::std::vec::Vec::new();
                loop {
                    let (spelled, after) = split_value(rest);
                    if spelled.is_empty() {
                        break;
                    }
                    let (value, after) = split_value(after.strip_prefix(':').unwrap_or(after));
                    members.push((::serde_json::from_str(spelled).unwrap_or_default(), spelled, value));
                    rest = after.strip_prefix(',').unwrap_or(after);
                }
                members.sort_by(|one, other| one.0.cmp(&other.0));
                into.push('{');
                let mut separator = "";
                let mut members = members.into_iter().peekable();
                while let ::core::option::Option::Some((key, spelled, value)) = members.next() {
                    if members.peek().is_some_and(|next| next.0 == key) {
                        continue;
                    }
                    into.push_str(separator);
                    separator = ",";
                    into.push_str(spelled);
                    into.push(':');
                    write_in_key_order(value, into);
                }
                into.push('}');
            } else if let ::core::option::Option::Some(mut rest) = text.strip_prefix('[') {
                into.push('[');
                let mut separator = "";
                loop {
                    let (value, after) = split_value(rest);
                    if value.is_empty() {
                        break;
                    }
                    into.push_str(separator);
                    separator = ",";
                    write_in_key_order(value, into);
                    rest = after.strip_prefix(',').unwrap_or(after);
                }
                into.push(']');
            } else {
                into.push_str(text);
            }
        }
    }
}

fn route_arm(module: &Ident, schema: &Ident, operation: &OperationDef) -> TokenStream {
    let tool = operation.mcp_tool_name();
    let reader = message_reader_ident(operation);
    let validator = message_validator_ident(operation);
    let method = &operation.ident;
    let wrapped = format_ident!(
        "wrapped_{}",
        written(&operation.ident),
        span = operation.ident.span()
    );
    let bound = HttpShape::of(operation).header_in;
    let call = call_arguments(operation);
    let take_headers = bound.iter().enumerate().map(|(position, header)| {
        let raw = format_ident!("raw_header_{position}");
        let name = &header.name;
        quote! { let #raw = arguments.remove(#name); }
    });
    let read_headers = bound.iter().enumerate().map(|(position, header)| {
        let raw = format_ident!("raw_header_{position}");
        let held = argument_local(&header.parameter);
        let name = &header.name;
        quote! {
            let #held = match ::serde_json::from_value(#raw.unwrap_or(::serde_json::Value::Null)) {
                ::core::result::Result::Ok(decoded) => decoded,
                ::core::result::Result::Err(detail) => {
                    return ::core::option::Option::Some(::core::result::Result::Ok(fault_result(
                        $crate::#module::ServiceFault::failed_validation(
                            #tool,
                            ::std::vec![$crate::#module::ServiceFaultIssue::new(
                                ::core::option::Option::Some(#name),
                                &::std::string::ToString::to_string(&detail),
                            )],
                        ),
                    )));
                }
            };
        }
    });
    let passed = read_apart(operation);
    let called = quote! { caught(move || svc.#method(ctx #(, #call)*)).await };
    let settled = settled(operation, schema, &called, tool);
    let prepared = interview::preparation(operation, module, schema, tool);
    quote! {
        #tool => {
            let mut arguments = match params.get("arguments") {
                ::core::option::Option::Some(::serde_json::Value::Object(held)) => held.clone(),
                ::core::option::Option::None | ::core::option::Option::Some(::serde_json::Value::Null) => ::serde_json::Map::new(),
                ::core::option::Option::Some(_) => {
                    return ::core::option::Option::Some(::core::result::Result::Ok(fault_result(
                        $crate::#module::ServiceFault::undeserializable_payload(
                            #tool,
                            "the arguments are not a JSON object",
                        ),
                    )));
                }
            };
            #(#take_headers)*
            #prepared
            let source = if $crate::#schema::#wrapped() {
                match arguments.remove("value") {
                    ::core::option::Option::Some(held) => held,
                    ::core::option::Option::None => {
                        return ::core::option::Option::Some(::core::result::Result::Ok(fault_result(
                            $crate::#module::ServiceFault::failed_validation(
                                #tool,
                                ::std::vec![$crate::#module::ServiceFaultIssue::new(
                                    ::core::option::Option::Some("value"),
                                    "missing field `value`",
                                )],
                            ),
                        )));
                    }
                }
            } else {
                ::serde_json::Value::Object(arguments)
            };
            let received = match read_tracked(source, |tracked| $crate::#module::#reader(tracked)) {
                ::core::result::Result::Ok(received) => received,
                ::core::result::Result::Err(rejected) => {
                    return ::core::option::Option::Some(::core::result::Result::Ok(fault_result(
                        refused_arguments(#tool, $crate::#schema::#wrapped(), &[#(#passed),*], params, &rejected),
                    )));
                }
            };
            if let ::core::result::Result::Err(violations) = $crate::#module::#validator(&received) {
                return ::core::option::Option::Some(::core::result::Result::Ok(fault_result(
                    $crate::#module::ServiceFault::failed_validation(
                        #tool,
                        $crate::#module::violation_issues(&violations),
                    ),
                )));
            }
            #(#read_headers)*
            #settled
        }
    }
}

/// What the handler's outcome becomes: the guard's `Err` is a panic, and an `Ok` is the outcome the
/// operation declared.
fn settled(
    operation: &OperationDef,
    schema: &Ident,
    called: &TokenStream,
    tool: &str,
) -> TokenStream {
    let OperationOutcome::Reply { error, success } = &operation.outcome else {
        return quote! {
            if let ::core::result::Result::Err(panicked) = #called {
                record_panic(#tool, &panicked);
            }
            ::core::option::Option::Some(::core::result::Result::Ok(completed(
                ::core::option::Option::None,
                ::core::option::Option::None,
            )))
        };
    };
    let (success_pattern, ordinary_success) =
        carried_arm(&success_carried(operation, success), tool, false);
    let success_arm = if operation.mcp.task.is_some() {
        tasks::success_arm(tool)
    } else if operation.mcp.content.is_some() {
        content::success_arm(operation, &ordinary_success)
    } else {
        ordinary_success
    };
    let (error_pattern, ordinary_error) = carried_arm(&error_carried(operation, error), tool, true);
    let error_arm = interview::asking(operation, schema, tool, ordinary_error);
    quote! {
        match #called {
            ::core::result::Result::Err(panicked) => {
                record_panic(#tool, &panicked);
                ::core::option::Option::Some(::core::result::Result::Err(internal_error(#tool, &panicked)))
            }
            ::core::result::Result::Ok(::core::result::Result::Ok(#success_pattern)) => #success_arm,
            ::core::result::Result::Ok(::core::result::Result::Err(#error_pattern)) => #error_arm,
        }
    }
}

/// The pattern an outcome is destructured by, and the arm that answers it.
fn carried_arm(carried: &Carried, tool: &str, is_error: bool) -> (TokenStream, TokenStream) {
    let values: Vec<Ident> = (0..carried.value_types.len())
        .map(|position| format_ident!("carried_value_{position}"))
        .collect();
    let headers: Vec<Ident> = (0..carried.header_names.len())
        .map(|position| format_ident!("carried_header_{position}"))
        .collect();
    let finish = |body: TokenStream| {
        if is_error {
            quote! {
                ::core::option::Option::Some(::core::result::Result::Ok(completed(
                    ::core::option::Option::None,
                    ::core::option::Option::Some(#body),
                )))
            }
        } else {
            quote! {
                ::core::option::Option::Some(::core::result::Result::Ok(completed_with(#body)))
            }
        }
    };
    let value_ref = if values.len() == 1 {
        let only = &values[0];
        quote! { &#only }
    } else {
        quote! { &(#(#values),*) }
    };
    if carried.header_names.is_empty() {
        if carried.unit {
            return (
                quote! { _ },
                quote! {
                    ::core::option::Option::Some(::core::result::Result::Ok(completed(
                        ::core::option::Option::None,
                        ::core::option::Option::None,
                    )))
                },
            );
        }
        let only = &values[0];
        let body = quote! { value };
        let answer = finish(body);
        return (
            quote! { #only },
            quote! {
                match written(#tool, &#only) {
                    ::core::result::Result::Ok(value) => #answer,
                    ::core::result::Result::Err(refused) => ::core::option::Option::Some(::core::result::Result::Err(refused)),
                }
            },
        );
    }
    let names = &carried.header_names;
    let answer = finish(quote! { joined(members) });
    (
        quote! { (#(#values),* , #(#headers),*) },
        quote! {
            {
                let mut members = ::std::vec::Vec::new();
                match written(#tool, #value_ref) {
                    ::core::result::Result::Ok(value) => members.push(("value", value)),
                    ::core::result::Result::Err(refused) => return ::core::option::Option::Some(::core::result::Result::Err(refused)),
                };
                #(
                    match written(#tool, &#headers) {
                        ::core::result::Result::Ok(value) => {
                            if value != "null" {
                                members.push((#names, value));
                            }
                        }
                        ::core::result::Result::Err(refused) => return ::core::option::Option::Some(::core::result::Result::Err(refused)),
                    }
                )*
                #answer
            }
        },
    )
}

fn endpoint_type(grouped: bool, sourced: bool) -> TokenStream {
    let source_check = (!sourced).then(|| {
        quote! {
            if same_text(kind, "skill-source") {
                skill_source_needs_a_sourced_endpoint(name);
            }
        }
    });
    let (groups_doc, groups_parameter, group_checks) = if grouped {
        (
            quote! {
                /// Panics on a name two services share, on a group no service describes, and on a
                /// group two services describe with different texts, so a `const` endpoint with one
                /// fails the build.
            },
            quote! {
                groups: &'static [&'static [(&'static str, ::core::option::Option<&'static str>)]],
            },
            group_checks(),
        )
    } else {
        (
            quote! {
                /// Panics on a name two services share, so a `const` endpoint with one fails the
                /// build.
            },
            TokenStream::new(),
            quote! {
                if same_text(kind, "group") {
                    groups_need_a_grouped_endpoint(name);
                }
            },
        )
    };
    quote! {
        /// The services of one endpoint, in order.
        pub struct McpEndpoint {
            catalogs: &'static [fn() -> ::serde_json::Value],
        }

        impl McpEndpoint {
            /// The `catalog` of each service, in order.
            pub const fn catalogs(&self) -> &'static [fn() -> ::serde_json::Value] {
                self.catalogs
            }

            #groups_doc
            pub const fn new(
                names: &'static [&'static [(&'static str, &'static str)]],
                catalogs: &'static [fn() -> ::serde_json::Value],
                #groups_parameter
            ) -> Self {
                let mut service = 0;
                while service < names.len() {
                    let mut position = 0;
                    while position < names[service].len() {
                        let (kind, name) = names[service][position];
                        #group_checks
                        #source_check
                        position += 1;
                    }
                    service += 1;
                }
                let mut earlier = 0;
                while earlier < names.len() {
                    let mut later = earlier + 1;
                    while later < names.len() {
                        let mut first = 0;
                        while first < names[earlier].len() {
                            let mut second = 0;
                            while second < names[later].len() {
                                let (kind, name) = names[earlier][first];
                                let (other_kind, other_name) = names[later][second];
                                if same_text(kind, other_kind) && same_text(name, other_name) && !same_text(kind, "group") {
                                    panic!("{}", name);
                                }
                                second += 1;
                            }
                            first += 1;
                        }
                        later += 1;
                    }
                    earlier += 1;
                }
                Self { catalogs }
            }
        }

    }
}

/// What `McpEndpoint::new` of a module with groups checks of each group a service names: one
/// description at most, and at least one.
fn group_checks() -> TokenStream {
    quote! {
        if same_text(kind, "group") {
            let mut described = ::core::option::Option::None;
            let mut service = 0;
            while service < groups.len() {
                let mut entry = 0;
                while entry < groups[service].len() {
                    let (group, text) = groups[service][entry];
                    if same_text(group, name) {
                        if let ::core::option::Option::Some(text) = text {
                            match described {
                                ::core::option::Option::None => described = ::core::option::Option::Some(text),
                                ::core::option::Option::Some(first) => {
                                    if !same_text(first, text) {
                                        group_with_two_descriptions(name);
                                    }
                                }
                            }
                        }
                    }
                    entry += 1;
                }
                service += 1;
            }
            if described.is_none() {
                group_without_description(name);
            }
        }
    }
}

/// The comparison `McpEndpoint::new` makes of two names.
fn endpoint_fns(grouped: bool, sourced: bool) -> TokenStream {
    let source_refusal = (!sourced).then(|| {
        quote! {
            const fn skill_source_needs_a_sourced_endpoint(name: &str) -> ! {
                panic!("{}", name)
            }
        }
    });
    let refusals = if grouped {
        quote! {
            const fn group_without_description(name: &str) -> ! {
                panic!("{}", name)
            }

            const fn group_with_two_descriptions(name: &str) -> ! {
                panic!("{}", name)
            }
        }
    } else {
        quote! {
            const fn groups_need_a_grouped_endpoint(name: &str) -> ! {
                panic!("{}", name)
            }
        }
    };
    quote! {
        #refusals
        #source_refusal

        /// This service as the only one of its endpoint.
        const fn alone() -> McpServer<'static> {
            McpServer::new(&ALONE, INSTRUCTIONS, SERVER_NAME)
        }

        const fn same_text(left: &str, right: &str) -> bool {
            let (left, right) = (left.as_bytes(), right.as_bytes());
            if left.len() != right.len() {
                return false;
            }
            let mut at = 0;
            while at < left.len() {
                if left[at] != right[at] {
                    return false;
                }
                at += 1;
            }
            true
        }
    }
}

/// `serve`, and the pieces of the protocol it answers with.
fn protocol() -> TokenStream {
    let canonical = super::canonical_json();
    quote! {
        #canonical

        /// A JSON-RPC error response; a `null` id is left out, which the official schema requires.
        fn failed(id: &::serde_json::Value, error: ::serde_json::Value) -> ::serde_json::Value {
            if id.is_null() {
                ::serde_json::json!({ "jsonrpc": "2.0", "error": error })
            } else {
                ::serde_json::json!({ "jsonrpc": "2.0", "id": id, "error": error })
            }
        }

        /// The error object of a JSON-RPC error response.
        fn error_object(code: i64, message: &str, data: ::core::option::Option<::serde_json::Value>) -> ::serde_json::Value {
            let mut error = ::serde_json::json!({ "code": code, "message": message });
            if let ::core::option::Option::Some(data) = data {
                error["data"] = data;
            }
            error
        }

        /// The message in `text`, or the `-32600` response that refuses it.
        fn read_request(text: &str) -> ::core::result::Result<::serde_json::Value, ::serde_json::Value> {
            let invalid = |detail: &str| {
                failed(
                    &::serde_json::Value::Null,
                    error_object(-32600, &format!("Invalid request: {detail}"), ::core::option::Option::None),
                )
            };
            let request: ::serde_json::Value =
                ::serde_json::from_str(text).map_err(|rejected| invalid(&rejected.to_string()))?;
            if !request.is_object() {
                return ::core::result::Result::Err(invalid("not a JSON object"));
            }
            if request["jsonrpc"] != "2.0" {
                return ::core::result::Result::Err(invalid("`jsonrpc` is not \"2.0\""));
            }
            if !request["method"].is_string() {
                return ::core::result::Result::Err(invalid("no `method`"));
            }
            if let ::core::option::Option::Some(id) = request.get("id") {
                if !(id.is_string() || id.is_number()) {
                    return ::core::result::Result::Err(invalid("`id` is neither a string nor a number"));
                }
            }
            ::core::result::Result::Ok(request)
        }

        /// The `-32602` or `-32022` response of a request that names no protocol version this
        /// server answers.
        fn checked(request: &::serde_json::Value) -> ::core::result::Result<(), ::serde_json::Value> {
            let id = &request["id"];
            let meta = &request["params"]["_meta"];
            for key in [PROTOCOL_KEY, CAPABILITIES_KEY] {
                if meta.get(key).is_none() {
                    return ::core::result::Result::Err(failed(
                        id,
                        error_object(-32602, &format!("Missing required _meta key: {key}"), ::core::option::Option::None),
                    ));
                }
            }
            let requested = &meta[PROTOCOL_KEY];
            if *requested != PROTOCOL_VERSION {
                return ::core::result::Result::Err(failed(
                    id,
                    error_object(
                        -32022,
                        "Unsupported protocol version",
                        ::core::option::Option::Some(::serde_json::json!({
                            "supported": [PROTOCOL_VERSION],
                            "requested": requested,
                        })),
                    ),
                ));
            }
            ::core::result::Result::Ok(())
        }

    }
}

/// How a message is answered by `serve` itself: the capabilities, the list of tools and the name
/// of the server beside each result.
fn answers() -> TokenStream {
    quote! {
        /// What a routed request asks for: the tool, the URI, or the URI of the template a
        /// completion is for.
        fn named<'params>(params: &'params ::serde_json::Value, method: &str) -> ::core::option::Option<&'params str> {
            match method {
                "tools/call" => params["name"].as_str(),
                "resources/read" => params["uri"].as_str(),
                "prompts/get" => params["name"].as_str(),
                "skills/get" => params["name"].as_str().or(params["uri"].as_str()),
                "tasks/get" | "tasks/cancel" | "tasks/update" => params["taskId"].as_str(),
                _ => params["argument"]["name"].as_str().and(
                    if params["ref"]["type"] == "ref/prompt" {
                        params["ref"]["name"].as_str()
                    } else {
                        params["ref"]["uri"].as_str()
                    },
                ),
            }
        }

        /// The text of the response to `id`: the result with the server's name beside it, or the
        /// error.
        fn response_text(
            id: &::serde_json::Value,
            answered: ::core::result::Result<::serde_json::Value, ::serde_json::Value>,
            server: &McpServer<'_>,
        ) -> ::std::string::String {
            let mut result = match answered {
                ::core::result::Result::Ok(result) => with_server_info(result, server),
                ::core::result::Result::Err(error) => return canonical(&failed(id, error)),
            };
            if let ::serde_json::Value::Object(members) = &mut result {
                if let ::core::option::Option::Some(::serde_json::Value::String(structured)) = members.remove(WRITTEN_KEY) {
                    return written_response(id, members, &structured);
                }
            }
            canonical(&::serde_json::json!({ "jsonrpc": "2.0", "id": id, "result": result }))
        }

        /// What `response_text` writes for a tool that answered `structured`, the canonical text of
        /// its value: the text goes into `content` as a string and into `structuredContent` as it
        /// is, with the keys in the order `canonical` writes them.
        fn written_response(
            id: &::serde_json::Value,
            members: &::serde_json::Map<::std::string::String, ::serde_json::Value>,
            structured: &str,
        ) -> ::std::string::String {
            let mut keys: ::std::vec::Vec<&str> = members.keys().map(::std::string::String::as_str).collect();
            keys.extend(["content", "structuredContent"]);
            keys.sort_unstable();
            let mut text = format!("{{\"id\":{},\"jsonrpc\":\"2.0\",\"result\":", canonical(id));
            let mut separator = '{';
            for key in keys {
                text.push(separator);
                separator = ',';
                text.push_str(&::serde_json::Value::String(key.to_owned()).to_string());
                text.push(':');
                match key {
                    "content" => {
                        text.push_str("[{\"text\":");
                        let mut quoted = text.into_bytes();
                        // Writing a string to memory does not fail, and it writes UTF-8.
                        let _written = ::serde_json::to_writer(&mut quoted, structured);
                        text = ::std::string::String::from_utf8(quoted).unwrap_or_default();
                        text.push_str(",\"type\":\"text\"}]");
                    }
                    "structuredContent" => text.push_str(structured),
                    other => text.push_str(&canonical(&members[other])),
                }
            }
            text.push_str("}}");
            text
        }

        /// A name the caller's credentials decided makes a public result private, because another
        /// caller gets another name.
        fn with_server_info(mut result: ::serde_json::Value, server: &McpServer<'_>) -> ::serde_json::Value {
            if let ::serde_json::Value::Object(members) = &mut result {
                if server.named_by_caller && members.get("cacheScope") == ::core::option::Option::Some(&::serde_json::json!("public")) {
                    members.insert("cacheScope".to_owned(), ::serde_json::json!("private"));
                }
                members
                    .entry("resultType")
                    .or_insert_with(|| ::serde_json::Value::String("complete".to_owned()));
                let meta = members
                    .entry("_meta")
                    .or_insert_with(|| ::serde_json::Value::Object(::serde_json::Map::new()));
                if let ::serde_json::Value::Object(meta) = meta {
                    meta.insert(
                        SERVER_INFO_KEY.to_owned(),
                        ::serde_json::json!({ "name": server.name(), "version": env!("CARGO_PKG_VERSION") }),
                    );
                }
            }
            result
        }
    }
}

/// What `server/discover` and the list methods answer from the catalogs of an endpoint.
fn discovery(sourced: bool) -> TokenStream {
    let sourced_capabilities = sourced.then(|| {
        quote! {
            capabilities.entry("resources").or_insert_with(|| ::serde_json::json!({}));
            extensions.entry("io.modelcontextprotocol/skills").or_insert_with(|| ::serde_json::json!({}));
        }
    });
    quote! {
        /// Whether any service of the endpoint offers the tasks extension.
        fn tasked(endpoint: &McpEndpoint) -> bool {
            endpoint
                .catalogs
                .iter()
                .any(|catalog| catalog()["extensions"].get("io.modelcontextprotocol/tasks").is_some())
        }

        fn discovered(instructions: ::core::option::Option<&str>, endpoint: &McpEndpoint, listens: bool) -> ::serde_json::Value {
            let mut capabilities = ::serde_json::Map::new();
            let mut extensions = ::serde_json::Map::new();
            for catalog in endpoint.catalogs() {
                let catalog = catalog();
                for (held, into) in [("capabilities", &mut capabilities), ("extensions", &mut extensions)] {
                    if let ::core::option::Option::Some(::serde_json::Value::Object(offered)) = catalog.get(held) {
                        for (key, value) in offered {
                            into.entry(key.clone()).or_insert_with(|| value.clone());
                        }
                    }
                }
            }
            if tools_listed(endpoint) {
                capabilities.entry("resources").or_insert_with(|| ::serde_json::json!({}));
                extensions.entry("io.modelcontextprotocol/skills").or_insert_with(|| ::serde_json::json!({}));
            }
            #sourced_capabilities
            if listens {
                if let ::core::option::Option::Some(::serde_json::Value::Object(resources)) = capabilities.get_mut("resources") {
                    resources.insert("listChanged".to_owned(), ::serde_json::Value::Bool(true));
                    resources.insert("subscribe".to_owned(), ::serde_json::Value::Bool(true));
                }
                if tools_listed(endpoint) {
                    if let ::core::option::Option::Some(::serde_json::Value::Object(tools)) = capabilities.get_mut("tools") {
                        tools.insert("listChanged".to_owned(), ::serde_json::Value::Bool(true));
                    }
                }
            }
            if !extensions.is_empty() {
                capabilities.insert("extensions".to_owned(), ::serde_json::Value::Object(extensions));
            }
            let mut result = ::serde_json::json!({
                "resultType": "complete",
                "supportedVersions": [PROTOCOL_VERSION],
                "capabilities": capabilities,
                "ttlMs": LISTED_FOR_MS,
                "cacheScope": "public",
            });
            if let ::core::option::Option::Some(text) = instructions {
                result["instructions"] = ::serde_json::Value::String(text.to_owned());
            }
            result
        }

        /// Whether the caller holds every scope `tool` of `catalog` needs. Where `scopes` is `None`
        /// the caller's scopes are not known and every tool is held.
        fn tool_held(catalog: &::serde_json::Value, tool: &::serde_json::Value, scopes: ::core::option::Option<&[::std::string::String]>) -> bool {
            let ::core::option::Option::Some(held) = scopes else {
                return true;
            };
            let ::core::option::Option::Some(needed) = tool["name"]
                .as_str()
                .and_then(|name| catalog["toolScopes"].get(name))
                .and_then(::serde_json::Value::as_array)
            else {
                return true;
            };
            needed
                .iter()
                .all(|scope| scope.as_str().is_some_and(|needed| held.iter().any(|given| given == needed)))
        }

        /// What the catalogs hold under `key`, one after the other, as a list result.
        fn listed(endpoint: &McpEndpoint, key: &str) -> ::serde_json::Value {
            let mut items = ::std::vec::Vec::new();
            for catalog in endpoint.catalogs() {
                if let ::core::option::Option::Some(::serde_json::Value::Array(offered)) = catalog().get(key) {
                    items.extend(offered.iter().cloned());
                }
            }
            ::serde_json::json!({
                "resultType": "complete",
                key: items,
                "ttlMs": LISTED_FOR_MS,
                "cacheScope": "public",
            })
        }
    }
}

/// `listed_tools`, which only a module with no group writes: a group answers its own list.
/// What `skills/list` answers once it is routed: whether it is, the skills of a service its route
/// skips, and the answer that joins the services' skills.
fn skill_listing(sourced: bool) -> TokenStream {
    let per_caller = (!sourced).then(|| {
        quote! {
            /// Whether a skill of the endpoint is built for each caller, so `skills/list` asks the
            /// services: one an operation writes, whose files the catalog lists with no digest.
            fn skills_per_caller(endpoint: &McpEndpoint) -> bool {
                endpoint.catalogs().iter().any(|catalog| {
                    catalog()["skills"].as_array().is_some_and(|skills| {
                        skills.iter().any(|skill| {
                            skill["resources"]
                                .as_array()
                                .is_some_and(|files| files.iter().any(|file| file.get("digest").is_none()))
                        })
                    })
                })
            }
        }
    });
    quote! {
        #per_caller

        /// The skills of `catalog` whose every file it lists with a digest: what a service the
        /// application does not route lists, so a skill built for the caller is never listed
        /// without one.
        fn complete_skills(catalog: &::serde_json::Value) -> ::std::vec::Vec<::serde_json::Value> {
            catalog["skills"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|skill| {
                    skill["resources"]
                        .as_array()
                        .is_some_and(|files| files.iter().all(|file| file.get("digest").is_some()))
                })
                .cloned()
                .collect()
        }

        /// `skills/list` once each service has answered its own skills, after `first` where the
        /// endpoint lists one ahead of them: not cached where any is built for the caller.
        fn skills_answered(
            first: ::core::option::Option<::serde_json::Value>,
            answers: ::std::vec::Vec<::serde_json::Value>,
        ) -> ::serde_json::Value {
            let mut per_caller = first.is_some();
            let mut items: ::std::vec::Vec<::serde_json::Value> = first.into_iter().collect();
            for answered in answers {
                per_caller |= answered["perCaller"] == true;
                if let ::core::option::Option::Some(::serde_json::Value::Array(skills)) = answered.get("skills") {
                    items.extend(skills.iter().cloned());
                }
            }
            ::serde_json::json!({
                "resultType": "complete",
                "skills": items,
                "ttlMs": if per_caller { 0_u64 } else { LISTED_FOR_MS },
                "cacheScope": if per_caller { "private" } else { "public" },
            })
        }
    }
}

fn filtered_tools_list() -> TokenStream {
    quote! {
        /// The `tools/list` of the endpoint. Where `admit` gave the caller's scopes it leaves
        /// out each tool that needs a scope outside them, and is private.
        fn listed_tools(server: &McpServer<'_>) -> ::serde_json::Value {
            let ::core::option::Option::Some(scopes) = server.scopes() else {
                return listed(server.endpoint(), "tools");
            };
            let mut items = ::std::vec::Vec::new();
            for catalog in server.endpoint().catalogs() {
                let catalog = catalog();
                if let ::core::option::Option::Some(::serde_json::Value::Array(offered)) = catalog.get("tools") {
                    items.extend(offered.iter().filter(|tool| tool_held(&catalog, tool, ::core::option::Option::Some(scopes))).cloned());
                }
            }
            ::serde_json::json!({
                "resultType": "complete",
                "tools": items,
                "ttlMs": LISTED_FOR_MS,
                "cacheScope": "private",
            })
        }

    }
}

/// The expressions that answer `tools/list` and `skills/list` ahead of a service.
fn list_methods(grouped: bool, sourced: bool) -> (TokenStream, TokenStream) {
    let tools = match (grouped, sourced) {
        (true, _) => quote! { "tools/list" => return Begun::Routed(request), },
        (false, false) => {
            quote! { "tools/list" => ::core::result::Result::Ok(listed_tools(server)), }
        }
        (false, true) => quote! {
            "tools/list" => ::core::result::Result::Ok(with_skill_tools(listed_tools(server))),
        },
    };
    let routed = if grouped {
        quote! { tools_listed(server.endpoint()) || skills_per_caller(server.endpoint()) }
    } else {
        quote! { skills_per_caller(server.endpoint()) }
    };
    let skills = if sourced {
        quote! { "skills/list" => return Begun::Routed(request), }
    } else {
        quote! {
            "skills/list" if #routed => return Begun::Routed(request),
            "skills/list" => ::core::result::Result::Ok(listed(server.endpoint(), "skills")),
        }
    };
    (tools, skills)
}

fn serving(module: &Ident, grouped: bool, sourced: bool) -> TokenStream {
    let (settle, begun_parameters) = if grouped {
        (quote! { Begun::Routed(request) }, quote! { text: &str })
    } else {
        (
            quote! { settled(request, server, listens) },
            quote! { text: &str, server: &McpServer<'_>, listens: bool },
        )
    };
    let (tools_list, skills_list) = list_methods(grouped, sourced);
    let filtered_list = (!grouped).then(filtered_tools_list);
    quote! {
        #filtered_list
        /// Everything `serve` does ahead of asking a service.
        fn begun(#begun_parameters) -> Begun {
            let request = match read_request(text) {
                ::core::result::Result::Ok(request) => request,
                ::core::result::Result::Err(refused) => return Begun::Answered(::core::option::Option::Some(canonical(&refused))),
            };
            if request.get("id").is_none() {
                return Begun::Notified(request);
            }
            if let ::core::result::Result::Err(refused) = checked(&request) {
                return Begun::Answered(::core::option::Option::Some(canonical(&refused)));
            }
            #settle
        }

        /// What a request that carries an id and passed `checked` is answered with before a
        /// service is asked.
        fn settled(request: ::serde_json::Value, server: &McpServer<'_>, listens: bool) -> Begun {
            let id = request["id"].clone();
            let answered = match request["method"].as_str().unwrap_or_default() {
                "server/discover" => ::core::result::Result::Ok(discovered(server.instructions(), server.endpoint(), listens)),
                #tools_list
                "resources/templates/list" => {
                    ::core::result::Result::Ok(listed(server.endpoint(), "resourceTemplates"))
                }
                "prompts/list" => ::core::result::Result::Ok(listed(server.endpoint(), "prompts")),
                #skills_list
                "resources/list" => return Begun::Routed(request),
                "subscriptions/listen" if listens => return Begun::Routed(request),
                method @ ("tasks/get" | "tasks/cancel" | "tasks/update") if tasked(server.endpoint()) => {
                    if named(&request["params"], method).is_some() {
                        return Begun::Routed(request);
                    }
                    ::core::result::Result::Err(error_object(
                        -32602,
                        &format!("Invalid params: {method} names nothing to answer"),
                        ::core::option::Option::None,
                    ))
                }
                method @ ("tools/call" | "resources/read" | "prompts/get" | "completion/complete"
                | "skills/get") => {
                    if named(&request["params"], method).is_some() {
                        return Begun::Routed(request);
                    }
                    ::core::result::Result::Err(error_object(
                        -32602,
                        &format!("Invalid params: {method} names nothing to answer"),
                        ::core::option::Option::None,
                    ))
                }
                other => ::core::result::Result::Err(error_object(
                    -32601,
                    &format!("Method not found: {other}"),
                    ::core::option::Option::None,
                )),
            };
            Begun::Answered(::core::option::Option::Some(response_text(&id, answered, server)))
        }

        /// What a routed request answers once its services have been asked.
        fn routed_text(
            request: &::serde_json::Value,
            answered: ::core::option::Option<::core::result::Result<::serde_json::Value, ::serde_json::Value>>,
            server: &McpServer<'_>,
        ) -> ::core::option::Option<::std::string::String> {
            let method = request["method"].as_str().unwrap_or_default();
            let name = named(&request["params"], method).unwrap_or_default();
            let answered = answered.unwrap_or_else(|| {
                let unknown = match method {
                    "tools/call" => "Unknown tool",
                    "resources/read" => "Resource not found",
                    "prompts/get" => "Unknown prompt",
                    "skills/get" => "Skill not found",
                    "tasks/get" | "tasks/cancel" | "tasks/update" => "Unknown task",
                    _ => "Unknown completion",
                };
                ::core::result::Result::Err(error_object(
                    -32602,
                    &format!("{unknown}: {name}"),
                    ::core::option::Option::Some(::serde_json::json!({
                        "isServiceFault": true,
                        "fault": $crate::#module::ServiceFault::unknown_operation(name),
                    })),
                ))
            });
            ::core::option::Option::Some(response_text(&request["id"], answered, server))
        }
    }
}

/// What a grouped entry point adds to the bound of its `Ctx`.
/// The parameter through which a grouped module's `put_to_services` and `put_to_service` receive
/// the scopes `admit` gave.
fn scopes_parameter(grouped: bool) -> TokenStream {
    if grouped {
        quote! { scopes: ::core::option::Option<&[::std::string::String]>, call: &McpCall, }
    } else {
        TokenStream::new()
    }
}

/// What a stdio core of a grouped module writes ahead of the answer: the bare
/// `notifications/tools/list_changed` of a group that was switched, unless a listen in
/// `in_flight` announces the change itself.
fn unannounced(grouped: bool, in_flight: &TokenStream) -> TokenStream {
    if grouped {
        quote! {
            if call.has_switched() && !#in_flight.tools_announced() {
                call.queue(Queued::Message(canonical(&::serde_json::json!({
                    "jsonrpc": "2.0",
                    "method": "notifications/tools/list_changed",
                }))));
            }
        }
    } else {
        TokenStream::new()
    }
}

/// The argument for `scopes_parameter`, `held` being the scopes of the request.
fn scopes_argument(grouped: bool, held: &TokenStream) -> TokenStream {
    if grouped {
        quote! { , #held, &call }
    } else {
        TokenStream::new()
    }
}

fn grouped_bound(grouped: bool) -> TokenStream {
    if grouped {
        quote! { + McpGrouped }
    } else {
        TokenStream::new()
    }
}

/// What the module's entry points add to the bound of their `Ctx`: `McpGrouped` where the service
/// declares groups, and `McpSkilled` where it declares `mcp(skill_source)`.
fn ctx_bound(grouped: bool, sourced: bool) -> TokenStream {
    let grouping = grouped_bound(grouped);
    if sourced {
        quote! { #grouping + McpSkilled }
    } else {
        grouping
    }
}

/// The call of `started`: the grouped form leaves a request's answer to `settled_after_seen`, so
/// it takes neither the server nor `listens`.
fn started_call(grouped: bool, server: &TokenStream, in_flight: &TokenStream) -> TokenStream {
    if grouped {
        quote! { started(text, #in_flight) }
    } else {
        quote! { started(text, #server, #in_flight, listens) }
    }
}

/// What a grouped HTTP core does once a request has passed the rules, before it is answered.
fn http_seen(grouped: bool, server: &TokenStream) -> Option<TokenStream> {
    grouped.then(|| {
        quote! {
            let asked_request = match settled_after_seen(asked_request, #server, &ctx, listens).await {
                ::core::result::Result::Ok(asked_request) => asked_request,
                ::core::result::Result::Err(answered) => {
                    return ::core::option::Option::Some(http_response(answered));
                }
            };
        }
    })
}

/// The type of the `route` that `serve` and `serve_http` take.
fn route_type() -> TokenStream {
    quote! {
        &(dyn for<'request> ::core::ops::Fn(&'request Ctx, usize, &'request str, &'request ::serde_json::Value) -> ::core::pin::Pin<
            ::std::boxed::Box<dyn ::core::future::Future<Output = ::core::option::Option<
                ::core::result::Result<::serde_json::Value, ::serde_json::Value>,
            >> + ::core::marker::Send + 'request>,
        > + ::core::marker::Sync)
    }
}

/// `serve`, and what it does around the services it asks.
fn routing(grouped: bool, sourced: bool) -> TokenStream {
    let bound = ctx_bound(grouped, sourced);
    let scopes_parameter = scopes_parameter(grouped);
    let (started_parameters, begun_call) = if grouped {
        (
            quote! { text: &str, in_flight: ::core::option::Option<&McpInFlight> },
            quote! { begun(text) },
        )
    } else {
        (
            quote! {
                text: &str,
                server: &McpServer<'_>,
                in_flight: ::core::option::Option<&McpInFlight>,
                listens: bool,
            },
            quote! { begun(text, server, listens) },
        )
    };
    let by_groups = grouped.then(|| {
        quote! {
            if let ::core::option::Option::Some(answered) = put_to_groups(request, endpoint, ctx, scopes, call).await {
                return ::core::option::Option::Some(answered);
            }
        }
    });
    let skills_by_services = skills_by_services(grouped, sourced);
    let by_source = by_services_source(grouped, sourced);
    quote! {
        /// What a message needs before a service is asked: `Ok` with the request that `route`
        /// is to answer, or `Err` with the answer it has already. A `notifications/cancelled`
        /// marks the request it names in `in_flight`.
        fn started(
            #started_parameters
        ) -> ::core::result::Result<::serde_json::Value, ::core::option::Option<::std::string::String>> {
            match #begun_call {
                Begun::Answered(answered) => ::core::result::Result::Err(answered),
                Begun::Notified(notice) => {
                    if let ::core::option::Option::Some(table) = in_flight {
                        if notice["method"] == "notifications/cancelled" {
                            table.cancel(&notice["params"]["requestId"]);
                        }
                    }
                    ::core::result::Result::Err(::core::option::Option::None)
                }
                Begun::Routed(request) => ::core::result::Result::Ok(request),
            }
        }

        /// Asks the services of the endpoint for what the routed request wants. A `resources/list`
        /// pages across them, and any other method goes to the first service that answers.
        async fn put_to_services<Ctx>(
            request: &::serde_json::Value,
            endpoint: &McpEndpoint,
            ctx: &Ctx,
            #scopes_parameter
            route: &(dyn for<'request> ::core::ops::Fn(&'request Ctx, usize, &'request str, &'request ::serde_json::Value) -> ::core::pin::Pin<
                ::std::boxed::Box<dyn ::core::future::Future<Output = ::core::option::Option<
                    ::core::result::Result<::serde_json::Value, ::serde_json::Value>,
                >> + ::core::marker::Send + 'request>,
            > + ::core::marker::Sync),
        ) -> ::core::option::Option<::core::result::Result<::serde_json::Value, ::serde_json::Value>>
        where
            Ctx: ::core::marker::Sync #bound,
        {
            #by_source
            #by_groups
            let method = request["method"].as_str().unwrap_or_default();
            #skills_by_services
            if method == "resources/list" {
                let (start, own, first) = match listing_start(request, endpoint.catalogs().len()) {
                    ::core::result::Result::Ok(start) => start,
                    ::core::result::Result::Err(refused) => return ::core::option::Option::Some(::core::result::Result::Err(refused)),
                };
                let mut page = ::core::option::Option::None;
                for part in start..endpoint.catalogs().len() {
                    let params = listing_params(if part == start { own.as_ref() } else { ::core::option::Option::None });
                    if let ::core::option::Option::Some(answered) = route(ctx, part, "resources/list", &params).await {
                        page = ::core::option::Option::Some((part, answered));
                        break;
                    }
                }
                return ::core::option::Option::Some(listed_resources(first, endpoint, page));
            }
            for part in 0..endpoint.catalogs().len() {
                let answered = route(ctx, part, method, &request["params"]).await;
                if answered.is_some() {
                    return answered;
                }
            }
            ::core::option::Option::None
        }

        /// The answer to a routed request once its services have been asked: dropped where the
        /// call was cancelled.
        fn finished(
            request: &::serde_json::Value,
            call: &McpCall,
            answered: ::core::option::Option<::core::result::Result<::serde_json::Value, ::serde_json::Value>>,
            server: &McpServer<'_>,
        ) -> ::core::option::Option<::std::string::String> {
            if call.cancelled() {
                return ::core::option::Option::None;
            }
            routed_text(request, answered, server)
        }

    }
}

/// The `skills/list` of `put_to_services`: each service's skills through its route, and those of
/// the catalog of a service the route skips.
fn skills_by_services(grouped: bool, sourced: bool) -> TokenStream {
    let first_skill = first_skill(grouped, &quote! { endpoint });
    let answered = sourced_listing(
        sourced,
        &quote! { endpoint },
        &quote! { skills_answered(#first_skill, answers) },
    );
    quote! {
            if method == "skills/list" {
                let mut answers = ::std::vec::Vec::new();
                for part in 0..endpoint.catalogs().len() {
                    match route(ctx, part, method, &request["params"]).await {
                        ::core::option::Option::Some(::core::result::Result::Ok(answered)) => answers.push(answered),
                        ::core::option::Option::Some(::core::result::Result::Err(refused)) => {
                            return ::core::option::Option::Some(::core::result::Result::Err(refused));
                        }
                        ::core::option::Option::None => {
                            if let ::core::option::Option::Some(catalog) = endpoint.catalogs().get(part) {
                                answers.push(::serde_json::json!({ "skills": complete_skills(&catalog()) }));
                            }
                        }
                    }
                }
                #answered
            }
    }
}

/// `by_source` in `put_to_services`, which reads a file through every service's `route`.
fn by_services_source(grouped: bool, sourced: bool) -> Option<TokenStream> {
    by_source(
        grouped,
        sourced,
        &quote! { endpoint },
        &quote! {
            for part in 0..endpoint.catalogs().len() {
                if let ::core::option::Option::Some(answered) = route(ctx, part, "resources/read", &read["params"]).await {
                    return ::core::option::Option::Some(answered.map(skill_tool_result));
                }
            }
        },
    )
}

/// The statement that answers a routed `skills/list` with `listed`, the services' answer: with the
/// sourced skills after theirs, in a module whose service declares `mcp(skill_source)`.
fn sourced_listing(sourced: bool, endpoint: &TokenStream, listed: &TokenStream) -> TokenStream {
    if sourced {
        quote! {
            return ::core::option::Option::Some(match sourced_entries(#endpoint, ctx).await {
                ::core::result::Result::Ok(entries) => ::core::result::Result::Ok(with_sourced(#listed, entries)),
                ::core::result::Result::Err(refused) => ::core::result::Result::Err(refused),
            });
        }
    } else {
        quote! {
            return ::core::option::Option::Some(::core::result::Result::Ok(#listed));
        }
    }
}

/// What a module whose service declares `mcp(skill_source)` answers ahead of the groups and the
/// services: `mcp_read_skill`, which reads the file through the group skill, the source or the
/// services as `resources/read` would (`read_services`), then `put_to_sourced`.
fn by_source(
    grouped: bool,
    sourced: bool,
    endpoint: &TokenStream,
    read_services: &TokenStream,
) -> Option<TokenStream> {
    if !sourced {
        return None;
    }
    let scopes = if grouped {
        quote! { , scopes }
    } else {
        TokenStream::new()
    };
    let group_read = grouped.then(|| {
        quote! {
            if let ::core::option::Option::Some(answered) = put_group_skill(&read, #endpoint, scopes) {
                return ::core::option::Option::Some(::core::result::Result::Ok(skill_tool_result(answered)));
            }
        }
    });
    Some(quote! {
        if request["method"] == "tools/call" && request["params"]["name"] == "mcp_read_skill" {
            let held = match skills_held(#endpoint, ctx).await {
                ::core::result::Result::Ok(held) => held,
                ::core::result::Result::Err(refused) => return ::core::option::Option::Some(::core::result::Result::Err(refused)),
            };
            let uri = match asked_skill_file(&request["params"]["arguments"], &held) {
                ::core::result::Result::Ok(uri) => uri,
                ::core::result::Result::Err(refused) => return ::core::option::Option::Some(::core::result::Result::Ok(refused)),
            };
            let read = ::serde_json::json!({ "method": "resources/read", "params": { "uri": uri } });
            #group_read
            if let ::core::option::Option::Some(answered) = put_to_sourced(&read, #endpoint, ctx #scopes).await {
                return ::core::option::Option::Some(answered.map(skill_tool_result));
            }
            #read_services
            return ::core::option::Option::Some(::core::result::Result::Err(error_object(-32602, "Skill file not found", ::core::option::Option::None)));
        }
        if let ::core::option::Option::Some(answered) = put_to_sourced(request, #endpoint, ctx #scopes).await {
            return ::core::option::Option::Some(answered);
        }
    })
}

/// The entry `skills/list` puts ahead of the services' skills: the skill of the groups, built for
/// the caller, where the endpoint lists the groups' tools, and none in a module with no group.
fn first_skill(grouped: bool, endpoint: &TokenStream) -> TokenStream {
    if grouped {
        quote! {
            tools_listed(#endpoint).then(|| group_skill_entry(&held_groups(#endpoint, scopes)))
        }
    } else {
        quote! { ::core::option::Option::None }
    }
}

/// `serve` over a stream of lines.
fn serve_fns(grouped: bool, sourced: bool) -> TokenStream {
    let route_type = route_type();
    let bound = ctx_bound(grouped, sourced);
    let none = scopes_argument(grouped, &quote! { ::core::option::Option::None });
    let unannounced = unannounced(grouped, &quote! { host.in_flight() });
    let started = started_call(
        grouped,
        &quote! { server },
        &quote! { ::core::option::Option::Some(host.in_flight()) },
    );
    let seen = grouped.then(|| {
        quote! {
            let request = match settled_after_seen(request, server, &ctx, listens).await {
                ::core::result::Result::Ok(request) => request,
                ::core::result::Result::Err(answered) => return answered,
            };
        }
    });
    quote! {
        /// One JSON-RPC message in, one out, for the services of the endpoint handed in. `route`
        /// answers for the service at that place in the endpoint, and receives the `Ctx` that
        /// `ctx` built from the request in flight. A notification answers `None`, and
        /// `notifications/cancelled` marks the request it names in `in_flight`. `route` boxes a
        /// `Send` future that owns what it routes to, so the future of `serve` can be spawned.
        pub async fn serve<Ctx, W, MakeCtx>(
            text: &str,
            server_name: &str,
            instructions: ::core::option::Option<&str>,
            endpoint: &McpEndpoint,
            ctx: MakeCtx,
            host: McpHost<'_, W>,
            route: #route_type,
        ) -> ::core::option::Option<::std::string::String>
        where
            MakeCtx: ::core::ops::FnOnce(McpCall) -> Ctx + ::core::marker::Send,
            Ctx: ::core::marker::Send + ::core::marker::Sync #bound,
            W: McpEventWriter + ::core::marker::Sync,
        {
            let server = McpServer::new(endpoint, instructions, server_name);
            serve_core(text, &server, ctx, host, route, &mut idle, false).await
        }

        /// `serve` for an application that hands in its source of changes: `subscriptions/listen`
        /// is answered, and `server/discover` says so.
        pub async fn serve_listening<Ctx, W, Changes, MakeCtx>(
            text: &str,
            server: &McpServer<'_>,
            ctx: MakeCtx,
            host: McpHost<'_, W>,
            route: #route_type,
            changes: &mut Changes,
        ) -> ::core::option::Option<::std::string::String>
        where
            MakeCtx: ::core::ops::FnOnce(McpCall) -> Ctx + ::core::marker::Send,
            Ctx: ::core::marker::Send + ::core::marker::Sync #bound,
            W: McpEventWriter + ::core::marker::Sync,
            Changes: McpChanges,
        {
            serve_core(text, server, ctx, host, route, changes, true).await
        }

        async fn serve_core<Ctx, W, Changes, MakeCtx>(
            text: &str,
            server: &McpServer<'_>,
            ctx: MakeCtx,
            host: McpHost<'_, W>,
            route: #route_type,
            changes: &mut Changes,
            listens: bool,
        ) -> ::core::option::Option<::std::string::String>
        where
            MakeCtx: ::core::ops::FnOnce(McpCall) -> Ctx + ::core::marker::Send,
            Ctx: ::core::marker::Send + ::core::marker::Sync #bound,
            W: McpEventWriter + ::core::marker::Sync,
            Changes: McpChanges,
        {
            let request = match #started {
                ::core::result::Result::Ok(request) => request,
                ::core::result::Result::Err(answered) => return answered,
            };
            let call = McpCall::of(&request);
            let ctx = ctx(call.clone());
            #seen
            let _entered = host.in_flight().enter(&request["id"], &call);
            let answered = if request["method"] == "subscriptions/listen" {
                Driven::new(&call, host.writer(), listening(&request, &call, server.endpoint(), changes)).await
            } else {
                Driven::new(&call, host.writer(), async {
                    let answered = put_to_services(&request, server.endpoint(), &ctx #none, route).await;
                    #unannounced
                    answered
                })
                .await
            };
            finished(&request, &call, answered, server)
        }
    }
}

fn answer(contract: &Ident, grouped: bool, sourced: bool) -> TokenStream {
    let bound = ctx_bound(grouped, sourced);
    let none = scopes_argument(grouped, &quote! { ::core::option::Option::None });
    let unannounced = unannounced(grouped, &quote! { in_flight });
    let alone = put_to_alone(contract, grouped, sourced);
    let started = started_call(
        grouped,
        &quote! { &alone() },
        &quote! { ::core::option::Option::Some(in_flight) },
    );
    let seen = grouped.then(|| {
        quote! {
            let request = match settled_after_seen(request, &alone(), &ctx, listens).await {
                ::core::result::Result::Ok(request) => request,
                ::core::result::Result::Err(answered) => return answered,
            };
        }
    });
    quote! {
        /// `serve` for this service alone, with `SERVER_NAME`, `INSTRUCTIONS`, `catalog()` and
        /// `route`. Usable as is for stdio, and its future is `Send` wherever `Svc`, `Ctx` and
        /// `writer` allow it.
        pub async fn answer<Svc, Ctx, W, MakeCtx>(
            text: &str,
            svc: &Svc,
            ctx: MakeCtx,
            writer: &W,
            in_flight: &McpInFlight,
        ) -> ::core::option::Option<::std::string::String>
        where
            MakeCtx: ::core::ops::FnOnce(McpCall) -> Ctx + ::core::marker::Send,
            Svc: $crate::#contract<Ctx> + ::core::marker::Sync,
            Ctx: ::core::marker::Send + ::core::marker::Sync #bound,
            W: McpEventWriter + ::core::marker::Sync,
        {
            answer_core(text, svc, ctx, writer, in_flight, &mut idle, false).await
        }

        /// `answer` for an application that hands in its source of changes: `subscriptions/listen`
        /// is answered, and `server/discover` says so.
        pub async fn answer_listening<Svc, Ctx, W, Changes, MakeCtx>(
            text: &str,
            svc: &Svc,
            ctx: MakeCtx,
            writer: &W,
            in_flight: &McpInFlight,
            changes: &mut Changes,
        ) -> ::core::option::Option<::std::string::String>
        where
            MakeCtx: ::core::ops::FnOnce(McpCall) -> Ctx + ::core::marker::Send,
            Svc: $crate::#contract<Ctx> + ::core::marker::Sync,
            Ctx: ::core::marker::Send + ::core::marker::Sync #bound,
            W: McpEventWriter + ::core::marker::Sync,
            Changes: McpChanges,
        {
            answer_core(text, svc, ctx, writer, in_flight, changes, true).await
        }

        async fn answer_core<Svc, Ctx, W, Changes, MakeCtx>(
            text: &str,
            svc: &Svc,
            ctx: MakeCtx,
            writer: &W,
            in_flight: &McpInFlight,
            changes: &mut Changes,
            listens: bool,
        ) -> ::core::option::Option<::std::string::String>
        where
            MakeCtx: ::core::ops::FnOnce(McpCall) -> Ctx + ::core::marker::Send,
            Svc: $crate::#contract<Ctx> + ::core::marker::Sync,
            Ctx: ::core::marker::Send + ::core::marker::Sync #bound,
            W: McpEventWriter + ::core::marker::Sync,
            Changes: McpChanges,
        {
            let request = match #started {
                ::core::result::Result::Ok(request) => request,
                ::core::result::Result::Err(answered) => return answered,
            };
            let call = McpCall::of(&request);
            let ctx = ctx(call.clone());
            #seen
            let _entered = in_flight.enter(&request["id"], &call);
            let answered = if request["method"] == "subscriptions/listen" {
                Driven::new(&call, writer, listening(&request, &call, &ALONE, changes)).await
            } else {
                Driven::new(&call, writer, async {
                    let answered = put_to_service(&request, svc, &ctx #none).await;
                    #unannounced
                    answered
                })
                .await
            };
            finished(&request, &call, answered, &alone())
        }
        #alone
    }
}

/// `put_to_services` for this service alone.
fn put_to_alone(contract: &Ident, grouped: bool, sourced: bool) -> TokenStream {
    let bound = ctx_bound(grouped, sourced);
    let scopes_parameter = scopes_parameter(grouped);
    let by_groups = grouped.then(|| {
        quote! {
            if let ::core::option::Option::Some(answered) = put_to_groups(request, &ALONE, ctx, scopes, call).await {
                return ::core::option::Option::Some(answered);
            }
        }
    });
    let first_skill = first_skill(grouped, &quote! { &ALONE });
    let answered = sourced_listing(
        sourced,
        &quote! { &ALONE },
        &quote! { skills_answered(#first_skill, answers) },
    );
    let by_source = by_source(
        grouped,
        sourced,
        &quote! { &ALONE },
        &quote! {
            if let ::core::option::Option::Some(answered) = route("resources/read", &read["params"], svc, ctx).await {
                return ::core::option::Option::Some(answered.map(skill_tool_result));
            }
        },
    );
    quote! {
        /// `put_to_services` for this service alone.
        async fn put_to_service<Svc, Ctx>(
            request: &::serde_json::Value,
            svc: &Svc,
            ctx: &Ctx,
            #scopes_parameter
        ) -> ::core::option::Option<::core::result::Result<::serde_json::Value, ::serde_json::Value>>
        where
            Svc: $crate::#contract<Ctx> + ::core::marker::Sync,
            Ctx: ::core::marker::Send + ::core::marker::Sync #bound,
        {
            #by_source
            #by_groups
            let method = request["method"].as_str().unwrap_or_default();
            if method == "skills/list" {
                let answers: ::std::vec::Vec<::serde_json::Value> = match route(method, &request["params"], svc, ctx).await {
                    ::core::option::Option::Some(::core::result::Result::Ok(answered)) => ::std::vec![answered],
                    ::core::option::Option::Some(::core::result::Result::Err(refused)) => {
                        return ::core::option::Option::Some(::core::result::Result::Err(refused));
                    }
                    ::core::option::Option::None => ::std::vec::Vec::new(),
                };
                #answered
            }
            if method == "resources/list" {
                let (_start, own, first) = match listing_start(request, ALONE.catalogs().len()) {
                    ::core::result::Result::Ok(start) => start,
                    ::core::result::Result::Err(refused) => return ::core::option::Option::Some(::core::result::Result::Err(refused)),
                };
                let page = route("resources/list", &listing_params(own.as_ref()), svc, ctx)
                    .await
                    .map(|page| (0, page));
                return ::core::option::Option::Some(listed_resources(first, &ALONE, page));
            }
            route(method, &request["params"], svc, ctx).await
        }

    }
}

/// `answer_http` and its core.
fn answer_http_fns(contract: &Ident, grouped: bool, sourced: bool) -> TokenStream {
    let bound = ctx_bound(grouped, sourced);
    let held = scopes_argument(grouped, &quote! { server.scopes() });
    let seen = http_seen(grouped, &quote! { &server });
    let started = started_call(
        grouped,
        &quote! { &server },
        &quote! { ::core::option::Option::None },
    );
    quote! {
        /// `serve_http` for this service alone.
        pub async fn answer_http<Svc, Ctx, Admit, Stream>(
            request: &McpHttpRequest,
            settings: &McpHttpSettings<'_>,
            stream: &Stream,
            svc: &Svc,
            admit: Admit,
        ) -> ::core::option::Option<McpHttpResponse>
        where
            Svc: $crate::#contract<Ctx> + ::core::marker::Sync,
            Ctx: ::core::marker::Send + ::core::marker::Sync #bound,
            Admit: ::core::ops::AsyncFn(&McpHttpRequest, McpCall) -> ::core::result::Result<McpAdmitted<Ctx>, McpDenied>,
            Stream: McpHttpStream + ::core::marker::Sync,
        {
            answer_http_core(&McpHttpAsk { request, settings, stream }, svc, admit, &mut idle, false).await
        }

        /// `answer_http` for an application that hands in its source of changes. A
        /// `subscriptions/listen` answers an event stream that ends when `changes` yields `None`.
        pub async fn answer_http_listening<Svc, Ctx, Admit, Stream, Changes>(
            request: &McpHttpRequest,
            settings: &McpHttpSettings<'_>,
            stream: &Stream,
            svc: &Svc,
            admit: Admit,
            changes: &mut Changes,
        ) -> ::core::option::Option<McpHttpResponse>
        where
            Svc: $crate::#contract<Ctx> + ::core::marker::Sync,
            Ctx: ::core::marker::Send + ::core::marker::Sync #bound,
            Admit: ::core::ops::AsyncFn(&McpHttpRequest, McpCall) -> ::core::result::Result<McpAdmitted<Ctx>, McpDenied>,
            Stream: McpHttpStream + ::core::marker::Sync,
            Changes: McpChanges,
        {
            answer_http_core(&McpHttpAsk { request, settings, stream }, svc, admit, changes, true).await
        }

        async fn answer_http_core<Svc, Ctx, Admit, Stream, Changes>(
            ask: &McpHttpAsk<'_, Stream>,
            svc: &Svc,
            admit: Admit,
            changes: &mut Changes,
            listens: bool,
        ) -> ::core::option::Option<McpHttpResponse>
        where
            Svc: $crate::#contract<Ctx> + ::core::marker::Sync,
            Ctx: ::core::marker::Send + ::core::marker::Sync #bound,
            Admit: ::core::ops::AsyncFn(&McpHttpRequest, McpCall) -> ::core::result::Result<McpAdmitted<Ctx>, McpDenied>,
            Stream: McpHttpStream + ::core::marker::Sync,
            Changes: McpChanges,
        {
            let McpHttpAsk { request, settings, stream } = *ask;
            if let ::core::result::Result::Err(refused) = before_admit(request, settings) {
                return ::core::option::Option::Some(refused);
            }
            let call = McpCall::of_body(request);
            let McpAdmitted { ctx, scopes, server_name } = match admit(request, call.clone()).await {
                ::core::result::Result::Ok(admitted_as) => admitted_as,
                ::core::result::Result::Err(denied) => return ::core::option::Option::Some(denial_response(&denied, settings, request)),
            };
            let server = match &server_name {
                ::core::option::Option::Some(name) => alone().named_by_caller(name),
                ::core::option::Option::None => alone(),
            };
            let server = match &scopes {
                ::core::option::Option::Some(held) => server.scoped(held),
                ::core::option::Option::None => server,
            };
            match admitted(request, listens, &ALONE) {
                ::core::result::Result::Err(refused) => ::core::option::Option::Some(refused),
                ::core::result::Result::Ok(text) => {
                    match #started {
                        ::core::result::Result::Err(answered) => ::core::option::Option::Some(http_response(answered)),
                        ::core::result::Result::Ok(asked_request) => {
                            #seen
                            let work = async {
                                if asked_request["method"] == "subscriptions/listen" {
                                    listening(&asked_request, &call, &ALONE, changes).await
                                } else {
                                    put_to_service(&asked_request, svc, &ctx #held).await
                                }
                            };
                            http_answer(&asked_request, &call, stream, &server, work).await
                        }
                    }
                }
            }
        }
    }
}

fn http_fns() -> TokenStream {
    quote! {
        fn without_body(status: u16) -> McpHttpResponse {
            McpHttpResponse::new(status, ::std::vec::Vec::new(), ::std::vec::Vec::new())
        }

        fn json_response(status: u16, body: &::serde_json::Value) -> McpHttpResponse {
            McpHttpResponse::new(
                status,
                ::std::vec![("Content-Type".to_owned(), "application/json".to_owned())],
                canonical(body).into_bytes(),
            )
        }
    }
}

/// What `admit` answers for a request it lets through.
fn admitted_type() -> TokenStream {
    quote! {
        /// What `admit` answers for a request it lets through: the context the services receive
        /// and, where the caller decides it, the name the server answers as.
        #[derive(Clone, Debug)]
        pub struct McpAdmitted<Ctx> {
            ctx: Ctx,
            scopes: ::core::option::Option<::std::vec::Vec<::std::string::String>>,
            server_name: ::core::option::Option<::std::string::String>,
        }

        impl<Ctx> McpAdmitted<Ctx> {
            /// Answers as `server_name`, with every public answer of the request made private.
            pub const fn named(ctx: Ctx, server_name: ::std::string::String) -> Self {
                Self { ctx, scopes: ::core::option::Option::None, server_name: ::core::option::Option::Some(server_name) }
            }

            /// Answers as the name of the server.
            pub const fn new(ctx: Ctx) -> Self {
                Self { ctx, scopes: ::core::option::Option::None, server_name: ::core::option::Option::None }
            }

            /// The scopes the caller holds. `tools/list` then leaves out each tool that needs a
            /// scope outside them, and is answered as private.
            #[must_use]
            pub fn with_scopes(mut self, scopes: ::std::vec::Vec<::std::string::String>) -> Self {
                self.scopes = ::core::option::Option::Some(scopes);
                self
            }
        }
    }
}

/// The server an endpoint answers as, and what an HTTP server of it is configured with.
fn server_and_settings_types() -> TokenStream {
    quote! {
        /// The server the services of an endpoint answer as.
        #[derive(Clone, Copy)]
        pub struct McpServer<'server> {
            endpoint: &'server McpEndpoint,
            instructions: ::core::option::Option<&'server str>,
            name: &'server str,
            named_by_caller: bool,
            scopes: ::core::option::Option<&'server [::std::string::String]>,
        }

        impl<'server> McpServer<'server> {
            /// The endpoint it answers for.
            pub const fn endpoint(&self) -> &'server McpEndpoint {
                self.endpoint
            }

            /// The text reported as `instructions`, where there is one.
            pub const fn instructions(&self) -> ::core::option::Option<&'server str> {
                self.instructions
            }

            /// The name reported as `serverInfo.name`.
            pub const fn name(&self) -> &'server str {
                self.name
            }

            fn named_by_caller<'name>(&self, name: &'name str) -> McpServer<'name>
            where
                'server: 'name,
            {
                McpServer { endpoint: self.endpoint, instructions: self.instructions, name, named_by_caller: true, scopes: self.scopes }
            }

            /// Binds a server to its endpoint, instructions and name.
            pub const fn new(
                endpoint: &'server McpEndpoint,
                instructions: ::core::option::Option<&'server str>,
                name: &'server str,
            ) -> Self {
                Self { endpoint, instructions, name, named_by_caller: false, scopes: ::core::option::Option::None }
            }

            fn scoped<'held>(&self, scopes: &'held [::std::string::String]) -> McpServer<'held>
            where
                'server: 'held,
            {
                McpServer { endpoint: self.endpoint, instructions: self.instructions, name: self.name, named_by_caller: self.named_by_caller, scopes: ::core::option::Option::Some(scopes) }
            }

            fn scopes(&self) -> ::core::option::Option<&'server [::std::string::String]> {
                self.scopes
            }
        }

        /// An HTTP request in plain terms, the way `http_rest` publishes its own.
        #[derive(Clone, Debug, Eq, PartialEq)]
        pub struct McpHttpRequest {
            body: ::std::vec::Vec<u8>,
            headers: ::std::vec::Vec<(::std::string::String, ::std::string::String)>,
            method: ::std::string::String,
            path: ::std::string::String,
        }

        /// What an HTTP server of this endpoint is configured with.
        #[derive(Clone, Copy, Debug)]
        pub struct McpHttpSettings<'settings> {
            allowed_origins: &'settings [&'settings str],
            oauth: ::core::option::Option<McpOAuth<'settings>>,
        }

        impl<'settings> McpHttpSettings<'settings> {
            /// The origins a request may come from.
            pub const fn allowed_origins(&self) -> &'settings [&'settings str] {
                self.allowed_origins
            }

            /// Binds the origins a request may come from and the OAuth metadata. `oauth` is `None`
            /// where the server authorizes by other means: no metadata document and no challenge.
            pub const fn new(
                allowed_origins: &'settings [&'settings str],
                oauth: ::core::option::Option<McpOAuth<'settings>>,
            ) -> Self {
                Self { allowed_origins, oauth }
            }

            /// The OAuth metadata, where the server authorizes by OAuth.
            pub const fn oauth(&self) -> ::core::option::Option<McpOAuth<'settings>> {
                self.oauth
            }
        }

        /// The protected-resource metadata of a server that authorizes by OAuth.
        #[derive(Clone, Copy, Debug)]
        pub struct McpOAuth<'oauth> {
            authorization_servers: &'oauth [&'oauth str],
            resource: &'oauth str,
            resource_metadata_url: &'oauth str,
            scopes_supported: &'oauth [&'oauth str],
        }

        impl<'oauth> McpOAuth<'oauth> {
            /// The authorization servers the resource trusts.
            pub const fn authorization_servers(&self) -> &'oauth [&'oauth str] {
                self.authorization_servers
            }

            /// Binds the metadata a protected resource publishes.
            pub const fn new(
                authorization_servers: &'oauth [&'oauth str],
                resource: &'oauth str,
                resource_metadata_url: &'oauth str,
                scopes_supported: &'oauth [&'oauth str],
            ) -> Self {
                Self { authorization_servers, resource, resource_metadata_url, scopes_supported }
            }

            /// The identifier of the protected resource.
            pub const fn resource(&self) -> &'oauth str {
                self.resource
            }

            /// Where the metadata document is served.
            pub const fn resource_metadata_url(&self) -> &'oauth str {
                self.resource_metadata_url
            }

            /// The scopes the resource understands.
            pub const fn scopes_supported(&self) -> &'oauth [&'oauth str] {
                self.scopes_supported
            }
        }
    }
}

/// The enum and structs the dispatcher publishes or reads, with their impls.
fn types(grouped: bool, sourced: bool) -> TokenStream {
    let endpoint = endpoint_type(grouped, sourced);
    let settings = server_and_settings_types();
    let admitted = admitted_type();
    quote! {
        #endpoint

        /// What a message needs before a service is asked: its answer, the notification it is, or
        /// the request that `route` is to answer.
        enum Begun {
            Answered(::core::option::Option<::std::string::String>),
            Notified(::serde_json::Value),
            Routed(::serde_json::Value),
        }

        #settings

        #admitted

        /// Why `admit` refused a request.
        #[derive(Clone, Debug, Eq, PartialEq)]
        #[non_exhaustive]
        pub enum McpDenied {
            /// `401`: no credentials, or credentials that do not hold. `scope` names what the
            /// called operation needs, where it is known.
            NoValidCredentials { scope: ::core::option::Option<::std::string::String> },
            /// `403` with a challenge: the credentials hold, but not the scopes `scope` names.
            InsufficientScope { scope: ::std::string::String },
            /// `403` with no challenge.
            Forbidden,
        }

        /// An HTTP response in plain terms.
        #[derive(Clone, Debug, Eq, PartialEq)]
        pub struct McpHttpResponse {
            body: ::std::vec::Vec<u8>,
            headers: ::std::vec::Vec<(::std::string::String, ::std::string::String)>,
            status: u16,
        }

        impl McpHttpResponse {
            /// The response body.
            pub fn body(&self) -> &[u8] {
                &self.body
            }

            /// Every header this response carries, in the order they were written.
            pub fn headers(&self) -> &[(::std::string::String, ::std::string::String)] {
                &self.headers
            }

            /// Binds one response, for an adapter to write back however its own framework answers.
            pub const fn new(
                status: u16,
                headers: ::std::vec::Vec<(::std::string::String, ::std::string::String)>,
                body: ::std::vec::Vec<u8>,
            ) -> Self {
                Self { body, headers, status }
            }

            /// The status code.
            pub const fn status(&self) -> u16 {
                self.status
            }
        }

        impl McpHttpRequest {
            /// The token of an `Authorization: Bearer` header, whatever the case of the scheme.
            pub fn bearer_token(&self) -> ::core::option::Option<&str> {
                let value = self.header("authorization")?;
                let (scheme, token) = value.split_once(' ')?;
                let token = token.trim();
                (scheme.eq_ignore_ascii_case("bearer") && !token.is_empty()).then_some(token)
            }

            /// The request body, undecoded.
            pub fn body(&self) -> &[u8] {
                &self.body
            }

            /// The value of the header called `name`, whatever its case.
            pub fn header(&self, name: &str) -> ::core::option::Option<&str> {
                self.headers()
                    .iter()
                    .find(|(held, _)| held.eq_ignore_ascii_case(name))
                    .map(|(_, value)| value.as_str())
            }

            /// Every header this request carried, in the order it carried them.
            pub fn headers(&self) -> &[(::std::string::String, ::std::string::String)] {
                &self.headers
            }

            /// The `Mcp-Name` header, decoded from `=?base64?...?=` where it is written so.
            pub fn mcp_name(&self) -> ::core::option::Option<::std::string::String> {
                decoded_header(self.header("mcp-name")?)
            }

            /// The method exactly as the request line carried it.
            pub fn method(&self) -> &str {
                &self.method
            }

            /// Binds one request as an adapter read it off the wire. `path` is the request's path,
            /// with or without its query.
            pub const fn new(
                method: ::std::string::String,
                path: ::std::string::String,
                headers: ::std::vec::Vec<(::std::string::String, ::std::string::String)>,
                body: ::std::vec::Vec<u8>,
            ) -> Self {
                Self { body, headers, method, path }
            }

            /// The path, with or without its query.
            pub fn path(&self) -> &str {
                &self.path
            }
        }
    }
}

/// The names the dispatcher reads.
fn constants(schema: &Ident, contract_name: &str, grouped: bool) -> TokenStream {
    let alone = if grouped {
        quote! {
            const ALONE: McpEndpoint = McpEndpoint { catalogs: &[catalog] };
        }
    } else {
        quote! {
            const ALONE: McpEndpoint = McpEndpoint::new(&[$crate::#schema::MCP_NAMES], &[catalog]);
        }
    };
    quote! {
        /// The trait's rustdoc, answered as `instructions` by `server/discover`.
        pub const INSTRUCTIONS: ::core::option::Option<&str> = $crate::#schema::MCP_INSTRUCTIONS;

        /// The trait's own name, reported as `serverInfo.name`.
        pub const SERVER_NAME: &str = #contract_name;

        #alone
        const CAPABILITIES_KEY: &str = "io.modelcontextprotocol/clientCapabilities";
        const LISTED_FOR_MS: u64 = 300_000;
        /// The methods `serve` answers itself or asks `route` for.
        const METHODS: [&str; 11] = [
            "completion/complete",
            "prompts/get",
            "prompts/list",
            "resources/list",
            "resources/read",
            "resources/templates/list",
            "server/discover",
            "skills/get",
            "skills/list",
            "tools/call",
            "tools/list",
        ];
        const PROTOCOL_KEY: &str = "io.modelcontextprotocol/protocolVersion";
        const PROTOCOL_VERSION: &str = "2026-07-28";
        const SERVER_INFO_KEY: &str = "io.modelcontextprotocol/serverInfo";
        const SUBSCRIPTION_KEY: &str = "io.modelcontextprotocol/subscriptionId";
        /// The key under which a tool's result holds the text of its structured value until
        /// `response_text` writes it. No answer that leaves the server has it.
        const WRITTEN_KEY: &str = "io.tixschema/written";
    }
}

/// The checks of a request's headers, and the reading of one.
fn http_rules() -> TokenStream {
    quote! {
        /// The text a header holds, decoded from `=?base64?...?=` where it is written so.
        fn decoded_header(value: &str) -> ::core::option::Option<::std::string::String> {
            let ::core::option::Option::Some(encoded) = value
                .strip_prefix("=?base64?")
                .and_then(|rest| rest.strip_suffix("?="))
            else {
                return ::core::option::Option::Some(value.to_owned());
            };
            let mut bytes = ::std::vec::Vec::new();
            let (mut bits, mut held) = (0_u32, 0_u32);
            for letter in encoded.trim_end_matches('=').bytes() {
                let sextet = match letter {
                    b'A'..=b'Z' => letter - b'A',
                    b'a'..=b'z' => letter - b'a' + 26,
                    b'0'..=b'9' => letter - b'0' + 52,
                    b'+' => 62,
                    b'/' => 63,
                    _ => return ::core::option::Option::None,
                };
                bits = (bits << 6_u32) | u32::from(sextet);
                held += 6;
                if held >= 8 {
                    held -= 8;
                    bytes.push(u8::try_from((bits >> held) & 0xff).ok()?);
                    bits &= (1 << held) - 1;
                }
            }
            ::std::string::String::from_utf8(bytes).ok()
        }

        /// The `-32020` response of a request whose headers do not say what its body says.
        fn header_mismatch(request: &McpHttpRequest, message: &::serde_json::Value) -> ::core::option::Option<McpHttpResponse> {
            let method = message["method"].as_str().unwrap_or_default();
            let named = match method {
                "tools/call" | "prompts/get" => ::core::option::Option::Some(&message["params"]["name"]),
                "resources/read" => ::core::option::Option::Some(&message["params"]["uri"]),
                _ => ::core::option::Option::None,
            };
            let mismatched = |header: &str| {
                json_response(
                    400,
                    &failed(
                        &message["id"],
                        error_object(-32020, &format!("Header mismatch: {header}"), ::core::option::Option::None),
                    ),
                )
            };
            let body_version = &message["params"]["_meta"][PROTOCOL_KEY];
            let version = request.header("mcp-protocol-version");
            if version.is_none() || (!body_version.is_null() && ::core::option::Option::Some(body_version.as_str().unwrap_or_default()) != version) {
                return ::core::option::Option::Some(mismatched("MCP-Protocol-Version"));
            }
            if request.header("mcp-method") != ::core::option::Option::Some(method) {
                return ::core::option::Option::Some(mismatched("Mcp-Method"));
            }
            if let ::core::option::Option::Some(body_name) = named {
                let header = request.header("mcp-name").and_then(decoded_header);
                if header.as_deref() != body_name.as_str() || header.is_none() {
                    return ::core::option::Option::Some(mismatched("Mcp-Name"));
                }
            }
            ::core::option::Option::None
        }
    }
}

/// The rules a request meets before `admit`, and the denials `admit` answers with.
fn http_authorization() -> TokenStream {
    quote! {
        /// The path of `url`, without its query or fragment.
        fn url_path(url: &str) -> &str {
            let after = url.split_once("://").map_or(url, |(_, rest)| rest);
            let from_path = after.find('/').and_then(|at| after.get(at..)).unwrap_or("/");
            from_path.split(['?', '#']).next().unwrap_or(from_path)
        }

        /// The response to a denial: its status, and the challenge where the server uses OAuth.
        fn denial_response(
            denied: &McpDenied,
            settings: &McpHttpSettings<'_>,
            request: &McpHttpRequest,
        ) -> McpHttpResponse {
            let (status, challenge) = match (denied, settings.oauth()) {
                (McpDenied::NoValidCredentials { scope }, oauth) => {
                    let challenge = oauth.map(|oauth| {
                        let mut parts = ::std::vec![format!("resource_metadata=\"{}\"", oauth.resource_metadata_url())];
                        if let ::core::option::Option::Some(scope) = scope {
                            parts.push(format!("scope=\"{scope}\""));
                        }
                        if request.bearer_token().is_some() {
                            parts.push("error=\"invalid_token\"".to_owned());
                        }
                        format!("Bearer {}", parts.join(", "))
                    });
                    (401, challenge)
                }
                (McpDenied::InsufficientScope { scope }, oauth) => (
                    403,
                    oauth.map(|oauth| {
                        format!(
                            "Bearer error=\"insufficient_scope\", scope=\"{scope}\", resource_metadata=\"{}\"",
                            oauth.resource_metadata_url()
                        )
                    }),
                ),
                (McpDenied::Forbidden, _) => (403, ::core::option::Option::None),
            };
            let mut response = without_body(status);
            if let ::core::option::Option::Some(challenge) = challenge {
                response.headers.push(("WWW-Authenticate".to_owned(), challenge));
            }
            response
        }

        /// The protected-resource metadata document of `oauth`.
        fn metadata_response(oauth: &McpOAuth<'_>) -> McpHttpResponse {
            let mut document = ::serde_json::json!({
                "authorization_servers": oauth.authorization_servers(),
                "bearer_methods_supported": ["header"],
                "resource": oauth.resource(),
            });
            if !oauth.scopes_supported().is_empty() {
                document["scopes_supported"] = ::serde_json::json!(oauth.scopes_supported());
            }
            json_response(200, &document)
        }

        /// The rules a request meets before `admit`: the metadata document, the method and the
        /// `Origin`.
        fn before_admit(
            request: &McpHttpRequest,
            settings: &McpHttpSettings<'_>,
        ) -> ::core::result::Result<(), McpHttpResponse> {
            if let ::core::option::Option::Some(oauth) = settings.oauth() {
                let path = request.path().split(['?', '#']).next().unwrap_or_default();
                if request.method() == "GET" && path == url_path(oauth.resource_metadata_url()) {
                    return ::core::result::Result::Err(metadata_response(&oauth));
                }
            }
            if request.method() != "POST" {
                let mut refused = without_body(405);
                refused.headers.push(("Allow".to_owned(), "POST".to_owned()));
                return ::core::result::Result::Err(refused);
            }
            if let ::core::option::Option::Some(origin) = request.header("origin") {
                if !settings.allowed_origins().contains(&origin) {
                    return ::core::result::Result::Err(without_body(403));
                }
            }
            ::core::result::Result::Ok(())
        }
    }
}

/// The rules a request meets after `admit`, and the entry that applies them all.
fn http_entry() -> TokenStream {
    quote! {
        /// The rules a request meets once `admit` let it through: the text of its body where they
        /// let it through, and the response that refuses it where they do not.
        fn admitted<'request>(request: &'request McpHttpRequest, listens: bool, endpoint: &McpEndpoint) -> ::core::result::Result<&'request str, McpHttpResponse> {
            let ::core::result::Result::Ok(text) = ::core::str::from_utf8(request.body()) else {
                return ::core::result::Result::Err(json_response(
                    400,
                    &failed(
                        &::serde_json::Value::Null,
                        error_object(-32600, "Invalid request: the body is not UTF-8 text", ::core::option::Option::None),
                    ),
                ));
            };
            let message = match read_request(text) {
                ::core::result::Result::Ok(message) => message,
                ::core::result::Result::Err(refused) => return ::core::result::Result::Err(json_response(400, &refused)),
            };
            if message.get("id").is_none() {
                return ::core::result::Result::Err(without_body(202));
            }
            if let ::core::option::Option::Some(refused) = header_mismatch(request, &message) {
                return ::core::result::Result::Err(refused);
            }
            if let ::core::result::Result::Err(refused) = checked(&message) {
                return ::core::result::Result::Err(json_response(400, &refused));
            }
            let method = message["method"].as_str().unwrap_or_default();
            let task_method = matches!(method, "tasks/get" | "tasks/cancel" | "tasks/update");
            let known = if task_method { tasked(endpoint) } else { METHODS.contains(&method) };
            if !(known || (listens && method == "subscriptions/listen")) {
                return ::core::result::Result::Err(json_response(
                    404,
                    &failed(
                        &message["id"],
                        error_object(-32601, &format!("Method not found: {method}"), ::core::option::Option::None),
                    ),
                ));
            }
            ::core::result::Result::Ok(text)
        }

        /// The response that carries the text `serve` answered.
        fn http_response(answered: ::core::option::Option<::std::string::String>) -> McpHttpResponse {
            match answered {
                ::core::option::Option::Some(body) => McpHttpResponse::new(
                    200,
                    ::std::vec![("Content-Type".to_owned(), "application/json".to_owned())],
                    body.into_bytes(),
                ),
                ::core::option::Option::None => without_body(202),
            }
        }

    }
}

/// `serve_http`, and the answer it writes around the services it asks.
fn http_serving(grouped: bool, sourced: bool) -> TokenStream {
    let route_type = route_type();
    let bound = ctx_bound(grouped, sourced);
    let held = scopes_argument(grouped, &quote! { server.scopes() });
    let seen = http_seen(grouped, &quote! { &server });
    let started = started_call(
        grouped,
        &quote! { &server },
        &quote! { ::core::option::Option::None },
    );
    quote! {
        /// The Streamable HTTP rules around `serve`. `route` also receives the `Ctx` that
        /// `admit` answered. An event-stream answer is written to `stream` and answers `None`.
        pub async fn serve_http<Ctx, Admit, Stream>(
            request: &McpHttpRequest,
            settings: &McpHttpSettings<'_>,
            stream: &Stream,
            server: &McpServer<'_>,
            admit: Admit,
            route: #route_type,
        ) -> ::core::option::Option<McpHttpResponse>
        where
            Ctx: ::core::marker::Send + ::core::marker::Sync #bound,
            Admit: ::core::ops::AsyncFn(&McpHttpRequest, McpCall) -> ::core::result::Result<McpAdmitted<Ctx>, McpDenied>,
            Admit: ::core::marker::Send + ::core::marker::Sync,
            Stream: McpHttpStream + ::core::marker::Sync,
        {
            serve_http_core(&McpHttpAsk { request, settings, stream }, server, admit, route, &mut idle, false).await
        }

        /// `serve_http` for an application that hands in its source of changes. A
        /// `subscriptions/listen` answers an event stream that ends when `changes` yields `None`.
        pub async fn serve_http_listening<Ctx, Admit, Stream, Changes>(
            request: &McpHttpRequest,
            settings: &McpHttpSettings<'_>,
            stream: &Stream,
            server: &McpServer<'_>,
            admit: Admit,
            route: #route_type,
            changes: &mut Changes,
        ) -> ::core::option::Option<McpHttpResponse>
        where
            Ctx: ::core::marker::Send + ::core::marker::Sync #bound,
            Admit: ::core::ops::AsyncFn(&McpHttpRequest, McpCall) -> ::core::result::Result<McpAdmitted<Ctx>, McpDenied>,
            Admit: ::core::marker::Send + ::core::marker::Sync,
            Stream: McpHttpStream + ::core::marker::Sync,
            Changes: McpChanges,
        {
            serve_http_core(&McpHttpAsk { request, settings, stream }, server, admit, route, changes, true).await
        }

        async fn serve_http_core<Ctx, Admit, Stream, Changes>(
            ask: &McpHttpAsk<'_, Stream>,
            server: &McpServer<'_>,
            admit: Admit,
            route: #route_type,
            changes: &mut Changes,
            listens: bool,
        ) -> ::core::option::Option<McpHttpResponse>
        where
            Ctx: ::core::marker::Send + ::core::marker::Sync #bound,
            Admit: ::core::ops::AsyncFn(&McpHttpRequest, McpCall) -> ::core::result::Result<McpAdmitted<Ctx>, McpDenied>,
            Admit: ::core::marker::Send + ::core::marker::Sync,
            Stream: McpHttpStream + ::core::marker::Sync,
            Changes: McpChanges,
        {
            let McpHttpAsk { request, settings, stream } = *ask;
            if let ::core::result::Result::Err(refused) = before_admit(request, settings) {
                return ::core::option::Option::Some(refused);
            }
            let call = McpCall::of_body(request);
            let McpAdmitted { ctx, scopes, server_name } = match admit(request, call.clone()).await {
                ::core::result::Result::Ok(admitted_as) => admitted_as,
                ::core::result::Result::Err(denied) => return ::core::option::Option::Some(denial_response(&denied, settings, request)),
            };
            let server = match &server_name {
                ::core::option::Option::Some(name) => server.named_by_caller(name),
                ::core::option::Option::None => *server,
            };
            let server = match &scopes {
                ::core::option::Option::Some(held) => server.scoped(held),
                ::core::option::Option::None => server,
            };
            match admitted(request, listens, server.endpoint) {
                ::core::result::Result::Err(refused) => ::core::option::Option::Some(refused),
                ::core::result::Result::Ok(text) => {
                    match #started {
                        ::core::result::Result::Err(answered) => ::core::option::Option::Some(http_response(answered)),
                        ::core::result::Result::Ok(asked_request) => {
                            #seen
                            let work = async {
                                if asked_request["method"] == "subscriptions/listen" {
                                    listening(&asked_request, &call, server.endpoint(), changes).await
                                } else {
                                    put_to_services(&asked_request, server.endpoint(), &ctx #held, route).await
                                }
                            };
                            http_answer(&asked_request, &call, stream, &server, work).await
                        }
                    }
                }
            }
        }
    }
}
