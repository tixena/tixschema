//! The shape a `#[service_schema]` trait is read into, and the only place it is read.

use super::skills::SkillsFolder;
use crate::model_schema::ranges::{any_json_bare, any_json_check, any_json_named};
use crate::model_schema::{UndescribableStd, undescribable_std_message};
use crate::rename_rule::RenameRule;
use crate::utils::{
    WireScalarKind, is_declared_ident, is_recorded_unit_struct_type, is_recorded_untagged_enum,
    is_wire_scalar_type, rustdoc_text, wire_scalar_kind,
};
use core::mem;
use proc_macro2::{TokenStream, TokenTree};
use quote::{ToTokens as _, format_ident};
use std::collections::{HashMap, HashSet};
use syn::ext::IdentExt as _;
use syn::meta::ParseNestedMeta;
use syn::parse::Parse;
use syn::punctuated::Punctuated;
use syn::spanned::Spanned as _;
use syn::{
    Attribute, Expr, ExprLit, FnArg, GenericArgument, GenericParam, Ident, ItemTrait, Lit, LitInt,
    LitStr, Pat, PathArguments, ReturnType, Token, TraitItem, TraitItemFn, Type,
};

/// The per-operation directive, read and then stripped before the trait is emitted.
pub const OPERATION_DIRECTIVE: &str = "service_schema_op";

const UNKNOWN_DIRECTIVE_MESSAGE: &str = concat!(
    "service_schema: unknown `service_schema_op` directive\n",
    "       the directives are `message = \"<wire name>\"`, `one_way`, `http(...)` and `mcp(...)`"
);

const UNKNOWN_HTTP_ARGUMENT_MESSAGE: &str = concat!(
    "service_schema: unknown `http` argument\n",
    "       the arguments are `method`, `path`, `ok_status`, `error_status`, `header_in`, \
     `header_out`, `error_header_out`, `part` and `body`"
);

const BYTES_BODY_SUCCESS_SHAPE_MESSAGE: &str = concat!(
    "service_schema: `body = \"bytes\"` requires a success type of `(Vec<u8>, String)`, plus one \
     more element per declared `header_out` entry\n",
    "       answer `Result<(Vec<u8>, String, ...), Error>` - the bytes, their content type, then \
     each declared header's own value, in declaration order"
);

const STREAM_BODY_SUCCESS_SHAPE_MESSAGE: &str = concat!(
    "service_schema: `body = \"stream\"` requires a success type naming `StreamedAnswer`, plus \
     one more element per declared `header_out` entry\n",
    "       answer `Result<StreamedAnswer, Error>` - the module `#[service_schema]` generates \
     beside this trait publishes that type; reach it with a `use`, or write the module-qualified \
     path directly; declaring `header_out` entries wraps it in a tuple with one more element per \
     entry, in declaration order"
);

const MISSING_HTTP_METHOD_MESSAGE: &str = concat!(
    "service_schema: `http(...)` declares no `method`\n",
    "       write `method = \"GET\"` (or `\"POST\"`, `\"PUT\"`, `\"DELETE\"`, `\"PATCH\"`)"
);

const MISSING_HTTP_PATH_MESSAGE: &str = concat!(
    "service_schema: `http(...)` declares no `path`\n",
    "       write `path = \"/resource/{field}\"`"
);

const HTTP_ERROR_STATUS_SHAPE_MESSAGE: &str = concat!(
    "service_schema: `error_status` entries are `Variant = code`\n",
    "       write `error_status(NotFound = 404, ...)`"
);

/// What a template is called in a refusal, and what ends it.
const HTTP_PATH: (&str, &str) = ("`http(...)`'s path", "path");
const RESOURCE_URI: (&str, &str) = ("`mcp(resource = ...)`'s URI", "URI");

/// The status a declared error answers at when its operation named no `http(...)` group at all, and
/// so declared no `error_status` table to read a code from.
pub const DEFAULT_BINDING_ERROR_STATUS: u16 = 422;

/// The words a declared message publishes a member's form in, beside its key.
pub const BIGINT_FORM: &str = "bigint";
pub const BOOLEAN_FORM: &str = "boolean";
pub const NUMBER_FORM: &str = "number";
pub const TEXT_FORM: &str = "text";
/// Written ahead of the form of a list's item: the text is split on `,`.
pub const LIST_FORM: &str = "list of ";

/// What every client answers, before sending, for a list whose item holds the comma a path divides
/// its items with.
pub const PATH_ITEM_HOLDS_A_COMMA: &str =
    "a list item holds a comma, which a path would read as two items";

/// One service, read once.
#[derive(Clone)]
pub struct ServiceDef {
    /// The trait's type parameter, which every operation takes and no message carries.
    pub context_param: Ident,
    /// The trait's rustdoc, a line to a `///` line with the one space after it removed, or `None`
    /// where it has none.
    pub doc: Option<String>,
    /// Every message the macro declares for this service, in declaration order: one per operation
    /// that named none.
    pub generated_messages: Vec<GeneratedMessage>,
    /// The groups `mcp(groups(...))` declares, in the order written.
    pub groups: Vec<McpGroup>,
    /// The trait as declared: `BillingService`.
    pub ident: Ident,
    pub operations: Vec<OperationDef>,
    /// `mcp(skill_source)`: the application lists and serves skills while the server runs.
    pub skill_source: bool,
    /// The folder `mcp(skills = "...")` names, read at expansion.
    pub skills: Option<SkillsFolder>,
}

/// One group of tools a service declares.
#[derive(Clone)]
pub struct McpGroup {
    /// The text `mcp_list_groups` answers for the group, where this service writes it.
    pub description: Option<String>,
    /// The group's name, with a raw identifier's `r#` dropped by `parse::written`.
    pub name: String,
}

impl ServiceDef {
    /// The service as `ws_rpc` and a transport-agnostic client or dispatcher see it: every
    /// operation [`OperationDef::carried_by_http_alone`] answers for left out.
    #[cfg(any(
        all(feature = "typescript", feature = "zod"),
        feature = "dart",
        feature = "kotlin",
        feature = "swift"
    ))]
    pub fn enveloped(&self) -> Self {
        let mut enveloped = self.clone();
        enveloped
            .operations
            .retain(|operation| operation.carried_by_http_alone().is_none());
        enveloped
    }

    /// The service with the page its listing answers named after the service, as every other
    /// generated name of a service is: the Rust module keeps `McpResourcePage`, a program that
    /// holds several services keeps one `{Service}McpResourcePage` for each.
    pub fn with_page_named(&self) -> Self {
        let mut named = self.clone();
        let page = format_ident!("{}McpResourcePage", self.ident);
        for operation in named
            .operations
            .iter_mut()
            .filter(|operation| operation.mcp.list_resources)
        {
            if let OperationOutcome::Reply { error, success } = &operation.outcome
                && matches!(
                    &**success,
                    Type::Path(path) if path.qself.is_none()
                        && path.path.segments.last().is_some_and(|last| last.ident == "McpResourcePage")
                )
            {
                operation.outcome = OperationOutcome::Reply {
                    error: error.clone(),
                    success: Box::new(syn::parse_quote!(#page)),
                };
            }
        }
        named
    }
}

/// What of an operation only `http_rest` carries: no envelope `ws_rpc` and `amqp_rpc` answer
/// with holds it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HttpAlone {
    /// A `part(...)` file part of a `body = "multipart"` operation.
    FilePart,
    /// A `body = "stream"` reply.
    Stream,
}

/// One message the macro declares, for an operation that named none. Everything the type needs to
/// be written and to be registered, so neither reader re-reads the operation it came from.
#[derive(Clone)]
pub struct GeneratedMessage {
    /// The operation it was declared for: `void_invoice`. Its rustdoc names it.
    pub declared_for: Ident,
    /// One field per argument, in declaration order, or none at all where the operation takes
    /// nothing after the context.
    pub fields: Vec<(Ident, Type)>,
    /// The type declared: `VoidInvoiceRequest`.
    pub ident: Ident,
}

/// One operation: a name in three spellings, a message in, and either a reply or nothing.
#[derive(Clone)]
pub struct OperationDef {
    /// The method's rustdoc, read as [`ServiceDef::doc`] is.
    pub doc: Option<String>,
    /// What `http(...)` declared, or `None` for an operation that named no group.
    pub http: Option<HttpBinding>,
    /// The trait method as declared: `get_open_balance`.
    pub ident: Ident,
    pub inputs: OperationInputs,
    /// What `mcp(...)` said, with every key unset for an operation that wrote no group.
    pub mcp: McpDirective,
    pub outcome: OperationOutcome,
    /// How a TypeScript caller spells it: `getOpenBalance`.
    pub ts_name: String,
    /// What the wire carries: `get-open-balance`, or the `message = "..."` override.
    pub wire_name: String,
}

impl OperationDef {
    /// What of this operation only `http_rest` carries, or `None` where every transport carries
    /// all of it.
    pub fn carried_by_http_alone(&self) -> Option<HttpAlone> {
        let binding = self.http.as_ref()?;
        match binding.body_kind {
            BodyKind::Stream => Some(HttpAlone::Stream),
            BodyKind::Multipart if !binding.multipart_parts.is_empty() => Some(HttpAlone::FilePart),
            BodyKind::Bytes | BodyKind::Json | BodyKind::Multipart => None,
        }
    }

    /// What the message declared for this operation is called: `void_invoice` becomes
    /// `VoidInvoiceRequest`. Nothing for the operation whose one argument already is the
    /// message, since none is declared for it.
    pub fn generated_message_ident(&self) -> Option<Ident> {
        match self.inputs {
            OperationInputs::Named(_) => None,
            OperationInputs::Empty | OperationInputs::Generated(_) => Some(format_ident!(
                "{}Request",
                RenameRule::PascalCase.apply_to_field(&written(&self.ident)),
                span = self.ident.span()
            )),
        }
    }

    /// Whether the operation is a prompt.
    pub const fn is_mcp_prompt(&self) -> bool {
        self.mcp.prompt.is_some()
    }

    /// Whether the operation is a tool: one that no `mcp(resource = ...)`, `mcp(list_resources)`,
    /// `mcp(prompt)`, `mcp(completes(...))` or `mcp(skill = ...)` made something else.
    pub const fn is_mcp_tool(&self) -> bool {
        self.mcp.resource.is_none()
            && !self.mcp.list_resources
            && self.mcp.prompt.is_none()
            && self.mcp.completes.is_none()
            && self.mcp.skill.is_none()
    }

    /// The name of the operation's tool: the `mcp(name = "...")` written, or the wire name.
    pub fn mcp_tool_name(&self) -> &str {
        self.mcp.name.as_deref().unwrap_or(&self.wire_name)
    }

    /// The title of the operation's tool: the `mcp(title = "...")` written, or the method's name
    /// in Title Case, so `get_version` becomes `Get Version`.
    pub fn mcp_tool_title(&self) -> String {
        self.mcp.title.clone().unwrap_or_else(|| {
            written(&self.ident)
                .split('_')
                .filter(|word| !word.is_empty())
                .map(|word| {
                    let mut letters = word.chars();
                    letters.next().map_or_else(String::new, |first| {
                        first.to_uppercase().chain(letters).collect()
                    })
                })
                .collect::<Vec<_>>()
                .join(" ")
        })
    }
}

/// How the incoming message was declared. Which one it is decides who declares the message, never
/// whether there is one — every operation receives exactly one.
#[derive(Clone)]
pub enum OperationInputs {
    /// No arguments after the context. An empty message is declared for it, so an operation that
    /// later gains a field does not change from carrying no payload to carrying one.
    Empty,
    /// More than one argument after the context, in declaration order. The message is declared
    /// from the list and each argument's name becomes a field on it.
    Generated(Vec<(Ident, Type)>),
    /// Exactly one argument after the context.
    Named(Box<Type>),
}

/// What the operation answers with.
#[derive(Clone)]
pub enum OperationOutcome {
    /// Marked `#[service_schema_op(one_way)]`: no reply, and therefore no error arm either. An
    /// operation that has to report failure is a request-and-reply operation declared wrong.
    OneWay,
    /// The two arms of the declared `Result<Success, Error>`, separately rendered on every
    /// surface. Boxed for the same reason [`OperationInputs::Named`] is.
    Reply {
        error: Box<Type>,
        success: Box<Type>,
    },
}

/// What `http(...)` declared on one operation, checked against its signature and its outcome.
///
/// An operation that named no group carries `None` on [`OperationDef::http`] instead of one of
/// these — the default (`POST /{wire-name}`, status 200, the whole message as the body) needs
/// nothing checked against the signature, so a transport computes it on its own rather than
/// reading it off a materialized value here.
#[derive(Clone, Debug)]
pub struct HttpBinding {
    /// How the body is carried: `Json` (the default), `Bytes` (`body = "bytes"`) or `Stream`
    /// (`body = "stream"`), each checked against the signature by [`build_http_binding`].
    pub body_kind: BodyKind,
    /// One entry per bare `error_header_out("name")`, in declaration order: the twin of
    /// [`HttpBinding::header_out`] on the error side.
    pub error_header_out: Vec<String>,
    /// One entry per declared `error_status(Variant = code)`, in declaration order.
    pub error_status: Vec<(Ident, u16)>,
    /// One entry per `header_in("name" = parameter)`, naming the request header and the
    /// operation's own argument it fills.
    pub header_in: Vec<HeaderIn>,
    /// One entry per bare `header_out("name")`, in declaration order.
    pub header_out: Vec<String>,
    /// The method the operation answers to.
    pub method: HttpMethod,
    /// One entry per `part("name" = parameter)`, naming a `body = "multipart"` operation's own file
    /// part and the operation's own argument it fills.
    pub multipart_parts: Vec<MultipartPart>,
    /// The status a success answers with: the declared `ok_status`, or 204 for a no-payload
    /// operation and 200 for every other one where the author wrote neither.
    pub ok_status: u16,
    /// The path template, walked left to right: a literal segment as written, or a `{field}`
    /// placeholder naming a field the path binds.
    pub path: Vec<PathSegment>,
}

/// The five methods `http(...)` answers to.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HttpMethod {
    Delete,
    Get,
    Patch,
    Post,
    Put,
}

impl HttpMethod {
    /// Whether this method carries a JSON body. `GET` and `DELETE` do not, so a field the path
    /// leaves unbound has nowhere left to go — [`build_http_binding`] refuses it rather than
    /// silently dropping it.
    ///
    /// `pub(crate)`: the `http_rest` transport reads the same fact to decide whether a field
    /// belongs in the body or the query string, on the wire rather than in this parser.
    pub(crate) const fn carries_a_body(self) -> bool {
        matches!(self, Self::Patch | Self::Post | Self::Put)
    }

    fn from_name(written: &str) -> Option<Self> {
        match written {
            "DELETE" => Some(Self::Delete),
            "GET" => Some(Self::Get),
            "PATCH" => Some(Self::Patch),
            "POST" => Some(Self::Post),
            "PUT" => Some(Self::Put),
            _ => None,
        }
    }

    /// The name an operation writes for it, for a refusal to quote back.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Delete => "DELETE",
            Self::Get => "GET",
            Self::Patch => "PATCH",
            Self::Post => "POST",
            Self::Put => "PUT",
        }
    }
}

/// One segment of an `http(...)` path template.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PathSegment {
    /// Written exactly as it appears in the template, slashes included.
    Literal(String),
    /// A `{field}` placeholder, holding the name between the braces.
    Placeholder(String),
}

/// One `header_in("name" = parameter)` binding.
#[derive(Clone, Debug)]
pub struct HeaderIn {
    /// The header name, as written.
    pub name: String,
    /// The operation's own argument it fills, keeping the argument's real span.
    pub parameter: Ident,
    /// The argument's declared type, which a transport carrying the header over its own channel
    /// types its extra parameter with.
    pub ty: Type,
}

/// One `part("name" = parameter)` binding — a `body = "multipart"` operation's own file part,
/// claimed out of the message's own fields exactly as [`HeaderIn`] claims a header-bound one. A
/// scalar field carries no binding of its own: it is read straight off the same-named part, the
/// same way a bodyless method's field is read off the query string.
#[derive(Clone, Debug)]
pub struct MultipartPart {
    /// The part name, as written.
    pub name: String,
    /// The operation's own argument it fills, keeping the argument's real span.
    pub parameter: Ident,
    /// The argument's declared type, read off the same signature `parameter` names.
    pub ty: Type,
}

/// How `http(...)` carries the body. `Json` is the default; `Bytes` answers raw bytes under a
/// declared content type; `Stream` answers a pulled body source, full or a `206` range slice;
/// `Multipart` reads the request as named parts, and says nothing about the response.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BodyKind {
    Bytes,
    Json,
    Multipart,
    Stream,
}

impl BodyKind {
    fn from_name(written: &str) -> Option<Self> {
        match written {
            "bytes" => Some(Self::Bytes),
            "json" => Some(Self::Json),
            "multipart" => Some(Self::Multipart),
            "stream" => Some(Self::Stream),
            _ => None,
        }
    }
}

/// The three shapes a query, path or header value coerces to. Anything this crate does not
/// recognise coerces as [`Text`](ScalarKind::Text) — a custom type, a `chrono` type, a plain
/// `String` — since a JSON string is what every one of those already reads from serde.
#[derive(Clone, Copy)]
pub enum ScalarKind {
    Bool,
    Number,
    Text,
}

/// What `http(...)` resolves to for one operation, whether it was written or defaulted. Every
/// renderer over HTTP — the Rust dispatcher, the Rust client, the TypeScript client — reads this
/// rather than [`OperationDef::http`] itself, so the default case is computed in exactly one
/// place.
pub struct HttpShape {
    pub body_kind: BodyKind,
    pub error_header_out: Vec<String>,
    pub error_status: Vec<(Ident, u16)>,
    pub header_in: Vec<HeaderIn>,
    pub header_out: Vec<String>,
    pub method: HttpMethod,
    pub multipart_parts: Vec<MultipartPart>,
    pub ok_status: u16,
    pub path: Vec<PathSegment>,
}

impl HttpShape {
    /// Whether a request at `path` reaches this template, matched the way the `http_rest`
    /// dispatcher's `match_path` matches it: literals compared as written, each placeholder taking
    /// one non-empty run of text up to the next `/`.
    pub fn answers_path(&self, path: &str) -> bool {
        let mut rest = path;
        for segment in &self.path {
            match segment {
                PathSegment::Literal(text) => match rest.strip_prefix(text.as_str()) {
                    Some(remainder) => rest = remainder,
                    None => return false,
                },
                PathSegment::Placeholder(_) => {
                    let end = rest.find('/').unwrap_or(rest.len());
                    if end == 0 {
                        return false;
                    }
                    rest = &rest[end..];
                }
            }
        }
        rest.is_empty()
    }

    pub fn of(operation: &OperationDef) -> Self {
        operation.http.as_ref().map_or_else(
            || Self {
                body_kind: BodyKind::Json,
                error_header_out: Vec::new(),
                error_status: Vec::new(),
                header_in: Vec::new(),
                header_out: Vec::new(),
                method: HttpMethod::Post,
                multipart_parts: Vec::new(),
                ok_status: default_ok_status(&operation.outcome),
                path: vec![PathSegment::Literal(format!("/{}", operation.wire_name))],
            },
            |binding| Self {
                body_kind: binding.body_kind,
                error_header_out: binding.error_header_out.clone(),
                error_status: binding.error_status.clone(),
                header_in: binding.header_in.clone(),
                header_out: binding.header_out.clone(),
                method: binding.method,
                multipart_parts: binding.multipart_parts.clone(),
                ok_status: binding.ok_status,
                path: binding.path.clone(),
            },
        )
    }

    /// The template written back out as `http(...)` would have declared it: `{field}` for a
    /// placeholder, the literal text otherwise.
    pub fn path_template(&self) -> String {
        self.path
            .iter()
            .map(|segment| match segment {
                PathSegment::Literal(text) => text.clone(),
                PathSegment::Placeholder(name) => format!("{{{name}}}"),
            })
            .collect()
    }

    /// Every placeholder's name, in the template's own order.
    pub fn placeholder_names(&self) -> Vec<String> {
        self.path
            .iter()
            .filter_map(|segment| match segment {
                PathSegment::Placeholder(name) => Some(name.clone()),
                PathSegment::Literal(_) => None,
            })
            .collect()
    }
}

/// What `mcp(...)` said of one operation. Every key is optional, and the group is read wherever it
/// is written, whatever transports the service asks for.
#[derive(Clone, Default)]
pub struct McpDirective {
    /// `cache_scope = "public" | "private"`: the `cacheScope` a resource read or listing answers.
    pub cache_scope: Option<String>,
    /// `completes(resource|prompt = "<operation>", parameter = "<argument>")`: the operation suggests
    /// values for one placeholder of a resource template, or one argument of a prompt.
    pub completes: Option<McpCompletes>,
    /// `content`: the tool answers content blocks, not a structured value. Where it was written.
    pub content: Option<proc_macro2::Span>,
    /// `destructive = <bool>`: the tool's `destructiveHint`.
    pub destructive: Option<bool>,
    /// `files = ["..."]`: the files of the skill the operation writes other than `SKILL.md`, each
    /// a path relative to the skill's root, with the span of its literal.
    pub files: Vec<(String, proc_macro2::Span)>,
    /// `group = "<name>"`: the group the tool is in, with the span of its literal.
    pub group: Option<(String, proc_macro2::Span)>,
    /// `header(<argument> = "<Header-Name>")`: each argument marked `x-mcp-header`, with the
    /// header it is mirrored into.
    pub header: Vec<(Ident, String)>,
    /// `icon = "<url>"`: the one icon the tool lists.
    pub icon: Option<String>,
    /// `idempotent`: the tool's `idempotentHint`.
    pub idempotent: bool,
    /// `interview(arm = "<Arm>", answers = <argument>)` or `interview(arm = "<Arm>", url)`: the
    /// arm of the declared error that asks the user, with a form or with a link.
    pub interview: Option<McpInterview>,
    /// `list_resources`: the operation lists the resources that change, a page at a time.
    pub list_resources: bool,
    /// `mime_type = "..."`: the MIME type of a resource whose success is text.
    pub mime_type: Option<String>,
    /// `name = "..."`: the tool's name, where the wire name is not it.
    pub name: Option<String>,
    /// `open_world = <bool>`: the tool's `openWorldHint`.
    pub open_world: Option<bool>,
    /// `prompt`: the operation is a prompt. Holds the operation's arguments, in order, once the
    /// signature is read.
    pub prompt: Option<McpPrompt>,
    /// `read_only`: the tool's `readOnlyHint`.
    pub read_only: bool,
    /// `resource = "<uri>"`: the operation is one resource, or a template where the URI holds a
    /// `{placeholder}`.
    pub resource: Option<McpResourceUri>,
    /// `scopes = ["..."]`: the scopes a caller needs to call the operation, each with the span of
    /// its literal.
    pub scopes: Vec<(String, proc_macro2::Span)>,
    /// `skill = "<name>"`: the operation writes the files of one skill at run time.
    pub skill: Option<(String, proc_macro2::Span)>,
    /// `task(get = "<operation>", cancel = "<operation>", update = "<operation>")`: the tool answers
    /// a task handle, and the operations named answer `tasks/get`, `tasks/cancel` and `tasks/update`.
    pub task: Option<McpTask>,
    /// `title = "..."`: the tool's title, where the method's name in Title Case is not it.
    pub title: Option<String>,
    /// `ttl_ms = <number>`: the `ttlMs` a resource read or listing answers.
    pub ttl_ms: Option<u64>,
}

/// What an `interview(...)` names: the arm that asks, and what it asks with.
#[derive(Clone)]
pub struct McpInterview {
    /// The argument that carries the form's answers. `None` for a link.
    pub answers: Option<Ident>,
    pub arm: Ident,
}

/// The operations a task tool names, as written, and where the group was written.
#[derive(Clone)]
pub struct McpTask {
    pub cancel: Option<String>,
    pub get: Option<String>,
    pub span: proc_macro2::Span,
    pub update: Option<String>,
}

/// What a prompt takes: the operation's own arguments, in declaration order.
#[derive(Clone, Default)]
pub struct McpPrompt {
    pub arguments: Vec<(Ident, Type)>,
}

/// Whether a `completes(...)` suggests for a resource template or for a prompt.
#[derive(Clone, Copy, Eq, PartialEq)]
pub enum McpCompletesKind {
    Prompt,
    Resource,
}

/// The operation and the placeholder or argument a `completes(...)` names.
#[derive(Clone)]
pub struct McpCompletes {
    pub kind: McpCompletesKind,
    /// The operation the completion is for, as written.
    pub operation: String,
    pub parameter: String,
}

/// The URI an operation is a resource at, as written and split at its placeholders.
#[derive(Clone)]
pub struct McpResourceUri {
    pub segments: Vec<PathSegment>,
    pub uri: String,
}

impl McpResourceUri {
    /// Whether the URI holds a placeholder, which makes the operation a template.
    pub fn is_template(&self) -> bool {
        self.segments
            .iter()
            .any(|segment| matches!(segment, PathSegment::Placeholder(_)))
    }

    /// Every placeholder's name, in the URI's own order.
    pub fn placeholder_names(&self) -> Vec<&str> {
        self.segments
            .iter()
            .filter_map(|segment| match segment {
                PathSegment::Placeholder(name) => Some(name.as_str()),
                PathSegment::Literal(_) => None,
            })
            .collect()
    }

    /// The URI with every placeholder's name dropped, so two templates that match the same URIs
    /// read alike.
    pub fn shape(&self) -> String {
        self.segments
            .iter()
            .map(|segment| match segment {
                PathSegment::Literal(text) => text.as_str(),
                PathSegment::Placeholder(_) => "{}",
            })
            .collect()
    }
}

/// What `http(...)` said, before it is checked against the operation's signature and outcome.
struct RawHttp {
    body: Option<(BodyKind, LitStr)>,
    error_header_out: Vec<LitStr>,
    error_status: Vec<(Ident, u16)>,
    header_in: Vec<(LitStr, Ident)>,
    header_out: Vec<LitStr>,
    method: (HttpMethod, LitStr),
    multipart_parts: Vec<(LitStr, Ident)>,
    ok_status: Option<u16>,
    path: LitStr,
}

/// What one `#[service_schema_op(...)]` said, before anything is derived from it.
struct OperationDirective {
    http: Option<RawHttp>,
    mcp: McpDirective,
    message: Option<String>,
    one_way: bool,
}

impl OperationDirective {
    fn read(attrs: &[Attribute], operation: &Ident) -> Result<Self, syn::Error> {
        let mut directive = Self {
            http: None,
            mcp: McpDirective::default(),
            message: None,
            one_way: false,
        };
        for attribute in attrs
            .iter()
            .filter(|carried| carried.path().is_ident(OPERATION_DIRECTIVE))
        {
            attribute.parse_nested_meta(|meta| {
                if meta.path.is_ident("one_way") {
                    directive.one_way = true;
                    return Ok(());
                }
                if meta.path.is_ident("message") {
                    directive.message = Some(meta.value()?.parse::<syn::LitStr>()?.value());
                    return Ok(());
                }
                if meta.path.is_ident("http") {
                    directive.http = Some(read_http_directive(&meta)?);
                    return Ok(());
                }
                if meta.path.is_ident("mcp") {
                    read_mcp_directive(&meta, operation, &mut directive.mcp)?;
                    return Ok(());
                }
                Err(meta.error(UNKNOWN_DIRECTIVE_MESSAGE))
            })?;
        }
        Ok(directive)
    }
}

/// Whether any operation in `service` declares `body = "stream"` — the body-source seam
/// (`BodySource`, `StreamedAnswer`) is published beside the trait only where at least one
/// operation needs it.
pub fn service_declares_a_stream(service: &ServiceDef) -> bool {
    service.operations.iter().any(|operation| {
        operation
            .http
            .as_ref()
            .is_some_and(|binding| matches!(binding.body_kind, BodyKind::Stream))
    })
}

/// Whether any operation in `service` declares `body = "multipart"` — the request is read as
/// named parts rather than one JSON object, and a file part's own `BodySource` handle is the same
/// seam type a streamed *response* uses.
///
/// `pub`: read identically by `support` (which publishes the seam `BodySource` belongs to) and by
/// the `http_rest` transport, so the two cannot disagree about whether a service carries it.
pub fn service_declares_multipart(service: &ServiceDef) -> bool {
    service.operations.iter().any(|operation| {
        operation
            .http
            .as_ref()
            .is_some_and(|binding| matches!(binding.body_kind, BodyKind::Multipart))
    })
}

/// Whether any operation in `service` declares a `{placeholder}` path segment — the
/// `http_rest` transport needs `PathToken::Placeholder` and its `match_path` arm only then;
/// a service whose every route is literal has nothing to construct that variant with.
pub fn service_declares_a_placeholder(service: &ServiceDef) -> bool {
    service.operations.iter().any(|operation| {
        HttpShape::of(operation)
            .path
            .iter()
            .any(|segment| matches!(segment, PathSegment::Placeholder(_)))
    })
}

/// Whether `service` needs the `BodySource` seam published at all — either body direction reaches
/// for it: a streamed *response* pulls from one, and a multipart *request*'s own file part hands
/// one through. The one gate [`crate::service_schema::support`]'s own `stream_seam` reads, so
/// declaring either kind alone is enough to publish it.
pub fn service_needs_body_source_seam(service: &ServiceDef) -> bool {
    service_declares_a_stream(service) || service_declares_multipart(service)
}

pub fn scalar_kind(ty: &Type) -> ScalarKind {
    match wire_scalar_kind(ty) {
        WireScalarKind::Bool => ScalarKind::Bool,
        WireScalarKind::Float
        | WireScalarKind::Integer
        | WireScalarKind::Signed64
        | WireScalarKind::Unsigned64
        | WireScalarKind::UnsignedSize => ScalarKind::Number,
        WireScalarKind::Text => ScalarKind::Text,
    }
}

/// The form the text of a path placeholder that binds a member of `ty` is read in: the judgement
/// [`scalar_kind`] makes, with a `u64` and an `i64` apart as the `bigint` TypeScript holds them as.
pub fn path_text_form(ty: &Type) -> String {
    let base = option_inner(ty).unwrap_or(ty);
    if let Some(item) = vec_inner(base) {
        return format!("{LIST_FORM}{}", path_text_form(item));
    }
    match wire_scalar_kind(base) {
        WireScalarKind::Bool => BOOLEAN_FORM,
        WireScalarKind::Float | WireScalarKind::Integer | WireScalarKind::UnsignedSize => {
            NUMBER_FORM
        }
        WireScalarKind::Signed64 | WireScalarKind::Unsigned64 => BIGINT_FORM,
        WireScalarKind::Text => TEXT_FORM,
    }
    .to_owned()
}

/// Whether `ty` is a `u64` or an `i64`, or a brand, a struct of one slot or an alias over one
/// declared above, which TypeScript holds as a `bigint`: the text of a path, a query, a header or
/// a text part is read as one from its digits.
#[cfg(all(feature = "typescript", feature = "zod"))]
pub fn held_as_a_bigint(ty: &Type) -> bool {
    wide_integer_range(ty).is_some()
}

/// The least and the most value, in decimal, of the `u64` or `i64` `ty` is or wraps.
#[cfg(all(feature = "typescript", feature = "zod"))]
pub fn wide_integer_range(ty: &Type) -> Option<(&'static str, &'static str)> {
    match wire_scalar_kind(ty) {
        WireScalarKind::Unsigned64 => Some(("0", "18446744073709551615")),
        WireScalarKind::Signed64 => Some(("-9223372036854775808", "9223372036854775807")),
        WireScalarKind::Bool
        | WireScalarKind::Float
        | WireScalarKind::Integer
        | WireScalarKind::Text
        | WireScalarKind::UnsignedSize => None,
    }
}

/// Whether `ty` is an integer type, or a brand, a struct of one slot or an alias over one: the
/// text a path, a query, a header or a text part carries for it holds whole digits.
#[cfg(all(feature = "typescript", feature = "zod"))]
pub fn is_integer_scalar(ty: &Type) -> bool {
    matches!(
        wire_scalar_kind(ty),
        WireScalarKind::Integer
            | WireScalarKind::Signed64
            | WireScalarKind::Unsigned64
            | WireScalarKind::UnsignedSize
    )
}

/// Whether a Named type's own declared type is one serde writes as a bare wire scalar — the only
/// case a whole message may be read back from a single path placeholder rather than an object.
///
/// Recognised through a registry, so a declaration *below* the service is not yet recorded.
pub fn is_scalar_named_type(ty: &Type) -> bool {
    is_wire_scalar_type(ty)
}

/// Whether a path placeholder reads a field of the operation's own `Named` message, whose type
/// this macro never sees, rather than the message bound whole as one wire scalar.
pub fn path_reads_a_named_field(operation: &OperationDef) -> bool {
    let OperationInputs::Named(declared) = &operation.inputs else {
        return false;
    };
    let placeholders = HttpShape::of(operation).placeholder_names();
    !placeholders.is_empty() && (placeholders.len() != 1 || !is_scalar_named_type(declared))
}

/// Whether a path placeholder of the operation may bind a list: a `Vec` the macro sees, or a field
/// of a `Named` message whose type it never sees. A client writes such a placeholder through the
/// join of a list's items, which refuses an item that holds a comma.
#[cfg(any(feature = "dart", feature = "kotlin", feature = "swift"))]
pub fn path_writes_a_list(operation: &OperationDef) -> bool {
    let placeholders = HttpShape::of(operation).placeholder_names();
    if placeholders.is_empty() {
        return false;
    }
    let is_list = |ty: &Type| vec_inner(option_inner(ty).unwrap_or(ty)).is_some();
    match &operation.inputs {
        OperationInputs::Empty => false,
        OperationInputs::Generated(fields) => fields
            .iter()
            .any(|(field, ty)| placeholders.contains(&written(field)) && is_list(ty)),
        OperationInputs::Named(declared) => {
            placeholders.len() != 1 || !is_scalar_named_type(declared) || is_list(declared)
        }
    }
}

/// The one generic argument inside `Option<...>` or `Vec<...>`, if `ty` is written as that generic.
pub fn generic_inner<'ty>(ty: &'ty Type, wanted: &str) -> Option<&'ty Type> {
    let Type::Path(named) = ty else {
        return None;
    };
    let last = named.path.segments.last()?;
    if last.ident != wanted {
        return None;
    }
    let PathArguments::AngleBracketed(generic) = &last.arguments else {
        return None;
    };
    generic.args.iter().find_map(|argument| {
        if let GenericArgument::Type(inner) = argument {
            Some(inner)
        } else {
            None
        }
    })
}

pub fn option_inner(ty: &Type) -> Option<&Type> {
    generic_inner(ty, "Option")
}

pub fn vec_inner(ty: &Type) -> Option<&Type> {
    generic_inner(ty, "Vec")
}

/// The elements of a tuple type with at least one element, or `None` for anything else (unit
/// included). A [`HttpBinding::header_out`] binding's own arity check guarantees a success type
/// naming one is exactly this shape, so a caller holding that guarantee reads the first element as
/// the body and the rest as the declared headers, in order.
pub fn tuple_elements(ty: &Type) -> Option<&Punctuated<Type, Token![,]>> {
    let Type::Tuple(tuple) = ty else {
        return None;
    };
    (!tuple.elems.is_empty()).then_some(&tuple.elems)
}

/// The declared error's own type: the tuple's first element where `error_header_out` entries were
/// declared, or `error` itself where none were.
pub fn error_declared_type(error_header_out_len: usize, error: &Type) -> &Type {
    if error_header_out_len == 0 {
        return error;
    }
    tuple_elements(error)
        .and_then(|elements| elements.first())
        .unwrap_or(error)
}

/// `ident` as it is named anywhere but in Rust: a raw identifier (`r#in`) without its `r#`.
pub fn written(ident: &Ident) -> String {
    ident.unraw().to_string()
}

/// The local a transport holds an operation's own header or part argument in: a name of its own,
/// since the argument's may be one of the locals the transport writes around it.
pub fn argument_local(parameter: &Ident) -> Ident {
    format_ident!("argument_{}", written(parameter))
}

/// The identifier a field named `name` is declared with: a raw one where `name` is a keyword.
pub fn field_ident(name: &str) -> Ident {
    let span = proc_macro2::Span::call_site();
    if syn::parse_str::<Ident>(name).is_ok() || matches!(name, "Self" | "crate" | "self" | "super")
    {
        Ident::new(name, span)
    } else {
        Ident::new_raw(name, span)
    }
}

/// The camelCase wire key one of an operation's own generated fields is read or written under:
/// a path segment, a query parameter and a header value all coerce against the same key a JSON
/// body would carry the field under.
pub fn wire_key(field: &Ident) -> String {
    RenameRule::CamelCase.apply_to_field(&written(field))
}

/// The name a declared type's own value carries at its leaf path segment — `WindowError` out of
/// `WindowError` or a module-qualified path — read the same shallow way every other type check
/// here reads one. Empty for anything not a bare path, which nothing that calls this reaches for.
pub fn type_leaf_name(ty: &Type) -> String {
    let Type::Path(named) = ty else {
        return String::new();
    };
    named
        .path
        .segments
        .last()
        .map_or_else(String::new, |segment| segment.ident.to_string())
}

/// An operation whose declared error type is a recorded `#[serde(untagged)]` enum, and whose
/// `error_status` table names more than one distinct status: no variant can be read off the
/// value, so a TypeScript reader could only guess which status the implementation meant.
fn untagged_multi_status_message(operation: &Ident, error_name: &str) -> String {
    format!(
        "service_schema: operation `{operation}`: `{error_name}` is `#[serde(untagged)]`, so no \
         variant can be read off its value to pick a status\n       \
         give the enum a tag or map every variant to one status"
    )
}

fn unknown_http_method_message(written: &str) -> String {
    format!(
        "service_schema: `{written}` is not an HTTP method this version knows\n       \
         write one of `GET`, `POST`, `PUT`, `DELETE`, `PATCH`"
    )
}

fn unknown_body_kind_message(written: &str) -> String {
    format!(
        "service_schema: `{written}` is not a body kind this version knows\n       \
         write `\"json\"` (the default), `\"bytes\"`, `\"multipart\"` or `\"stream\"`"
    )
}

fn parse_method_arg(inner: &ParseNestedMeta<'_>) -> Result<(HttpMethod, LitStr), syn::Error> {
    let written: LitStr = inner.value()?.parse()?;
    let Some(parsed) = HttpMethod::from_name(&written.value()) else {
        return Err(syn::Error::new(
            written.span(),
            unknown_http_method_message(&written.value()),
        ));
    };
    Ok((parsed, written))
}

fn parse_body_arg(inner: &ParseNestedMeta<'_>) -> Result<(BodyKind, LitStr), syn::Error> {
    let written: LitStr = inner.value()?.parse()?;
    let Some(parsed) = BodyKind::from_name(&written.value()) else {
        return Err(syn::Error::new(
            written.span(),
            unknown_body_kind_message(&written.value()),
        ));
    };
    Ok((parsed, written))
}

fn parse_error_status_arg(inner: &ParseNestedMeta<'_>) -> Result<Vec<(Ident, u16)>, syn::Error> {
    let mut error_status = Vec::new();
    inner.parse_nested_meta(|deepest| {
        let Some(variant) = deepest.path.get_ident().cloned() else {
            return Err(deepest.error(HTTP_ERROR_STATUS_SHAPE_MESSAGE));
        };
        let code: LitInt = deepest.value()?.parse()?;
        error_status.push((variant, code.base10_parse()?));
        Ok(())
    })?;
    Ok(error_status)
}

/// Reads a `("name" = parameter)` group out of `inner` - the shape `header_in` and `part` share.
fn parse_named_parameter_arg(inner: &ParseNestedMeta<'_>) -> Result<(LitStr, Ident), syn::Error> {
    let content;
    syn::parenthesized!(content in inner.input);
    let name: LitStr = content.parse()?;
    content.parse::<Token![=]>()?;
    let parameter: Ident = content.parse()?;
    Ok((name, parameter))
}

fn parse_header_out_arg(inner: &ParseNestedMeta<'_>) -> Result<LitStr, syn::Error> {
    let content;
    syn::parenthesized!(content in inner.input);
    content.parse()
}

/// Reads `mcp(...)` into `read`, refusing a key the group does not take and an empty value.
fn read_mcp_directive(
    meta: &ParseNestedMeta<'_>,
    operation: &Ident,
    read: &mut McpDirective,
) -> Result<(), syn::Error> {
    meta.parse_nested_meta(|inner| {
        if inner.path.is_ident("title") {
            read.title = Some(non_empty_mcp_text(&inner, operation, "title")?);
            return Ok(());
        }
        if inner.path.is_ident("name") {
            read.name = Some(non_empty_mcp_text(&inner, operation, "name")?);
            return Ok(());
        }
        if inner.path.is_ident("icon") {
            read.icon = Some(non_empty_mcp_text(&inner, operation, "icon")?);
            return Ok(());
        }
        if inner.path.is_ident("read_only") {
            mcp_bare_flag(&inner, operation, "read_only")?;
            read.read_only = true;
            return Ok(());
        }
        if inner.path.is_ident("idempotent") {
            mcp_bare_flag(&inner, operation, "idempotent")?;
            read.idempotent = true;
            return Ok(());
        }
        if inner.path.is_ident("destructive") {
            read.destructive = Some(mcp_bool(&inner, operation, "destructive")?);
            return Ok(());
        }
        if inner.path.is_ident("group") {
            read_mcp_group(&inner, operation, read)?;
            return Ok(());
        }
        if inner.path.is_ident("open_world") {
            read.open_world = Some(mcp_bool(&inner, operation, "open_world")?);
            return Ok(());
        }
        if inner.path.is_ident("scopes") {
            read.scopes = mcp_scopes(&inner, operation)?;
            return Ok(());
        }
        if inner.path.is_ident("resource") {
            read.resource = Some(read_mcp_resource(&inner, operation)?);
            return Ok(());
        }
        if inner.path.is_ident("skill") || inner.path.is_ident("files") {
            return read_mcp_skill(&inner, operation, read);
        }
        if inner.path.is_ident("mime_type") {
            read.mime_type = Some(non_empty_mcp_text(&inner, operation, "mime_type")?);
            return Ok(());
        }
        if inner.path.is_ident("list_resources") {
            mcp_bare_flag(&inner, operation, "list_resources")?;
            read.list_resources = true;
            return Ok(());
        }
        if inner.path.is_ident("prompt") {
            mcp_bare_flag(&inner, operation, "prompt")?;
            read.prompt = Some(McpPrompt::default());
            return Ok(());
        }
        if inner.path.is_ident("task") {
            read.task = Some(read_mcp_task(&inner, operation)?);
            return Ok(());
        }
        if inner.path.is_ident("ttl_ms") {
            read.ttl_ms = Some(
                inner
                    .value()?
                    .parse::<syn::LitInt>()?
                    .base10_parse::<u64>()?,
            );
            return Ok(());
        }
        if inner.path.is_ident("cache_scope") {
            read.cache_scope = Some(read_cache_scope(&inner, operation)?);
            return Ok(());
        }
        if inner.path.is_ident("completes") {
            read.completes = Some(read_mcp_completes(&inner, operation)?);
            return Ok(());
        }
        if inner.path.is_ident("content") {
            mcp_bare_flag(&inner, operation, "content")?;
            read.content = Some(inner.path.span());
            return Ok(());
        }
        if inner.path.is_ident("interview") {
            read.interview = Some(read_mcp_interview(&inner, operation)?);
            return Ok(());
        }
        if inner.path.is_ident("header") {
            read_mcp_header(&inner, operation, read)?;
            return Ok(());
        }
        Err(inner.error(unknown_mcp_key_message(operation)))
    })
}

fn read_mcp_resource(
    inner: &ParseNestedMeta<'_>,
    operation: &Ident,
) -> Result<McpResourceUri, syn::Error> {
    let uri = inner.value()?.parse::<LitStr>()?;
    if uri.value().is_empty() {
        return Err(syn::Error::new(
            uri.span(),
            empty_mcp_text_message(operation, "resource"),
        ));
    }
    Ok(McpResourceUri {
        segments: parse_path_template(&uri, RESOURCE_URI)?,
        uri: uri.value(),
    })
}

/// Reads `group = "<name>"`, the group one tool is in. A `group` written twice, and a value that is
/// no string literal, earn one refusal: an operation is in one group or in none.
fn read_mcp_group(
    inner: &ParseNestedMeta<'_>,
    operation: &Ident,
    read: &mut McpDirective,
) -> Result<(), syn::Error> {
    if read.group.is_some() || !inner.input.peek(Token![=]) {
        return Err(syn::Error::new(inner.path.span(), group_message(operation)));
    }
    let value: Expr = inner.value()?.parse()?;
    let Expr::Lit(ExprLit {
        lit: Lit::Str(named),
        attrs: _attrs,
    }) = value
    else {
        return Err(syn::Error::new(value.span(), group_message(operation)));
    };
    if named.value().is_empty() {
        return Err(syn::Error::new(
            named.span(),
            empty_mcp_text_message(operation, "group"),
        ));
    }
    read.group = Some((named.value(), named.span()));
    Ok(())
}

/// Reads `header(<argument> = "<Header-Name>")`, each argument marked `x-mcp-header`.
fn read_mcp_header(
    inner: &ParseNestedMeta<'_>,
    operation: &Ident,
    read: &mut McpDirective,
) -> Result<(), syn::Error> {
    inner.parse_nested_meta(|bound| {
        let argument = bound.path.require_ident()?.clone();
        let header = non_empty_mcp_text(&bound, operation, "header")?;
        read.header.push((argument, header));
        Ok(())
    })
}

fn group_message(operation: &Ident) -> String {
    format!(
        "service_schema: operation `{operation}` writes `group` in `mcp(...)` twice or with a \
         list\n       an operation is in one group or in none; write `group = \"lookups\"`"
    )
}

fn read_cache_scope(inner: &ParseNestedMeta<'_>, operation: &Ident) -> Result<String, syn::Error> {
    let scope = inner.value()?.parse::<LitStr>()?;
    if !matches!(scope.value().as_str(), "public" | "private") {
        return Err(syn::Error::new(
            scope.span(),
            format!(
                "service_schema: operation `{operation}` writes `cache_scope = \"{}\"` in \
                 `mcp(...)`\n       the scope is \"public\" or \"private\"",
                scope.value()
            ),
        ));
    }
    Ok(scope.value())
}

fn mcp_scopes(
    inner: &ParseNestedMeta<'_>,
    operation: &Ident,
) -> Result<Vec<(String, proc_macro2::Span)>, syn::Error> {
    if !inner.input.peek(Token![=]) {
        return Err(inner.error(format!(
            "service_schema: operation `{operation}` writes `scopes` in `mcp(...)` with no list\n       \
             write `scopes = [\"documents:read\"]`"
        )));
    }
    let stream = inner.value()?;
    let content;
    syn::bracketed!(content in stream);
    let written = content.parse_terminated(<LitStr as Parse>::parse, Token![,])?;
    Ok(written
        .iter()
        .map(|scope| (scope.value(), scope.span()))
        .collect())
}

/// Reads `skill = "<name>"` or `files = ["..."]` of an operation that writes a skill.
fn read_mcp_skill(
    inner: &ParseNestedMeta<'_>,
    operation: &Ident,
    read: &mut McpDirective,
) -> Result<(), syn::Error> {
    if inner.path.is_ident("files") {
        read.files = mcp_files(inner, operation)?;
        return Ok(());
    }
    let name = inner.value()?.parse::<LitStr>()?;
    read.skill = Some((name.value(), name.span()));
    Ok(())
}

fn mcp_files(
    inner: &ParseNestedMeta<'_>,
    operation: &Ident,
) -> Result<Vec<(String, proc_macro2::Span)>, syn::Error> {
    if !inner.input.peek(Token![=]) {
        return Err(inner.error(format!(
            "service_schema: operation `{operation}` writes `files` in `mcp(...)` with no list\n       \
             write `files = [\"references/checklist.md\"]`"
        )));
    }
    let stream = inner.value()?;
    let content;
    syn::bracketed!(content in stream);
    let written = content.parse_terminated(<LitStr as Parse>::parse, Token![,])?;
    Ok(written
        .iter()
        .map(|file| (file.value(), file.span()))
        .collect())
}

fn non_empty_mcp_text(
    inner: &ParseNestedMeta<'_>,
    operation: &Ident,
    key: &str,
) -> Result<String, syn::Error> {
    let written = inner.value()?.parse::<LitStr>()?;
    if written.value().is_empty() {
        return Err(syn::Error::new(
            written.span(),
            empty_mcp_text_message(operation, key),
        ));
    }
    Ok(written.value())
}

fn empty_mcp_text_message(operation: &Ident, key: &str) -> String {
    format!(
        "service_schema: operation `{operation}` writes an empty `{key}` in `mcp(...)`\n       \
         write the text, or leave `{key}` out"
    )
}

/// Reads `completes(resource = "<operation>", parameter = "<argument>")` and
/// `completes(prompt = "<operation>", parameter = "<argument>")`.
fn read_mcp_completes(
    inner: &ParseNestedMeta<'_>,
    operation: &Ident,
) -> Result<McpCompletes, syn::Error> {
    let mut target_written = None;
    let mut parameter_written = None;
    let mut targets = 0_u8;
    inner.parse_nested_meta(|key| {
        for (name, kind) in [
            ("resource", McpCompletesKind::Resource),
            ("prompt", McpCompletesKind::Prompt),
        ] {
            if key.path.is_ident(name) {
                targets += 1;
                target_written = Some((
                    kind,
                    non_empty_mcp_text(&key, operation, &format!("completes({name})"))?,
                ));
                return Ok(());
            }
        }
        if key.path.is_ident("parameter") {
            parameter_written = Some(non_empty_mcp_text(&key, operation, "completes(parameter)")?);
            return Ok(());
        }
        Err(key.error(format!(
            "service_schema: operation `{operation}` writes a key `completes(...)` does not take\n       \
             the keys are `resource = \"<operation>\"` or `prompt = \"<operation>\"`, and \
             `parameter = \"<argument>\"`"
        )))
    })?;
    match (target_written, parameter_written) {
        (Some((kind, target)), Some(parameter)) if targets == 1 => Ok(McpCompletes {
            kind,
            operation: target,
            parameter,
        }),
        _ => Err(inner.error(format!(
            "service_schema: operation `{operation}` writes `completes(...)` without exactly one \
             of `resource` and `prompt`, and `parameter`\n       \
             write `completes(resource = \"<operation>\", parameter = \"<argument>\")` or \
             `completes(prompt = \"<operation>\", parameter = \"<argument>\")`"
        ))),
    }
}

/// Reads `task(get = "<operation>", cancel = "<operation>", update = "<operation>")`.
fn read_mcp_task(inner: &ParseNestedMeta<'_>, operation: &Ident) -> Result<McpTask, syn::Error> {
    let mut task = McpTask {
        cancel: None,
        get: None,
        span: inner.path.span(),
        update: None,
    };
    inner.parse_nested_meta(|key| {
        for (name, slot) in [
            ("get", &mut task.get),
            ("cancel", &mut task.cancel),
            ("update", &mut task.update),
        ] {
            if key.path.is_ident(name) {
                *slot = Some(non_empty_mcp_text(&key, operation, &format!("task({name})"))?);
                return Ok(());
            }
        }
        Err(key.error(format!(
            "service_schema: operation `{operation}` writes a key `task(...)` does not take\n       \
             the keys are `get = \"<operation>\"`, `cancel = \"<operation>\"` and \
             `update = \"<operation>\"`"
        )))
    })?;
    Ok(task)
}

/// Reads `interview(arm = "<Arm>", answers = <argument>)` and `interview(arm = "<Arm>", url)`.
fn read_mcp_interview(
    inner: &ParseNestedMeta<'_>,
    operation: &Ident,
) -> Result<McpInterview, syn::Error> {
    let mut arm_written = None;
    let mut answers_written = None;
    let mut url = false;
    inner.parse_nested_meta(|key| {
        if key.path.is_ident("arm") {
            let written = key.value()?.parse::<LitStr>()?;
            arm_written = Some(written.parse::<Ident>().map_err(|_unreadable| {
                syn::Error::new(
                    written.span(),
                    format!(
                        "service_schema: operation `{operation}` writes `interview(arm = \"{}\")` \
                         in `mcp(...)`\n       \
                         the arm is the name of one variant of the declared error",
                        written.value()
                    ),
                )
            })?);
            return Ok(());
        }
        if key.path.is_ident("answers") {
            answers_written = Some(key.value()?.parse::<Ident>()?);
            return Ok(());
        }
        if key.path.is_ident("url") {
            mcp_bare_flag(&key, operation, "interview(url)")?;
            url = true;
            return Ok(());
        }
        Err(key.error(format!(
            "service_schema: operation `{operation}` writes a key `interview(...)` does not take\n       \
             the keys are `arm = \"<Arm>\"`, then `answers = <argument>` or `url`"
        )))
    })?;
    let usage = format!(
        "service_schema: operation `{operation}` writes `interview(...)` in `mcp(...)` without \
         its arm and exactly one of `answers` and `url`\n       \
         write `interview(arm = \"<Arm>\", answers = <argument>)` for a form, or \
         `interview(arm = \"<Arm>\", url)` for a link"
    );
    match (arm_written, answers_written, url) {
        (Some(arm), Some(answers), false) => Ok(McpInterview {
            answers: Some(answers),
            arm,
        }),
        (Some(arm), None, true) => Ok(McpInterview { answers: None, arm }),
        _ => Err(inner.error(usage)),
    }
}

fn mcp_bare_flag(
    inner: &ParseNestedMeta<'_>,
    operation: &Ident,
    key: &str,
) -> Result<(), syn::Error> {
    if inner.input.peek(Token![=]) {
        return Err(inner.error(format!(
            "service_schema: operation `{operation}` writes `{key} = ...` in `mcp(...)`\n       \
             `{key}` is a bare flag and takes no value; write `{key}`"
        )));
    }
    Ok(())
}

fn mcp_bool(inner: &ParseNestedMeta<'_>, operation: &Ident, key: &str) -> Result<bool, syn::Error> {
    if !inner.input.peek(Token![=]) {
        return Err(inner.error(format!(
            "service_schema: operation `{operation}` writes `{key}` in `mcp(...)` with no value\n       \
             write `{key} = true` or `{key} = false`"
        )));
    }
    Ok(inner.value()?.parse::<syn::LitBool>()?.value)
}

fn unknown_mcp_key_message(operation: &Ident) -> String {
    format!(
        "service_schema: operation `{operation}` writes a key `mcp(...)` does not take\n       \
         the keys are `title`, `name`, `icon`, `read_only`, `destructive`, `idempotent`, \
         `open_world`, `scopes = [\"...\"]`, `header(<argument> = \"<Header-Name>\")`, `resource`, \
         `mime_type`, `list_resources`, `prompt`, `task(get = \"<operation>\", cancel = \"<operation>\", \
         update = \"<operation>\")`, \
         `completes(resource = \"<operation>\", parameter = \"<argument>\")` or \
         `completes(prompt = \"<operation>\", parameter = \"<argument>\")`, `ttl_ms`, \
         `cache_scope`, `skill`, `files = [\"...\"]`, `group = \"...\"`, `content` and `interview(arm = \"<Arm>\", answers = <argument>)` or \
         `interview(arm = \"<Arm>\", url)`"
    )
}

/// Reads the content of one `http(...)` group. `header_in`, `header_out`, `error_header_out` and
/// `part` are read by hand: their first token is a string literal, not a bare ident.
fn read_http_directive(meta: &ParseNestedMeta<'_>) -> Result<RawHttp, syn::Error> {
    let mut method_written: Option<(HttpMethod, LitStr)> = None;
    let mut path_written: Option<LitStr> = None;
    let mut ok_status: Option<u16> = None;
    let mut body_written: Option<(BodyKind, LitStr)> = None;
    let mut error_status: Vec<(Ident, u16)> = Vec::new();
    let mut header_in: Vec<(LitStr, Ident)> = Vec::new();
    let mut header_out: Vec<LitStr> = Vec::new();
    let mut error_header_out: Vec<LitStr> = Vec::new();
    let mut multipart_parts: Vec<(LitStr, Ident)> = Vec::new();

    meta.parse_nested_meta(|inner| {
        if inner.path.is_ident("method") {
            method_written = Some(parse_method_arg(&inner)?);
            return Ok(());
        }
        if inner.path.is_ident("path") {
            path_written = Some(inner.value()?.parse()?);
            return Ok(());
        }
        if inner.path.is_ident("ok_status") {
            let written: LitInt = inner.value()?.parse()?;
            ok_status = Some(written.base10_parse()?);
            return Ok(());
        }
        if inner.path.is_ident("body") {
            body_written = Some(parse_body_arg(&inner)?);
            return Ok(());
        }
        if inner.path.is_ident("error_status") {
            error_status = parse_error_status_arg(&inner)?;
            return Ok(());
        }
        if inner.path.is_ident("part") {
            multipart_parts.push(parse_named_parameter_arg(&inner)?);
            return Ok(());
        }
        if inner.path.is_ident("header_in") {
            header_in.push(parse_named_parameter_arg(&inner)?);
            return Ok(());
        }
        if inner.path.is_ident("header_out") {
            header_out.push(parse_header_out_arg(&inner)?);
            return Ok(());
        }
        if inner.path.is_ident("error_header_out") {
            error_header_out.push(parse_header_out_arg(&inner)?);
            return Ok(());
        }
        Err(inner.error(UNKNOWN_HTTP_ARGUMENT_MESSAGE))
    })?;

    let resolved_method = method_written
        .ok_or_else(|| syn::Error::new(meta.path.span(), MISSING_HTTP_METHOD_MESSAGE))?;
    let resolved_path =
        path_written.ok_or_else(|| syn::Error::new(meta.path.span(), MISSING_HTTP_PATH_MESSAGE))?;

    Ok(RawHttp {
        body: body_written,
        error_header_out,
        error_status,
        header_in,
        header_out,
        method: resolved_method,
        multipart_parts,
        ok_status,
        path: resolved_path,
    })
}

/// Reads and validates a declared trait into the representation every emitter consumes.
///
/// Refusals are accumulated rather than reported one per build, so an author fixing a service sees
/// everything wrong with it at once.
pub fn parse_service(declared: &ItemTrait) -> Result<ServiceDef, syn::Error> {
    let context_param = context_parameter(declared)?;
    let mut operations = Vec::new();
    let mut refusals: Option<syn::Error> = None;
    for member in &declared.items {
        let TraitItem::Fn(operation) = member else {
            continue;
        };
        match parse_operation(operation, &context_param) {
            Ok(parsed) => operations.push(parsed),
            Err(refusal) => refusals = Some(combined(refusals.take(), refusal)),
        }
    }
    let service = ServiceDef {
        context_param,
        doc: rustdoc_text(&declared.attrs),
        generated_messages: operations.iter().filter_map(generated_message).collect(),
        groups: Vec::new(),
        ident: declared.ident.clone(),
        operations,
        skill_source: false,
        skills: None,
    };
    if let Some(across) = service_refusals(&service) {
        refusals = Some(combined(refusals.take(), across));
    }
    refusals.map_or(Ok(service), Err)
}

fn combined(collected: Option<syn::Error>, refusal: syn::Error) -> syn::Error {
    match collected {
        Some(mut existing) => {
            existing.combine(refusal);
            existing
        }
        None => refusal,
    }
}

/// The context is the trait's first type parameter. A trait without one has nothing to hand an
/// implementation that is not also on the wire.
fn context_parameter(declared: &ItemTrait) -> Result<Ident, syn::Error> {
    declared
        .generics
        .params
        .iter()
        .find_map(|parameter| match parameter {
            GenericParam::Type(named) => Some(named.ident.clone()),
            GenericParam::Const(_) | GenericParam::Lifetime(_) => None,
        })
        .ok_or_else(|| {
            syn::Error::new(
                declared.ident.span(),
                missing_context_parameter_message(&declared.ident),
            )
        })
}

fn is_context_argument(declared: &Type, context: &Ident) -> bool {
    let Type::Reference(borrowed) = declared else {
        return false;
    };
    let Type::Path(named) = borrowed.elem.as_ref() else {
        return false;
    };
    named.qself.is_none() && named.path.is_ident(context)
}

fn missing_context_argument_message(operation: &Ident, context: &Ident) -> String {
    format!(
        "service_schema: operation `{operation}` does not take the context\n       \
         every operation takes `ctx: &{context}` as its first argument after `&self`"
    )
}

fn missing_context_parameter_message(service: &Ident) -> String {
    format!(
        "service_schema: trait `{service}` declares no context type parameter\n       \
         give it one, as in `trait {service}<Ctx>`, and take it in every operation"
    )
}

fn missing_receiver_message(operation: &Ident) -> String {
    format!(
        "service_schema: operation `{operation}` does not take `&self`\n       \
         an operation is called on the service value, so `&self` comes first"
    )
}

fn missing_return_type_message(operation: &Ident) -> String {
    format!(
        "service_schema: operation `{operation}` has no return type\n       \
         add `#[service_schema_op(one_way)]` if it expects no reply,\n       \
         or give it a `Result<Success, Error>` return"
    )
}

fn non_result_return_message(operation: &Ident) -> String {
    format!(
        "service_schema: operation `{operation}` must return `Result<Success, Error>`\n       \
         an operation declares its success type and its error type in one signature"
    )
}

fn one_way_returns_a_value_message(operation: &Ident) -> String {
    format!(
        "service_schema: operation `{operation}` is marked `one_way` but returns a value\n       \
         a one-way operation produces no reply"
    )
}

/// Everything the operation takes after `&self` and the context, in declaration order, less
/// whatever `header_in` or `part` claimed. An operation with no `http(...)` group claims nothing,
/// so this is exactly the pre-`http` behavior for it: every argument still becomes a field on the
/// message.
fn operation_inputs(
    operation: &TraitItemFn,
    context: &Ident,
    extra_claims: &HashSet<String>,
) -> Result<OperationInputs, syn::Error> {
    let named = &operation.sig.ident;
    let mut positional = operation.sig.inputs.iter();
    let Some(FnArg::Receiver(_)) = positional.next() else {
        return Err(syn::Error::new(
            operation.sig.span(),
            missing_receiver_message(named),
        ));
    };
    let Some(FnArg::Typed(first)) = positional.next() else {
        return Err(syn::Error::new(
            operation.sig.span(),
            missing_context_argument_message(named, context),
        ));
    };
    if !is_context_argument(first.ty.as_ref(), context) {
        return Err(syn::Error::new(
            first.ty.span(),
            missing_context_argument_message(named, context),
        ));
    }

    let mut carried = Vec::new();
    for typed in positional.filter_map(|input| match input {
        FnArg::Typed(typed) => Some(typed),
        FnArg::Receiver(_) => None,
    }) {
        let Pat::Ident(argument) = typed.pat.as_ref() else {
            return Err(syn::Error::new(
                typed.pat.span(),
                plain_argument_name_message(named),
            ));
        };
        if extra_claims.contains(&written(&argument.ident)) {
            continue;
        }
        carried.push((argument.ident.clone(), typed.ty.as_ref().clone()));
    }

    if carried.len() > 1 {
        Ok(OperationInputs::Generated(carried))
    } else if let Some((_, only)) = carried.pop() {
        Ok(OperationInputs::Named(Box::new(only)))
    } else {
        Ok(OperationInputs::Empty)
    }
}

/// The `one_way` flag and the return type have to agree, and the check runs in both directions:
/// a forgotten `Result` is a build failure naming both choices rather than a silent
/// fire-and-forget, and a `one_way` operation that returns something is refused just as loudly.
fn operation_outcome(
    operation: &TraitItemFn,
    one_way: bool,
) -> Result<OperationOutcome, syn::Error> {
    let named = &operation.sig.ident;
    match (&operation.sig.output, one_way) {
        (ReturnType::Default, true) => Ok(OperationOutcome::OneWay),
        (ReturnType::Default, false) => Err(syn::Error::new(
            operation.sig.span(),
            missing_return_type_message(named),
        )),
        (ReturnType::Type(_, answered), true) => Err(syn::Error::new(
            answered.span(),
            one_way_returns_a_value_message(named),
        )),
        (ReturnType::Type(_, answered), false) => result_arms(answered)
            .map(|(success, error)| OperationOutcome::Reply {
                error: Box::new(error),
                success: Box::new(success),
            })
            .ok_or_else(|| syn::Error::new(answered.span(), non_result_return_message(named))),
    }
}

fn mapped_or_default<T, U>(value: Option<T>, map: impl FnOnce(T) -> U) -> U
where
    U: Default,
{
    value.map_or_else(U::default, map)
}

fn parse_operation(operation: &TraitItemFn, context: &Ident) -> Result<OperationDef, syn::Error> {
    let directive = OperationDirective::read(&operation.attrs, &operation.sig.ident)?;
    // `header_in` and `part` each claim one ordinary argument beside the message, out of the same
    // pool: neither becomes a field on the message [`operation_inputs`] declares one from.
    let extra_claims: HashSet<String> = mapped_or_default(directive.http.as_ref(), |raw| {
        raw.header_in
            .iter()
            .map(|(_, parameter)| written(parameter))
            .chain(
                raw.multipart_parts
                    .iter()
                    .map(|(_, parameter)| written(parameter)),
            )
            .collect()
    });
    let inputs = operation_inputs(operation, context, &extra_claims)?;
    let outcome = operation_outcome(operation, directive.one_way)?;
    let ident = operation.sig.ident.clone();
    let http = directive
        .http
        .map(|raw| build_http_binding(&ident, operation, raw, &inputs, &outcome))
        .transpose()?;
    let declared = written(&ident);
    let mut mcp = directive.mcp;
    if let Some(prompt) = mcp.prompt.as_mut() {
        prompt.arguments = declared_arguments(operation);
    }
    mcp_header_refusals(&ident, &mcp, &inputs, http.as_ref())?;
    mcp_placeholder_refusals(&ident, &mcp, &extra_arguments(operation))?;
    Ok(OperationDef {
        doc: rustdoc_text(&operation.attrs),
        http,
        ident,
        inputs,
        mcp,
        outcome,
        ts_name: RenameRule::CamelCase.apply_to_field(&declared),
        wire_name: directive
            .message
            .unwrap_or_else(|| RenameRule::KebabCase.apply_to_field(&declared)),
    })
}

/// Every argument's name and declared type beyond `&self` and the context, in declaration order.
fn declared_arguments(operation: &TraitItemFn) -> Vec<(Ident, Type)> {
    operation
        .sig
        .inputs
        .iter()
        .skip(2)
        .filter_map(|input| {
            let FnArg::Typed(typed) = input else {
                return None;
            };
            let Pat::Ident(named) = typed.pat.as_ref() else {
                return None;
            };
            Some((named.ident.clone(), typed.ty.as_ref().clone()))
        })
        .collect()
}

/// Every argument's name and declared type beyond `&self` and the context — checked against a
/// `header_in` claim, since [`operation_inputs`] has already removed its own claims from what it
/// returns and cannot itself say whether one named nothing real, and read again here for the type
/// a `header_in` binding carries forward so a transport need not read the signature a second time.
fn extra_arguments(operation: &TraitItemFn) -> HashMap<String, Type> {
    operation
        .sig
        .inputs
        .iter()
        .skip(2)
        .filter_map(|input| {
            let FnArg::Typed(typed) = input else {
                return None;
            };
            let Pat::Ident(named) = typed.pat.as_ref() else {
                return None;
            };
            Some((written(&named.ident), typed.ty.as_ref().clone()))
        })
        .collect()
}

/// Refuses an `mcp(header(...))` that marks something the tool's input does not carry as a
/// property of its own: an argument of a generated message, or a `header_in` argument.
fn mcp_header_refusals(
    operation: &Ident,
    mcp: &McpDirective,
    inputs: &OperationInputs,
    http: Option<&HttpBinding>,
) -> Result<(), syn::Error> {
    for (argument, header) in &mcp.header {
        let name = written(argument);
        let in_message = matches!(
            inputs,
            OperationInputs::Generated(fields) if fields.iter().any(|(field, _)| written(field) == name)
        );
        let in_headers = http.is_some_and(|binding| {
            binding
                .header_in
                .iter()
                .any(|bound| written(&bound.parameter) == name)
        });
        if !in_message && !in_headers {
            return Err(syn::Error::new(
                argument.span(),
                format!(
                    "service_schema: operation `{operation}` marks `{name}` with `header({name} = \
                     \"{header}\")` in `mcp(...)`, and `{name}` is no property of the tool's input\n       \
                     name an argument of a message the macro declares, or one a `header_in` binds"
                ),
            ));
        }
    }
    Ok(())
}

/// Refuses a `{placeholder}` of an `mcp(resource = ...)` URI that names no argument of the
/// operation.
fn mcp_placeholder_refusals(
    operation: &Ident,
    mcp: &McpDirective,
    arguments: &HashMap<String, Type>,
) -> Result<(), syn::Error> {
    let Some(resource) = &mcp.resource else {
        return Ok(());
    };
    for name in resource.placeholder_names() {
        if !arguments.contains_key(name) {
            return Err(syn::Error::new(
                operation.span(),
                format!(
                    "service_schema: operation `{operation}` writes the placeholder `{{{name}}}` in \
                     `mcp(resource = \"{}\")`, and `{name}` is no argument of it\n       \
                     name an argument of the operation between the braces",
                    resource.uri
                ),
            ));
        }
    }
    Ok(())
}

/// The one argument beside `&self`, the context and any `header_in`/`part` binding — the argument
/// [`OperationInputs::Named`] boxed away its own name for.
fn named_message_argument<'op>(operation: &'op TraitItemFn, raw: &RawHttp) -> Option<&'op Ident> {
    let claimed: HashSet<String> = raw
        .header_in
        .iter()
        .map(|(_, parameter)| written(parameter))
        .chain(
            raw.multipart_parts
                .iter()
                .map(|(_, parameter)| written(parameter)),
        )
        .collect();
    operation.sig.inputs.iter().skip(2).find_map(|input| {
        let FnArg::Typed(typed) = input else {
            return None;
        };
        let Pat::Ident(named) = typed.pat.as_ref() else {
            return None;
        };
        (!claimed.contains(&written(&named.ident))).then_some(&named.ident)
    })
}

/// Checks `http(...)` against the operation it was written on: every `header_in` claims a real
/// argument, every path placeholder matches a field the message actually has, a required field a
/// bodyless method cannot carry any other way is bound in the path, and a tuple success type is
/// exactly explained by `header_out`.
///
/// The error-variant mapping is deliberately not checked here — this function cannot see the
/// error type's own declaration, that type being an ordinary sibling item rather than one this
/// macro reads, the same problem `error_status` completeness always has. `support::emit` answers
/// it instead, with a match carrying exactly the declared arms and no wildcard, so rustc's own
/// exhaustiveness check is what refuses a variant the mapping left out — see
/// `http_error_status_completeness` in [`crate::service_schema::support`] for that one.
///
/// # A full declaration, compiling
///
/// Every grammar arm at once: two path placeholders each bound to their own generated field, one
/// header claimed beside the message, one header written out beside the response, and a complete
/// status table.
///
/// ```rust
/// use tixschema::service_schema;
///
/// #[derive(serde::Deserialize, serde::Serialize)]
/// pub struct VersionResponse {
///     pub content: String,
/// }
///
/// #[tixschema::model_schema()]
/// #[derive(serde::Deserialize, serde::Serialize)]
/// pub enum GetVersionError {
///     NotFound,
///     VersionGone,
/// }
///
/// #[service_schema(transports = ["http_rest"])]
/// pub trait DocumentService<Ctx> {
///     #[service_schema_op(http(
///         method = "GET",
///         path = "/documents/{document_id}/versions/{version_id}",
///         ok_status = 200,
///         header_in("range" = byte_range),
///         header_out("etag"),
///         error_status(NotFound = 404, VersionGone = 410),
///     ))]
///     async fn get_version(
///         &self,
///         ctx: &Ctx,
///         document_id: String,
///         version_id: String,
///         byte_range: Option<String>,
///     ) -> Result<(VersionResponse, String), GetVersionError>;
/// }
///
/// fn main() {}
/// ```
///
/// # A path placeholder naming no field is refused, naming the placeholder
///
/// The message below has fields `widget_id` and `label`; the path names neither:
///
/// ```rust,compile_fail
/// use tixschema::service_schema;
///
/// #[derive(serde::Deserialize, serde::Serialize)]
/// pub struct WidgetResponse;
///
/// #[derive(serde::Deserialize, serde::Serialize)]
/// pub enum WidgetError {
///     NotFound,
/// }
///
/// #[service_schema()]
/// pub trait WidgetService<Ctx> {
///     #[service_schema_op(http(
///         method = "POST",
///         path = "/widgets/{item_id}",
///         ok_status = 200,
///         error_status(NotFound = 404),
///     ))]
///     async fn get_widget(
///         &self,
///         ctx: &Ctx,
///         widget_id: String,
///         label: String,
///     ) -> Result<WidgetResponse, WidgetError>;
/// }
///
/// fn main() {}
/// ```
///
/// A `compile_fail` doctest asserts only that *something* was refused, so the file above was
/// compiled standalone and the diagnostic read off that run, verbatim, and it was the only error
/// the file earned:
///
/// ```text
/// error: service_schema: operation `get_widget`'s path names `{item_id}`, and its message has no field named `item_id`
///               a path placeholder binds a same-named field on the message
///   --> tests/zz_probe.rs:15:16
///    |
/// 15 |         path = "/widgets/{item_id}",
///    |                ^^^^^^^^^^^^^^^^^^^^
///
/// error: could not compile `tixschema` (test "zz_probe") due to 1 previous error
/// ```
///
/// # A required field a bodyless method cannot carry is refused, naming the field
///
/// The same shape with the path corrected to name `widget_id`, `method` changed to `GET`, and
/// `label` left unbound — `GET` carries no body, so `label` has nowhere left to go:
///
/// ```rust,compile_fail
/// use tixschema::service_schema;
///
/// #[derive(serde::Deserialize, serde::Serialize)]
/// pub struct WidgetResponse;
///
/// #[derive(serde::Deserialize, serde::Serialize)]
/// pub enum WidgetError {
///     NotFound,
/// }
///
/// #[service_schema()]
/// pub trait WidgetService<Ctx> {
///     #[service_schema_op(http(
///         method = "GET",
///         path = "/widgets/{widget_id}",
///         ok_status = 200,
///         error_status(NotFound = 404),
///     ))]
///     async fn get_widget(
///         &self,
///         ctx: &Ctx,
///         widget_id: String,
///         filter: String,
///     ) -> Result<WidgetResponse, WidgetError>;
/// }
///
/// fn main() {}
/// ```
///
/// ```text
/// error: service_schema: operation `get_widget`'s field `filter` is required and is bound by no path placeholder
///               `GET` carries no body, so a required field must appear in the path
///   --> tests/zz_probe.rs:15:16
///    |
/// 15 |         path = "/widgets/{widget_id}",
///    |                ^^^^^^^^^^^^^^^^^^^^^^
///
/// error: could not compile `tixschema` (test "zz_probe") due to 1 previous error
/// ```
///
/// # `header_in` naming an argument that does not exist is refused, naming the parameter
///
/// `byte_range` is written nowhere in the signature:
///
/// ```rust,compile_fail
/// use tixschema::service_schema;
///
/// #[derive(serde::Deserialize, serde::Serialize)]
/// pub struct WidgetResponse;
///
/// #[derive(serde::Deserialize, serde::Serialize)]
/// pub enum WidgetError {
///     NotFound,
/// }
///
/// #[service_schema()]
/// pub trait WidgetService<Ctx> {
///     #[service_schema_op(http(
///         method = "GET",
///         path = "/widgets/{widget_id}",
///         ok_status = 200,
///         header_in("range" = byte_range),
///         error_status(NotFound = 404),
///     ))]
///     async fn get_widget(
///         &self,
///         ctx: &Ctx,
///         widget_id: String,
///     ) -> Result<WidgetResponse, WidgetError>;
/// }
///
/// fn main() {}
/// ```
///
/// ```text
/// error: service_schema: operation `get_widget` binds header "range" to a parameter named `byte_range`, and `get_widget` takes no argument by that name
///               `header_in` binds one ordinary argument beside the message; name it in the signature, or remove the binding
///   --> tests/zz_probe.rs:17:29
///    |
/// 17 |         header_in("range" = byte_range),
///    |                             ^^^^^^^^^^
///
/// error: could not compile `tixschema` (test "zz_probe") due to 1 previous error
/// ```
///
/// # A tuple success type with no `header_out` is refused, naming the requirement
///
/// The same shape returning a two-element tuple and declaring no `header_out`:
///
/// ```rust,compile_fail
/// use tixschema::service_schema;
///
/// #[derive(serde::Deserialize, serde::Serialize)]
/// pub struct WidgetResponse;
///
/// #[derive(serde::Deserialize, serde::Serialize)]
/// pub enum WidgetError {
///     NotFound,
/// }
///
/// #[service_schema()]
/// pub trait WidgetService<Ctx> {
///     #[service_schema_op(http(
///         method = "GET",
///         path = "/widgets/{widget_id}",
///         ok_status = 200,
///         error_status(NotFound = 404),
///     ))]
///     async fn get_widget(
///         &self,
///         ctx: &Ctx,
///         widget_id: String,
///     ) -> Result<(WidgetResponse, String), WidgetError>;
/// }
///
/// fn main() {}
/// ```
///
/// ```text
/// error: service_schema: operation `get_widget` returns a tuple success type and declares no `header_out`
///               name what each element after the first is with `header_out("name")`, or return the type directly
///   --> tests/zz_probe.rs:23:17
///    |
/// 23 |     ) -> Result<(WidgetResponse, String), WidgetError>;
///    |                 ^^^^^^^^^^^^^^^^^^^^^^^^
///
/// error: could not compile `tixschema` (test "zz_probe") due to 1 previous error
/// ```
///
/// # A `body = "bytes"` declaration whose signature still claims a JSON success type is refused
///
/// `body = "bytes"` requires a reply's success type to be exactly `(Vec<u8>, String)` — the bytes,
/// then their content type. The operation below still answers its own JSON type:
///
/// ```rust,compile_fail
/// use tixschema::service_schema;
///
/// #[derive(serde::Deserialize, serde::Serialize)]
/// pub struct ThumbnailResponse {
///     pub url: String,
/// }
///
/// #[derive(serde::Deserialize, serde::Serialize)]
/// pub enum ThumbnailError {
///     NotFound,
/// }
///
/// #[service_schema()]
/// pub trait ThumbnailService<Ctx> {
///     #[service_schema_op(http(
///         method = "GET",
///         path = "/thumbnails/{document_id}",
///         body = "bytes",
///         error_status(NotFound = 404),
///     ))]
///     async fn get_thumbnail(
///         &self,
///         ctx: &Ctx,
///         document_id: String,
///     ) -> Result<ThumbnailResponse, ThumbnailError>;
/// }
///
/// fn main() {}
/// ```
///
/// ```text
/// error: service_schema: `body = "bytes"` requires a success type of `(Vec<u8>, String)`
///               the operation's signature still claims a JSON success type - answer `Result<(Vec<u8>, String), Error>`, the bytes and their content type
///   --> tests/zz_probe.rs:25:17
///    |
/// 25 |     ) -> Result<ThumbnailResponse, ThumbnailError>;
///    |                 ^^^^^^^^^^^^^^^^^
///
/// error: could not compile `tixschema` (test "zz_probe") due to 1 previous error
/// ```
///
/// # A `body = "bytes"` declaration composes `header_out` onto its own tuple, body pair first
///
/// `header_out` appends one more element per entry after the bytes and their content type, in
/// declaration order — the dispatcher writes each as a response header exactly as the JSON path
/// does, and the client reads them back the same way:
///
/// ```rust
/// use tixschema::service_schema;
///
/// #[tixschema::model_schema()]
/// #[derive(serde::Deserialize, serde::Serialize)]
/// pub enum ThumbnailError {
///     NotFound,
/// }
///
/// #[service_schema()]
/// pub trait ThumbnailService<Ctx> {
///     #[service_schema_op(http(
///         method = "GET",
///         path = "/thumbnails/{document_id}",
///         body = "bytes",
///         header_out("etag"),
///         error_status(NotFound = 404),
///     ))]
///     async fn get_thumbnail(
///         &self,
///         ctx: &Ctx,
///         document_id: String,
///     ) -> Result<(Vec<u8>, String, String), ThumbnailError>;
/// }
///
/// fn main() {}
/// ```
///
/// # A `body = "bytes"` declaration with `header_out` but the wrong tuple arity is refused
///
/// One `header_out` entry requires a three-element tuple; the signature below still answers only
/// the bytes and their content type:
///
/// ```rust,compile_fail
/// use tixschema::service_schema;
///
/// #[derive(serde::Deserialize, serde::Serialize)]
/// pub enum ThumbnailError {
///     NotFound,
/// }
///
/// #[service_schema()]
/// pub trait ThumbnailService<Ctx> {
///     #[service_schema_op(http(
///         method = "GET",
///         path = "/thumbnails/{document_id}",
///         body = "bytes",
///         header_out("etag"),
///         error_status(NotFound = 404),
///     ))]
///     async fn get_thumbnail(
///         &self,
///         ctx: &Ctx,
///         document_id: String,
///     ) -> Result<(Vec<u8>, String), ThumbnailError>;
/// }
///
/// fn main() {}
/// ```
///
/// ```text
/// error: service_schema: `body = "bytes"` requires a success type of `(Vec<u8>, String)`, plus one more element per declared `header_out` entry
///               answer `Result<(Vec<u8>, String, ...), Error>` - the bytes, their content type, then each declared header's own value, in declaration order
///   --> tests/zz_probe.rs:25:17
///    |
/// 25 |     ) -> Result<(Vec<u8>, String), ThumbnailError>;
///    |                 ^^^^^^^^^^^^^^^^^
///
/// error: could not compile `tixschema` (test "zz_probe") due to 1 previous error
/// ```
///
/// # A `body = "stream"` declaration whose signature still claims a JSON success type is refused
///
/// `body = "stream"` requires a reply's success type to name `StreamedAnswer`, the seam type
/// `#[service_schema]` publishes beside the trait. The operation below still answers its own JSON
/// type:
///
/// ```rust,compile_fail
/// use tixschema::service_schema;
///
/// #[derive(serde::Deserialize, serde::Serialize)]
/// pub struct ThumbnailResponse {
///     pub url: String,
/// }
///
/// #[derive(serde::Deserialize, serde::Serialize)]
/// pub enum ContentError {
///     NotFound,
/// }
///
/// #[service_schema()]
/// pub trait ContentService<Ctx> {
///     #[service_schema_op(http(
///         method = "GET",
///         path = "/documents/{document_id}/content",
///         body = "stream",
///         error_status(NotFound = 404),
///     ))]
///     async fn get_content(
///         &self,
///         ctx: &Ctx,
///         document_id: String,
///     ) -> Result<ThumbnailResponse, ContentError>;
/// }
///
/// fn main() {}
/// ```
///
/// ```text
/// error: service_schema: `body = "stream"` requires a success type naming `StreamedAnswer`, plus one more element per declared `header_out` entry
///               answer `Result<StreamedAnswer, Error>` - the module `#[service_schema]` generates beside this trait publishes that type; reach it with a `use`, or write the module-qualified path directly; declaring `header_out` entries wraps it in a tuple with one more element per entry, in declaration order
///   --> tests/zz_probe.rs:25:17
///    |
/// 25 |     ) -> Result<ThumbnailResponse, ContentError>;
///    |                 ^^^^^^^^^^^^^^^^^
///
/// error: could not compile `tixschema` (test "zz_probe") due to 1 previous error
/// ```
///
/// # A `body = "stream"` declaration composes `header_out` onto its own answer, wrapped in a tuple
///
/// `header_out` wraps `StreamedAnswer` in a tuple with one more element per entry — the header
/// travels beside whichever arm (`Full` or `Partial`) the handler answers with, exactly as the
/// JSON path's own `header_out` composition works:
///
/// ```rust
/// use tixschema::service_schema;
///
/// #[tixschema::model_schema()]
/// #[derive(serde::Deserialize, serde::Serialize)]
/// pub enum ContentError {
///     NotFound,
/// }
///
/// #[service_schema()]
/// pub trait ContentService<Ctx> {
///     #[service_schema_op(http(
///         method = "GET",
///         path = "/documents/{document_id}/content",
///         body = "stream",
///         header_out("etag"),
///         error_status(NotFound = 404),
///     ))]
///     async fn get_content(
///         &self,
///         ctx: &Ctx,
///         document_id: String,
///     ) -> Result<(content_service_schema::StreamedAnswer, String), ContentError>;
/// }
///
/// fn main() {}
/// ```
///
/// # A `body = "stream"` declaration with `header_out` but the wrong tuple arity is refused
///
/// One `header_out` entry requires a two-element tuple; the signature below still answers the
/// bare `StreamedAnswer`:
///
/// ```rust,compile_fail
/// use tixschema::service_schema;
///
/// #[derive(serde::Deserialize, serde::Serialize)]
/// pub enum ContentError {
///     NotFound,
/// }
///
/// #[service_schema()]
/// pub trait ContentService<Ctx> {
///     #[service_schema_op(http(
///         method = "GET",
///         path = "/documents/{document_id}/content",
///         body = "stream",
///         header_out("etag"),
///         error_status(NotFound = 404),
///     ))]
///     async fn get_content(
///         &self,
///         ctx: &Ctx,
///         document_id: String,
///     ) -> Result<content_service_schema::StreamedAnswer, ContentError>;
/// }
///
/// fn main() {}
/// ```
///
/// ```text
/// error: service_schema: `body = "stream"` requires a success type naming `StreamedAnswer`, plus one more element per declared `header_out` entry
///               answer `Result<StreamedAnswer, Error>` - the module `#[service_schema]` generates beside this trait publishes that type; reach it with a `use`, or write the module-qualified path directly; declaring `header_out` entries wraps it in a tuple with one more element per entry, in declaration order
///   --> tests/zz_probe.rs:14:20
///    |
/// 14 |         header_out("etag"),
///    |                    ^^^^^^
///
/// error: could not compile `tixschema` (test "zz_probe") due to 1 previous error
/// ```
///
/// # A `body = "multipart"` declaration on a bodyless method is refused
///
/// `GET` carries no request body for parts to travel in:
///
/// ```rust,compile_fail
/// use tixschema::service_schema;
///
/// #[derive(serde::Deserialize, serde::Serialize)]
/// pub struct UploadResponse {
///     pub document_id: String,
/// }
///
/// #[derive(serde::Deserialize, serde::Serialize)]
/// pub enum UploadError {
///     TooLarge,
/// }
///
/// #[service_schema()]
/// pub trait UploadService<Ctx> {
///     #[service_schema_op(http(
///         method = "GET",
///         path = "/documents",
///         body = "multipart",
///         error_status(TooLarge = 413),
///     ))]
///     async fn upload_document(
///         &self,
///         ctx: &Ctx,
///         title: String,
///     ) -> Result<UploadResponse, UploadError>;
/// }
///
/// fn main() {}
/// ```
///
/// ```text
/// error: service_schema: operation `upload_document` declares `body = "multipart"` on a `GET`
///               `GET` carries no request body for parts to travel in; write `POST`, `PUT` or `PATCH`
///   --> tests/zz_probe.rs:16:16
///    |
/// 16 |         body = "multipart",
///    |                ^^^^^^^^^^^
///
/// error: could not compile `tixschema` (test "zz_probe") due to 1 previous error
/// ```
///
/// # A single-argument message the path does not bind is refused on a bodyless method
///
/// `req` is the author's own struct, and the path names only `document_id`:
///
/// ```rust,compile_fail
/// use tixschema::service_schema;
///
/// #[derive(serde::Deserialize, serde::Serialize)]
/// pub struct DownloadRequest {
///     pub document_id: String,
///     pub verbose: Option<bool>,
/// }
///
/// #[derive(serde::Deserialize, serde::Serialize)]
/// pub struct MediaDescriptor {
///     pub document_id: String,
/// }
///
/// #[derive(serde::Deserialize, serde::Serialize)]
/// pub enum DownloadError {
///     NotFound,
/// }
///
/// #[service_schema()]
/// pub trait MediaService<Ctx> {
///     #[service_schema_op(http(method = "GET", path = "/media/{document_id}", error_status(NotFound = 404)))]
///     async fn download(&self, ctx: &Ctx, req: DownloadRequest) -> Result<MediaDescriptor, DownloadError>;
/// }
///
/// fn main() {}
/// ```
///
/// ```text
/// error: service_schema: operation `download` takes its whole message as the one argument `req` on a `GET`
///               a `GET` carries no body, and the path does not bind `req`; this macro cannot see its fields to read them off the query string
///               declare each field as its own argument, so the message is generated and every field is read by its type
///   --> tests/zz_probe.rs:22:57
///    |
/// 22 |     async fn download(&self, ctx: &Ctx, req: DownloadRequest) -> Result<MediaDescriptor, DownloadError>;
///    |                                                         ^^^^^^^^^^^^^^^
///
/// error: could not compile `tixschema` (test "zz_probe") due to 1 previous error
/// ```
///
/// # A lone scalar argument the path does not bind is refused the same way
///
/// `q` is a plain `String`, but nothing in the path names it:
///
/// ```rust,compile_fail
/// use tixschema::service_schema;
///
/// #[derive(serde::Deserialize, serde::Serialize)]
/// pub struct SearchResult {
///     pub matched: u32,
/// }
///
/// #[derive(serde::Deserialize, serde::Serialize)]
/// pub enum SearchError {
///     TooBroad,
/// }
///
/// #[service_schema()]
/// pub trait MediaService<Ctx> {
///     #[service_schema_op(http(method = "GET", path = "/search", error_status(TooBroad = 422)))]
///     async fn search(&self, ctx: &Ctx, q: String) -> Result<SearchResult, SearchError>;
/// }
///
/// fn main() {}
/// ```
///
/// ```text
/// error: service_schema: operation `search` takes its whole message as the one argument `q` on a `GET`
///               a `GET` carries no body, and the path does not bind `q`; this macro cannot see its fields to read them off the query string
///               declare each field as its own argument, so the message is generated and every field is read by its type
///   --> tests/zz_probe.rs:15:44
///    |
/// 15 |     async fn search(&self, ctx: &Ctx, q: String) -> Result<SearchResult, SearchError>;
///    |                                            ^^^^^^
///
/// error: could not compile `tixschema` (test "zz_probe") due to 1 previous error
/// ```
///
/// # A single-argument message under `body = "multipart"` is refused
///
/// `req` carries its own fields, which this macro cannot see to write or read as parts:
///
/// ```rust,compile_fail
/// use tixschema::service_schema;
///
/// #[derive(serde::Deserialize, serde::Serialize)]
/// pub struct UploadMediaRequest {
///     pub filename: Option<String>,
///     pub mime: String,
/// }
///
/// #[derive(serde::Deserialize, serde::Serialize)]
/// pub struct UploadResponse {
///     pub document_id: String,
/// }
///
/// #[derive(serde::Deserialize, serde::Serialize)]
/// pub enum UploadError {
///     TooLarge,
/// }
///
/// #[service_schema()]
/// pub trait UploadService<Ctx> {
///     #[service_schema_op(http(method = "POST", path = "/media", body = "multipart", error_status(TooLarge = 413)))]
///     async fn upload(&self, ctx: &Ctx, req: UploadMediaRequest) -> Result<UploadResponse, UploadError>;
/// }
///
/// fn main() {}
/// ```
///
/// ```text
/// error: service_schema: operation `upload` takes its whole message as the one argument `req` under `body = "multipart"`
///               a multipart request carries its fields as text parts, and this macro cannot see `req`'s fields to write or read them
///               declare each field as its own argument beside the `part(...)` bindings
///   --> tests/zz_probe.rs:20:33
///    |
/// 20 |     async fn upload(&self, ctx: &Ctx, req: UploadMediaRequest) -> Result<UploadResponse, UploadError>;
///    |                                                 ^^^^^^^^^^^^^^^^^
///
/// error: could not compile `tixschema` (test "zz_probe") due to 1 previous error
/// ```
///
/// # A lone scalar argument under `body = "multipart"` is refused the same way
///
/// `title` is a plain `String` beside the `part("file" = file)` binding:
///
/// ```rust,compile_fail
/// use tixschema::service_schema;
///
/// #[derive(serde::Deserialize, serde::Serialize)]
/// pub struct UploadResponse {
///     pub document_id: String,
/// }
///
/// #[derive(serde::Deserialize, serde::Serialize)]
/// pub enum UploadError {
///     TooLarge,
/// }
///
/// #[service_schema()]
/// pub trait UploadService<Ctx> {
///     #[service_schema_op(http(
///         method = "POST",
///         path = "/media",
///         body = "multipart",
///         part("file" = file),
///         error_status(TooLarge = 413),
///     ))]
///     async fn upload(
///         &self,
///         ctx: &Ctx,
///         title: String,
///         file: Box<dyn upload_service_schema::BodySource + Send>,
///     ) -> Result<UploadResponse, UploadError>;
/// }
///
/// fn main() {}
/// ```
///
/// ```text
/// error: service_schema: operation `upload` takes its whole message as the one argument `title` under `body = "multipart"`
///               a multipart request carries its fields as text parts, and this macro cannot see `title`'s fields to write or read them
///               declare each field as its own argument beside the `part(...)` bindings
///   --> tests/zz_probe.rs:19:16
///    |
/// 19 |         title: String,
///    |                ^^^^^^
///
/// error: could not compile `tixschema` (test "zz_probe") due to 1 previous error
/// ```
///
/// # A `part` naming an argument the operation does not have is refused
///
/// `attachment` is written nowhere in the signature:
///
/// ```rust,compile_fail
/// use tixschema::service_schema;
///
/// #[derive(serde::Deserialize, serde::Serialize)]
/// pub struct UploadResponse {
///     pub document_id: String,
/// }
///
/// #[derive(serde::Deserialize, serde::Serialize)]
/// pub enum UploadError {
///     TooLarge,
/// }
///
/// #[service_schema()]
/// pub trait UploadService<Ctx> {
///     #[service_schema_op(http(
///         method = "POST",
///         path = "/documents",
///         body = "multipart",
///         part("file" = attachment),
///         error_status(TooLarge = 413),
///     ))]
///     async fn upload_document(
///         &self,
///         ctx: &Ctx,
///         title: String,
///     ) -> Result<UploadResponse, UploadError>;
/// }
///
/// fn main() {}
/// ```
///
/// ```text
/// error: service_schema: operation `upload_document` binds part "file" to a parameter named `attachment`, and `upload_document` takes no argument by that name
///               `part` binds one ordinary argument beside the message; name it in the signature, or remove the binding
///   --> tests/zz_probe.rs:18:24
///    |
/// 18 |         part("file" = attachment),
///    |                       ^^^^^^^^^^
///
/// error: could not compile `tixschema` (test "zz_probe") due to 1 previous error
/// ```
///
/// # A body-source-shaped argument with no `part` binding is refused
///
/// `attachment` looks like a file part - its type names `BodySource` - but nothing declares which
/// multipart part fills it, and a generated message has no `Deserialize` for it to fall back to:
///
/// ```rust,compile_fail
/// use tixschema::service_schema;
///
/// #[derive(serde::Deserialize, serde::Serialize)]
/// pub struct UploadResponse {
///     pub document_id: String,
/// }
///
/// #[derive(serde::Deserialize, serde::Serialize)]
/// pub enum UploadError {
///     TooLarge,
/// }
///
/// #[service_schema()]
/// pub trait UploadService<Ctx> {
///     #[service_schema_op(http(
///         method = "POST",
///         path = "/documents",
///         body = "multipart",
///         error_status(TooLarge = 413),
///     ))]
///     async fn upload_document(
///         &self,
///         ctx: &Ctx,
///         title: String,
///         attachment: Box<dyn upload_service_schema::BodySource + Send>,
///     ) -> Result<UploadResponse, UploadError>;
/// }
///
/// fn main() {}
/// ```
///
/// ```text
/// error: service_schema: operation `upload_document`'s argument `attachment` is a body-source handle with no `part(...)` binding
///               name it with `part("..." = attachment)`, or it has nowhere to read its bytes from - a generated message has no `Deserialize` for it to fall back to
///   --> tests/zz_probe.rs:20:21
///    |
/// 20 |         attachment: Box<dyn upload_service_schema::BodySource + Send>,
///    |                     ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^
///
/// error: could not compile `tixschema` (test "zz_probe") due to 1 previous error
/// ```
///
/// # Refusing an untagged error type mapped to more than one status
///
/// The TypeScript `http_rest` server reads a declared error's status off the Rust variant name a
/// `#[model_schema]` reader publishes for the error enum, and an enum declared `#[serde(untagged)]`
/// publishes no such name — its wire form carries nothing to read one off. A table mapping every
/// variant to the *same* status needs no reader at all and is served unchanged; one naming more
/// than one distinct status is refused here, naming the operation and the enum:
///
/// ```rust,compile_fail
/// use tixschema::{model_schema, service_schema};
///
/// #[model_schema()]
/// #[derive(serde::Deserialize, serde::Serialize)]
/// pub struct WidgetResponse;
///
/// #[model_schema()]
/// #[derive(serde::Deserialize, serde::Serialize)]
/// #[serde(untagged)]
/// pub enum WidgetError {
///     Gone(GoneDetail),
///     NotFound(NotFoundDetail),
/// }
///
/// #[model_schema()]
/// #[derive(serde::Deserialize, serde::Serialize)]
/// pub struct GoneDetail;
///
/// #[model_schema()]
/// #[derive(serde::Deserialize, serde::Serialize)]
/// pub struct NotFoundDetail;
///
/// #[service_schema()]
/// pub trait WidgetService<Ctx> {
///     #[service_schema_op(http(
///         method = "GET",
///         path = "/widgets/{widget_id}",
///         error_status(Gone = 410, NotFound = 404),
///     ))]
///     async fn get_widget(&self, ctx: &Ctx, widget_id: String) -> Result<WidgetResponse, WidgetError>;
/// }
///
/// fn main() {}
/// ```
///
/// ```text
/// error: service_schema: operation `get_widget`: `WidgetError` is `#[serde(untagged)]`, so no variant can be read off its value to pick a status
///        give the enum a tag or map every variant to one status
/// ```
fn untagged_multi_status_refusal(
    operation_ident: &Ident,
    error_status: &[(Ident, u16)],
    error_header_out_len: usize,
    outcome: &OperationOutcome,
) -> Option<syn::Error> {
    let OperationOutcome::Reply {
        error: raw_error,
        success: _success,
    } = outcome
    else {
        return None;
    };
    let error = error_declared_type(error_header_out_len, raw_error);
    if !is_recorded_untagged_enum(error) {
        return None;
    }
    let mut distinct: Vec<u16> = Vec::new();
    for (_, code) in error_status {
        if !distinct.contains(code) {
            distinct.push(*code);
        }
    }
    if distinct.len() < 2 {
        return None;
    }
    Some(syn::Error::new_spanned(
        operation_ident,
        untagged_multi_status_message(operation_ident, &type_leaf_name(error)),
    ))
}

fn build_http_binding(
    operation_ident: &Ident,
    operation: &TraitItemFn,
    raw: RawHttp,
    inputs: &OperationInputs,
    outcome: &OperationOutcome,
) -> Result<HttpBinding, syn::Error> {
    let mut refusals: Option<syn::Error> = None;

    let existing = extra_arguments(operation);
    for (name, parameter) in &raw.header_in {
        if !existing.contains_key(&written(parameter)) {
            refusals = Some(combined(
                refusals.take(),
                syn::Error::new(
                    parameter.span(),
                    unclaimed_extra_parameter_message(operation_ident, &name.value(), parameter),
                ),
            ));
        }
    }

    if let Some(refusal) = multipart_refusals(operation_ident, operation, &raw, &existing, inputs) {
        refusals = Some(combined(refusals.take(), refusal));
    }

    let path = parse_path_template(&raw.path, HTTP_PATH)?;
    if let Some(refusal) =
        placeholder_refusals(operation_ident, &raw.path, raw.method.0, &path, inputs)
    {
        refusals = Some(combined(refusals.take(), refusal));
    }

    if let Some(refusal) =
        bodyless_single_argument_refusal(operation_ident, operation, &raw, &path, inputs)
    {
        refusals = Some(combined(refusals.take(), refusal));
    }

    if let Some(refusal) = header_out_refusals(operation_ident, &raw, outcome) {
        refusals = Some(combined(refusals.take(), refusal));
    }

    if let Some(refusal) = error_header_out_refusals(operation_ident, &raw, outcome) {
        refusals = Some(combined(refusals.take(), refusal));
    }

    if let Some(refusal) = header_name_safety_refusals(operation_ident, &raw) {
        refusals = Some(combined(refusals.take(), refusal));
    }

    if let Some(refusal) = body_kind_refusals(&raw, outcome) {
        refusals = Some(combined(refusals.take(), refusal));
    }

    if let Some(refusal) = untagged_multi_status_refusal(
        operation_ident,
        &raw.error_status,
        raw.error_header_out.len(),
        outcome,
    ) {
        refusals = Some(combined(refusals.take(), refusal));
    }

    if let Some(built) = refusals {
        return Err(built);
    }

    Ok(HttpBinding {
        body_kind: raw.body.as_ref().map_or(BodyKind::Json, |(kind, _)| *kind),
        error_header_out: raw
            .error_header_out
            .into_iter()
            .map(|name| name.value())
            .collect(),
        error_status: raw.error_status,
        // A parameter absent from `existing` was refused above, and `refusals` returned `Err`
        // before this point ran, so `filter_map` drops it here.
        header_in: raw
            .header_in
            .into_iter()
            .filter_map(|(name, parameter)| {
                let ty = existing.get(&written(&parameter))?.clone();
                Some(HeaderIn {
                    name: name.value(),
                    parameter,
                    ty,
                })
            })
            .collect(),
        header_out: raw
            .header_out
            .into_iter()
            .map(|name| name.value())
            .collect(),
        method: raw.method.0,
        multipart_parts: raw
            .multipart_parts
            .into_iter()
            .filter_map(|(name, parameter)| {
                let ty = existing.get(&written(&parameter))?.clone();
                Some(MultipartPart {
                    name: name.value(),
                    parameter,
                    ty,
                })
            })
            .collect(),
        ok_status: raw.ok_status.unwrap_or_else(|| default_ok_status(outcome)),
        path,
    })
}

fn unterminated_placeholder_message((subject, end): (&str, &str)) -> String {
    format!(
        "service_schema: {subject} opens `{{` with no matching `}}`\n       \
         write `{{field}}`, closed before the {end} ends"
    )
}

fn empty_placeholder_message((subject, _end): (&str, &str)) -> String {
    format!(
        "service_schema: {subject} has an empty `{{}}`\n       \
         name the field it binds: `{{field}}`"
    )
}

fn unmatched_closing_brace_message((subject, _end): (&str, &str)) -> String {
    format!(
        "service_schema: {subject} has a `}}` with no matching `{{`\n       \
         write `{{field}}`, or escape a literal brace some other way"
    )
}

/// Splits a path template into its literal runs and `{field}` placeholders, left to right.
fn parse_path_template(
    path: &LitStr,
    subject: (&str, &str),
) -> Result<Vec<PathSegment>, syn::Error> {
    let written = path.value();
    let mut segments = Vec::new();
    let mut literal = String::new();
    let mut chars = written.chars();
    while let Some(ch) = chars.next() {
        match ch {
            '{' => {
                if !literal.is_empty() {
                    segments.push(PathSegment::Literal(mem::take(&mut literal)));
                }
                let mut name = String::new();
                loop {
                    match chars.next() {
                        Some('}') => break,
                        Some(inner) => name.push(inner),
                        None => {
                            return Err(syn::Error::new(
                                path.span(),
                                unterminated_placeholder_message(subject),
                            ));
                        }
                    }
                }
                if name.is_empty() {
                    return Err(syn::Error::new(
                        path.span(),
                        empty_placeholder_message(subject),
                    ));
                }
                segments.push(PathSegment::Placeholder(name));
            }
            '}' => {
                return Err(syn::Error::new(
                    path.span(),
                    unmatched_closing_brace_message(subject),
                ));
            }
            other => literal.push(other),
        }
    }
    if !literal.is_empty() {
        segments.push(PathSegment::Literal(literal));
    }
    Ok(segments)
}

/// Whether a field's declared type is `Option<...>`, read syntactically off the written type —
/// there being no type resolution available to a proc macro, this is the same shallow check every
/// other optional-field convention in this crate makes.
fn is_option_type(ty: &Type) -> bool {
    let Type::Path(named) = ty else {
        return false;
    };
    named
        .path
        .segments
        .last()
        .is_some_and(|segment| segment.ident == "Option")
}

/// Whether a type is the unit type `()`, or a unit struct recorded by
/// [`record_unit_struct`](crate::utils::record_unit_struct) — both write as an empty declared reply.
pub fn is_unit_type(ty: &Type) -> bool {
    matches!(ty, Type::Tuple(tuple) if tuple.elems.is_empty()) || is_recorded_unit_struct_type(ty)
}

/// Whether `ty` is written as the bare path `name`, read the same shallow, syntactic way every
/// other check here reads a type.
fn is_named_type(ty: &Type, name: &str) -> bool {
    let Type::Path(named) = ty else {
        return false;
    };
    named.path.is_ident(name)
}

/// Whether `ty` is written exactly as `Vec<u8>`.
fn is_vec_u8_type(ty: &Type) -> bool {
    let Type::Path(named) = ty else {
        return false;
    };
    let Some(last) = named.path.segments.last() else {
        return false;
    };
    if last.ident != "Vec" {
        return false;
    }
    let PathArguments::AngleBracketed(generic) = &last.arguments else {
        return false;
    };
    let mut arguments = generic.args.iter();
    match (arguments.next(), arguments.next()) {
        (Some(GenericArgument::Type(inner)), None) => is_named_type(inner, "u8"),
        _ => false,
    }
}

/// Whether `ty` is `(Vec<u8>, String)` — the shape `body = "bytes"` requires of a reply's success
/// type with no declared `header_out` — followed by exactly `header_out_len` further elements
/// where one was declared: the bytes, their content type, then each declared header's own value,
/// in declaration order.
fn is_bytes_success_shape(ty: &Type, header_out_len: usize) -> bool {
    let Type::Tuple(tuple) = ty else {
        return false;
    };
    let mut elements = tuple.elems.iter();
    match (elements.next(), elements.next()) {
        (Some(first), Some(second)) => {
            is_vec_u8_type(first)
                && is_named_type(second, "String")
                && elements.len() == header_out_len
        }
        _ => false,
    }
}

/// Whether `ty`'s last path segment is `StreamedAnswer` — the seam type `support` publishes
/// beside the trait, named either bare (`StreamedAnswer`, in scope through `use super::*` inside
/// that module) or module-qualified (`{module}::StreamedAnswer`) from the trait's own signature.
/// Read by its last segment rather than [`is_named_type`]'s single-segment match for exactly that
/// reason: `body = "bytes"`'s own tuple elements are always bare stdlib names, this one is not.
fn is_streamed_answer_type(ty: &Type) -> bool {
    let Type::Path(named) = ty else {
        return false;
    };
    named
        .path
        .segments
        .last()
        .is_some_and(|segment| segment.ident == "StreamedAnswer")
}

/// Whether `ty` is `StreamedAnswer` (bare or module-qualified) — the shape `body = "stream"`
/// requires with no declared `header_out` — or, where one was declared, a tuple whose first
/// element is that same shape, followed by exactly `header_out_len` further elements: the answer,
/// then each declared header's own value, in declaration order.
fn is_stream_success_shape(ty: &Type, header_out_len: usize) -> bool {
    if header_out_len == 0 {
        return is_streamed_answer_type(ty);
    }
    let Type::Tuple(tuple) = ty else {
        return false;
    };
    let mut elements = tuple.elems.iter();
    elements
        .next()
        .is_some_and(|first| is_streamed_answer_type(first) && elements.len() == header_out_len)
}

/// Refuses a `body = "bytes"` or `body = "stream"` declaration whose success type does not match
/// what that body kind requires: `(Vec<u8>, String)` for bytes, a bare or module-qualified
/// `StreamedAnswer` for stream — either one followed by exactly one further tuple element per
/// declared `header_out` entry, in declaration order, where one was declared. A one-way operation,
/// having no reply to shape at all, is refused under the same message either way.
fn body_kind_refusals(raw: &RawHttp, outcome: &OperationOutcome) -> Option<syn::Error> {
    let (kind, declared) = raw.body.as_ref()?;
    let header_out_len = raw.header_out.len();
    let (shape_message, shaped_correctly): (&str, bool) = match kind {
        // Neither says anything about the *response* shape: `Json` never did, and `Multipart`
        // only changes how the *request* is read - its own refusals are `multipart_refusals`'s.
        BodyKind::Json | BodyKind::Multipart => return None,
        BodyKind::Bytes => (
            BYTES_BODY_SUCCESS_SHAPE_MESSAGE,
            match outcome {
                OperationOutcome::OneWay => false,
                OperationOutcome::Reply {
                    success,
                    error: _error,
                } => is_bytes_success_shape(success, header_out_len),
            },
        ),
        BodyKind::Stream => (
            STREAM_BODY_SUCCESS_SHAPE_MESSAGE,
            match outcome {
                OperationOutcome::OneWay => false,
                OperationOutcome::Reply {
                    success,
                    error: _error,
                } => is_stream_success_shape(success, header_out_len),
            },
        ),
    };
    if shaped_correctly {
        return None;
    }
    let spanned = match outcome {
        OperationOutcome::OneWay => declared.span(),
        OperationOutcome::Reply {
            success,
            error: _error,
        } => success.span(),
    };
    Some(syn::Error::new(spanned, shape_message))
}

/// The status a success answers with where the author wrote no `ok_status`: 204 for an operation
/// with nothing to serialize, 200 for every other one.
pub fn default_ok_status(outcome: &OperationOutcome) -> u16 {
    match outcome {
        OperationOutcome::OneWay => 204,
        OperationOutcome::Reply {
            success,
            error: _error,
        } if is_unit_type(success) => 204,
        OperationOutcome::Reply {
            error: _error,
            success: _success,
        } => 200,
    }
}

fn unclaimed_extra_parameter_message(operation: &Ident, name: &str, parameter: &Ident) -> String {
    format!(
        "service_schema: operation `{operation}` binds header \"{name}\" to a parameter named \
         `{parameter}`, and `{operation}` takes no argument by that name\n       \
         `header_in` binds one ordinary argument beside the message; name it in the signature, \
         or remove the binding"
    )
}

fn unclaimed_part_parameter_message(operation: &Ident, name: &str, parameter: &Ident) -> String {
    format!(
        "service_schema: operation `{operation}` binds part \"{name}\" to a parameter named \
         `{parameter}`, and `{operation}` takes no argument by that name\n       \
         `part` binds one ordinary argument beside the message; name it in the signature, or \
         remove the binding"
    )
}

fn multipart_on_bodyless_method_message(operation: &Ident, method: HttpMethod) -> String {
    format!(
        "service_schema: operation `{operation}` declares `body = \"multipart\"` on a `{}`\n       \
         `{}` carries no request body for parts to travel in; write `POST`, `PUT` or `PATCH`",
        method.name(),
        method.name(),
    )
}

fn unbound_body_source_message(operation: &Ident, parameter: &str) -> String {
    format!(
        "service_schema: operation `{operation}`'s argument `{parameter}` is a body-source \
         handle with no `part(...)` binding\n       \
         name it with `part(\"...\" = {parameter})`, or it has nowhere to read its bytes from - \
         a generated message has no `Deserialize` for it to fall back to"
    )
}

/// Whether `ty` mentions `BodySource` anywhere in its written tokens — shallow and syntactic, the
/// same way [`names_the_context`] reads for the trait's own type parameter. What this catches: an
/// argument typed `Box<dyn BodySource + Send>` (or any wrapper naming it) that no `part(...)`
/// binding claims, which would otherwise fall through to becoming an ordinary field on the
/// generated message — and `BodySource` publishes no `Deserialize` for that field's own derive to
/// find.
fn mentions_body_source(ty: &Type) -> bool {
    fn mentions(tree: &TokenTree) -> bool {
        match tree {
            TokenTree::Group(group) => group.stream().into_iter().any(|inner| mentions(&inner)),
            TokenTree::Ident(named) => named == "BodySource",
            TokenTree::Literal(_) | TokenTree::Punct(_) => false,
        }
    }
    ty.to_token_stream().into_iter().any(|tree| mentions(&tree))
}

fn multipart_single_argument_message(operation: &Ident, argument: &Ident) -> String {
    format!(
        "service_schema: operation `{operation}` takes its whole message as the one argument \
         `{argument}` under `body = \"multipart\"`\n       \
         a multipart request carries its fields as text parts, and this macro cannot see \
         `{argument}`'s fields to write or read them\n       \
         declare each field as its own argument beside the `part(...)` bindings"
    )
}

/// The four ways a multipart declaration can be wrong at compile time, checked together since none
/// needs the others' guarantee first: a `part(...)` naming an argument the operation does not have,
/// `body = "multipart"` on a method with no request body for parts to travel in, a single-argument
/// message this macro cannot see the fields of to send or read as parts, and a body-source-shaped
/// argument no `part(...)` binding claims.
fn multipart_refusals(
    operation_ident: &Ident,
    operation: &TraitItemFn,
    raw: &RawHttp,
    existing: &HashMap<String, Type>,
    inputs: &OperationInputs,
) -> Option<syn::Error> {
    let mut refusals: Option<syn::Error> = None;
    for (name, parameter) in &raw.multipart_parts {
        if !existing.contains_key(&written(parameter)) {
            refusals = Some(combined(
                refusals.take(),
                syn::Error::new(
                    parameter.span(),
                    unclaimed_part_parameter_message(operation_ident, &name.value(), parameter),
                ),
            ));
        }
    }
    if let Some((BodyKind::Multipart, declared)) = &raw.body {
        if !raw.method.0.carries_a_body() {
            refusals = Some(combined(
                refusals.take(),
                syn::Error::new(
                    declared.span(),
                    multipart_on_bodyless_method_message(operation_ident, raw.method.0),
                ),
            ));
        }
        if let OperationInputs::Named(ty) = inputs
            && let Some(argument) = named_message_argument(operation, raw)
        {
            refusals = Some(combined(
                refusals.take(),
                syn::Error::new(
                    ty.span(),
                    multipart_single_argument_message(operation_ident, argument),
                ),
            ));
        }
    }
    let claimed: HashSet<String> = raw
        .header_in
        .iter()
        .map(|(_, parameter)| written(parameter))
        .chain(
            raw.multipart_parts
                .iter()
                .map(|(_, parameter)| written(parameter)),
        )
        .collect();
    // A sorted, owned snapshot of `existing`: a refusal's ordering must not depend on the hasher's
    // bucket order.
    let mut candidates: Vec<(&String, &Type)> = existing.iter().collect();
    candidates.sort_by_key(|(name, _)| (*name).clone());
    for (name, ty) in candidates {
        if claimed.contains(name) || !mentions_body_source(ty) {
            continue;
        }
        refusals = Some(combined(
            refusals.take(),
            syn::Error::new(
                ty.span(),
                unbound_body_source_message(operation_ident, name),
            ),
        ));
    }
    refusals
}

fn unmatched_placeholder_message(operation: &Ident, placeholder: &str) -> String {
    format!(
        "service_schema: operation `{operation}`'s path names `{{{placeholder}}}`, and its \
         message has no field named `{placeholder}`\n       \
         a path placeholder binds a same-named field on the message"
    )
}

fn unbound_required_field_message(operation: &Ident, field: &str, method: HttpMethod) -> String {
    format!(
        "service_schema: operation `{operation}`'s field `{field}` is required and is bound by \
         no path placeholder\n       \
         `{}` carries no body, so a required field must appear in the path",
        method.name(),
    )
}

/// Every placeholder the path names must match a field the message actually has, and — on a
/// method with no body to fall back to — every required field must be named by one.
fn placeholder_refusals(
    operation_ident: &Ident,
    path_literal: &LitStr,
    method: HttpMethod,
    path: &[PathSegment],
    inputs: &OperationInputs,
) -> Option<syn::Error> {
    let fields: &[(Ident, Type)] = match inputs {
        OperationInputs::Generated(fields) => fields,
        OperationInputs::Empty => &[],
        OperationInputs::Named(_) => return None,
    };
    let placeholders: Vec<&str> = path
        .iter()
        .filter_map(|segment| match segment {
            PathSegment::Placeholder(name) => Some(name.as_str()),
            PathSegment::Literal(_) => None,
        })
        .collect();

    let mut refusals: Option<syn::Error> = None;
    for &placeholder in &placeholders {
        if !fields
            .iter()
            .any(|(field, _)| written(field) == placeholder)
        {
            refusals = Some(combined(
                refusals.take(),
                syn::Error::new(
                    path_literal.span(),
                    unmatched_placeholder_message(operation_ident, placeholder),
                ),
            ));
        }
    }

    if !method.carries_a_body() {
        for (field, ty) in fields {
            let named = written(field);
            if placeholders.contains(&named.as_str()) || is_option_type(ty) {
                continue;
            }
            refusals = Some(combined(
                refusals.take(),
                syn::Error::new(
                    path_literal.span(),
                    unbound_required_field_message(operation_ident, &named, method),
                ),
            ));
        }
    }
    refusals
}

fn bodyless_single_argument_message(
    operation: &Ident,
    method: HttpMethod,
    argument: &Ident,
) -> String {
    format!(
        "service_schema: operation `{operation}` takes its whole message as the one argument \
         `{argument}` on a `{}`\n       \
         a `{}` carries no body, and the path does not bind `{argument}`; this macro cannot see \
         its fields to read them off the query string\n       \
         declare each field as its own argument, so the message is generated and every field is \
         read by its type",
        method.name(),
        method.name(),
    )
}

/// A single-argument message has no fields to read off the query string by type on a bodyless
/// method. The one shape that stays legal: a scalar the path binds whole, under its own name.
fn bodyless_single_argument_refusal(
    operation_ident: &Ident,
    operation: &TraitItemFn,
    raw: &RawHttp,
    path: &[PathSegment],
    inputs: &OperationInputs,
) -> Option<syn::Error> {
    let OperationInputs::Named(ty) = inputs else {
        return None;
    };
    if raw.method.0.carries_a_body() {
        return None;
    }
    let argument = named_message_argument(operation, raw)?;
    let placeholders: Vec<&str> = path
        .iter()
        .filter_map(|segment| match segment {
            PathSegment::Placeholder(name) => Some(name.as_str()),
            PathSegment::Literal(_) => None,
        })
        .collect();
    let bound_whole =
        is_scalar_named_type(ty) && placeholders.len() == 1 && argument == placeholders[0];
    if bound_whole {
        return None;
    }
    Some(syn::Error::new(
        ty.span(),
        bodyless_single_argument_message(operation_ident, raw.method.0, argument),
    ))
}

fn tuple_without_header_out_message(operation: &Ident) -> String {
    format!(
        "service_schema: operation `{operation}` returns a tuple success type and declares no \
         `header_out`\n       \
         name what each element after the first is with `header_out(\"name\")`, or return the \
         type directly"
    )
}

fn header_out_arity_message(operation: &Ident, declared: usize) -> String {
    let expected = declared + 1;
    let plural = if declared == 1 { "entry" } else { "entries" };
    format!(
        "service_schema: operation `{operation}` declares {declared} `header_out` {plural}, and \
         its success type is not a tuple of {expected} elements\n       \
         the tuple carries the response first, then one element per `header_out`, in declaration \
         order"
    )
}

fn header_out_on_one_way_message(operation: &Ident) -> String {
    format!(
        "service_schema: operation `{operation}` is marked `one_way` and declares `header_out`\n       \
         a one-way operation produces no reply to carry a header in"
    )
}

/// A tuple success type is explained only by `header_out`: as many entries as elements after the
/// first, in declaration order. A one-way operation has no reply to carry one in at all.
fn header_out_refusals(
    operation_ident: &Ident,
    raw: &RawHttp,
    outcome: &OperationOutcome,
) -> Option<syn::Error> {
    match outcome {
        OperationOutcome::OneWay => raw.header_out.first().map(|first| {
            syn::Error::new(first.span(), header_out_on_one_way_message(operation_ident))
        }),
        OperationOutcome::Reply {
            success,
            error: _error,
        } => {
            // `body = "bytes"` and `body = "stream"` each compose `header_out` onto their own fixed
            // shape, whose arity `body_kind_refusals` checks itself, so this check stands down.
            if matches!(raw.body, Some((BodyKind::Bytes | BodyKind::Stream, _))) {
                return None;
            }
            let tuple_arity = if let Type::Tuple(tuple) = success.as_ref() {
                (!tuple.elems.is_empty()).then(|| tuple.elems.len())
            } else {
                None
            };
            let declared = raw.header_out.len();
            let explained =
                (tuple_arity.is_none() && declared == 0) || tuple_arity == Some(declared + 1);
            if explained {
                None
            } else if tuple_arity.is_some() && declared == 0 {
                Some(syn::Error::new(
                    success.span(),
                    tuple_without_header_out_message(operation_ident),
                ))
            } else {
                Some(syn::Error::new(
                    success.span(),
                    header_out_arity_message(operation_ident, declared),
                ))
            }
        }
    }
}

fn error_tuple_without_header_out_message(operation: &Ident) -> String {
    format!(
        "service_schema: operation `{operation}` returns a tuple error type and declares no \
         `error_header_out`\n       \
         name what each element after the first is with `error_header_out(\"name\")`, or return \
         the type directly"
    )
}

fn error_header_out_arity_message(operation: &Ident, declared: usize) -> String {
    let expected = declared + 1;
    let plural = if declared == 1 { "entry" } else { "entries" };
    format!(
        "service_schema: operation `{operation}` declares {declared} `error_header_out` \
         {plural}, and its error type is not a tuple of {expected} elements\n       \
         the tuple carries the declared error first, then one element per `error_header_out`, in \
         declaration order"
    )
}

fn error_header_out_on_one_way_message(operation: &Ident) -> String {
    format!(
        "service_schema: operation `{operation}` is marked `one_way` and declares \
         `error_header_out`\n       \
         a one-way operation produces no reply and therefore no declared error to carry a header \
         in"
    )
}

/// `error_header_out`'s own twin of [`header_out_refusals`], checked against the declared error
/// instead of the success type; a one-way operation has no declared error to carry one in at all.
fn error_header_out_refusals(
    operation_ident: &Ident,
    raw: &RawHttp,
    outcome: &OperationOutcome,
) -> Option<syn::Error> {
    match outcome {
        OperationOutcome::OneWay => raw.error_header_out.first().map(|first| {
            syn::Error::new(
                first.span(),
                error_header_out_on_one_way_message(operation_ident),
            )
        }),
        OperationOutcome::Reply {
            error,
            success: _success,
        } => {
            let tuple_arity = if let Type::Tuple(tuple) = error.as_ref() {
                (!tuple.elems.is_empty()).then(|| tuple.elems.len())
            } else {
                None
            };
            let declared = raw.error_header_out.len();
            let explained =
                (tuple_arity.is_none() && declared == 0) || tuple_arity == Some(declared + 1);
            if explained {
                None
            } else if tuple_arity.is_some() && declared == 0 {
                Some(syn::Error::new(
                    error.span(),
                    error_tuple_without_header_out_message(operation_ident),
                ))
            } else {
                Some(syn::Error::new(
                    error.span(),
                    error_header_out_arity_message(operation_ident, declared),
                ))
            }
        }
    }
}

/// Whether every byte of `name` is a legal HTTP token character (RFC 9110 `tchar`): a letter, a
/// digit, or one of ``!#$%&'*+-.^_`|~``.
const fn is_tchar(byte: u8) -> bool {
    byte.is_ascii_alphanumeric()
        || matches!(
            byte,
            b'!' | b'#'
                | b'$'
                | b'%'
                | b'&'
                | b'\''
                | b'*'
                | b'+'
                | b'-'
                | b'.'
                | b'^'
                | b'_'
                | b'`'
                | b'|'
                | b'~'
        )
}

/// Whether `name` is a legal HTTP header name: a non-empty run of `tchar`s and nothing else.
fn is_http_token(name: &str) -> bool {
    !name.is_empty() && name.bytes().all(is_tchar)
}

fn illegal_header_name_message(operation: &Ident, name: &str) -> String {
    format!(
        "service_schema: operation `{operation}` declares the header name \"{name}\", which is \
         not a legal HTTP token\n       \
         a header name is letters, digits and `!#$%&'*+-.^_`|~`, RFC 9110's own `tchar` set, and \
         nothing else"
    )
}

fn reserved_header_name_message(operation: &Ident, name: &str, writes_it: &str) -> String {
    format!(
        "service_schema: operation `{operation}` declares the header name \"{name}\", which \
         {writes_it} writes itself\n       \
         name a header this transport does not already control"
    )
}

fn duplicate_header_name_message(operation: &Ident, name: &str) -> String {
    format!(
        "service_schema: operation `{operation}` declares the header name \"{name}\" twice in \
         one list\n       \
         one name cannot bind two headers within the same `header_in`, `header_out` or \
         `error_header_out` list"
    )
}

/// The reason `http_rest` already writes `name` itself, case-insensitively, or `None` where it
/// writes nothing under that name. `content-range` is reserved only on a `body = "stream"`
/// operation's success side: the transport writes it on a `206` and never on a declared error,
/// which is free to carry `bytes */<size>` on a `416`.
const fn transport_reserved_header_writer(
    name: &str,
    raw: &RawHttp,
    error_side: bool,
) -> Option<&'static str> {
    if name.eq_ignore_ascii_case("content-type") {
        return Some(
            "`json_response`, and a `body = \"bytes\"` or `body = \"stream\"` reply's own \
             content type,",
        );
    }
    if name.eq_ignore_ascii_case("content-length") {
        return Some("the HTTP transport itself");
    }
    if !error_side
        && name.eq_ignore_ascii_case("content-range")
        && matches!(raw.body, Some((BodyKind::Stream, _)))
    {
        return Some("a `body = \"stream\"` reply's own range answer");
    }
    None
}

/// Every declared header name - `header_in`, `header_out` and `error_header_out` alike - refused
/// for an illegal token or a name `http_rest` already writes itself.
fn header_name_safety_refusals(operation_ident: &Ident, raw: &RawHttp) -> Option<syn::Error> {
    let mut refusals: Option<syn::Error> = None;
    let named: Vec<(&LitStr, bool)> = raw
        .header_in
        .iter()
        .map(|(name, _)| (name, false))
        .chain(raw.header_out.iter().map(|name| (name, false)))
        .chain(raw.error_header_out.iter().map(|name| (name, true)))
        .collect();
    for (literal, error_side) in named {
        let name = literal.value();
        if !is_http_token(&name) {
            refusals = Some(combined(
                refusals.take(),
                syn::Error::new(
                    literal.span(),
                    illegal_header_name_message(operation_ident, &name),
                ),
            ));
            continue;
        }
        if let Some(writes_it) = transport_reserved_header_writer(&name, raw, error_side) {
            refusals = Some(combined(
                refusals.take(),
                syn::Error::new(
                    literal.span(),
                    reserved_header_name_message(operation_ident, &name, writes_it),
                ),
            ));
        }
    }
    let header_in_names: Vec<&LitStr> = raw.header_in.iter().map(|(name, _)| name).collect();
    for list in [
        header_in_names.as_slice(),
        raw.header_out.iter().collect::<Vec<_>>().as_slice(),
        raw.error_header_out.iter().collect::<Vec<_>>().as_slice(),
    ] {
        duplicate_within_list_refusals(operation_ident, list, &mut refusals);
    }
    refusals
}

/// A name declared twice within one `header_in`/`header_out`/`error_header_out` list is refused;
/// the same name echoed across two different lists (an echoed request header) is legal.
fn duplicate_within_list_refusals(
    operation_ident: &Ident,
    names: &[&LitStr],
    refusals: &mut Option<syn::Error>,
) {
    let mut seen: Vec<String> = Vec::new();
    for literal in names {
        let lowered = literal.value().to_ascii_lowercase();
        if seen.contains(&lowered) {
            *refusals = Some(combined(
                refusals.take(),
                syn::Error::new(
                    literal.span(),
                    duplicate_header_name_message(operation_ident, &literal.value()),
                ),
            ));
        } else {
            seen.push(lowered);
        }
    }
}

fn context_on_the_wire_message(operation: &Ident, context: &Ident) -> String {
    format!(
        "service_schema: operation `{operation}` puts the context type `{context}` on the wire\n       \
         the context reaches no message and no schema, so it belongs in neither the arguments nor \
         either result arm"
    )
}

fn duplicate_ts_name_message(
    service: &Ident,
    spelling: &str,
    taken: &Ident,
    second: &Ident,
) -> String {
    format!(
        "service_schema: trait `{service}` spells two operations `{spelling}` in TypeScript\n       \
         `{taken}` and `{second}` differ in Rust and collide once camelCased"
    )
}

fn duplicate_wire_name_message(
    service: &Ident,
    carried: &str,
    taken: &Ident,
    second: &Ident,
) -> String {
    format!(
        "service_schema: trait `{service}` carries the wire name `{carried}` on two operations\n       \
         `{taken}` and `{second}` would be indistinguishable on the wire; move one with \
         `#[service_schema_op(message = \"...\")]`"
    )
}

/// The message declared for one operation, or nothing where its one argument already is the
/// message.
fn generated_message(operation: &OperationDef) -> Option<GeneratedMessage> {
    let fields = match &operation.inputs {
        OperationInputs::Named(_) => return None,
        OperationInputs::Empty => Vec::new(),
        OperationInputs::Generated(arguments) => arguments.clone(),
    };
    Some(GeneratedMessage {
        declared_for: operation.ident.clone(),
        fields,
        ident: operation.generated_message_ident()?,
    })
}

fn generated_message_collision_message(
    operation: &Ident,
    declared: &Ident,
    taken: &Ident,
) -> String {
    format!(
        "service_schema: operation `{operation}` names no message, so `{declared}` is declared \
         for it, and operation `{taken}` already names a type spelled `{declared}`\n       \
         one name cannot carry two declarations; rename the operation, or have it take the \
         existing `{declared}` as its one argument"
    )
}

/// A message the macro declares lands beside the trait, so a type of that name written there
/// already would be declared twice, and the compiler would report a duplicate definition against
/// a declaration the author never wrote. What is visible from here is the service itself: a name
/// another operation writes as its message or as a result arm is a type the author declared, and
/// colliding with one is refused by name.
fn generated_message_collisions(service: &ServiceDef) -> Option<syn::Error> {
    let mut refusals: Option<syn::Error> = None;
    for declared in &service.generated_messages {
        let Some(taken) = service
            .operations
            .iter()
            .filter(|other| other.ident != declared.declared_for)
            .find(|other| {
                wire_types(other)
                    .into_iter()
                    .any(|named| unqualified_name(named) == Some(&declared.ident))
            })
        else {
            continue;
        };
        refusals = Some(combined(
            refusals.take(),
            syn::Error::new(
                declared.ident.span(),
                generated_message_collision_message(
                    &declared.declared_for,
                    &declared.ident,
                    &taken.ident,
                ),
            ),
        ));
    }
    refusals
}

/// Whether a type names the context anywhere inside it, `Ctx` and `Vec<Ctx>` alike. The context is
/// a type parameter of the trait, so an occurrence of its name in a message or a result arm is the
/// context itself rather than a coincidence.
fn names_the_context(declared: &Type, context: &Ident) -> bool {
    fn mentions(tree: &TokenTree, context: &Ident) -> bool {
        match tree {
            TokenTree::Group(group) => group
                .stream()
                .into_iter()
                .any(|inner| mentions(&inner, context)),
            TokenTree::Ident(named) => named == context,
            TokenTree::Literal(_) | TokenTree::Punct(_) => false,
        }
    }
    declared
        .to_token_stream()
        .into_iter()
        .any(|tree| mentions(&tree, context))
}

fn plain_argument_name_message(operation: &Ident) -> String {
    format!(
        "service_schema: operation `{operation}` takes an argument that is not a plain name\n       \
         an argument's name becomes a field on the message declared from the argument list"
    )
}

/// The rules that can only be checked once every operation has been read: no wire name and no
/// TypeScript spelling is carried by two operations, the context reaches neither the message nor
/// either result arm, and no type on the wire reaches a JSON value.
fn service_refusals(service: &ServiceDef) -> Option<syn::Error> {
    let mut refusals: Option<syn::Error> = None;
    let mut wire_names: HashMap<&str, &Ident> = HashMap::new();
    let mut ts_names: HashMap<&str, &Ident> = HashMap::new();
    for operation in &service.operations {
        if let Some(taken) = wire_names.insert(operation.wire_name.as_str(), &operation.ident) {
            refusals = Some(combined(
                refusals.take(),
                syn::Error::new(
                    operation.ident.span(),
                    duplicate_wire_name_message(
                        &service.ident,
                        &operation.wire_name,
                        taken,
                        &operation.ident,
                    ),
                ),
            ));
        }
        if let Some(taken) = ts_names.insert(operation.ts_name.as_str(), &operation.ident) {
            refusals = Some(combined(
                refusals.take(),
                syn::Error::new(
                    operation.ident.span(),
                    duplicate_ts_name_message(
                        &service.ident,
                        &operation.ts_name,
                        taken,
                        &operation.ident,
                    ),
                ),
            ));
        }
        for declared in wire_types(operation) {
            if names_the_context(declared, &service.context_param) {
                refusals = Some(combined(
                    refusals.take(),
                    syn::Error::new(
                        declared.span(),
                        context_on_the_wire_message(&operation.ident, &service.context_param),
                    ),
                ));
            }
        }
        for refusal in any_json_refusals(operation) {
            refusals = Some(combined(refusals.take(), refusal));
        }
    }
    if let Some(collisions) = generated_message_collisions(service) {
        refusals = Some(combined(refusals.take(), collisions));
    }
    refusals
}

/// The refusal of each type `operation` puts on the wire that reaches `serde_json::Value` or
/// `serde_json::Map` written by its full path, spanned on the type as written. A bare name is asked
/// of the compiler instead ([`any_json_checks`]).
fn any_json_refusals(operation: &OperationDef) -> Vec<syn::Error> {
    json_positions(operation)
        .into_iter()
        .filter_map(|(position, declared)| {
            let message = any_json_message(operation, &position, any_json_named(declared)?);
            Some(syn::Error::new_spanned(declared, message))
        })
        .collect()
}

/// The check, beside the trait, of each `Value` and `Map` a type `service` puts on the wire writes
/// by its bare name: the build fails with the refusal of [`any_json_refusals`] where the name is
/// `serde_json`'s type. The context and a name the crate declared a type under above are that
/// type.
pub fn any_json_checks(service: &ServiceDef) -> Vec<TokenStream> {
    let context = service.context_param.to_string();
    let kept = |name: &str| context == name || is_declared_ident(name);
    let parameters = [context.clone()];
    service
        .operations
        .iter()
        .flat_map(|operation| {
            json_positions(operation)
                .into_iter()
                .flat_map(|(position, declared)| {
                    any_json_bare(declared, kept, &parameters)
                        .into_iter()
                        .map(|(name, probed)| {
                            any_json_check(
                                name,
                                probed,
                                &any_json_message(operation, &position, name),
                            )
                        })
                        .collect::<Vec<_>>()
                })
                .collect::<Vec<_>>()
        })
        .collect()
}

/// The refusal of `name`, `serde_json`'s `Value` or `Map`, reached at `position` of `operation`.
fn any_json_message(operation: &OperationDef, position: &str, name: &str) -> String {
    let subject = format!("operation `{}`: {position}", operation.ident);
    format!(
        "service_schema: {}",
        undescribable_std_message(&subject, &UndescribableStd::AnyJson(name))
    )
}

/// Every type `operation` puts on the wire, beside the position a refusal names it by: the message
/// it names, each header and part it binds, and both arms of its reply, a tuple that carries
/// headers taken apart. The message declared from several arguments is a `#[model_schema()]`
/// struct, refused by that expansion.
fn json_positions(operation: &OperationDef) -> Vec<(String, &Type)> {
    let mut positions = Vec::new();
    if let OperationInputs::Named(declared) = &operation.inputs {
        positions.push(("the request".to_owned(), declared.as_ref()));
    }
    let binding = operation.http.as_ref();
    for header in binding.into_iter().flat_map(|http| &http.header_in) {
        positions.push((format!("request header `{}`", header.name), &header.ty));
    }
    for part in binding.into_iter().flat_map(|http| &http.multipart_parts) {
        positions.push((format!("request part `{}`", part.name), &part.ty));
    }
    if let OperationOutcome::Reply { error, success } = &operation.outcome {
        let header_out = mapped_or_default(binding, |http| http.header_out.as_slice());
        let error_header_out = mapped_or_default(binding, |http| http.error_header_out.as_slice());
        positions.extend(arm_positions("the reply", "reply", success, header_out));
        positions.extend(arm_positions("the fault", "fault", error, error_header_out));
    }
    positions
}

/// A result arm's positions: the arm itself, or, where `headers` are declared, the tuple's trailing
/// elements as those headers, in order, and every element ahead of them as the arm.
fn arm_positions<'op>(
    arm: &str,
    side: &str,
    answered: &'op Type,
    headers: &[String],
) -> Vec<(String, &'op Type)> {
    let Some(elements) = tuple_elements(answered).filter(|_| !headers.is_empty()) else {
        return vec![(arm.to_owned(), answered)];
    };
    let ahead = elements.len().saturating_sub(headers.len());
    elements
        .iter()
        .enumerate()
        .map(|(index, element)| {
            let position = index
                .checked_sub(ahead)
                .and_then(|at| headers.get(at))
                .map_or_else(|| arm.to_owned(), |name| format!("{side} header `{name}`"));
            (position, element)
        })
        .collect()
}

/// The name a type is written with, where that name is the one that resolves in the scope a
/// generated message lands in: a path of one segment, unqualified and carrying no arguments.
/// Anything else — `crate::messages::SweepRequest`, `Vec<SweepRequest>` — names something a
/// declaration beside the trait does not collide with.
fn unqualified_name(declared: &Type) -> Option<&Ident> {
    let Type::Path(named) = declared else {
        return None;
    };
    if named.qself.is_some() || named.path.segments.len() != 1 {
        return None;
    }
    let only = named.path.segments.first()?;
    only.arguments.is_none().then_some(&only.ident)
}

/// Every type an operation puts on the wire: the message it receives, and both arms of the reply
/// it answers with.
fn wire_types(operation: &OperationDef) -> Vec<&Type> {
    let mut carried: Vec<&Type> = match &operation.inputs {
        OperationInputs::Empty => Vec::new(),
        OperationInputs::Generated(arguments) => {
            arguments.iter().map(|(_, declared)| declared).collect()
        }
        OperationInputs::Named(declared) => vec![declared.as_ref()],
    };
    match &operation.outcome {
        OperationOutcome::OneWay => (),
        OperationOutcome::Reply { error, success } => {
            carried.push(success.as_ref());
            carried.push(error.as_ref());
        }
    }
    carried
}

/// The success and error arms of a `Result<Success, Error>`, or `None` for anything else — a bare
/// value, a unit, or a `Result` that names only one arm.
fn result_arms(answered: &Type) -> Option<(Type, Type)> {
    let Type::Path(named) = answered else {
        return None;
    };
    let last = named.path.segments.last()?;
    if last.ident != "Result" {
        return None;
    }
    let PathArguments::AngleBracketed(declared) = &last.arguments else {
        return None;
    };
    let mut arms = Vec::new();
    for argument in &declared.args {
        let GenericArgument::Type(arm) = argument else {
            continue;
        };
        arms.push(arm.clone());
    }
    let [success, error] = arms.as_slice() else {
        return None;
    };
    Some((success.clone(), error.clone()))
}
