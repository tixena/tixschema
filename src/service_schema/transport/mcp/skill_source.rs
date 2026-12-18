//! The skills an application lists and serves while the server runs, in the Rust dispatcher of a
//! service that declares `mcp(skill_source)`: the trait the application implements, the checks a
//! listed skill passes, `skills/list`, `skills/get` and `resources/read` of a sourced skill, and the
//! two tools that reach every skill of the endpoint, `mcp_list_skills` and `mcp_read_skill`.

use super::groups::SKILL_DESCRIPTION;
use crate::service_schema::skills::{NAME_LIMIT, RESERVED_SKILL_NAME};
use proc_macro2::TokenStream;
use quote::quote;
use syn::Ident;

/// The description of `mcp_list_skills`.
pub const LIST_SKILLS_DESCRIPTION: &str = "This server has skills: instructions for doing a task the way this server expects. Call this tool before you start a task this server may have a skill for. It answers each skill you may use, with what it is for. Then call `mcp_read_skill` with the name of the one that fits, and follow what it says.";

/// The description of `mcp_read_skill`.
pub const READ_SKILL_DESCRIPTION: &str = "Answers the instructions of one skill of this server, or one of the files those instructions name. Call `mcp_list_skills` first to learn the names.";

/// The most characters a skill's description holds.
const DESCRIPTION_LIMIT: usize = 1024;

/// What a module whose service declares `mcp(skill_source)` adds, as its types and the functions
/// it answers with; nothing for a module that declares none.
pub(super) fn module_items(
    sourced: bool,
    module: &Ident,
    grouped: bool,
) -> (TokenStream, TokenStream) {
    if sourced {
        (types(), functions(module, grouped))
    } else {
        (TokenStream::new(), TokenStream::new())
    }
}

/// The types a sourced module adds: the failure of a source, a listed skill, a file, the source and
/// the context that leads to it.
fn types() -> TokenStream {
    quote! {
        /// The source of the skills could not answer.
        #[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
        #[non_exhaustive]
        pub struct McpSkillSourceFailed;

        impl McpSkillSourceFailed {
            /// The failure a source answers when it cannot read its data.
            pub const fn new() -> Self {
                Self
            }
        }

        /// One skill the source lists for a caller.
        #[derive(Clone, Debug, Eq, PartialEq)]
        #[non_exhaustive]
        pub struct McpSourcedSkill {
            /// What the skill is for and when to use it, at most 1024 characters.
            pub description: ::std::string::String,
            /// The paths of the skill's files other than `SKILL.md`, relative to its root.
            pub files: ::std::vec::Vec<::std::string::String>,
            /// The skill's name, by the Agent Skills rules.
            pub name: ::std::string::String,
        }

        impl McpSourcedSkill {
            /// A skill named `name`, described by `description`, whose other files are `files`.
            pub const fn new(
                name: ::std::string::String,
                description: ::std::string::String,
                files: ::std::vec::Vec<::std::string::String>,
            ) -> Self {
                Self { description, files, name }
            }
        }

        /// One file of a skill.
        #[derive(Clone, Debug, Eq, PartialEq)]
        #[non_exhaustive]
        pub enum McpSkillFile {
            /// Bytes, with their content type.
            Blob {
                /// The file's bytes.
                bytes: ::std::vec::Vec<u8>,
                /// Their content type, such as `image/png`.
                content_type: ::std::string::String,
            },
            /// Text. For `SKILL.md`, the instructions with no frontmatter.
            Text(::std::string::String),
        }

        /// Lists and serves, for each caller, the skills kept outside the program.
        pub trait McpSkillSource<Ctx> {
            /// The skills the caller of this request may use.
            fn listed(&self, ctx: &Ctx) -> impl ::core::future::Future<Output = ::core::result::Result<::std::vec::Vec<McpSourcedSkill>, McpSkillSourceFailed>> + ::core::marker::Send;

            /// The file at `path`, relative to the root of the skill `name`, or `None` where the
            /// skill holds no such file. Called only for a name `listed` answered for this caller,
            /// and a path that is `SKILL.md` or one of the files `listed` gave for it.
            fn read(&self, ctx: &Ctx, name: &str, path: &str) -> impl ::core::future::Future<Output = ::core::result::Result<::core::option::Option<McpSkillFile>, McpSkillSourceFailed>> + ::core::marker::Send;
        }

        /// A request context that leads to the source of the skills.
        pub trait McpSkilled: ::core::marker::Sized {
            /// The source.
            type Skills: McpSkillSource<Self> + ::core::marker::Sync;

            /// The source of this request.
            fn skill_source(&self) -> &Self::Skills;
        }
    }
}

/// The functions a sourced module answers with. `grouped` adds the `tools/list` of a module with
/// groups, which the groups answer, with the two tools put after theirs.
fn functions(module: &Ident, grouped: bool) -> TokenStream {
    let checks = checks();
    let reads = reads();
    let tools = tools();
    let reading = reading(module);
    let answer = answer(grouped);
    quote! {
        #checks
        #reads
        #tools
        #reading
        #answer
    }
}

fn checks() -> TokenStream {
    let limit = NAME_LIMIT;
    let described = DESCRIPTION_LIMIT;
    let reserved = RESERVED_SKILL_NAME;
    quote! {
        /// Whether `name` is a skill name: 1 to 64 characters of `a-z`, `0-9` and `-`, with no
        /// `-` at either end and no two together.
        pub fn skill_name_allowed(name: &str) -> bool {
            (1..=#limit).contains(&name.chars().count())
                && name.chars().all(|letter| letter.is_ascii_lowercase() || letter.is_ascii_digit() || letter == '-')
                && !name.starts_with('-')
                && !name.ends_with('-')
                && !name.contains("--")
        }

        /// Whether `path` names a file inside a skill's root: not empty, no leading `/`, no `\`,
        /// and no segment that is empty, `.` or `..`.
        pub fn skill_path_allowed(path: &str) -> bool {
            !path.is_empty()
                && !path.starts_with('/')
                && !path.contains('\\')
                && path.split('/').all(|segment| !matches!(segment, "" | "." | ".."))
        }

        /// Whether the source's `skill` is listed: a skill name other than the skill of the
        /// groups', a description of 1 to 1024 characters, and files whose paths are allowed, are
        /// not `SKILL.md` and are not written twice.
        fn sourced_skill_allowed(skill: &McpSourcedSkill) -> bool {
            skill_name_allowed(&skill.name)
                && skill.name != #reserved
                && (1..=#described).contains(&skill.description.chars().count())
                && skill.files.iter().enumerate().all(|(at, path)| {
                    skill_path_allowed(path)
                        && path != "SKILL.md"
                        && !skill.files.iter().take(at).any(|earlier| earlier == path)
                })
        }

        /// The names of the skills the endpoint answers itself: its folders', its operations' and
        /// the skill of the groups.
        fn held_skill_names(endpoint: &McpEndpoint) -> ::std::vec::Vec<::std::string::String> {
            let mut names: ::std::vec::Vec<::std::string::String> = endpoint
                .catalogs()
                .iter()
                .flat_map(|catalog| catalog()["skills"].as_array().cloned().unwrap_or_default())
                .filter_map(|skill| skill["frontmatter"]["name"].as_str().map(::std::borrow::ToOwned::to_owned))
                .collect();
            if tools_listed(endpoint) {
                names.push(::std::borrow::ToOwned::to_owned(#reserved));
            }
            names
        }

        /// The `-32603` of a source that could not answer.
        fn skills_unread() -> ::serde_json::Value {
            error_object(-32603, "The skills could not be read.", ::core::option::Option::None)
        }

        /// The skills the source lists for the caller of `ctx` that the endpoint answers, in name
        /// order: each that passes `sourced_skill_allowed` and whose name no skill of the endpoint
        /// and no earlier one holds.
        async fn sourced_skills<Ctx>(endpoint: &McpEndpoint, ctx: &Ctx) -> ::core::result::Result<::std::vec::Vec<McpSourcedSkill>, ::serde_json::Value>
        where
            Ctx: McpSkilled + ::core::marker::Sync,
        {
            let mut listed = McpSkillSource::listed(ctx.skill_source(), ctx)
                .await
                .map_err(|_failed| skills_unread())?;
            listed.sort_by(|left, right| left.name.cmp(&right.name));
            let mut held = held_skill_names(endpoint);
            let mut kept = ::std::vec::Vec::new();
            for skill in listed {
                if sourced_skill_allowed(&skill) && !held.contains(&skill.name) {
                    held.push(skill.name.clone());
                    kept.push(skill);
                }
            }
            ::core::result::Result::Ok(kept)
        }
    }
}

fn reads() -> TokenStream {
    quote! {
        /// `text` as YAML reads it back: a JSON string.
        fn skill_json_string(text: &str) -> ::std::string::String {
            let mut written = ::std::string::String::from("\"");
            for letter in text.chars() {
                match letter {
                    '"' => written.push_str("\\\""),
                    '\\' => written.push_str("\\\\"),
                    '\n' => written.push_str("\\n"),
                    '\r' => written.push_str("\\r"),
                    '\t' => written.push_str("\\t"),
                    control if u32::from(control) < 0x20 => {
                        written.push_str(&::std::format!("\\u{:04x}", u32::from(control)));
                    }
                    other => written.push(other),
                }
            }
            written.push('"');
            written
        }

        /// The frontmatter the transport writes ahead of a sourced `SKILL.md`: the name, written
        /// plain where YAML reads it as text, and the description as a JSON string.
        fn skill_frontmatter(name: &str, description: &str) -> ::std::string::String {
            let reads_as_text = !name.starts_with(|letter: char| letter.is_ascii_digit())
                && !matches!(name, "null" | "true" | "false" | "yes" | "no" | "on" | "off" | "y" | "n");
            let written_name = if reads_as_text { name.to_owned() } else { skill_json_string(name) };
            ::std::format!("---\nname: {}\ndescription: {}\n---\n\n", written_name, skill_json_string(description))
        }

        /// What `resources/read` answers for the file at `path` of the sourced `skill`, and the
        /// bytes its digest covers; `None` where the source holds no such file.
        async fn sourced_file<Ctx>(
            ctx: &Ctx,
            skill: &McpSourcedSkill,
            path: &str,
        ) -> ::core::result::Result<::core::option::Option<(::serde_json::Value, ::std::vec::Vec<u8>)>, ::serde_json::Value>
        where
            Ctx: McpSkilled + ::core::marker::Sync,
        {
            let read = McpSkillSource::read(ctx.skill_source(), ctx, &skill.name, path)
                .await
                .map_err(|_failed| skills_unread())?;
            let uri = ::std::format!("skill://{}/{}", skill.name, path);
            ::core::result::Result::Ok(read.map(|file| match file {
                McpSkillFile::Text(text) => {
                    let written = if path == "SKILL.md" {
                        ::std::format!("{}{}", skill_frontmatter(&skill.name, &skill.description), text)
                    } else {
                        text
                    };
                    let bytes = written.as_bytes().to_vec();
                    (::serde_json::json!({ "uri": uri, "mimeType": "text/markdown", "text": written }), bytes)
                }
                McpSkillFile::Blob { bytes, content_type } => (
                    ::serde_json::json!({ "uri": uri, "mimeType": content_type, "blob": base64_encoded(&bytes) }),
                    bytes,
                ),
            }))
        }

        /// The entry of the sourced `skill` for the caller of `ctx`: each of its files read, with
        /// its digest and size; `None` where the source holds one of them no more.
        async fn sourced_entry<Ctx>(ctx: &Ctx, skill: &McpSourcedSkill) -> ::core::result::Result<::core::option::Option<::serde_json::Value>, ::serde_json::Value>
        where
            Ctx: McpSkilled + ::core::marker::Sync,
        {
            let mut files = ::std::vec::Vec::new();
            for path in ::core::iter::once("SKILL.md").chain(skill.files.iter().map(::std::string::String::as_str)) {
                let ::core::option::Option::Some((_content, bytes)) = sourced_file(ctx, skill, path).await? else {
                    return ::core::result::Result::Ok(::core::option::Option::None);
                };
                files.push(::serde_json::json!({
                    "digest": skill_digest(&bytes),
                    "size": bytes.len(),
                    "uri": ::std::format!("skill://{}/{}", skill.name, path),
                }));
            }
            ::core::result::Result::Ok(::core::option::Option::Some(::serde_json::json!({
                "frontmatter": { "description": skill.description, "name": skill.name },
                "resources": files,
                "uri": ::std::format!("skill://{}/SKILL.md", skill.name),
            })))
        }

        /// The entries of every sourced skill the caller of `ctx` may use, in name order.
        async fn sourced_entries<Ctx>(endpoint: &McpEndpoint, ctx: &Ctx) -> ::core::result::Result<::std::vec::Vec<::serde_json::Value>, ::serde_json::Value>
        where
            Ctx: McpSkilled + ::core::marker::Sync,
        {
            let mut entries = ::std::vec::Vec::new();
            for skill in sourced_skills(endpoint, ctx).await? {
                if let ::core::option::Option::Some(entry) = sourced_entry(ctx, &skill).await? {
                    entries.push(entry);
                }
            }
            ::core::result::Result::Ok(entries)
        }

        /// `listed`, a `skills/list` the services answered, with the sourced skills after theirs:
        /// not cached, since they are the caller's.
        fn with_sourced(mut listed: ::serde_json::Value, entries: ::std::vec::Vec<::serde_json::Value>) -> ::serde_json::Value {
            if let ::core::option::Option::Some(items) = listed["skills"].as_array_mut() {
                items.extend(entries);
            }
            listed["ttlMs"] = ::serde_json::json!(0_u64);
            listed["cacheScope"] = ::serde_json::json!("private");
            listed
        }
    }
}

fn tools() -> TokenStream {
    let list_description = LIST_SKILLS_DESCRIPTION;
    let read_description = READ_SKILL_DESCRIPTION;
    quote! {
        /// `mcp_list_skills` and `mcp_read_skill`.
        fn skill_tools() -> [::serde_json::Value; 2] {
            [
                ::serde_json::json!({
                    "annotations": { "readOnlyHint": true },
                    "description": #list_description,
                    "inputSchema": { "additionalProperties": false, "properties": {}, "required": [], "type": "object" },
                    "name": "mcp_list_skills",
                    "title": "Mcp List Skills",
                }),
                ::serde_json::json!({
                    "annotations": { "readOnlyHint": true },
                    "description": #read_description,
                    "inputSchema": {
                        "additionalProperties": false,
                        "properties": {
                            "name": { "type": "string" },
                            "path": { "default": "SKILL.md", "type": "string" },
                        },
                        "required": ["name"],
                        "type": "object",
                    },
                    "name": "mcp_read_skill",
                    "title": "Mcp Read Skill",
                }),
            ]
        }

        /// `listed`, a `tools/list`, with the two tools of the skills after the tools of the
        /// groups and ahead of the services'.
        fn with_skill_tools(mut listed: ::serde_json::Value) -> ::serde_json::Value {
            if let ::core::option::Option::Some(items) = listed["tools"].as_array_mut() {
                let at = items
                    .iter()
                    .take_while(|tool| matches!(tool["name"].as_str(), ::core::option::Option::Some("mcp_list_groups" | "mcp_enable_group" | "mcp_disable_group")))
                    .count();
                for (offset, tool) in skill_tools().into_iter().enumerate() {
                    items.insert(at + offset, tool);
                }
            }
            listed
        }

    }
}

fn reading(module: &Ident) -> TokenStream {
    let reserved = RESERVED_SKILL_NAME;
    let group_description = SKILL_DESCRIPTION;
    quote! {
        /// Every skill `skills/list` answers the caller of `ctx`, by name, with the paths of its
        /// files and its description, in that order: the skill of the groups, the services' and
        /// the sourced ones.
        async fn skills_held<Ctx>(endpoint: &McpEndpoint, ctx: &Ctx) -> ::core::result::Result<::std::vec::Vec<(::std::string::String, ::std::string::String, ::std::vec::Vec<::std::string::String>)>, ::serde_json::Value>
        where
            Ctx: McpSkilled + ::core::marker::Sync,
        {
            let mut held = ::std::vec::Vec::new();
            if tools_listed(endpoint) {
                held.push((
                    ::std::borrow::ToOwned::to_owned(#reserved),
                    ::std::borrow::ToOwned::to_owned(#group_description),
                    ::std::vec![::std::borrow::ToOwned::to_owned("SKILL.md")],
                ));
            }
            for catalog in endpoint.catalogs() {
                for skill in catalog()["skills"].as_array().cloned().unwrap_or_default() {
                    let name = skill["frontmatter"]["name"].as_str().unwrap_or_default().to_owned();
                    let description = skill["frontmatter"]["description"].as_str().unwrap_or_default().to_owned();
                    let root = ::std::format!("skill://{name}/");
                    let paths = skill["resources"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|file| file["uri"].as_str()?.strip_prefix(root.as_str()).map(::std::borrow::ToOwned::to_owned))
                        .collect();
                    held.push((name, description, paths));
                }
            }
            for skill in sourced_skills(endpoint, ctx).await? {
                let paths = ::core::iter::once(::std::borrow::ToOwned::to_owned("SKILL.md"))
                    .chain(skill.files.iter().cloned())
                    .collect();
                held.push((skill.name, skill.description, paths));
            }
            ::core::result::Result::Ok(held)
        }

        /// `mcp_list_skills`: the name and description of each skill `skills/list` answers.
        async fn listed_skills_tool<Ctx>(endpoint: &McpEndpoint, ctx: &Ctx) -> ::core::result::Result<::serde_json::Value, ::serde_json::Value>
        where
            Ctx: McpSkilled + ::core::marker::Sync,
        {
            let skills: ::std::vec::Vec<::serde_json::Value> = skills_held(endpoint, ctx)
                .await?
                .into_iter()
                .map(|(name, description, _paths)| ::serde_json::json!({ "description": description, "name": name }))
                .collect();
            ::core::result::Result::Ok(completed(
                ::core::option::Option::Some(::serde_json::json!({ "skills": skills })),
                ::core::option::Option::None,
            ))
        }

        /// The URI `mcp_read_skill` asks for with `arguments`, or the tool result of the
        /// `failed-validation` fault that names `name` or `path`.
        fn asked_skill_file(
            arguments: &::serde_json::Value,
            held: &[(::std::string::String, ::std::string::String, ::std::vec::Vec<::std::string::String>)],
        ) -> ::core::result::Result<::std::string::String, ::serde_json::Value> {
            let refused = |field: &str, detail: &str| {
                fault_result($crate::#module::ServiceFault::failed_validation(
                    "mcp_read_skill",
                    ::std::vec![$crate::#module::ServiceFaultIssue::new(::core::option::Option::Some(field), detail)],
                ))
            };
            let ::core::option::Option::Some((name, _description, paths)) = arguments["name"]
                .as_str()
                .and_then(|asked| held.iter().find(|skill| skill.0 == asked))
            else {
                return ::core::result::Result::Err(refused("name", "not the name of a skill of this server"));
            };
            let path = arguments.get("path").map_or(::core::option::Option::Some("SKILL.md"), ::serde_json::Value::as_str);
            match path.filter(|path| paths.iter().any(|held_path| held_path == path)) {
                ::core::option::Option::Some(path) => ::core::result::Result::Ok(::std::format!("skill://{name}/{path}")),
                ::core::option::Option::None => ::core::result::Result::Err(refused("path", "not a file of the skill")),
            }
        }

        /// The tool result of `mcp_read_skill`, from the `resources/read` result of the file: one
        /// text block of the text as it is, or one resource block of the bytes.
        fn skill_tool_result(read: ::serde_json::Value) -> ::serde_json::Value {
            let content = &read["contents"][0];
            let block = if let ::core::option::Option::Some(text) = content["text"].as_str() {
                ::serde_json::json!({ "text": text, "type": "text" })
            } else {
                ::serde_json::json!({ "resource": content, "type": "resource" })
            };
            ::serde_json::json!({ "content": [block], "isError": false, "resultType": "complete" })
        }
    }
}

fn answer(grouped: bool) -> TokenStream {
    let (scopes_parameter, tools_list) = if grouped {
        (
            quote! { scopes: ::core::option::Option<&[::std::string::String]>, },
            quote! {
                "tools/list" => ::core::option::Option::Some(listed_for(endpoint, ctx, scopes).await.map(with_skill_tools)),
            },
        )
    } else {
        (TokenStream::new(), TokenStream::new())
    };
    let bound = if grouped {
        quote! { + McpGrouped }
    } else {
        TokenStream::new()
    };
    quote! {
        /// What the source answers for a routed request: `skills/get` and `resources/read` of a
        /// sourced skill, and `mcp_list_skills`. `None` for any other request, and for a skill the
        /// endpoint answers itself.
        async fn put_to_sourced<Ctx>(
            request: &::serde_json::Value,
            endpoint: &McpEndpoint,
            ctx: &Ctx,
            #scopes_parameter
        ) -> ::core::option::Option<::core::result::Result<::serde_json::Value, ::serde_json::Value>>
        where
            Ctx: McpSkilled + ::core::marker::Sync #bound,
        {
            let params = &request["params"];
            match request["method"].as_str().unwrap_or_default() {
                #tools_list
                "tools/call" if params["name"] == "mcp_list_skills" => {
                    ::core::option::Option::Some(listed_skills_tool(endpoint, ctx).await)
                }
                "skills/get" => {
                    let asked = params["name"].as_str();
                    let uri = params["uri"].as_str();
                    let held = held_skill_names(endpoint);
                    let named = |name: &str| {
                        asked == ::core::option::Option::Some(name)
                            || uri == ::core::option::Option::Some(::std::format!("skill://{name}/SKILL.md").as_str())
                    };
                    if held.iter().any(|name| named(name)) {
                        return ::core::option::Option::None;
                    }
                    let skills = match sourced_skills(endpoint, ctx).await {
                        ::core::result::Result::Ok(skills) => skills,
                        ::core::result::Result::Err(refused) => return ::core::option::Option::Some(::core::result::Result::Err(refused)),
                    };
                    let skill = skills.into_iter().find(|skill| named(&skill.name))?;
                    match sourced_entry(ctx, &skill).await {
                        ::core::result::Result::Ok(entry) => entry.map(|entry| ::core::result::Result::Ok(::serde_json::json!({
                            "resultType": "complete",
                            "skill": entry,
                            "ttlMs": 0_u64,
                            "cacheScope": "private",
                        }))),
                        ::core::result::Result::Err(refused) => ::core::option::Option::Some(::core::result::Result::Err(refused)),
                    }
                }
                "resources/read" => {
                    let (name, path) = params["uri"].as_str()?.strip_prefix("skill://")?.split_once('/')?;
                    if held_skill_names(endpoint).iter().any(|held| held == name) {
                        return ::core::option::Option::None;
                    }
                    let missing = || error_object(-32602, "Skill file not found", ::core::option::Option::None);
                    let skills = match sourced_skills(endpoint, ctx).await {
                        ::core::result::Result::Ok(skills) => skills,
                        ::core::result::Result::Err(refused) => return ::core::option::Option::Some(::core::result::Result::Err(refused)),
                    };
                    let ::core::option::Option::Some(skill) = skills
                        .into_iter()
                        .find(|skill| skill.name == name && (path == "SKILL.md" || skill.files.iter().any(|file| file == path)))
                    else {
                        return ::core::option::Option::Some(::core::result::Result::Err(missing()));
                    };
                    ::core::option::Option::Some(match sourced_file(ctx, &skill, path).await {
                        ::core::result::Result::Ok(::core::option::Option::Some((content, _bytes))) => ::core::result::Result::Ok(::serde_json::json!({
                            "resultType": "complete",
                            "contents": [content],
                            "ttlMs": 0_u64,
                            "cacheScope": "private",
                        })),
                        ::core::result::Result::Ok(::core::option::Option::None) => ::core::result::Result::Err(missing()),
                        ::core::result::Result::Err(refused) => ::core::result::Result::Err(refused),
                    })
                }
                _ => ::core::option::Option::None,
            }
        }
    }
}
