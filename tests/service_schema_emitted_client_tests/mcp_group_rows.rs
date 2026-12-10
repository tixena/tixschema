//! Groups of tools as the TypeScript, Dart and Kotlin `mcp` servers are held to them: the requests,
//! the state each state manager starts with, the scopes `admit` gives, what the Rust dispatchers of
//! `AtlasService`, `ChartService` and `VaultService` answer, and the cases a memory state manager
//! is held to. Every message the Rust side answers is checked against the official 2026-07-28
//! schema. Nothing here waits on a clock; a state manager that expires reads a clock a script
//! moves.

use super::mcp_atlas_dispatcher;
use super::mcp_chart_dispatcher;
use super::mcp_group_service::{Caller, Stand, store};
use super::mcp_streams::Recorded;
use super::mcp_vault_dispatcher;
use super::mcp_writer_rows::ready_output;
use super::{AtlasServiceSchema, ChartServiceSchema, VaultServiceSchema};
use crate::mcp_auth_rows::list_row;
use crate::mcp_streams::through;
use alloc::sync::Arc;
use core::future::{Future, ready};
use core::iter::repeat_n;
use core::slice::from_ref;
use serde_json::{Value, json};
use std::sync::Mutex;

macro_rules! writes_to {
    ($($dispatcher:ident),*) => {$(
        impl $dispatcher::McpEventWriter for Recorder {
            fn write(
                &self,
                message: String,
            ) -> impl Future<Output = Result<(), $dispatcher::McpClientGone>> + Send {
                ready(if self.keep(message) {
                    Ok(())
                } else {
                    Err($dispatcher::McpClientGone::new())
                })
            }
        }
    )*};
}

/// What a grouped dispatcher module, expanded into `$module`, answers through every entry point it
/// writes, and how its memory state manager keeps the groups: so that nothing it writes goes
/// unused in this harness.
macro_rules! every_entry_point {
    ($module:ident, $schema:ty, $described:expr) => {{
        use $module as m;
        struct Fixed;
        impl m::McpClock for Fixed {
            fn now_ms(&self) -> u64 {
                0
            }
        }
        macro_rules! route {
            () => {
                &|ctx: &Caller, _part, method: &str, params: &Value| {
                    Box::pin(async move { m::route(method, params, &Stand, ctx).await })
                }
            };
        }
        let caller = Caller::default();
        let endpoint = m::McpEndpoint::new(
            &[<$schema>::MCP_NAMES],
            &[m::catalog],
            $described,
        );
        let server = m::McpServer::new(&endpoint, m::INSTRUCTIONS, m::SERVER_NAME);
        let lines = Recorder::default();
        let request = m::McpHttpRequest::new(
            "POST".to_owned(),
            "/mcp".to_owned(),
            headers_of(&listen_for(1, &json!({ "toolsListChanged": true }))),
            listen_for(1, &json!({ "toolsListChanged": true })).to_string().into_bytes(),
        );
        let text = listen_for(1, &json!({ "toolsListChanged": true })).to_string();
        let script = || {
            alloc::collections::VecDeque::from([
                m::McpChange::ResourcesListChanged,
                m::McpChange::ToolsListChanged,
                m::McpChange::ResourceUpdated {
                    uri: "atlas://maps/map-1".to_owned(),
                },
                m::McpChange::Task {
                    task_id: "export:1".to_owned(),
                    state: json!({}),
                },
                m::McpChange::KeepAlive,
            ])
        };
        let asked = |call: m::McpCall| {
            call.progress(0.0_f64, None, None);
            caller.clone()
        };
        let mut queue = script();
        let mut source = async || queue.pop_front();
        let alone = ready_output(m::answer_listening(
            &text,
            &Stand,
            asked,
            &lines,
            &m::McpInFlight::default(),
            &mut source,
        ));
        let mut queue = script();
        let mut source = async || queue.pop_front();
        let served = ready_output(m::serve_listening(
            &text,
            &server,
            asked,
            m::McpHost::new(&m::McpInFlight::default(), &lines),
            route!(),
            &mut source,
        ));
        assert_eq!(alone, served);
        let plain = ready_output(m::answer(
            &text,
            &Stand,
            asked,
            &lines,
            &m::McpInFlight::default(),
        ));
        let plain_served = ready_output(m::serve(
            &text,
            m::SERVER_NAME,
            m::INSTRUCTIONS,
            &endpoint,
            asked,
            m::McpHost::new(&m::McpInFlight::default(), &lines),
            route!(),
        ));
        assert_eq!(plain, plain_served);
        let oauth = m::McpOAuth::new(&["https://auth.example"], "https://r.example", "https://r.example/meta", &["maps:read"]);
        let settings = m::McpHttpSettings::new(&[], Some(oauth));
        let denials = [
            m::McpDenied::NoValidCredentials { scope: None },
            m::McpDenied::InsufficientScope { scope: "maps:read".to_owned() },
            m::McpDenied::Forbidden,
        ];
        for denied in denials {
            let refused = through(|stream: &Recorded| {
                ready_output(m::answer_http(
                    &request,
                    &settings,
                    stream,
                    &Stand,
                    async |held: &m::McpHttpRequest, _call: m::McpCall| {
                        assert!(held.mcp_name().is_none());
                        assert_eq!(held.header("mcp-method"), Some("subscriptions/listen"));
                        assert!(held.bearer_token().is_none());
                        assert!(<$schema>::mcp_scopes("tools/call", None).is_empty());
                        Err::<m::McpAdmitted<Caller>, _>(denied.clone())
                    },
                ))
            });
            let refused: m::McpHttpResponse = refused;
            assert!(matches!(refused.status(), 401 | 403));
        }
        let mut queue = script();
        let mut source = async || queue.pop_front();
        let streamed: m::McpHttpResponse = through(|stream: &Recorded| {
            ready_output(m::serve_http_listening(
                &request,
                &m::McpHttpSettings::new(&[], None),
                stream,
                &server,
                async |_request: &m::McpHttpRequest, _call: m::McpCall| {
                    Ok::<_, m::McpDenied>(m::McpAdmitted::new(caller.clone()))
                },
                route!(),
                &mut source,
            ))
        });
        assert_eq!(streamed.status(), 200);
        assert!(!streamed.body().is_empty());
        assert!(!streamed.headers().is_empty());
        let mut queue = script();
        let mut source = async || queue.pop_front();
        let over_alone: m::McpHttpResponse = through(|stream: &Recorded| {
            ready_output(m::answer_http_listening(
                &request,
                &m::McpHttpSettings::new(&[], None),
                stream,
                &Stand,
                async |_request: &m::McpHttpRequest, _call: m::McpCall| {
                    Ok::<_, m::McpDenied>(
                        m::McpAdmitted::named(caller.clone(), "Named".to_owned())
                            .with_scopes(Vec::new()),
                    )
                },
                &mut source,
            ))
        });
        assert_eq!(over_alone.status(), 200);
        let listed = m::McpHttpRequest::new(
            "POST".to_owned(),
            "/mcp".to_owned(),
            headers_of(&listing(1)),
            listing(1).to_string().into_bytes(),
        );
        let over_served: m::McpHttpResponse = through(|stream: &Recorded| {
            ready_output(m::serve_http(
                &listed,
                &m::McpHttpSettings::new(&[], None),
                stream,
                &server,
                async |_request: &m::McpHttpRequest, _call: m::McpCall| {
                    Ok::<_, m::McpDenied>(m::McpAdmitted::new(caller.clone()))
                },
                route!(),
            ))
        });
        assert_eq!(over_served.status(), 200);
        let held = m::McpMemoryGroupState::new(30, |ctx: &Caller| ctx.store.groups().len());
        let mut changes = held.changes(&caller);
        ready_output(m::McpGroupState::set(&held, &caller, "maps", true)).unwrap();
        assert_eq!(
            ready_output(m::McpGroupState::enabled(&held, &caller)).unwrap(),
            ["maps"]
        );
        assert!(matches!(
            ready_output(changes.next()),
            Some(m::McpChange::ToolsListChanged)
        ));
        let timed = m::McpMemoryGroupState::with_clock(0, |_ctx: &Caller| (), Fixed);
        ready_output(m::McpGroupState::seen(&timed, &caller));
        let system = m::McpSystemClock::default();
        assert!(m::McpClock::now_ms(&system) < u64::MAX);
        assert!(m::McpClock::now_ms(&m::McpSystemClock::new()) < u64::MAX);
    }};
}

/// The official 2026-07-28 schema of the Model Context Protocol.
const MCP_SCHEMA: &str = include_str!("../mcp_declaration_tests/mcp-schema-2026-07-28.json");

const VERSION: &str = "2026-07-28";
const SKILL_URI: &str = "skill://mcp-tool-groups/SKILL.md";

const LIST_DESCRIPTION: &str = "Some tools of this server are in groups that are off. This tool answers each group, what it holds, its tools, and whether it is on for you. To use a tool of a group, call mcp_enable_group with the group. Its tools are then in your list of tools.";
const ENABLE_DESCRIPTION: &str =
    "Turns one group on for you. Its tools are then in your list of tools.";
const DISABLE_DESCRIPTION: &str =
    "Turns one group off for you. Its tools leave your list of tools.";

const SKILL_HEAD: &str = "---
name: mcp-tool-groups
description: \"How to find and turn on the tools of this server. Some of its tools are in groups that are off. Read this before you say that a tool is missing.\"
---

# Some tools of this server are in groups

Some tools of this server are always in your list. The others are in groups, and a group is off until you turn it on.

1. Call `mcp_list_groups`. It answers each group, what it holds, its tools, and whether it is on.
2. Call `mcp_enable_group` with the group you need. Its tools are then in your list of tools.
3. Call the tool.
4. Call `mcp_disable_group` when you need the group no more. A group stays on for your next conversations.

| Group | What it holds | Tools |
|---|---|---|
";

const THREE: [&str; 3] = ["mcp_list_groups", "mcp_enable_group", "mcp_disable_group"];

pub const SETTINGS: mcp_atlas_dispatcher::McpHttpSettings<'static> =
    mcp_atlas_dispatcher::McpHttpSettings::new(&[], None);

pub const WORKSPACE: mcp_atlas_dispatcher::McpEndpoint = mcp_atlas_dispatcher::McpEndpoint::new(
    &[AtlasServiceSchema::MCP_NAMES, ChartServiceSchema::MCP_NAMES],
    &[mcp_atlas_dispatcher::catalog, mcp_chart_dispatcher::catalog],
    &[
        AtlasServiceSchema::MCP_GROUPS,
        ChartServiceSchema::MCP_GROUPS,
    ],
);

/// Which server a request is asked of: the service of an atlas alone, the service of a vault
/// alone, or the endpoint of the atlas and the charts.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Place {
    Atlas,
    Vault,
    Workspace,
}

/// How a request arrives.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Via {
    Http,
    Stdio,
}

/// One request, and what the server is given beside it.
#[derive(Clone)]
pub struct Step {
    pub at: Place,
    pub gone: bool,
    pub headers: Vec<(String, String)>,
    pub named: Option<&'static str>,
    pub request: String,
    pub scopes: Option<Vec<&'static str>>,
    pub script: Option<Vec<Value>>,
    pub via: Via,
}

/// Requests asked in turn of servers that share one state manager.
#[derive(Clone)]
pub struct Row {
    pub fails_enabled: bool,
    pub fails_set: bool,
    pub name: &'static str,
    pub on: Vec<&'static str>,
    pub steps: Vec<Step>,
}

/// One case of a memory state manager: the operations a script runs against it, and what each
/// operation that carries an `expect` must answer.
#[derive(Clone)]
pub struct MemoryCase {
    pub expiry_minutes: u32,
    pub name: &'static str,
    pub steps: Vec<Value>,
}

/// Where a stdio host writes: every message kept.
#[derive(Default)]
pub struct Recorder {
    gone: bool,
    written: Mutex<Vec<String>>,
}

impl Recorder {
    /// A writer whose client has gone: every write fails.
    pub fn gone() -> Self {
        Self {
            gone: true,
            written: Mutex::new(Vec::new()),
        }
    }

    pub fn keep(&self, message: String) -> bool {
        if self.gone {
            return false;
        }
        self.written.lock().unwrap().push(message);
        true
    }

    pub fn written(&self) -> Vec<String> {
        self.written.lock().unwrap().clone()
    }
}

writes_to!(
    mcp_atlas_dispatcher,
    mcp_chart_dispatcher,
    mcp_vault_dispatcher
);

impl Step {
    fn at(at: Place, via: Via, request: &Value) -> Self {
        Self {
            at,
            gone: false,
            headers: if via == Via::Http {
                headers_of(request)
            } else {
                Vec::new()
            },
            named: None,
            request: request.to_string(),
            scopes: None,
            script: None,
            via,
        }
    }

    fn gone(mut self) -> Self {
        self.gone = true;
        self
    }

    fn http(at: Place, request: &Value) -> Self {
        Self::at(at, Via::Http, request)
    }

    fn listening(mut self, script: Vec<Value>) -> Self {
        self.script = Some(script);
        self
    }

    fn named(mut self, name: &'static str) -> Self {
        self.named = Some(name);
        self
    }

    fn raw(at: Place, text: &str) -> Self {
        Self {
            request: text.to_owned(),
            ..Self::at(at, Via::Stdio, &Value::Null)
        }
    }

    fn scoped(mut self, scopes: &[&'static str]) -> Self {
        self.scopes = Some(scopes.to_vec());
        self
    }

    fn stdio(at: Place, request: &Value) -> Self {
        Self::at(at, Via::Stdio, request)
    }
}

fn meta() -> Value {
    json!({
        "io.modelcontextprotocol/protocolVersion": VERSION,
        "io.modelcontextprotocol/clientCapabilities": {},
    })
}

fn asked(number: u64, method: &str, params: &Value) -> Value {
    let mut carried = params.clone();
    carried["_meta"] = meta();
    json!({ "jsonrpc": "2.0", "id": number, "method": method, "params": carried })
}

fn calling(number: u64, tool: &str, arguments: &Value) -> Value {
    asked(
        number,
        "tools/call",
        &json!({ "name": tool, "arguments": arguments }),
    )
}

fn enable(number: u64, group: &str) -> Value {
    calling(number, "mcp_enable_group", &json!({ "group": group }))
}

fn disable(number: u64, group: &str) -> Value {
    calling(number, "mcp_disable_group", &json!({ "group": group }))
}

fn groups(number: u64) -> Value {
    calling(number, "mcp_list_groups", &json!({}))
}

fn listing(number: u64) -> Value {
    asked(number, "tools/list", &json!({}))
}

fn read(number: u64, uri: &str) -> Value {
    asked(number, "resources/read", &json!({ "uri": uri }))
}

fn discovering(number: u64) -> Value {
    asked(number, "server/discover", &json!({}))
}

fn listen_for(number: u64, filter: &Value) -> Value {
    asked(
        number,
        "subscriptions/listen",
        &json!({ "notifications": filter }),
    )
}

fn headers_of(message: &Value) -> Vec<(String, String)> {
    let method = message["method"].as_str().unwrap_or_default();
    let mut headers = vec![
        ("MCP-Protocol-Version".to_owned(), VERSION.to_owned()),
        ("Mcp-Method".to_owned(), method.to_owned()),
    ];
    let named = match method {
        "tools/call" | "prompts/get" => message["params"]["name"].as_str(),
        "resources/read" => message["params"]["uri"].as_str(),
        _ => None,
    };
    if let Some(name) = named {
        headers.push(("Mcp-Name".to_owned(), name.to_owned()));
    }
    headers
}

fn row(name: &'static str, steps: Vec<Step>) -> Row {
    Row {
        fails_enabled: false,
        fails_set: false,
        name,
        on: Vec::new(),
        steps,
    }
}

fn started_on(mut held: Row, on: &[&'static str]) -> Row {
    held.on = on.to_vec();
    held
}

fn changed() -> Value {
    json!({ "kind": "toolsListChanged" })
}

fn listed() -> Value {
    json!({ "kind": "resourcesListChanged" })
}

/// A request another caller of the same server makes once the listen is in flight and has
/// written its acknowledgment.
fn ask(request: &Value) -> Value {
    json!({ "kind": "ask", "request": request.to_string() })
}

/// A request asked of the same server once the listen has ended and its graceful answer was
/// returned.
fn after(request: &Value) -> Value {
    json!({ "kind": "after", "request": request.to_string() })
}

fn kept_alive() -> Value {
    json!({ "kind": "keepAlive" })
}

/// The rows that turn a group on and off, and call what it holds.
fn switching_rows() -> Vec<Row> {
    use Place::{Atlas, Vault};
    let found = json!({ "book_id": "book-1" });
    let missing = json!({ "book_id": "book-9" });
    vec![
        row(
            "a list with no group on",
            vec![
                Step::stdio(Atlas, &listing(1)),
                Step::http(Atlas, &listing(2)),
            ],
        ),
        row(
            "the groups with none on",
            vec![
                Step::stdio(Atlas, &groups(1)),
                Step::http(Atlas, &groups(2)),
            ],
        ),
        row(
            "a group turned on and off",
            vec![
                Step::stdio(Atlas, &enable(1, "maps")),
                Step::stdio(Atlas, &listing(2)),
                Step::stdio(Atlas, &groups(3)),
                Step::stdio(Atlas, &calling(4, "find-map", &found)),
                Step::stdio(Atlas, &disable(5, "maps")),
                Step::stdio(Atlas, &listing(6)),
                Step::http(Atlas, &enable(7, "maps")),
                Step::http(Atlas, &listing(8)),
                Step::http(Atlas, &disable(9, "maps")),
                Step::http(Atlas, &listing(10)),
            ],
        ),
        row(
            "a group turned on twice and a group of a service that declares none",
            vec![
                Step::stdio(Atlas, &enable(1, "maps")),
                Step::stdio(Atlas, &enable(2, "maps")),
                Step::stdio(Atlas, &disable(3, "maps")),
                Step::stdio(Atlas, &disable(4, "maps")),
                Step::stdio(Vault, &enable(5, "maps")),
                Step::stdio(Vault, &disable(6, "maps")),
            ],
        ),
        row(
            "a call to a tool of a group that is off",
            vec![
                Step::stdio(Atlas, &calling(1, "find-map", &found)),
                Step::stdio(Atlas, &calling(2, "find-map", &missing)),
                Step::http(Atlas, &calling(3, "find-map", &found)),
                Step::stdio(Atlas, &calling(4, "get-edition", &found)),
            ],
        ),
        row(
            "a group the endpoint does not hold",
            vec![
                Step::stdio(Atlas, &enable(1, "exports")),
                Step::stdio(Atlas, &disable(2, "exports")),
                Step::stdio(Atlas, &calling(3, "mcp_enable_group", &json!({}))),
                Step::stdio(
                    Atlas,
                    &calling(4, "mcp_enable_group", &json!({ "group": 1 })),
                ),
                Step::stdio(Atlas, &calling(5, "mcp_disable_group", &json!([]))),
                Step::http(Atlas, &enable(6, "exports")),
            ],
        ),
    ]
}

/// The rows of a state manager that fails, and of one that names a group the endpoint does not.
fn state_rows() -> Vec<Row> {
    use Place::{Atlas, Workspace};
    let mut cannot_read = row(
        "a state manager that cannot read",
        vec![
            Step::stdio(Atlas, &listing(1)),
            Step::stdio(Atlas, &groups(2)),
            Step::stdio(Atlas, &enable(3, "maps")),
            Step::http(Atlas, &listing(4)),
        ],
    );
    cannot_read.fails_enabled = true;
    let mut cannot_write = row(
        "a state manager that cannot write",
        vec![
            Step::stdio(Atlas, &enable(1, "maps")),
            Step::stdio(Atlas, &disable(2, "maps")),
            Step::stdio(Atlas, &listing(3)),
            Step::http(Atlas, &enable(4, "maps")),
        ],
    );
    cannot_write.fails_set = true;
    vec![
        cannot_read,
        cannot_write,
        started_on(
            row(
                "a group the state manager names and the endpoint does not hold",
                vec![
                    Step::stdio(Atlas, &listing(1)),
                    Step::stdio(Atlas, &groups(2)),
                    Step::stdio(Atlas, &enable(3, "maps")),
                ],
            ),
            &["exports"],
        ),
        started_on(
            row(
                "a group that is on to begin with",
                vec![
                    Step::stdio(Atlas, &listing(1)),
                    Step::stdio(Atlas, &groups(2)),
                    Step::stdio(Workspace, &listing(3)),
                    Step::http(Workspace, &listing(4)),
                ],
            ),
            &["maps"],
        ),
    ]
}

/// The rows of `server/discover` and `subscriptions/listen`.
fn listening_rows() -> Vec<Row> {
    use Place::{Atlas, Vault, Workspace};
    vec![
        row(
            "server discover with and without a source of changes",
            vec![
                Step::stdio(Atlas, &discovering(1)),
                Step::stdio(Atlas, &discovering(2)).listening(Vec::new()),
                Step::http(Atlas, &discovering(3)),
                Step::http(Atlas, &discovering(4)).listening(Vec::new()),
                Step::stdio(Workspace, &discovering(5)),
                Step::stdio(Vault, &discovering(6)),
                Step::stdio(Vault, &discovering(7)).listening(Vec::new()),
            ],
        ),
        row(
            "a group turned on while a listen is in flight",
            vec![
                Step::stdio(Atlas, &listen_for(1, &json!({ "toolsListChanged": true })))
                    .listening(vec![ask(&enable(2, "maps")), changed()]),
                Step::stdio(
                    Atlas,
                    &listen_for(3, &json!({ "resourcesListChanged": true })),
                )
                .listening(vec![ask(&enable(4, "maps")), listed()]),
                Step::stdio(
                    Atlas,
                    &listen_for(
                        5,
                        &json!({ "toolsListChanged": true, "resourcesListChanged": true }),
                    ),
                )
                .listening(vec![ask(&disable(6, "maps")), ask(&enable(7, "exports"))]),
                Step::stdio(Atlas, &listen_for(8, &json!({ "toolsListChanged": true })))
                    .listening(vec![ask(&enable(9, "maps")), after(&enable(10, "maps"))]),
                Step::stdio(Atlas, &enable(11, "maps")).gone(),
                Step::stdio(Atlas, &disable(12, "maps")).gone(),
                Step::stdio(Atlas, &listing(13)).gone(),
                Step::stdio(Atlas, &groups(14)).gone(),
            ],
        ),
        row(
            "a listen for the tool list",
            vec![
                Step::stdio(Atlas, &listen_for(1, &json!({ "toolsListChanged": true })))
                    .listening(vec![changed(), listed(), changed(), kept_alive()]),
                Step::stdio(
                    Atlas,
                    &listen_for(
                        2,
                        &json!({ "toolsListChanged": true, "resourcesListChanged": true }),
                    ),
                )
                .listening(vec![listed(), changed()]),
                Step::stdio(
                    Atlas,
                    &listen_for(
                        3,
                        &json!({ "toolsListChanged": true, "promptsListChanged": true }),
                    ),
                )
                .listening(vec![changed()]),
                Step::stdio(
                    Atlas,
                    &listen_for(4, &json!({ "resourcesListChanged": true })),
                )
                .listening(vec![changed()]),
                Step::stdio(Atlas, &listen_for(5, &json!({ "toolsListChanged": "yes" })))
                    .listening(Vec::new()),
                Step::stdio(Atlas, &listen_for(6, &json!({}))).listening(Vec::new()),
                Step::http(Atlas, &listen_for(7, &json!({ "toolsListChanged": true })))
                    .listening(vec![changed(), changed()]),
                Step::stdio(Vault, &listen_for(8, &json!({ "toolsListChanged": true })))
                    .listening(vec![changed()]),
                Step::stdio(Vault, &listen_for(9, &json!({ "toolsListChanged": "yes" })))
                    .listening(Vec::new()),
            ],
        ),
    ]
}

/// The rows of the skill that teaches the groups.
fn skill_rows() -> Vec<Row> {
    use Place::{Atlas, Vault, Workspace};
    let named = |number: u64, name: &str| asked(number, "skills/get", &json!({ "name": name }));
    vec![row(
        "the skill that teaches the groups",
        vec![
            Step::stdio(Atlas, &asked(1, "skills/list", &json!({}))),
            Step::stdio(Atlas, &named(2, "mcp-tool-groups")),
            Step::stdio(Atlas, &asked(3, "skills/get", &json!({ "uri": SKILL_URI }))),
            Step::stdio(Atlas, &named(4, "other-skill")),
            Step::stdio(Atlas, &read(5, SKILL_URI)),
            Step::stdio(Atlas, &read(6, "skill://mcp-tool-groups/OTHER.md")),
            Step::stdio(Atlas, &read(7, "skill://other-skill/SKILL.md")),
            Step::http(Atlas, &asked(8, "skills/list", &json!({}))),
            Step::http(Atlas, &read(9, SKILL_URI)),
            Step::stdio(Workspace, &asked(10, "skills/list", &json!({}))),
            Step::stdio(Workspace, &read(11, SKILL_URI)),
            Step::stdio(Vault, &asked(12, "skills/list", &json!({}))),
            Step::stdio(Vault, &read(13, SKILL_URI)),
            Step::stdio(Vault, &named(14, "mcp-tool-groups")),
        ],
    )]
}

/// The rows of `tools/list` for a caller whose scopes `admit` gave.
fn scope_rows() -> Vec<Row> {
    use Place::{Atlas, Vault, Workspace};
    let held = ["maps:read", "charts:read", "archive:read"];
    let through = |scopes: Option<&[&'static str]>, request: &Value| {
        let step = Step::http(Workspace, request);
        match scopes {
            Some(given) => step.scoped(given),
            None => step,
        }
    };
    let mut steps = Vec::new();
    for scopes in [
        Some(&["archive:read"][..]),
        Some(&[][..]),
        Some(&held[..]),
        None,
    ] {
        steps.push(through(scopes, &groups(1)));
        steps.push(through(scopes, &listing(2)));
        steps.push(through(scopes, &read(3, SKILL_URI)));
        steps.push(through(scopes, &enable(4, "archive")));
    }
    steps.extend([
        Step::http(Atlas, &groups(5)).scoped(&[]),
        Step::http(Atlas, &listing(6)).scoped(&[]),
        Step::http(Atlas, &disable(7, "maps")).scoped(&[]),
    ]);
    vec![
        row(
            "tools over http for a caller with the scope, with none and with no scopes given",
            vec![
                Step::http(Atlas, &listing(1)).scoped(&["maps:read"]),
                Step::http(Atlas, &listing(2)).scoped(&[]),
                Step::http(Atlas, &listing(3)).scoped(&["maps:write", "Maps:Read"]),
                Step::http(Atlas, &listing(4)),
                Step::http(Atlas, &listing(5))
                    .scoped(&["maps:read"])
                    .named("Atlas-acme"),
                Step::stdio(Atlas, &listing(6)),
                Step::http(Vault, &listing(7)).scoped(&["vaults:read"]),
                Step::http(Vault, &listing(8)).scoped(&[]),
                Step::http(Vault, &listing(9)),
                Step::http(Vault, &listing(10))
                    .scoped(&["vaults:read"])
                    .named("Vault-acme"),
                Step::stdio(Vault, &listing(11)),
                Step::http(Vault, &asked(12, "prompts/list", &json!({}))).scoped(&[]),
                Step::http(Vault, &asked(13, "resources/list", &json!({}))).scoped(&[]),
            ],
        ),
        started_on(
            row("a caller whose scopes leave a tool and a group out", steps),
            &["maps", "archive"],
        ),
    ]
}

/// The rows of an endpoint of two services that declare one group, and of the requests a state
/// manager is told of.
fn endpoint_rows() -> Vec<Row> {
    use Place::{Atlas, Workspace};
    let found = json!({ "book_id": "book-1" });
    let initialized = r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#;
    let unversioned = r#"{"jsonrpc":"2.0","id":9,"method":"tools/list","params":{}}"#;
    let old = r#"{"jsonrpc":"2.0","id":10,"method":"tools/list","params":{"_meta":{"io.modelcontextprotocol/protocolVersion":"2000-01-01","io.modelcontextprotocol/clientCapabilities":{}}}}"#;
    vec![
        row(
            "an endpoint of two services that declare one group",
            vec![
                Step::stdio(Workspace, &groups(1)),
                Step::stdio(Workspace, &enable(2, "maps")),
                Step::stdio(Workspace, &listing(3)),
                Step::stdio(Workspace, &calling(4, "find-chart", &found)),
                Step::stdio(Workspace, &calling(5, "find-map", &found)),
                Step::stdio(Workspace, &enable(6, "archive")),
                Step::stdio(Workspace, &groups(7)),
                Step::stdio(Workspace, &read(8, SKILL_URI)),
                Step::http(Workspace, &groups(9)),
                Step::http(Workspace, &disable(10, "maps")),
                Step::http(Workspace, &listing(11)),
                Step::http(Workspace, &calling(12, "open-archive", &found)),
                Step::stdio(Workspace, &discovering(13)),
            ],
        ),
        row(
            "a request the state manager is told of",
            vec![
                Step::stdio(Atlas, &discovering(1)),
                Step::stdio(Atlas, &listing(2)),
                Step::stdio(Atlas, &asked(3, "prompts/list", &json!({}))),
                Step::stdio(Atlas, &calling(4, "find-map", &found)),
                Step::stdio(Atlas, &read(5, SKILL_URI)),
                Step::stdio(Atlas, &asked(6, "tools/call", &json!({}))),
                Step::stdio(Atlas, &asked(7, "no/such", &json!({}))),
                Step::raw(Atlas, initialized),
                Step::raw(Atlas, unversioned),
                Step::raw(Atlas, old),
                Step::http(Atlas, &listing(11)),
                Step::http(Atlas, &calling(12, "find-map", &found)),
            ],
        ),
    ]
}

/// The rows of the groups: each a request or more, the groups that are on to begin with, and
/// whether the state manager fails.
pub fn rows() -> Vec<Row> {
    [
        switching_rows(),
        state_rows(),
        listening_rows(),
        skill_rows(),
        scope_rows(),
        endpoint_rows(),
    ]
    .concat()
}

fn place_of(at: Place) -> &'static str {
    match at {
        Place::Atlas => "atlas",
        Place::Vault => "vault",
        Place::Workspace => "workspace",
    }
}

fn pairs(headers: &[(String, String)]) -> Vec<Value> {
    headers
        .iter()
        .map(|(name, value)| json!([name, value]))
        .collect()
}

fn set(who: &str, group: &str, on: bool) -> Value {
    json!({ "op": "set", "who": who, "group": group, "on": on })
}

fn seen(who: &str) -> Value {
    json!({ "op": "seen", "who": who })
}

fn enabled(who: &str, expect: &[&str]) -> Value {
    json!({ "op": "enabled", "who": who, "expect": expect })
}

fn forward(minutes: u64) -> Value {
    json!({ "op": "forward", "minutes": minutes })
}

fn open(source: &str, who: &str) -> Value {
    json!({ "op": "open", "source": source, "who": who })
}

fn poll(source: &str, expect: &str) -> Value {
    json!({ "op": "poll", "source": source, "expect": expect })
}

fn case(name: &'static str, expiry_minutes: u32, steps: Vec<Value>) -> MemoryCase {
    MemoryCase {
        expiry_minutes,
        name,
        steps,
    }
}

/// The cases of the groups a state manager keeps: who is on, in what order, and when it expires.
fn keeping_cases() -> Vec<MemoryCase> {
    vec![
        case(
            "a group is on for the caller that turned it on and for no other",
            30,
            vec![
                set("ana", "lookups", true),
                enabled("ana", &["lookups"]),
                enabled("luis", &[]),
            ],
        ),
        case(
            "the groups come in name order each once",
            30,
            vec![
                set("ana", "templates", true),
                set("ana", "lookups", true),
                set("ana", "lookups", true),
                set("ana", "archive", true),
                enabled("ana", &["archive", "lookups", "templates"]),
            ],
        ),
        case(
            "turning a group off removes it",
            30,
            vec![
                set("ana", "lookups", true),
                set("ana", "templates", true),
                set("ana", "lookups", false),
                enabled("ana", &["templates"]),
                set("ana", "templates", false),
                enabled("ana", &[]),
                set("ana", "templates", false),
                enabled("ana", &[]),
            ],
        ),
        case(
            "the groups expire thirty minutes after the last request",
            30,
            vec![
                set("ana", "lookups", true),
                forward(29),
                enabled("ana", &["lookups"]),
                forward(1),
                enabled("ana", &[]),
                set("ana", "templates", true),
                enabled("ana", &["templates"]),
            ],
        ),
        case(
            "enabled does not renew but seen does",
            30,
            vec![
                set("ana", "lookups", true),
                forward(29),
                enabled("ana", &["lookups"]),
                seen("ana"),
                forward(29),
                enabled("ana", &["lookups"]),
                forward(1),
                enabled("ana", &[]),
            ],
        ),
        case(
            "seen by a caller with no group on keeps no time for the next group",
            30,
            vec![
                seen("ana"),
                forward(10),
                set("ana", "lookups", true),
                forward(25),
                enabled("ana", &["lookups"]),
            ],
        ),
        case(
            "seen after the groups expired does not bring them back",
            30,
            vec![
                set("ana", "lookups", true),
                forward(30),
                seen("ana"),
                enabled("ana", &[]),
            ],
        ),
        case(
            "an expiry of zero turns the groups off at the next request",
            0,
            vec![set("ana", "lookups", true), enabled("ana", &[])],
        ),
    ]
}

/// The cases of the source of changes of a caller.
fn watching_cases() -> Vec<MemoryCase> {
    vec![
        case(
            "a source resolves once for each change of its caller",
            30,
            vec![
                open("first", "ana"),
                poll("first", "pending"),
                set("ana", "lookups", true),
                poll("first", "change"),
                poll("first", "pending"),
                set("ana", "lookups", false),
                poll("first", "change"),
                poll("first", "pending"),
            ],
        ),
        case(
            "two changes before one poll resolve the source once",
            30,
            vec![
                open("first", "ana"),
                set("ana", "lookups", true),
                set("ana", "lookups", false),
                poll("first", "change"),
                poll("first", "pending"),
            ],
        ),
        case(
            "a change of another caller does not resolve the source",
            30,
            vec![
                open("first", "ana"),
                poll("first", "pending"),
                set("luis", "lookups", true),
                poll("first", "pending"),
                set("luis", "lookups", false),
                poll("first", "pending"),
            ],
        ),
        case(
            "a set that changes nothing does not resolve the source",
            30,
            vec![
                set("ana", "lookups", true),
                open("first", "ana"),
                poll("first", "pending"),
                set("ana", "lookups", true),
                set("ana", "templates", false),
                poll("first", "pending"),
            ],
        ),
        case(
            "an expiry is not announced",
            30,
            vec![
                set("ana", "lookups", true),
                open("first", "ana"),
                poll("first", "pending"),
                forward(30),
                enabled("ana", &[]),
                poll("first", "pending"),
            ],
        ),
        case(
            "a set on an expired caller is a change and a set off is not",
            30,
            vec![
                set("ana", "lookups", true),
                open("first", "ana"),
                poll("first", "pending"),
                forward(30),
                set("ana", "lookups", false),
                poll("first", "pending"),
                set("ana", "lookups", true),
                poll("first", "change"),
            ],
        ),
        case(
            "every source of a caller resolves, and a source opened later works",
            30,
            vec![
                open("first", "ana"),
                open("second", "ana"),
                poll("first", "pending"),
                poll("second", "pending"),
                poll("second", "pending"),
                set("ana", "lookups", true),
                poll("first", "change"),
                poll("second", "change"),
                open("later", "ana"),
                poll("later", "pending"),
                set("ana", "lookups", false),
                poll("later", "change"),
            ],
        ),
    ]
}

/// The case of one source polled many times, which keeps the last poll only.
fn polled_case() -> MemoryCase {
    let mut polled = vec![open("first", "ana")];
    polled.extend(repeat_n(poll("first", "pending"), 100));
    polled.extend([
        set("ana", "lookups", true),
        poll("first", "change"),
        poll("first", "pending"),
    ]);
    case("one source polled many times is resolved once", 30, polled)
}

/// The cases of a memory state manager. A case's script runs against one state manager whose
/// clock the script moves: `set`, `seen` and `enabled` for a caller named by `who`, `forward` in
/// minutes, and a source of changes of a caller, `open`ed under a name and `poll`ed, where the
/// answer is the text `change`, or `pending` where it is not there yet.
pub fn memory_cases() -> Vec<MemoryCase> {
    [keeping_cases(), watching_cases(), vec![polled_case()]].concat()
}

/// What the Rust side hands each language's program.
pub fn input() -> Value {
    json!({
        "rows": rows().iter().map(|held| json!({
            "failsEnabled": held.fails_enabled,
            "failsSet": held.fails_set,
            "name": held.name,
            "on": held.on,
            "steps": held.steps.iter().map(|step| json!({
                "at": place_of(step.at),
                "gone": step.gone,
                "headers": pairs(&step.headers),
                "method": "POST",
                "named": step.named,
                "path": "/mcp",
                "request": step.request,
                "scopes": step.scopes,
                "script": step.script,
                "via": if step.via == Via::Http { "http" } else { "stdio" },
            })).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
        "memory": memory_cases().iter().map(|held| json!({
            "expiryMinutes": held.expiry_minutes,
            "name": held.name,
            "steps": held.steps,
        })).collect::<Vec<_>>(),
    })
}

/// The answers each case of the memory state manager must give, in order.
pub fn memory_expectations() -> Vec<Value> {
    memory_cases()
        .iter()
        .map(|held| {
            Value::Array(
                held.steps
                    .iter()
                    .filter_map(|step| step.get("expect").cloned())
                    .collect(),
            )
        })
        .collect()
}

pub fn http_json(body: &[u8], headers: &[(String, String)], status: u16) -> Value {
    json!({
        "body": String::from_utf8(body.to_vec()).unwrap(),
        "headers": pairs(headers),
        "status": status,
    })
}

fn workspace_stdio(step: &Step, caller: &Caller) -> Value {
    let lines = Recorder::default();
    let in_flight = mcp_atlas_dispatcher::McpInFlight::default();
    let reply = ready_output(mcp_atlas_dispatcher::serve(
        &step.request,
        "Workspace",
        None,
        &WORKSPACE,
        |_call| caller.clone(),
        mcp_atlas_dispatcher::McpHost::new(&in_flight, &lines),
        &|ctx: &Caller, part, method: &str, params: &Value| {
            Box::pin(async move {
                match part {
                    0 => mcp_atlas_dispatcher::route(method, params, &Stand, ctx).await,
                    1 => mcp_chart_dispatcher::route(method, params, &Stand, ctx).await,
                    _ => None,
                }
            })
        },
    ));
    json!({ "reply": reply, "written": lines.written() })
}

fn workspace_http(step: &Step, caller: &Caller) -> Value {
    let terms = mcp_atlas_dispatcher::McpHttpRequest::new(
        "POST".to_owned(),
        "/mcp".to_owned(),
        step.headers.clone(),
        step.request.clone().into_bytes(),
    );
    let server = mcp_atlas_dispatcher::McpServer::new(&WORKSPACE, None, "Workspace");
    let mut admitted = step.named.map_or_else(
        || mcp_atlas_dispatcher::McpAdmitted::new(caller.clone()),
        |name| mcp_atlas_dispatcher::McpAdmitted::named(caller.clone(), name.to_owned()),
    );
    if let Some(scopes) = &step.scopes {
        admitted = admitted.with_scopes(scopes.iter().map(|scope| (*scope).to_owned()).collect());
    }
    let response: mcp_atlas_dispatcher::McpHttpResponse = through(|stream: &Recorded| {
        ready_output(mcp_atlas_dispatcher::serve_http(
            &terms,
            &SETTINGS,
            stream,
            &server,
            async |_request: &mcp_atlas_dispatcher::McpHttpRequest,
                   _call: mcp_atlas_dispatcher::McpCall| {
                Ok::<_, mcp_atlas_dispatcher::McpDenied>(admitted.clone())
            },
            &|ctx: &Caller, part, method: &str, params: &Value| {
                Box::pin(async move {
                    match part {
                        0 => mcp_atlas_dispatcher::route(method, params, &Stand, ctx).await,
                        1 => mcp_chart_dispatcher::route(method, params, &Stand, ctx).await,
                        _ => None,
                    }
                })
            },
        ))
    });
    http_json(response.body(), response.headers(), response.status())
}

fn answered(step: &Step, caller: &Caller) -> Value {
    match (step.at, step.via) {
        (Place::Atlas, Via::Stdio) => mcp_atlas_dispatcher::driving::driven_stdio(step, caller),
        (Place::Atlas, Via::Http) => mcp_atlas_dispatcher::driving::driven_http(step, caller),
        (Place::Vault, Via::Stdio) => mcp_vault_dispatcher::driving::driven_stdio(step, &()),
        (Place::Vault, Via::Http) => mcp_vault_dispatcher::driving::driven_http(step, &()),
        (Place::Workspace, Via::Stdio) => workspace_stdio(step, caller),
        (Place::Workspace, Via::Http) => workspace_http(step, caller),
    }
}

fn rust_row(held: &Row) -> Value {
    let caller = Caller {
        store: Arc::new(store(&held.on, held.fails_enabled, held.fails_set)),
    };
    let steps: Vec<Value> = held
        .steps
        .iter()
        .map(|step| answered(step, &caller))
        .collect();
    json!({
        "calls": caller.store.calls(),
        "on": caller.store.groups(),
        "steps": steps,
    })
}

/// What the Rust dispatchers answer for every row, in the shape each language's program reports.
pub fn rust_report() -> Value {
    json!({ "rows": rows().iter().map(rust_row).collect::<Vec<_>>() })
}

fn schema_errors(definition: &str, instance: &Value) -> Vec<String> {
    let schema: Value = serde_json::from_str(MCP_SCHEMA).unwrap();
    let rooted = json!({ "$ref": format!("#/$defs/{definition}"), "$defs": schema["$defs"] });
    let validator = jsonschema::validator_for(&rooted).unwrap();
    validator
        .iter_errors(instance)
        .map(|error| format!("{error} at {}", error.instance_path()))
        .collect()
}

fn held_to(definition: &str, instance: &Value) {
    assert_eq!(
        schema_errors(definition, instance),
        Vec::<String>::new(),
        "{definition}: {instance:#}"
    );
}

/// The definition of the official schema the `result` of `method` is.
fn result_definition(method: &str) -> Option<&'static str> {
    match method {
        "tools/list" => Some("ListToolsResult"),
        "tools/call" => Some("CallToolResult"),
        "resources/read" => Some("ReadResourceResult"),
        "server/discover" => Some("DiscoverResult"),
        _ => None,
    }
}

/// Holds one message a server wrote to the definition of the official schema it is, `method`
/// being the method of the request it answers.
fn assert_message_valid(method: &str, text: &str) {
    let message: Value = serde_json::from_str(text).unwrap();
    if message.get("error").is_some() {
        held_to("JSONRPCErrorResponse", &message);
    } else if message.get("result").is_some() {
        held_to("JSONRPCResultResponse", &message);
        if let Some(definition) = result_definition(method) {
            held_to(definition, &message["result"]);
        }
        if method == "subscriptions/listen" {
            held_to("SubscriptionsListenResultResponse", &message);
        }
    } else {
        let definition = match message["method"].as_str().unwrap() {
            "notifications/subscriptions/acknowledged" => {
                Some("SubscriptionsAcknowledgedNotification")
            }
            "notifications/tools/list_changed" => Some("ToolListChangedNotification"),
            "notifications/resources/list_changed" => Some("ResourceListChangedNotification"),
            _ => None,
        };
        held_to(definition.unwrap(), &message);
    }
}

fn event_texts(body: &str) -> Vec<&str> {
    body.split_terminator("\n\n")
        .map(|event| {
            event
                .strip_prefix("event: message\ndata: ")
                .unwrap_or(event)
        })
        .filter(|event| *event != ":")
        .collect()
}

/// Holds every message of a row's answers to the official schema.
fn assert_row_valid(held: &Row, answers: &Value) {
    for (step, answer) in held.steps.iter().zip(answers["steps"].as_array().unwrap()) {
        let method = serde_json::from_str::<Value>(&step.request)
            .ok()
            .and_then(|request| request["method"].as_str().map(str::to_owned))
            .unwrap_or_default();
        if let Some(body) = answer["body"].as_str() {
            for text in event_texts(body) {
                assert_message_valid(&method, text);
            }
        }
        if let Some(reply) = answer["reply"].as_str() {
            assert_message_valid(&method, reply);
        }
        for text in answer["written"].as_array().into_iter().flatten() {
            assert_message_valid(&method, text.as_str().unwrap());
        }
        for text in answer["asked"].as_array().into_iter().flatten() {
            assert_message_valid("tools/call", text.as_str().unwrap());
        }
    }
}

/// The message a step answered, whichever way it travelled.
fn message_of(answer: &Value) -> Value {
    let text = answer["reply"]
        .as_str()
        .or_else(|| answer["body"].as_str())
        .unwrap();
    serde_json::from_str(text).unwrap()
}

fn result_of(answer: &Value) -> Value {
    message_of(answer)["result"].clone()
}

fn names_of(answer: &Value) -> Vec<String> {
    result_of(answer)["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|tool| tool["name"].as_str().unwrap().to_owned())
        .collect()
}

fn row_named<'rows>(report: &'rows Value, name: &str) -> &'rows Value {
    let at = rows().iter().position(|held| held.name == name).unwrap();
    &report["rows"][at]
}

fn with_three(more: &[&str]) -> Vec<String> {
    THREE
        .iter()
        .chain(more)
        .map(|name| (*name).to_owned())
        .collect()
}

fn text_with(table: &[&str]) -> String {
    format!("{SKILL_HEAD}{}", table.concat())
}

/// The three tools as the owner wrote them, for a server whose one group is `maps`.
fn assert_three_tools(listed: &Value) {
    let chosen = json!({
        "additionalProperties": false,
        "properties": { "group": { "enum": ["maps"], "type": "string" } },
        "required": ["group"],
        "type": "object",
    });
    assert_eq!(
        listed["tools"][0],
        json!({
            "annotations": { "readOnlyHint": true },
            "description": LIST_DESCRIPTION,
            "inputSchema": {
                "additionalProperties": false,
                "properties": {},
                "required": [],
                "type": "object",
            },
            "name": "mcp_list_groups",
            "title": "Mcp List Groups",
        })
    );
    assert_eq!(
        listed["tools"][1],
        json!({
            "description": ENABLE_DESCRIPTION,
            "inputSchema": chosen,
            "name": "mcp_enable_group",
            "title": "Mcp Enable Group",
        })
    );
    assert_eq!(
        listed["tools"][2],
        json!({
            "description": DISABLE_DESCRIPTION,
            "inputSchema": chosen,
            "name": "mcp_disable_group",
            "title": "Mcp Disable Group",
        })
    );
}

/// What the owner wrote of switching a group on and off.
fn assert_switching(report: &Value) {
    let first = row_named(report, "a list with no group on");
    assert_eq!(names_of(&first["steps"][0]), with_three(&["get-edition"]));
    let listed = result_of(&first["steps"][0]);
    assert_eq!(listed["ttlMs"], 0_u64);
    assert_eq!(listed["cacheScope"], "private");
    assert_three_tools(&listed);

    let turned = row_named(report, "a group turned on and off");
    let steps = turned["steps"].as_array().unwrap();
    assert_eq!(
        result_of(&steps[0])["structuredContent"],
        json!({ "on": ["maps"] })
    );
    assert_eq!(
        names_of(&steps[1]),
        with_three(&["find-map", "get-edition"])
    );
    assert_eq!(
        result_of(&steps[4])["structuredContent"],
        json!({ "on": [] })
    );
    assert_eq!(names_of(&steps[5]), with_three(&["get-edition"]));
    assert_eq!(turned["on"], json!([]));

    let off = row_named(report, "a call to a tool of a group that is off");
    assert_eq!(off["calls"], json!(["seen", "seen", "seen", "seen"]));
}

/// What the owner wrote of a group the endpoint does not hold and of a state manager that fails.
fn assert_refusals(report: &Value) {
    let refused = row_named(report, "a group the endpoint does not hold");
    assert!(
        !refused["calls"]
            .as_array()
            .unwrap()
            .iter()
            .any(|call| call.as_str().unwrap().starts_with("set")),
        "{refused:#}"
    );
    let fault: Value = serde_json::from_str(
        result_of(&refused["steps"][0])["content"][0]["text"]
            .as_str()
            .unwrap(),
    )
    .unwrap();
    assert_eq!(fault["fault"]["kind"], "failed-validation");
    assert_eq!(fault["fault"]["issues"][0]["field"], "group");

    let unreadable = row_named(report, "a state manager that cannot read");
    for at in [0, 1, 3] {
        let answer = message_of(&unreadable["steps"][at]);
        assert_eq!(answer["error"]["code"], -32_603_i64, "{answer}");
    }
    let unwritable = row_named(report, "a state manager that cannot write");
    assert_eq!(
        result_of(&unwritable["steps"][0])["content"],
        json!([{ "text": "The group could not be turned on.", "type": "text" }])
    );
    assert_eq!(
        result_of(&unwritable["steps"][1])["content"],
        json!([{ "text": "The group could not be turned off.", "type": "text" }])
    );
    let told = row_named(report, "a request the state manager is told of");
    let seen_calls = told["calls"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|call| *call == "seen")
        .count();
    assert_eq!(seen_calls, 9, "{told:#}");
}

/// What the owner wrote of the skill, and of the groups of an endpoint and of a caller's scopes.
fn assert_endpoint(report: &Value) {
    let skills = row_named(report, "the skill that teaches the groups");
    assert_eq!(
        result_of(&skills["steps"][4])["contents"][0]["text"],
        text_with(&["| `maps` | Finds a map by its identifier. | `find-map` |\n"])
    );
    let held = row_named(report, "an endpoint of two services that declare one group");
    assert_eq!(
        result_of(&held["steps"][0])["structuredContent"],
        json!({
            "groups": [{
                "description": "Reads the archive.",
                "name": "archive",
                "on": false,
                "tools": ["open-archive"],
            }, {
                "description": "Finds a map by its identifier.",
                "name": "maps",
                "on": false,
                "tools": ["find-map", "find-chart", "list-charts"],
            }],
        })
    );
    assert_eq!(
        names_of(&held["steps"][2]),
        with_three(&["find-map", "get-edition", "find-chart", "list-charts"])
    );
    let scoped = row_named(report, "a caller whose scopes leave a tool and a group out");
    let steps = scoped["steps"].as_array().unwrap();
    assert_eq!(
        result_of(&steps[0])["structuredContent"],
        json!({
            "groups": [{
                "description": "Reads the archive.",
                "name": "archive",
                "on": true,
                "tools": ["open-archive"],
            }, {
                "description": "Finds a map by its identifier.",
                "name": "maps",
                "on": true,
                "tools": ["list-charts"],
            }],
        })
    );
    assert_eq!(
        result_of(&steps[2])["contents"][0]["text"],
        text_with(&[
            "| `archive` | Reads the archive. | `open-archive` |\n",
            "| `maps` | Finds a map by its identifier. | `list-charts` |\n",
        ])
    );
}

fn written_of(answer: &Value) -> Vec<Value> {
    answer["written"]
        .as_array()
        .unwrap()
        .iter()
        .map(|line| serde_json::from_str(line.as_str().unwrap()).unwrap())
        .collect()
}

/// What a stdio server writes ahead of the answer of a switch: the bare notification, unless a
/// listen that asked for tool list changes is in flight.
fn assert_notices(report: &Value) {
    let bare = json!({ "jsonrpc": "2.0", "method": "notifications/tools/list_changed" });
    let twice = row_named(
        report,
        "a group turned on twice and a group of a service that declares none",
    );
    for at in 0..4 {
        assert_eq!(written_of(&twice["steps"][at]), from_ref(&bare), "{at}");
    }
    for at in 4..6 {
        assert_eq!(written_of(&twice["steps"][at]), Vec::<Value>::new(), "{at}");
    }
    let inside = row_named(report, "a group turned on while a listen is in flight");
    let steps = inside["steps"].as_array().unwrap();
    let announced = written_of(&steps[0]);
    assert_eq!(announced.len(), 2, "{announced:?}");
    assert_eq!(
        announced[1]["params"]["_meta"]["io.modelcontextprotocol/subscriptionId"],
        1_u64
    );
    assert_eq!(
        message_of(&json!({ "reply": steps[0]["asked"][0] }))["result"]["structuredContent"],
        json!({ "on": ["maps"] })
    );
    let listed = written_of(&steps[1]);
    assert_eq!(listed.len(), 2, "{listed:?}");
    assert_eq!(
        listed[0]["method"],
        "notifications/subscriptions/acknowledged"
    );
    assert_eq!(listed[1], bare);
    assert_eq!(written_of(&steps[2]).len(), 1);
    assert_eq!(steps[2]["asked"].as_array().unwrap().len(), 2);
    let ended = written_of(&steps[3]);
    assert_eq!(ended.len(), 2, "{ended:?}");
    assert_eq!(
        ended[0]["method"],
        "notifications/subscriptions/acknowledged"
    );
    assert_eq!(ended[1], bare);
    assert_eq!(steps[3]["asked"].as_array().unwrap().len(), 2);
    for at in [4, 5] {
        assert_eq!(steps[at]["reply"], Value::Null, "{at}");
        assert_eq!(written_of(&steps[at]), Vec::<Value>::new(), "{at}");
    }
    for at in [6, 7] {
        assert!(steps[at]["reply"].is_string(), "{at}");
    }
}

/// Holds what a report says to what the owner wrote of the groups, so that a server that agrees
/// with the Rust dispatcher on a wrong text still fails.
fn assert_design(report: &Value) {
    assert_switching(report);
    assert_refusals(report);
    assert_endpoint(report);
    assert_notices(report);
}

/// Holds the report of a language's program to what the Rust dispatchers answered and to what the
/// owner wrote, and the answers of its memory state manager to the cases.
pub fn assert_matches(report: &Value) {
    let rust = rust_report();
    let held = rows();
    assert_eq!(
        report["rows"].as_array().unwrap().len(),
        held.len(),
        "{report:#}"
    );
    for (at, one) in held.iter().enumerate() {
        assert_eq!(report["rows"][at], rust["rows"][at], "{}", one.name);
    }
    assert_design(report);
    assert_eq!(
        report["memory"],
        Value::Array(memory_expectations()),
        "{report:#}"
    );
}

#[test]
fn the_rust_report_holds_to_the_schema_and_to_the_design() {
    let report = rust_report();
    for (one, answers) in rows().iter().zip(report["rows"].as_array().unwrap()) {
        assert_row_valid(one, answers);
    }
    assert_design(&report);
}

#[test]
fn every_row_and_every_case_has_a_name_and_a_step() {
    let mut names: Vec<&str> = rows().iter().map(|held| held.name).collect();
    for held in rows() {
        assert!(!held.steps.is_empty(), "{}", held.name);
    }
    let count = names.len();
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), count);
    let mut cases: Vec<&str> = memory_cases().iter().map(|held| held.name).collect();
    let held = cases.len();
    cases.sort_unstable();
    cases.dedup();
    assert_eq!(cases.len(), held);
}

#[test]
fn every_entry_point_of_the_atlas_module_answers_alike() {
    every_entry_point!(
        mcp_atlas_dispatcher,
        AtlasServiceSchema,
        &[AtlasServiceSchema::MCP_GROUPS]
    );
}

#[test]
fn every_entry_point_of_the_chart_module_answers_alike() {
    every_entry_point!(
        mcp_chart_dispatcher,
        ChartServiceSchema,
        &[
            AtlasServiceSchema::MCP_GROUPS,
            ChartServiceSchema::MCP_GROUPS
        ]
    );
}

#[test]
fn every_entry_point_of_the_vault_module_answers_alike() {
    let (alone, served, status) = rust_serves_alike!(
        mcp_vault_dispatcher,
        VaultServiceSchema,
        Stand,
        ready_output
    );
    assert_eq!(alone, served);
    assert_eq!(status, 200);
    let (listening, listening_served) = rust_listens_alike!(
        mcp_vault_dispatcher,
        VaultServiceSchema,
        Stand,
        ready_output
    );
    assert_eq!(listening, listening_served);
    let (refused, ..) = rust_auth_answer!(
        mcp_vault_dispatcher,
        VaultServiceSchema,
        Stand,
        &list_row(),
        ready_output
    );
    assert_eq!(refused, 401);
}
