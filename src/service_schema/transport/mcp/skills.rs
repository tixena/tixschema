//! Skills in the Rust dispatcher: what `skills/list` and `skills/get` answer, and the reads of a
//! skill's files, from the folder the service embeds and from the operations that write a skill.
//! The entry of a skill an operation writes is built for the caller: the dispatcher reads each of
//! its files and lists its SHA-256 digest and size, as it does for the folder at compile time.

use super::resources::reading;
use crate::service_schema::parse::{OperationDef, OperationOutcome, ServiceDef};
use crate::service_schema::skills::written_frontmatter;
use crate::service_schema::support::{message_reader_ident, message_validator_ident};
use crate::service_schema::transport::amqp_rpc::call_arguments;
use core::iter::once;
use proc_macro2::TokenStream;
use quote::format_ident;
use quote::quote;
use syn::Ident;

const MANIFEST: &str = "SKILL.md";

/// What the skills of a service add to its `route`: the `resources/read` blocks, the `skills/get`
/// and `skills/list` arms, and the functions they call.
pub(super) struct Parts {
    pub functions: TokenStream,
    pub get: Option<TokenStream>,
    pub list: Option<TokenStream>,
    pub reads: Vec<TokenStream>,
}

/// The operations that write a skill at run time.
pub(super) fn dynamic(service: &ServiceDef) -> Vec<&OperationDef> {
    service
        .operations
        .iter()
        .filter(|operation| operation.mcp.skill.is_some())
        .collect()
}

/// Whether the service ships a folder or has an operation that writes a skill.
pub(super) fn any(service: &ServiceDef) -> bool {
    service.skills.is_some()
        || service
            .operations
            .iter()
            .any(|operation| operation.mcp.skill.is_some())
}

/// Whether a skill an operation writes answers bytes.
pub(super) fn reads_bytes(service: &ServiceDef) -> bool {
    dynamic(service).into_iter().any(is_blob)
}

fn is_blob(operation: &OperationDef) -> bool {
    matches!(
        &operation.outcome,
        OperationOutcome::Reply { success, error: _error }
            if matches!(success.as_ref(), syn::Type::Tuple(_))
    )
}

/// The parts the skills of `service` add to its `route`.
pub(super) fn parts(
    service: &ServiceDef,
    module: &Ident,
    schema: &Ident,
    contract: &Ident,
) -> Parts {
    Parts {
        functions: functions(service, module, contract),
        get: get_arm(service, schema),
        list: list_arm(service, schema),
        reads: read_blocks(service, schema),
    }
}

/// The paths of the files of the skill `operation` writes, `SKILL.md` first.
fn listed_paths(operation: &OperationDef) -> Vec<String> {
    once(MANIFEST.to_owned())
        .chain(operation.mcp.files.iter().map(|(path, _)| path.clone()))
        .collect()
}

fn file_fn(operation: &OperationDef) -> Ident {
    format_ident!("skill_file_{}", operation.ident)
}

fn entry_fn(operation: &OperationDef) -> Ident {
    format_ident!("skill_entry_{}", operation.ident)
}

/// The arms that swap a catalog entry, matched by the skill's name, for the entry
/// `skill_entry_{operation}` builds for the caller.
fn entry_arms(service: &ServiceDef) -> Vec<TokenStream> {
    dynamic(service)
        .into_iter()
        .filter_map(|operation| {
            let (name, _) = operation.mcp.skill.as_ref()?;
            let entry = entry_fn(operation);
            Some(quote! {
                #name => match #entry(svc, ctx).await {
                    ::core::result::Result::Ok(entry) => (entry, true),
                    ::core::result::Result::Err(refused) => {
                        return ::core::option::Option::Some(::core::result::Result::Err(refused));
                    }
                },
            })
        })
        .collect()
}

/// The `route` arm of `skills/list`: the service's skills, each operation's built for the caller,
/// and whether any is.
fn list_arm(service: &ServiceDef, schema: &Ident) -> Option<TokenStream> {
    if !any(service) {
        return None;
    }
    if dynamic(service).is_empty() {
        return Some(quote! {
            "skills/list" => ::core::option::Option::Some(::core::result::Result::Ok(::serde_json::json!({
                "perCaller": false,
                "skills": $crate::#schema::mcp_skills(),
            }))),
        });
    }
    let arms = entry_arms(service);
    Some(quote! {
        "skills/list" => {
            let mut skills = ::std::vec::Vec::new();
            for entry in $crate::#schema::mcp_skills() {
                let name = entry["frontmatter"]["name"].as_str().unwrap_or_default().to_owned();
                let (listed, _per_caller) = match name.as_str() {
                    #(#arms)*
                    _ => (entry, false),
                };
                skills.push(listed);
            }
            ::core::option::Option::Some(::core::result::Result::Ok(::serde_json::json!({
                "perCaller": true,
                "skills": skills,
            })))
        }
    })
}

/// The `route` arm of `skills/get`.
fn get_arm(service: &ServiceDef, schema: &Ident) -> Option<TokenStream> {
    if !any(service) {
        return None;
    }
    let arms = entry_arms(service);
    let built = if arms.is_empty() {
        quote! { let (entry, per_caller) = (entry, false); }
    } else {
        quote! {
            let name = entry["frontmatter"]["name"].as_str().unwrap_or_default().to_owned();
            let (entry, per_caller) = match name.as_str() {
                #(#arms)*
                _ => (entry, false),
            };
        }
    };
    Some(quote! {
        "skills/get" => {
            let name = params.get("name").and_then(::serde_json::Value::as_str);
            let uri = params.get("uri").and_then(::serde_json::Value::as_str);
            let entry = $crate::#schema::mcp_skills().into_iter().find(|entry| {
                name.is_some_and(|name| entry["frontmatter"]["name"] == name)
                    || uri.is_some_and(|uri| entry["uri"] == uri)
            })?;
            #built
            ::core::option::Option::Some(::core::result::Result::Ok(::serde_json::json!({
                "resultType": "complete",
                "skill": entry,
                "ttlMs": if per_caller { 0_u64 } else { LISTED_FOR_MS },
                "cacheScope": if per_caller { "private" } else { "public" },
            })))
        }
    })
}

/// The blocks of the `resources/read` arm that answer a `skill://` URI.
fn read_blocks(service: &ServiceDef, schema: &Ident) -> Vec<TokenStream> {
    let mut blocks = Vec::new();
    if service.skills.is_some() {
        blocks.push(quote! {
            if let ::core::option::Option::Some(content) = $crate::#schema::mcp_skill_file(uri) {
                return ::core::option::Option::Some(::core::result::Result::Ok(::serde_json::json!({
                    "resultType": "complete",
                    "contents": [content],
                    "ttlMs": LISTED_FOR_MS,
                    "cacheScope": "public",
                })));
            }
        });
    }
    blocks.extend(dynamic(service).into_iter().filter_map(read_block));
    blocks
}

fn read_block(operation: &OperationDef) -> Option<TokenStream> {
    let (name, _) = operation.mcp.skill.as_ref()?;
    let root = format!("skill://{name}/");
    let paths = listed_paths(operation);
    let file = file_fn(operation);
    Some(quote! {
        if let ::core::option::Option::Some(path) = uri.strip_prefix(#root) {
            if ![#(#paths),*].contains(&path) {
                return ::core::option::Option::Some(::core::result::Result::Err(invalid_params(
                    "Skill file not found",
                    ::core::option::Option::None,
                )));
            }
            return ::core::option::Option::Some(match #file(svc, ctx, path).await? {
                ::core::result::Result::Ok((content, _bytes)) => ::core::result::Result::Ok(::serde_json::json!({
                    "resultType": "complete",
                    "contents": [content],
                    "ttlMs": 0_u64,
                    "cacheScope": "private",
                })),
                ::core::result::Result::Err(refused) => ::core::result::Result::Err(refused),
            });
        }
    })
}

/// For each operation that writes a skill, `skill_file_{operation}`, which reads one of its files
/// for the caller, and `skill_entry_{operation}`, which builds its entry; and the digest and the
/// failure of a listing they share.
fn functions(service: &ServiceDef, module: &Ident, contract: &Ident) -> TokenStream {
    let operations = dynamic(service);
    if operations.is_empty() {
        return TokenStream::new();
    }
    let files = operations
        .iter()
        .filter_map(|operation| file_function(operation, module, contract));
    let entries = operations
        .iter()
        .filter_map(|operation| entry_function(operation, contract));
    quote! {
        #(#files)*
        #(#entries)*

        /// A failure while a listing reads a skill's files: the `-32603` of a panic as it is, and
        /// any other as `-32603` with its `data`.
        fn listing_failure(refused: ::serde_json::Value) -> ::serde_json::Value {
            if refused["code"] == -32603_i64 {
                return refused;
            }
            error_object(-32603, "The skills could not be read.", refused.get("data").cloned())
        }
    }
}

fn file_function(
    operation: &OperationDef,
    module: &Ident,
    contract: &Ident,
) -> Option<TokenStream> {
    let (name, _) = operation.mcp.skill.as_ref()?;
    let root = format!("skill://{name}/");
    let frontmatter = written_frontmatter(name, operation.doc.as_deref().unwrap_or_default());
    let wire = &operation.wire_name;
    let method = &operation.ident;
    let reader = message_reader_ident(operation);
    let validator = message_validator_ident(operation);
    let call = call_arguments(operation);
    let source = quote! { ::serde_json::Value::String(path.to_owned()) };
    let reading = reading(operation, module, &source, &reader, &validator, None);
    let function = file_fn(operation);
    let doc = format!(
        " What `resources/read` answers for the file at `path` of the skill `{name}`, and the \
         bytes its digest covers."
    );
    let answered = if is_blob(operation) {
        quote! {
            (bytes, content_type) => {
                let content = ::serde_json::json!({ "uri": uri, "mimeType": content_type, "blob": base64_encoded(&bytes) });
                ::core::result::Result::Ok((content, bytes))
            }
        }
    } else {
        quote! {
            text => {
                let written = if path == #MANIFEST {
                    ::std::format!("{}{}", #frontmatter, text)
                } else {
                    text
                };
                let bytes = written.as_bytes().to_vec();
                ::core::result::Result::Ok((
                    ::serde_json::json!({ "uri": uri, "mimeType": "text/markdown", "text": written }),
                    bytes,
                ))
            }
        }
    };
    Some(quote! {
        #[doc = #doc]
        async fn #function<Svc, Ctx>(
            svc: &Svc,
            ctx: &Ctx,
            path: &str,
        ) -> ::core::option::Option<::core::result::Result<(::serde_json::Value, ::std::vec::Vec<u8>), ::serde_json::Value>>
        where
            Svc: $crate::#contract<Ctx> + ::core::marker::Sync,
            Ctx: ::core::marker::Sync,
        {
            let uri = ::std::format!("{}{}", #root, path);
            #reading
            ::core::option::Option::Some(match caught(move || svc.#method(ctx #(, #call)*)).await {
                ::core::result::Result::Err(panicked) => {
                    record_panic(#wire, &panicked);
                    ::core::result::Result::Err(internal_error(#wire, &panicked))
                }
                ::core::result::Result::Ok(::core::result::Result::Err(error)) => {
                    match encoded(#wire, &error) {
                        ::core::result::Result::Ok(data) => ::core::result::Result::Err(invalid_params(
                            "Skill file not found",
                            ::core::option::Option::Some(data),
                        )),
                        ::core::result::Result::Err(refused) => ::core::result::Result::Err(refused),
                    }
                }
                ::core::result::Result::Ok(::core::result::Result::Ok(answered)) => match answered {
                    #answered
                },
            })
        }
    })
}

fn entry_function(operation: &OperationDef, contract: &Ident) -> Option<TokenStream> {
    let (name, _) = operation.mcp.skill.as_ref()?;
    let root = format!("skill://{name}/");
    let uri = format!("{root}{MANIFEST}");
    let description = operation.doc.as_deref().unwrap_or_default();
    let paths = listed_paths(operation);
    let file = file_fn(operation);
    let function = entry_fn(operation);
    let doc = format!(
        " The entry of the skill `{name}` for the caller of `ctx`: each of its files read, with its \
         digest and size."
    );
    Some(quote! {
        #[doc = #doc]
        async fn #function<Svc, Ctx>(
            svc: &Svc,
            ctx: &Ctx,
        ) -> ::core::result::Result<::serde_json::Value, ::serde_json::Value>
        where
            Svc: $crate::#contract<Ctx> + ::core::marker::Sync,
            Ctx: ::core::marker::Sync,
        {
            let mut files = ::std::vec::Vec::new();
            for path in [#(#paths),*] {
                match #file(svc, ctx, path).await {
                    ::core::option::Option::Some(::core::result::Result::Ok((_content, bytes))) => {
                        files.push(::serde_json::json!({
                            "digest": skill_digest(&bytes),
                            "size": bytes.len(),
                            "uri": ::std::format!("{}{}", #root, path),
                        }));
                    }
                    ::core::option::Option::Some(::core::result::Result::Err(refused)) => {
                        return ::core::result::Result::Err(listing_failure(refused));
                    }
                    ::core::option::Option::None => {
                        return ::core::result::Result::Err(error_object(-32603, "The skills could not be read.", ::core::option::Option::None));
                    }
                }
            }
            ::core::result::Result::Ok(::serde_json::json!({
                "frontmatter": { "description": #description, "name": #name },
                "resources": files,
                "uri": #uri,
            }))
        }
    })
}

/// `skill_digest`: the `sha256:` digest a listing names a file's bytes by, written into the module
/// because the consumer's crate has no SHA-256 of its own to call.
pub(super) fn digest_fn() -> TokenStream {
    quote! {
        /// `sha256:` and the SHA-256 of `bytes` in lowercase hex.
        fn skill_digest(bytes: &[u8]) -> ::std::string::String {
            const ROUNDS: [u32; 64] = [
                0x428a_2f98, 0x7137_4491, 0xb5c0_fbcf, 0xe9b5_dba5, 0x3956_c25b, 0x59f1_11f1, 0x923f_82a4, 0xab1c_5ed5,
                0xd807_aa98, 0x1283_5b01, 0x2431_85be, 0x550c_7dc3, 0x72be_5d74, 0x80de_b1fe, 0x9bdc_06a7, 0xc19b_f174,
                0xe49b_69c1, 0xefbe_4786, 0x0fc1_9dc6, 0x240c_a1cc, 0x2de9_2c6f, 0x4a74_84aa, 0x5cb0_a9dc, 0x76f9_88da,
                0x983e_5152, 0xa831_c66d, 0xb003_27c8, 0xbf59_7fc7, 0xc6e0_0bf3, 0xd5a7_9147, 0x06ca_6351, 0x1429_2967,
                0x27b7_0a85, 0x2e1b_2138, 0x4d2c_6dfc, 0x5338_0d13, 0x650a_7354, 0x766a_0abb, 0x81c2_c92e, 0x9272_2c85,
                0xa2bf_e8a1, 0xa81a_664b, 0xc24b_8b70, 0xc76c_51a3, 0xd192_e819, 0xd699_0624, 0xf40e_3585, 0x106a_a070,
                0x19a4_c116, 0x1e37_6c08, 0x2748_774c, 0x34b0_bcb5, 0x391c_0cb3, 0x4ed8_aa4a, 0x5b9c_ca4f, 0x682e_6ff3,
                0x748f_82ee, 0x78a5_636f, 0x84c8_7814, 0x8cc7_0208, 0x90be_fffa, 0xa450_6ceb, 0xbef9_a3f7, 0xc671_78f2,
            ];
            let mut state: [u32; 8] = [
                0x6a09_e667, 0xbb67_ae85, 0x3c6e_f372, 0xa54f_f53a, 0x510e_527f, 0x9b05_688c, 0x1f83_d9ab, 0x5be0_cd19,
            ];
            let length = u64::try_from(bytes.len()).unwrap_or(u64::MAX).wrapping_mul(8);
            let mut padded = bytes.to_vec();
            padded.push(0x80);
            while padded.len() & 63 != 56 {
                padded.push(0);
            }
            for shift in [56_u32, 48, 40, 32, 24, 16, 8, 0] {
                padded.push(u8::try_from((length >> shift) & 0xff).unwrap_or(0));
            }
            for block in padded.chunks_exact(64) {
                let mut words: ::std::vec::Vec<u32> = block
                    .chunks_exact(4)
                    .map(|four| four.iter().fold(0_u32, |word, byte| (word << 8_u32) | u32::from(*byte)))
                    .collect();
                while words.len() < 64 {
                    let back = |offset: usize| words.len().checked_sub(offset).and_then(|at| words.get(at)).copied().unwrap_or(0);
                    let (far, near) = (back(15), back(2));
                    let low = far.rotate_right(7) ^ far.rotate_right(18) ^ (far >> 3_u32);
                    let high = near.rotate_right(17) ^ near.rotate_right(19) ^ (near >> 10_u32);
                    let next = back(16).wrapping_add(low).wrapping_add(back(7)).wrapping_add(high);
                    words.push(next);
                }
                let mut working = state;
                for (round, word) in ROUNDS.iter().zip(&words) {
                    let [alpha, beta, gamma, delta, epsilon, zeta, eta, theta] = working;
                    let upper = epsilon.rotate_right(6) ^ epsilon.rotate_right(11) ^ epsilon.rotate_right(25);
                    let choice = (epsilon & zeta) ^ (!epsilon & eta);
                    let first = theta.wrapping_add(upper).wrapping_add(choice).wrapping_add(*round).wrapping_add(*word);
                    let lower = alpha.rotate_right(2) ^ alpha.rotate_right(13) ^ alpha.rotate_right(22);
                    let majority = (alpha & beta) ^ (alpha & gamma) ^ (beta & gamma);
                    let second = lower.wrapping_add(majority);
                    working = [first.wrapping_add(second), alpha, beta, gamma, delta.wrapping_add(first), epsilon, zeta, eta];
                }
                for (held, added) in state.iter_mut().zip(working) {
                    *held = held.wrapping_add(added);
                }
            }
            let hex: ::std::string::String = state.iter().map(|word| ::std::format!("{word:08x}")).collect();
            ::std::format!("sha256:{hex}")
        }
    }
}
