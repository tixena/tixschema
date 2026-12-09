//! The groups half of the dispatcher: the state manager the application supplies, the three tools
//! that turn a group on and off, and the `tools/list` answered for each caller.

use crate::service_schema::parse::ServiceDef;
use crate::service_schema::skills::{RESERVED_SKILL_NAME, written_frontmatter};
use proc_macro2::TokenStream;
use quote::quote;
use syn::Ident;

const SKILL_DESCRIPTION: &str = "How to find and turn on the tools of this server. Some of its tools are in groups that are off. Read this before you say that a tool is missing.";

const SKILL_BODY: &str = "# Some tools of this server are in groups

Some tools of this server are always in your list. The others are in groups, and a group is off until you turn it on.

1. Call `mcp_list_groups`. It answers each group, what it holds, its tools, and whether it is on.
2. Call `mcp_enable_group` with the group you need. Its tools are then in your list of tools.
3. Call the tool.
4. Call `mcp_disable_group` when you need the group no more. A group stays on for your next conversations.

| Group | What it holds | Tools |
|---|---|---|
";

/// The `groups` and `toolGroups` members a service that declares groups adds to its `catalog()`.
pub(super) fn catalog_members(service: &ServiceDef) -> TokenStream {
    if service.groups.is_empty() {
        return TokenStream::new();
    }
    let groups = service.groups.iter().map(|group| {
        let name = &group.name;
        group.description.as_ref().map_or_else(
            || quote! { { "name": #name } },
            |text| quote! { { "name": #name, "description": #text } },
        )
    });
    let tools = service.operations.iter().filter_map(|operation| {
        let (group, _) = operation.mcp.group.as_ref()?;
        let tool = operation.mcp_tool_name();
        operation.is_mcp_tool().then(|| quote! { #tool: #group })
    });
    quote! {
        "groups": [#(#groups),*],
        "toolGroups": { #(#tools),* },
    }
}

/// The state manager of the groups and the context that leads to it.
pub(super) fn types() -> TokenStream {
    quote! {
        /// The state manager of the groups could not answer.
        #[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
        #[non_exhaustive]
        pub struct McpGroupStateFailed;

        impl McpGroupStateFailed {
            /// The failure a state manager answers when it cannot read or write its data.
            pub const fn new() -> Self {
                Self
            }
        }

        /// Keeps, for each caller, the groups that are on.
        pub trait McpGroupState<Ctx> {
            /// The groups that are on for the caller of this request.
            fn enabled(&self, ctx: &Ctx) -> impl ::core::future::Future<Output = ::core::result::Result<::std::vec::Vec<::std::string::String>, McpGroupStateFailed>> + ::core::marker::Send;

            /// The caller of this request made a request. The default does nothing.
            fn seen(&self, _ctx: &Ctx) -> impl ::core::future::Future<Output = ()> + ::core::marker::Send {
                ::core::future::ready(())
            }

            /// Turns one group on (`true`) or off (`false`) for the caller of this request.
            fn set(&self, ctx: &Ctx, group: &str, on: bool) -> impl ::core::future::Future<Output = ::core::result::Result<(), McpGroupStateFailed>> + ::core::marker::Send;
        }

        /// A group of the endpoint that holds a tool.
        struct HeldGroup {
            description: ::core::option::Option<::std::string::String>,
            name: ::std::string::String,
            tools: ::std::vec::Vec<::std::string::String>,
        }

        /// A request context that leads to the state manager of the groups.
        pub trait McpGrouped: ::core::marker::Sized {
            /// The state manager.
            type State: McpGroupState<Self> + ::core::marker::Sync;

            /// The state manager of this request.
            fn group_state(&self) -> &Self::State;
        }
    }
}

/// What the groups answer: `tools/list` for each caller, the three tools, and the call of `seen`.
pub(super) fn functions(module: &Ident) -> TokenStream {
    let held = held();
    let tools = tool_list();
    let listing = listing();
    let calling = calling(module);
    let skill = skill();
    quote! {
        #held
        #skill
        #tools
        #listing
        #calling
    }
}

fn held() -> TokenStream {
    quote! {
        /// The groups of the endpoint that hold a tool, in name order: each with the one description
        /// it is given and the tools of every service, in the endpoint's order. A tool that needs a
        /// scope outside `scopes` is left out, and so is a group left with none.
        fn held_groups(endpoint: &McpEndpoint, scopes: ::core::option::Option<&[::std::string::String]>) -> ::std::vec::Vec<HeldGroup> {
            let mut held = ::std::collections::BTreeMap::<::std::string::String, HeldGroup>::new();
            for catalog in endpoint.catalogs() {
                let catalog = catalog();
                if let ::core::option::Option::Some(::serde_json::Value::Array(declared)) = catalog.get("groups") {
                    for group in declared {
                        let ::core::option::Option::Some(name) = group["name"].as_str() else {
                            continue;
                        };
                        let entry = held.entry(name.to_owned()).or_insert_with(|| HeldGroup {
                            description: ::core::option::Option::None,
                            name: name.to_owned(),
                            tools: ::std::vec::Vec::new(),
                        });
                        if entry.description.is_none() {
                            entry.description = group["description"].as_str().map(::std::borrow::ToOwned::to_owned);
                        }
                    }
                }
                let (
                    ::core::option::Option::Some(::serde_json::Value::Array(tools)),
                    ::core::option::Option::Some(::serde_json::Value::Object(grouped)),
                ) = (catalog.get("tools"), catalog.get("toolGroups"))
                else {
                    continue;
                };
                for tool_value in tools {
                    let ::core::option::Option::Some(tool) = tool_value["name"].as_str() else {
                        continue;
                    };
                    let ::core::option::Option::Some(group) = grouped.get(tool).and_then(::serde_json::Value::as_str) else {
                        continue;
                    };
                    if !tool_held(&catalog, tool_value, scopes) {
                        continue;
                    }
                    if let ::core::option::Option::Some(entry) = held.get_mut(group) {
                        entry.tools.push(tool.to_owned());
                    }
                }
            }
            held.into_values().filter(|group| !group.tools.is_empty()).collect()
        }
    }
}

fn tool_list() -> TokenStream {
    quote! {
        /// The three tools that turn a group on and off, for the groups in `held`.
        fn group_tools(held: &[HeldGroup]) -> [::serde_json::Value; 3] {
            let names: ::std::vec::Vec<&str> = held.iter().map(|group| group.name.as_str()).collect();
            let chosen = ::serde_json::json!({
                "additionalProperties": false,
                "properties": { "group": { "enum": names, "type": "string" } },
                "required": ["group"],
                "type": "object",
            });
            [
                ::serde_json::json!({
                    "annotations": { "readOnlyHint": true },
                    "description": "Some tools of this server are in groups that are off. This tool answers each group, what it holds, its tools, and whether it is on for you. To use a tool of a group, call mcp_enable_group with the group. Its tools are then in your list of tools.",
                    "inputSchema": {
                        "additionalProperties": false,
                        "properties": {},
                        "required": [],
                        "type": "object",
                    },
                    "name": "mcp_list_groups",
                    "title": "Mcp List Groups",
                }),
                ::serde_json::json!({
                    "description": "Turns one group on for you. Its tools are then in your list of tools.",
                    "inputSchema": chosen,
                    "name": "mcp_enable_group",
                    "title": "Mcp Enable Group",
                }),
                ::serde_json::json!({
                    "description": "Turns one group off for you. Its tools leave your list of tools.",
                    "inputSchema": chosen,
                    "name": "mcp_disable_group",
                    "title": "Mcp Disable Group",
                }),
            ]
        }

        /// Asks the state manager which groups are on, or answers the `-32603` of its failure.
        async fn enabled_groups<Ctx>(ctx: &Ctx) -> ::core::result::Result<::std::vec::Vec<::std::string::String>, ::serde_json::Value>
        where
            Ctx: McpGrouped + ::core::marker::Sync,
        {
            McpGroupState::enabled(ctx.group_state(), ctx)
                .await
                .map_err(|_failed| error_object(-32603, "The groups that are on could not be read.", ::core::option::Option::None))
        }

        /// The `tools/list` of the caller of `ctx`: the three tools, then each tool whose group is
        /// not off for the caller, in the endpoint's order.
        async fn listed_for<Ctx>(endpoint: &McpEndpoint, ctx: &Ctx, scopes: ::core::option::Option<&[::std::string::String]>) -> ::core::result::Result<::serde_json::Value, ::serde_json::Value>
        where
            Ctx: McpGrouped + ::core::marker::Sync,
        {
            let on = enabled_groups(ctx).await?;
            let held = held_groups(endpoint, scopes);
            let mut items: ::std::vec::Vec<::serde_json::Value> = ::std::vec::Vec::new();
            if !held.is_empty() {
                items.extend(group_tools(&held));
            }
            for catalog in endpoint.catalogs() {
                let catalog = catalog();
                let ::core::option::Option::Some(::serde_json::Value::Array(offered)) = catalog.get("tools") else {
                    continue;
                };
                for tool in offered {
                    let group = tool["name"]
                        .as_str()
                        .and_then(|name| catalog["toolGroups"].get(name))
                        .and_then(::serde_json::Value::as_str);
                    if tool_held(&catalog, tool, scopes) && group.is_none_or(|group| on.iter().any(|held_on| held_on == group)) {
                        items.push(tool.clone());
                    }
                }
            }
            ::core::result::Result::Ok(::serde_json::json!({
                "resultType": "complete",
                "tools": items,
                "ttlMs": 0_u64,
                "cacheScope": "private",
            }))
        }
    }
}

fn listing() -> TokenStream {
    quote! {
        /// The groups of `held` that are on, as the names `enabled` answered, in name order.
        fn groups_on(held: &[HeldGroup], on: &[::std::string::String]) -> ::std::vec::Vec<::std::string::String> {
            held.iter()
                .filter(|group| on.contains(&group.name))
                .map(|group| group.name.clone())
                .collect()
        }

        /// `mcp_list_groups`: each group, what it holds, its tools and whether it is on.
        async fn listed_groups<Ctx>(endpoint: &McpEndpoint, ctx: &Ctx, scopes: ::core::option::Option<&[::std::string::String]>) -> ::core::result::Result<::serde_json::Value, ::serde_json::Value>
        where
            Ctx: McpGrouped + ::core::marker::Sync,
        {
            let on = enabled_groups(ctx).await?;
            let groups: ::std::vec::Vec<::serde_json::Value> = held_groups(endpoint, scopes)
                .into_iter()
                .map(|group| {
                    let mut listed = ::serde_json::json!({
                        "name": group.name,
                        "on": on.contains(&group.name),
                        "tools": group.tools,
                    });
                    if let ::core::option::Option::Some(text) = group.description {
                        listed["description"] = ::serde_json::Value::String(text);
                    }
                    listed
                })
                .collect();
            ::core::result::Result::Ok(completed(
                ::core::option::Option::Some(::serde_json::json!({ "groups": groups })),
                ::core::option::Option::None,
            ))
        }
    }
}

fn skill() -> TokenStream {
    let name = RESERVED_SKILL_NAME;
    let uri = format!("skill://{name}/SKILL.md");
    let description = SKILL_DESCRIPTION;
    let head = format!("{}{SKILL_BODY}", written_frontmatter(name, description));
    quote! {
        /// The entry of `skills/list` for the skill that teaches the groups.
        fn group_skill_entry() -> ::serde_json::Value {
            ::serde_json::json!({
                "uri": #uri,
                "frontmatter": { "name": #name, "description": #description },
                "resources": "dynamic",
            })
        }

        /// Whether the endpoint has the skill of the groups and the request names it.
        fn names_group_skill(endpoint: &McpEndpoint, named: ::core::option::Option<&str>) -> bool {
            named.is_some_and(|named| named == #name || named == #uri) && tools_listed(endpoint)
        }

        /// A cell of the skill's table on one line, with each `|` escaped.
        fn table_cell(text: &str) -> ::std::string::String {
            text.replace("\r\n", " ").replace(['\n', '\r'], " ").replace('|', "\\|")
        }

        /// The text of the skill for the caller whose groups are `held`.
        fn group_skill_text(held: &[HeldGroup]) -> ::std::string::String {
            let mut text = ::std::string::String::from(#head);
            for group in held {
                let tools: ::std::vec::Vec<::std::string::String> =
                    group.tools.iter().map(|tool| ::std::format!("`{tool}`")).collect();
                text.push_str(&::std::format!(
                    "| `{}` | {} | {} |\n",
                    group.name,
                    table_cell(group.description.as_deref().unwrap_or_default()),
                    tools.join(", "),
                ));
            }
            text
        }

        /// What `skills/get` and `resources/read` answer for the skill of the groups, or `None`
        /// for any other request.
        fn put_group_skill(
            request: &::serde_json::Value,
            endpoint: &McpEndpoint,
            scopes: ::core::option::Option<&[::std::string::String]>,
        ) -> ::core::option::Option<::serde_json::Value> {
            let params = &request["params"];
            match request["method"].as_str().unwrap_or_default() {
                "skills/get" if names_group_skill(endpoint, params["name"].as_str().or(params["uri"].as_str())) => {
                    ::core::option::Option::Some(::serde_json::json!({
                        "resultType": "complete",
                        "skill": group_skill_entry(),
                        "ttlMs": 0_u64,
                        "cacheScope": "private",
                    }))
                }
                "resources/read" if params["uri"] == #uri && tools_listed(endpoint) => {
                    ::core::option::Option::Some(::serde_json::json!({
                        "resultType": "complete",
                        "contents": [{
                            "uri": #uri,
                            "mimeType": "text/markdown",
                            "text": group_skill_text(&held_groups(endpoint, scopes)),
                        }],
                        "ttlMs": 0_u64,
                        "cacheScope": "private",
                    }))
                }
                _ => ::core::option::Option::None,
            }
        }

        /// `skills/list` of an endpoint with groups: the skill of the groups ahead of the rest.
        fn listed_skills(endpoint: &McpEndpoint) -> ::serde_json::Value {
            let mut listed = listed(endpoint, "skills");
            if tools_listed(endpoint) {
                if let ::core::option::Option::Some(items) = listed["skills"].as_array_mut() {
                    items.insert(0, group_skill_entry());
                }
                listed["ttlMs"] = ::serde_json::json!(0_u64);
                listed["cacheScope"] = ::serde_json::json!("private");
            }
            listed
        }
    }
}

fn calling(module: &Ident) -> TokenStream {
    quote! {
        /// `mcp_enable_group` (`on`) or `mcp_disable_group`: the groups that are on afterwards.
        async fn switched_group<Ctx>(
            tool: &str,
            arguments: &::serde_json::Value,
            on: bool,
            endpoint: &McpEndpoint,
            ctx: &Ctx,
            scopes: ::core::option::Option<&[::std::string::String]>,
        ) -> ::core::result::Result<::serde_json::Value, ::serde_json::Value>
        where
            Ctx: McpGrouped + ::core::marker::Sync,
        {
            let held = held_groups(endpoint, scopes);
            let ::core::option::Option::Some(group) = arguments["group"]
                .as_str()
                .filter(|group| held.iter().any(|held_group| held_group.name == *group))
            else {
                return ::core::result::Result::Ok(fault_result(
                    $crate::#module::ServiceFault::failed_validation(
                        tool,
                        ::std::vec![$crate::#module::ServiceFaultIssue::new(
                            ::core::option::Option::Some("group"),
                            "not the name of a group of this server",
                        )],
                    ),
                ));
            };
            if McpGroupState::set(ctx.group_state(), ctx, group, on).await.is_err() {
                let failure = if on {
                    "The group could not be turned on."
                } else {
                    "The group could not be turned off."
                };
                return ::core::result::Result::Ok(completed(
                    ::core::option::Option::None,
                    ::core::option::Option::Some(failure.to_owned()),
                ));
            }
            let now = enabled_groups(ctx).await?;
            ::core::result::Result::Ok(completed(
                ::core::option::Option::Some(::serde_json::json!({ "on": groups_on(&held, &now) })),
                ::core::option::Option::None,
            ))
        }

        /// What the groups answer for a routed request: `tools/list`, and a `tools/call` of one of
        /// the three tools. `None` for any other request.
        async fn put_to_groups<Ctx>(
            request: &::serde_json::Value,
            endpoint: &McpEndpoint,
            ctx: &Ctx,
            scopes: ::core::option::Option<&[::std::string::String]>,
        ) -> ::core::option::Option<::core::result::Result<::serde_json::Value, ::serde_json::Value>>
        where
            Ctx: McpGrouped + ::core::marker::Sync,
        {
            let params = &request["params"];
            match request["method"].as_str().unwrap_or_default() {
                "skills/get" | "resources/read" => put_group_skill(request, endpoint, scopes).map(::core::result::Result::Ok),
                "tools/list" => ::core::option::Option::Some(listed_for(endpoint, ctx, scopes).await),
                "tools/call" => match params["name"].as_str().unwrap_or_default() {
                    "mcp_list_groups" => ::core::option::Option::Some(listed_groups(endpoint, ctx, scopes).await),
                    tool @ ("mcp_enable_group" | "mcp_disable_group") => {
                        ::core::option::Option::Some(
                            switched_group(tool, &params["arguments"], tool == "mcp_enable_group", endpoint, ctx, scopes).await,
                        )
                    }
                    _ => ::core::option::Option::None,
                },
                _ => ::core::option::Option::None,
            }
        }

        /// Tells the state manager the caller made a request, then settles what needs no service.
        async fn settled_after_seen<Ctx>(
            request: ::serde_json::Value,
            server: &McpServer<'_>,
            ctx: &Ctx,
            listens: bool,
        ) -> ::core::result::Result<::serde_json::Value, ::core::option::Option<::std::string::String>>
        where
            Ctx: McpGrouped + ::core::marker::Sync,
        {
            McpGroupState::seen(ctx.group_state(), ctx).await;
            match settled(request, server, listens) {
                Begun::Routed(request) => ::core::result::Result::Ok(request),
                Begun::Answered(answered) => ::core::result::Result::Err(answered),
                Begun::Notified(_notice) => ::core::result::Result::Err(::core::option::Option::None),
            }
        }
    }
}
