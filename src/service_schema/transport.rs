//! The transports a service can ask for, and the one place a name is bound to one.

mod amqp_rpc;
pub mod http_rest;
pub mod mcp;
mod ws_rpc;

use super::parse::{ServiceDef, written};
use crate::rename_rule::RenameRule;
use proc_macro2::TokenStream;
use quote::format_ident;
use syn::meta::{ParseNestedMeta, parser};
use syn::parse::{Parse, ParseStream};
use syn::spanned::Spanned as _;
use syn::token::Paren;
use syn::{Expr, ExprLit, Ident, Lit, LitStr, Token, parse::Parser as _};

const TRANSPORTS_ARGUMENT: &str = "transports";
const NON_EXHAUSTIVE_ARGUMENT: &str = "non_exhaustive";
const MCP_ARGUMENT: &str = "mcp";
const MCP_SKILLS_KEY: &str = "skills";
const MCP_GROUPS_KEY: &str = "groups";
const MCP_SKILL_SOURCE_KEY: &str = "skill_source";
const OPENAPI_ARGUMENT: &str = "openapi";
const OPENAPI_PATH_KEY: &str = "path";
const OPENAPI_TITLE_KEY: &str = "title";
const DEFAULT_OPENAPI_PATH: &str = "/openapi.json";

const UNKNOWN_ARGUMENT_MESSAGE: &str = concat!(
    "service_schema: unknown `service_schema` argument\n",
    "       the arguments are `transports`, written `transports = [\"amqp_rpc\"]`,\n",
    "       `non_exhaustive`, written bare, `openapi`, written bare or ",
    "`openapi(title = \"...\", path = \"...\")`, and `mcp`, written `mcp(skills = \"skills\")`, ",
    "`mcp(groups(lookups = \"...\"))` or `mcp(skill_source)`"
);

const UNKNOWN_OPENAPI_KEY_MESSAGE: &str = concat!(
    "service_schema: unknown `openapi` argument\n",
    "       the arguments are `title` and `path`, each written `name = \"...\"`"
);

const UNKNOWN_MCP_KEY_MESSAGE: &str = concat!(
    "service_schema: unknown `mcp` argument\n",
    "       the arguments are `skills`, written `skills = \"skills\"`: a folder, relative to the ",
    "crate's `Cargo.toml`, with one directory for each skill, and `groups`, written ",
    "`groups(lookups = \"Finds a document by its identifier.\")`: the groups of tools the service declares, ",
    "and `skill_source`, written bare: the application lists and serves skills while the server runs"
);

const SKILL_SOURCE_SHAPE_MESSAGE: &str = concat!(
    "service_schema: `skill_source` in `mcp(...)` is written bare, once\n",
    "       write `mcp(skill_source)`: the application lists and serves the skills"
);

const OPENAPI_PATH_SHAPE_MESSAGE: &str =
    "service_schema: `openapi(path = \"...\")` is a route, so it starts with `/`";

const WRITTEN_SHAPE_MESSAGE: &str = concat!(
    "service_schema: `transports` takes a bracketed list of transport names\n",
    "       write `transports = [\"amqp_rpc\"]`, or `transports = []` for none"
);

const NON_EXHAUSTIVE_SHAPE_MESSAGE: &str = concat!(
    "service_schema: `non_exhaustive` is a bare flag and takes no value\n",
    "       write `non_exhaustive`, and leave it out for the exhaustive generated types"
);

const OPENAPI_SHAPE_MESSAGE: &str = concat!(
    "service_schema: `openapi` takes no value\n",
    "       write `openapi`, or `openapi(title = \"...\", path = \"...\")`"
);

/// Everything `#[service_schema(...)]`'s own arguments say, read once by [`parse_arguments`].
#[derive(Debug, Default, Eq, PartialEq)]
pub struct ServiceArguments {
    /// `mcp(groups(...))`: the groups of tools the service declares, in the order written.
    pub groups: Vec<GroupArgument>,
    /// The `groups` key as written, which a refusal of the groups is spanned on.
    pub groups_key: Option<Ident>,
    /// Whether the generated types carry `#[non_exhaustive]`.
    pub non_exhaustive: bool,
    /// `Some` where the service asked for `openapi`.
    pub openapi: Option<OpenApiArguments>,
    /// `mcp(skill_source)`: the key as written, where the application lists and serves skills
    /// while the server runs.
    pub skill_source: Option<Ident>,
    /// `mcp(skills = "...")`: the folder of skills the server ships, as written.
    pub skills: Option<LitStr>,
    /// The transports asked for, in the order written. Nothing sorts or dedupes it.
    pub transports: Vec<Transport>,
}

/// One group `mcp(groups(...))` declares.
#[derive(Debug, Eq, PartialEq)]
pub struct GroupArgument {
    /// The text after `=`, where the group has one.
    pub description: Option<LitStr>,
    /// The group as written.
    pub name: Ident,
}

impl Parse for GroupArgument {
    fn parse(input: ParseStream<'_>) -> syn::Result<Self> {
        let name: Ident = input.parse()?;
        let description = if input.peek(Token![=]) {
            input.parse::<Token![=]>()?;
            Some(input.parse::<LitStr>()?)
        } else {
            None
        };
        Ok(Self { description, name })
    }
}

/// What `openapi` or `openapi(...)` asked for.
#[derive(Debug, Eq, PartialEq)]
pub struct OpenApiArguments {
    /// `openapi` as written, which a refusal of the argument as a whole is spanned on.
    pub keyword: Ident,
    /// The path the dispatchers answer the document at, kept as written so a refusal of it is
    /// spanned on the literal.
    pub path: Option<LitStr>,
    /// `info.title`, and the service's name where none is written.
    pub title: Option<String>,
}

impl OpenApiArguments {
    /// The path the document is answered at: the `path` written, or `/openapi.json`.
    pub fn served_at(&self) -> String {
        self.path
            .as_ref()
            .map_or_else(|| DEFAULT_OPENAPI_PATH.to_owned(), LitStr::value)
    }
}

/// One transport a service asks for by name.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Transport {
    AmqpRpc,
    HttpRest,
    Mcp,
    WsRpc,
}

impl Transport {
    /// Every transport this version knows, in the order a refusal lists them.
    pub const KNOWN: &'static [Self] = &[Self::AmqpRpc, Self::HttpRest, Self::Mcp, Self::WsRpc];

    fn from_name(written: &str) -> Option<Self> {
        Self::KNOWN
            .iter()
            .copied()
            .find(|known| known.name() == written)
    }

    /// The name a service writes for it.
    pub const fn name(self) -> &'static str {
        match self {
            Self::AmqpRpc => "amqp_rpc",
            Self::HttpRest => "http_rest",
            Self::Mcp => "mcp",
            Self::WsRpc => "ws_rpc",
        }
    }
}

/// The name a transport's client macro publishes under: `{service}_{transport}_client`.
pub fn client_macro_ident(service: &ServiceDef, transport: Transport) -> Ident {
    macro_ident(service, transport, "client")
}

/// The name a transport's dispatcher macro publishes under: `{service}_{transport}_dispatcher`.
pub fn dispatcher_macro_ident(service: &ServiceDef, transport: Transport) -> Ident {
    macro_ident(service, transport, "dispatcher")
}

/// The name a transport's server macro publishes under: `{service}_{transport}_server`.
pub fn server_macro_ident(service: &ServiceDef, transport: Transport) -> Ident {
    macro_ident(service, transport, "server")
}

/// Either half's macro name, spelled in one place so the two cannot drift apart.
///
/// `#[macro_export]` places each at the declaring crate's root whatever module it was written in,
/// so the service name is what keeps two services in one crate from claiming one name.
fn macro_ident(service: &ServiceDef, transport: Transport, half: &str) -> Ident {
    format_ident!(
        "{}_{}_{}",
        RenameRule::SnakeCase.apply_to_variant(&service.ident.to_string()),
        transport.name(),
        half,
        span = service.ident.span()
    )
}

/// What every transport the service asked for contributes, in the registry's own order.
///
/// Each contributes at most once however many times it was named: what it publishes is
/// `#[macro_export]`ed, and one name at a crate root can be defined once.
pub fn emit(
    service: &ServiceDef,
    asked: &[Transport],
    openapi: Option<&OpenApiArguments>,
    non_exhaustive: bool,
) -> TokenStream {
    Transport::KNOWN
        .iter()
        .filter(|known| asked.contains(known))
        .map(|known| match *known {
            Transport::AmqpRpc => amqp_rpc::emit(service, *known, non_exhaustive),
            Transport::HttpRest => http_rest::emit(service, *known, openapi, non_exhaustive),
            Transport::Mcp => mcp::emit(service, *known),
            Transport::WsRpc => ws_rpc::emit(service, *known, non_exhaustive),
        })
        .collect()
}

/// Reads `#[service_schema(...)]`'s own arguments into a [`ServiceArguments`], in the order they
/// were written. Argument order is free — `non_exhaustive, transports = [...]` and the reverse
/// read the same.
///
/// A bare `#[service_schema]` and an empty `#[service_schema()]` ask for nothing, and so does
/// `transports = []` — the same list, said out loud. Anything else the attribute carries is
/// refused rather than dropped, so a service cannot ask for a transport this version does not have
/// and be handed silence.
///
/// # An unknown name is refused, under the name itself
///
/// The service below asks for a transport that does not exist:
///
/// ```rust,compile_fail
/// use tixschema::service_schema;
///
/// #[derive(serde::Deserialize, serde::Serialize)]
/// pub struct BalanceResponse;
///
/// #[derive(serde::Deserialize, serde::Serialize)]
/// pub enum BalanceError {
///     DbError,
/// }
///
/// #[service_schema(transports = ["grpc"])]
/// pub trait BillingService<Ctx> {
///     async fn sweep(&self, ctx: &Ctx) -> Result<BalanceResponse, BalanceError>;
/// }
///
/// fn main() {}
/// ```
///
/// A `compile_fail` doctest asserts only that *something* was refused, so the file above was
/// compiled standalone and the diagnostic read off that run, verbatim. It was the only error the
/// file earned, and the caret sits under the name rather than under the attribute:
///
/// ```text
/// error: service_schema: `grpc` is not a transport this version knows
///               known transports: `amqp_rpc`, `http_rest`, `mcp`, `ws_rpc`
///   --> tests/zz_probe.rs:11:32
///    |
/// 11 | #[service_schema(transports = ["grpc"])]
///    |                                ^^^^^^
///
/// error: could not compile `tixschema` (test "zz_probe") due to 1 previous error
/// ```
///
/// # A list written without brackets is refused, and so is an argument that is not `transports`
///
/// The same service with the brackets left off earns a sentence naming the shape that was
/// expected:
///
/// ```rust,compile_fail
/// use tixschema::service_schema;
///
/// #[derive(serde::Deserialize, serde::Serialize)]
/// pub struct BalanceResponse;
///
/// #[derive(serde::Deserialize, serde::Serialize)]
/// pub enum BalanceError {
///     DbError,
/// }
///
/// #[service_schema(transports = "amqp_rpc")]
/// pub trait BillingService<Ctx> {
///     async fn sweep(&self, ctx: &Ctx) -> Result<BalanceResponse, BalanceError>;
/// }
///
/// fn main() {}
/// ```
///
/// ```text
/// error: service_schema: `transports` takes a bracketed list of transport names
///               write `transports = ["amqp_rpc"]`, or `transports = []` for none
///   --> tests/zz_probe.rs:11:31
///    |
/// 11 | #[service_schema(transports = "amqp_rpc")]
///    |                               ^^^^^^^^^^
///
/// error: could not compile `tixschema` (test "zz_probe") due to 1 previous error
/// ```
///
/// And the singular spelling is a name the attribute does not take, rather than a second way of
/// saying the same thing:
///
/// ```rust,compile_fail
/// use tixschema::service_schema;
///
/// #[derive(serde::Deserialize, serde::Serialize)]
/// pub struct BalanceResponse;
///
/// #[derive(serde::Deserialize, serde::Serialize)]
/// pub enum BalanceError {
///     DbError,
/// }
///
/// #[service_schema(transport = ["amqp_rpc"])]
/// pub trait BillingService<Ctx> {
///     async fn sweep(&self, ctx: &Ctx) -> Result<BalanceResponse, BalanceError>;
/// }
///
/// fn main() {}
/// ```
///
/// ```text
/// error: service_schema: unknown `service_schema` argument
///               the arguments are `transports`, written `transports = ["amqp_rpc"]`,
///               `non_exhaustive`, written bare, `openapi`, written bare or `openapi(title = "...", path = "...")`, and `mcp`, written `mcp(skills = "skills")`, `mcp(groups(lookups = "..."))` or `mcp(skill_source)`
///   --> tests/zz_probe.rs:11:18
///    |
/// 11 | #[service_schema(transport = ["amqp_rpc"])]
///    |                  ^^^^^^^^^
///
/// error: could not compile `tixschema` (test "zz_probe") due to 1 previous error
/// ```
///
/// Each of the three is the service below with exactly one thing changed — the name, the
/// brackets, the argument — so the refusal can only be what was changed. This one asks for the
/// transport this version does know, and compiles:
///
/// ```rust
/// use tixschema::service_schema;
///
/// #[derive(serde::Deserialize, serde::Serialize)]
/// pub struct BalanceResponse;
///
/// #[derive(serde::Deserialize, serde::Serialize)]
/// pub enum BalanceError {
///     DbError,
/// }
///
/// #[service_schema(transports = ["amqp_rpc"])]
/// pub trait BillingService<Ctx> {
///     async fn sweep(&self, ctx: &Ctx) -> Result<BalanceResponse, BalanceError>;
/// }
///
/// fn main() {}
/// ```
///
/// # `non_exhaustive` is a bare flag, and takes no value
///
/// It reads as the attribute it produces, so `= true` is refused rather than read as a second way
/// of asking for the default:
///
/// ```rust,compile_fail
/// use tixschema::service_schema;
///
/// #[derive(serde::Deserialize, serde::Serialize)]
/// pub struct BalanceResponse;
///
/// #[derive(serde::Deserialize, serde::Serialize)]
/// pub enum BalanceError {
///     DbError,
/// }
///
/// #[service_schema(non_exhaustive = true)]
/// pub trait BillingService<Ctx> {
///     async fn sweep(&self, ctx: &Ctx) -> Result<BalanceResponse, BalanceError>;
/// }
///
/// fn main() {}
/// ```
///
/// ```text
/// error: service_schema: `non_exhaustive` is a bare flag and takes no value
///               write `non_exhaustive`, and leave it out for the exhaustive generated types
///   --> tests/zz_probe.rs:11:18
///    |
/// 11 | #[service_schema(non_exhaustive = true)]
///    |                  ^^^^^^^^^^^^^^
///
/// error: could not compile `tixschema` (test "zz_probe") due to 1 previous error
/// ```
pub fn parse_arguments(args: TokenStream) -> Result<ServiceArguments, syn::Error> {
    let mut read = ServiceArguments::default();
    let reader = parser(|meta| {
        if meta.path.is_ident(NON_EXHAUSTIVE_ARGUMENT) {
            if meta.input.peek(syn::Token![=]) {
                return Err(meta.error(NON_EXHAUSTIVE_SHAPE_MESSAGE));
            }
            read.non_exhaustive = true;
            return Ok(());
        }
        if meta.path.is_ident(MCP_ARGUMENT) {
            meta.parse_nested_meta(|nested| {
                if nested.path.is_ident(MCP_SKILLS_KEY) {
                    let folder = nested.value()?.parse::<LitStr>()?;
                    if read.skills.replace(folder).is_some() {
                        return Err(nested.error(UNKNOWN_MCP_KEY_MESSAGE));
                    }
                    return Ok(());
                }
                if nested.path.is_ident(MCP_GROUPS_KEY) {
                    return read_groups_argument(&nested, &mut read);
                }
                if nested.path.is_ident(MCP_SKILL_SOURCE_KEY) {
                    let bare = !nested.input.peek(syn::Token![=]) && !nested.input.peek(Paren);
                    let key = nested.path.get_ident().cloned();
                    if !bare || read.skill_source.is_some() {
                        return Err(nested.error(SKILL_SOURCE_SHAPE_MESSAGE));
                    }
                    read.skill_source = key;
                    return Ok(());
                }
                Err(nested.error(UNKNOWN_MCP_KEY_MESSAGE))
            })?;
            return Ok(());
        }
        if meta.path.is_ident(OPENAPI_ARGUMENT) {
            if meta.input.peek(syn::Token![=]) {
                return Err(meta.error(OPENAPI_SHAPE_MESSAGE));
            }
            let keyword = meta.path.require_ident()?.clone();
            let asked = read.openapi.get_or_insert(OpenApiArguments {
                keyword,
                path: None,
                title: None,
            });
            if meta.input.peek(Paren) {
                meta.parse_nested_meta(|nested| openapi_key(&nested, asked))?;
            }
            return Ok(());
        }
        if !meta.path.is_ident(TRANSPORTS_ARGUMENT) {
            return Err(meta.error(UNKNOWN_ARGUMENT_MESSAGE));
        }
        let written = meta.value()?.parse::<Expr>()?;
        let Expr::Array(listed) = written else {
            return Err(syn::Error::new(written.span(), WRITTEN_SHAPE_MESSAGE));
        };
        for element in &listed.elems {
            read.transports.push(transport_written(element)?);
        }
        Ok(())
    });
    reader.parse2(args)?;
    Ok(read)
}

/// Reads `mcp(groups(...))`: a parenthesized list, each entry an identifier alone or followed by
/// `= "<description>"`, and each group named once.
fn read_groups_argument(
    nested: &ParseNestedMeta<'_>,
    read: &mut ServiceArguments,
) -> Result<(), syn::Error> {
    let keyword = nested.path.span();
    if !read.groups.is_empty() {
        return Err(syn::Error::new(
            keyword,
            groups_message("`groups` is written twice"),
        ));
    }
    if !nested.input.peek(Paren) {
        return Err(syn::Error::new(
            keyword,
            groups_message("it holds no group"),
        ));
    }
    let content;
    syn::parenthesized!(content in nested.input);
    let entries = content.parse_terminated(<GroupArgument as Parse>::parse, Token![,])?;
    if entries.is_empty() {
        return Err(syn::Error::new(
            keyword,
            groups_message("it holds no group"),
        ));
    }
    for (position, entry) in entries.iter().enumerate() {
        let name = written(&entry.name);
        if let Some(description) = &entry.description
            && description.value().is_empty()
        {
            return Err(syn::Error::new(
                description.span(),
                groups_message(&format!(
                    "`{name}` has an empty description; write the text, or leave `= \"\"` out"
                )),
            ));
        }
        if entries
            .iter()
            .take(position)
            .any(|earlier| written(&earlier.name) == name)
        {
            return Err(syn::Error::new(
                entry.name.span(),
                groups_message(&format!("`{name}` is written twice")),
            ));
        }
    }
    read.groups = entries.into_iter().collect();
    read.groups_key = nested.path.get_ident().cloned();
    Ok(())
}

fn groups_message(problem: &str) -> String {
    format!(
        "service_schema: `mcp(groups(...))` names each group once, as `lookups` or \
         `lookups = \"<what the group holds>\"`\n       {problem}"
    )
}

/// One `title = "..."` or `path = "..."` inside `openapi(...)`, each read at most once.
fn openapi_key(
    nested: &ParseNestedMeta<'_>,
    asked: &mut OpenApiArguments,
) -> Result<(), syn::Error> {
    if nested.path.is_ident(OPENAPI_TITLE_KEY) {
        let written = nested.value()?.parse::<LitStr>()?;
        if asked.title.replace(written.value()).is_some() {
            return Err(syn::Error::new(
                nested.path.span(),
                repeated_openapi_key_message(OPENAPI_TITLE_KEY),
            ));
        }
        return Ok(());
    }
    if !nested.path.is_ident(OPENAPI_PATH_KEY) {
        return Err(nested.error(UNKNOWN_OPENAPI_KEY_MESSAGE));
    }
    let written = nested.value()?.parse::<LitStr>()?;
    if !written.value().starts_with('/') {
        return Err(syn::Error::new(written.span(), OPENAPI_PATH_SHAPE_MESSAGE));
    }
    if asked.path.replace(written).is_some() {
        return Err(syn::Error::new(
            nested.path.span(),
            repeated_openapi_key_message(OPENAPI_PATH_KEY),
        ));
    }
    Ok(())
}

fn repeated_openapi_key_message(key: &str) -> String {
    format!(
        "service_schema: `{key}` is written twice in `openapi(...)`\n       \
         write it once"
    )
}

/// One element of the written list, which is a string naming a transport this version has.
fn transport_written(element: &Expr) -> Result<Transport, syn::Error> {
    let Expr::Lit(ExprLit {
        lit: Lit::Str(named),
        attrs: _attrs,
    }) = element
    else {
        return Err(syn::Error::new(element.span(), WRITTEN_SHAPE_MESSAGE));
    };
    let written = named.value();
    Transport::from_name(&written)
        .ok_or_else(|| syn::Error::new(named.span(), unknown_transport_message(&written)))
}

fn unknown_transport_message(written: &str) -> String {
    let known = Transport::KNOWN
        .iter()
        .map(|transport| format!("`{}`", transport.name()))
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        "service_schema: `{written}` is not a transport this version knows\n       \
         known transports: {known}"
    )
}

#[cfg(test)]
mod tests;
