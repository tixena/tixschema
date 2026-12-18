//! Skills the application lists and serves while the server runs, as the TypeScript, Dart and
//! Kotlin `mcp` servers are held to them: `TorqueService`, which declares `mcp(skill_source)`, and
//! `BayService`, which also declares a group; the source every server is handed, which answers by
//! the account of the request; the requests; and what the Rust dispatchers answer to each, for
//! each account. Every message the Rust side answers is checked against the official schema.

use super::mcp_bay_dispatcher;
use super::mcp_library_rows::{Match, Row, assert_answer_valid, headers_for, request};
use super::mcp_library_service::{
    BookError, BookInfo, BookInfoDraft, BookRequest, book_info_schema, book_request_schema,
};
use super::mcp_streams::Recorded;
use super::mcp_torque_dispatcher;
use super::mcp_writer_rows::ready_output;
use crate::mcp_streams::through;
use core::future::{Future, ready};
use serde_json::{Value, json};
use tixschema::service_schema;

/// Writes, for one dispatcher module, the source of `Bench` and the writer of `Quiet`.
macro_rules! sourced_module {
    ($module:ident) => {
        impl $module::McpSkilled for Bench {
            type Skills = Shelf;

            fn skill_source(&self) -> &Shelf {
                &Shelf
            }
        }

        impl $module::McpSkillSource<Bench> for Shelf {
            fn listed(
                &self,
                ctx: &Bench,
            ) -> impl Future<
                Output = Result<Vec<$module::McpSourcedSkill>, $module::McpSkillSourceFailed>,
            > + Send {
                ready(
                    listed_for(ctx.0)
                        .ok_or_else($module::McpSkillSourceFailed::new)
                        .map(|listed| {
                            listed
                                .into_iter()
                                .map(|(name, description, files)| {
                                    $module::McpSourcedSkill::new(name, description, files)
                                })
                                .collect()
                        }),
                )
            }

            fn read(
                &self,
                ctx: &Bench,
                name: &str,
                path: &str,
            ) -> impl Future<
                Output = Result<Option<$module::McpSkillFile>, $module::McpSkillSourceFailed>,
            > + Send {
                ready(
                    read_for(ctx.0, name, path)
                        .map_err(|_unreadable| $module::McpSkillSourceFailed::new())
                        .map(|read| {
                            read.map(|file| match file {
                                Filed::Text(text) => $module::McpSkillFile::Text(text.to_owned()),
                                Filed::Blob(bytes, content_type) => $module::McpSkillFile::Blob {
                                    bytes: bytes.to_vec(),
                                    content_type: content_type.to_owned(),
                                },
                            })
                        }),
                )
            }
        }

        impl $module::McpEventWriter for Quiet {
            fn write(
                &self,
                _message: String,
            ) -> impl Future<Output = Result<(), $module::McpClientGone>> + Send {
                ready(Ok(()))
            }
        }
    };
}

/// Writes a test that answers through every entry point of one dispatcher module, so that nothing
/// it writes goes unused here.
macro_rules! every_entry_point {
    ($module:ident, $schema:ident, $test:ident $(, $groups:ident)?) => {
        #[test]
        fn $test() {
            use $module as m;
            macro_rules! route {
                () => {
                    &|ctx: &Bench, _part, method: &str, params: &Value| {
                        Box::pin(async move { m::route(method, params, &Bay, ctx).await })
                    }
                };
            }
            let endpoint = m::McpEndpoint::new(&[$schema::MCP_NAMES], &[m::catalog] $(, &[$schema::$groups])?);
            let server = m::McpServer::new(&endpoint, m::INSTRUCTIONS, m::SERVER_NAME);
            let text = request(&Value::from(1_u64), "skills/list", &json!({})).to_string();
            let asked = |call: m::McpCall| {
                call.progress(0.0_f64, None, None);
                Bench("ana")
            };
            let alone = ready_output(m::answer(&text, &Bay, asked, &Quiet, &m::McpInFlight::default()));
            let served = ready_output(m::serve(
                &text,
                m::SERVER_NAME,
                m::INSTRUCTIONS,
                &endpoint,
                asked,
                m::McpHost::new(&m::McpInFlight::default(), &Quiet),
                route!(),
            ));
            assert_eq!(alone, served);
            let mut changes = alloc::collections::VecDeque::from([
                m::McpChange::ResourcesListChanged,
                m::McpChange::ToolsListChanged,
                m::McpChange::ResourceUpdated { uri: "skill://torque-check/SKILL.md".to_owned() },
                m::McpChange::Task { task_id: "bay:1".to_owned(), state: json!({}) },
                m::McpChange::KeepAlive,
            ]);
            let mut source = async || changes.pop_front();
            let listening = ready_output(m::answer_listening(&text, &Bay, asked, &Quiet, &m::McpInFlight::default(), &mut source));
            assert_eq!(alone, listening);
            let mut never = async || None;
            let listening_served = ready_output(m::serve_listening(
                &text,
                &server,
                asked,
                m::McpHost::new(&m::McpInFlight::default(), &Quiet),
                route!(),
                &mut never,
            ));
            assert_eq!(alone, listening_served);
            let posted = m::McpHttpRequest::new(
                "POST".to_owned(),
                "/mcp".to_owned(),
                headers_for(&serde_json::from_str(&text).unwrap()),
                text.clone().into_bytes(),
            );
            let oauth = m::McpOAuth::new(&["https://auth.example"], "https://r.example", "https://r.example/meta", &["bay:read"]);
            let settings = m::McpHttpSettings::new(&[], Some(oauth));
            for denied in [
                m::McpDenied::NoValidCredentials { scope: None },
                m::McpDenied::InsufficientScope { scope: "bay:read".to_owned() },
                m::McpDenied::Forbidden,
            ] {
                let refused: m::McpHttpResponse = through(|stream: &Recorded| {
                    ready_output(m::answer_http(&posted, &settings, stream, &Bay, async |held: &m::McpHttpRequest, call: m::McpCall| {
                        assert!(held.mcp_name().is_none());
                        assert!(!held.headers().is_empty());
                        call.progress(1.0_f64, None, None);
                        Err::<m::McpAdmitted<Bench>, _>(denied.clone())
                    }))
                });
                assert!(matches!(refused.status(), 401 | 403));
            }
            let admitted: m::McpHttpResponse = through(|stream: &Recorded| {
                ready_output(m::serve_http(&posted, &settings, stream, &server, async |_held: &m::McpHttpRequest, _call: m::McpCall| {
                    Ok::<_, m::McpDenied>(m::McpAdmitted::named(Bench("ana"), "Named".to_owned()).with_scopes(Vec::new()))
                }, route!()))
            });
            assert_eq!(admitted.status(), 200);
            let mut never = async || None;
            let over: m::McpHttpResponse = through(|stream: &Recorded| {
                ready_output(m::answer_http_listening(&posted, &settings, stream, &Bay, async |_held: &m::McpHttpRequest, _call: m::McpCall| {
                    Ok::<_, m::McpDenied>(m::McpAdmitted::new(Bench("ana")))
                }, &mut never))
            });
            assert_eq!(over.status(), 200);
            let mut never = async || None;
            let over_served: m::McpHttpResponse = through(|stream: &Recorded| {
                ready_output(m::serve_http_listening(&posted, &settings, stream, &server, async |_held: &m::McpHttpRequest, _call: m::McpCall| {
                    Ok::<_, m::McpDenied>(m::McpAdmitted::new(Bench("ana")))
                }, route!(), &mut never))
            });
            assert_eq!(over_served.status(), 200);
            let rebuilt = m::McpHttpResponse::new(over_served.status(), over_served.headers().to_vec(), over_served.body().to_vec());
            assert_eq!(rebuilt, over_served);
        }
    };
}

macro_rules! answers_for {
    ($module:ident, $name:ident, $account:literal) => {
        /// What the Rust dispatcher answers to `text` for this account.
        pub fn $name(text: &str) -> Option<String> {
            ready_output($module::answer(
                text,
                &Bay,
                |_call| Bench($account),
                &Quiet,
                &$module::McpInFlight::default(),
            ))
        }
    };
}

macro_rules! http_answers_for {
    ($module:ident, $name:ident) => {
        /// What the Rust dispatcher answers to `text` posted over HTTP for `ana`: the status and the
        /// body.
        pub fn $name(text: &str) -> (u16, String) {
            let message: Value = serde_json::from_str(text).unwrap();
            let posted = $module::McpHttpRequest::new(
                "POST".to_owned(),
                "/mcp".to_owned(),
                headers_for(&message),
                text.as_bytes().to_vec(),
            );
            let settings = $module::McpHttpSettings::new(&[], None);
            let answered: $module::McpHttpResponse = through(|stream: &Recorded| {
                ready_output($module::answer_http(
                    &posted,
                    &settings,
                    stream,
                    &Bay,
                    async |_held: &$module::McpHttpRequest, _call: $module::McpCall| {
                        Ok::<_, $module::McpDenied>($module::McpAdmitted::new(Bench("ana")))
                    },
                ))
            });
            (
                answered.status(),
                String::from_utf8(answered.body().to_vec()).unwrap(),
            )
        }
    };
}

/// The description of `torque-check`.
pub const TORQUE: &str =
    "How to check the torque of a wheel nut. Use it before a car leaves the lift.";

/// What every server answers each account's rows with, the accounts in this order.
pub const ACCOUNTS: [&str; 4] = ["ana", "bob", "broken", "unreadable"];

/// The bytes of `chart.png`.
pub const CHART: [u8; 4] = [137, 80, 78, 71];

/// The Rust answer of each account, in the order of `ACCOUNTS`.
pub const TORQUE_ANSWERS: [fn(&str) -> Option<String>; 4] =
    [torque_ana, torque_bob, torque_broken, torque_unreadable];

/// The Rust answer of each account of the bay, in the order of `ACCOUNTS`.
pub const BAY_ANSWERS: [fn(&str) -> Option<String>; 4] =
    [bay_ana, bay_bob, bay_broken, bay_unreadable];

/// The account of a request: `ana` holds `torque-check`, `bob` holds nothing, the source fails to
/// list for `broken` and to read for `unreadable`.
#[derive(Clone, Copy, Default)]
pub struct Bench(pub &'static str);

/// The stand-in that answers every operation of both services.
pub struct Bay;

/// One file on the shelf.
enum Filed {
    Blob(&'static [u8], &'static str),
    Text(&'static str),
}

/// Writes nowhere: these runs compare the answer alone.
pub struct Quiet;

/// The source of the skills, for every account.
pub struct Shelf;

/// Answers the tools of both services.
#[service_schema(transports = ["mcp"], mcp(skill_source))]
pub trait TorqueService<Ctx> {
    /// Answers how many pages one manual has.
    async fn get_manual(&self, ctx: &Ctx, req: BookRequest) -> Result<BookInfo, BookError>;
}

/// The bays of a workshop, whose lifts are in a group.
#[service_schema(transports = ["mcp"], mcp(groups(lifts = "Raises and lowers the lifts."), skill_source))]
pub trait BayService<Ctx> {
    /// Answers how many pages one lift's manual has.
    #[service_schema_op(mcp(group = "lifts"))]
    async fn get_lift(&self, ctx: &Ctx, req: BookRequest) -> Result<BookInfo, BookError>;
}

impl Bay {
    fn manual(req: &BookRequest) -> Result<BookInfo, BookError> {
        if req.book_id == "manual-1" {
            Ok(BookInfoDraft { pages: 9 }.into())
        } else {
            Err(BookError::NotFound)
        }
    }
}

impl TorqueService<Bench> for Bay {
    fn get_manual(
        &self,
        _ctx: &Bench,
        req: BookRequest,
    ) -> impl Future<Output = Result<BookInfo, BookError>> {
        ready(Self::manual(&req))
    }
}

impl BayService<Bench> for Bay {
    fn get_lift(
        &self,
        _ctx: &Bench,
        req: BookRequest,
    ) -> impl Future<Output = Result<BookInfo, BookError>> {
        ready(Self::manual(&req))
    }
}

impl mcp_bay_dispatcher::McpGrouped for Bench {
    type State = Shelf;

    fn group_state(&self) -> &Shelf {
        &Shelf
    }
}

impl mcp_bay_dispatcher::McpGroupState<Bench> for Shelf {
    fn enabled(
        &self,
        _ctx: &Bench,
    ) -> impl Future<Output = Result<Vec<String>, mcp_bay_dispatcher::McpGroupStateFailed>> + Send
    {
        ready(Ok(Vec::new()))
    }

    fn set(
        &self,
        _ctx: &Bench,
        _group: &str,
        _on: bool,
    ) -> impl Future<Output = Result<(), mcp_bay_dispatcher::McpGroupStateFailed>> + Send {
        ready(Err(mcp_bay_dispatcher::McpGroupStateFailed::new()))
    }
}

/// A clock that stands still, for a memory state manager built with `with_clock`.
struct Fixed;

impl mcp_bay_dispatcher::McpClock for Fixed {
    fn now_ms(&self) -> u64 {
        0
    }
}

sourced_module!(mcp_torque_dispatcher);
sourced_module!(mcp_bay_dispatcher);

every_entry_point!(
    mcp_torque_dispatcher,
    TorqueServiceSchema,
    the_torque_dispatcher_answers_through_every_entry_point
);
every_entry_point!(
    mcp_bay_dispatcher,
    BayServiceSchema,
    the_bay_dispatcher_answers_through_every_entry_point,
    MCP_GROUPS
);

answers_for!(mcp_torque_dispatcher, torque_ana, "ana");
answers_for!(mcp_torque_dispatcher, torque_bob, "bob");
answers_for!(mcp_torque_dispatcher, torque_broken, "broken");
answers_for!(mcp_torque_dispatcher, torque_unreadable, "unreadable");
answers_for!(mcp_bay_dispatcher, bay_ana, "ana");
answers_for!(mcp_bay_dispatcher, bay_bob, "bob");
answers_for!(mcp_bay_dispatcher, bay_broken, "broken");
answers_for!(mcp_bay_dispatcher, bay_unreadable, "unreadable");

http_answers_for!(mcp_torque_dispatcher, torque_http);
http_answers_for!(mcp_bay_dispatcher, bay_http);

/// What `listed` answers for `account`, `None` where it fails: each skill's name, description and
/// files other than `SKILL.md`. `ana` also lists a skill whose name breaks the rules, one that takes
/// the name of the skill of the groups, and one whose file leaves its root.
fn listed_for(account: &str) -> Option<Vec<(String, String, Vec<String>)>> {
    let held = |name: &str, description: &str, files: &[&str]| {
        (
            name.to_owned(),
            description.to_owned(),
            files.iter().map(|path| (*path).to_owned()).collect(),
        )
    };
    match account {
        "ana" | "unreadable" => Some(vec![
            held(
                "torque-check",
                TORQUE,
                &["references/values.md", "chart.png"],
            ),
            held("Bad_Name", "Breaks the rule of a name.", &[]),
            held(
                "mcp-tool-groups",
                "Takes the name of the skill of the groups.",
                &[],
            ),
            held(
                "escapes",
                "Names a file outside its root.",
                &["../torque-check/SKILL.md"],
            ),
            held("alignment", "How to align the wheels.", &[]),
        ]),
        "bob" => Some(Vec::new()),
        _ => None,
    }
}

/// What `read` answers for the file at `path` of `account`'s skill `name`, an error where it fails.
fn read_for(account: &str, name: &str, path: &str) -> Result<Option<Filed>, &'static str> {
    if account == "unreadable" {
        return Err("the shelf is unreadable");
    }
    Ok(match (name, path) {
        ("torque-check", "SKILL.md") => Some(Filed::Text(
            "# Torque check\n\n1. Set the wrench to the value in references/values.md.\n2. Tighten in a star pattern.\n",
        )),
        ("torque-check", "references/values.md") => Some(Filed::Text("110 Nm\n")),
        ("torque-check", "chart.png") => Some(Filed::Blob(&CHART, "image/png")),
        ("alignment", "SKILL.md") => Some(Filed::Text("# Alignment\n\nSet the toe to zero.\n")),
        _ => None,
    })
}

fn row(name: &'static str, request_id: u64, method: &str, params: &Value) -> Row {
    Row {
        matches: Match::Exact,
        name,
        text: request(&Value::from(request_id), method, params).to_string(),
    }
}

fn read_tool(name: &'static str, request_id: u64, arguments: &Value) -> Row {
    row(
        name,
        request_id,
        "tools/call",
        &json!({ "name": "mcp_read_skill", "arguments": arguments }),
    )
}

/// The rows that list and read the skills.
fn listing_rows() -> Vec<Row> {
    vec![
        row("server/discover", 1, "server/discover", &json!({})),
        row("tools/list", 2, "tools/list", &json!({})),
        row("skills/list", 3, "skills/list", &json!({})),
        row(
            "a sourced skill by name",
            4,
            "skills/get",
            &json!({ "name": "torque-check" }),
        ),
        row(
            "a sourced skill by URI",
            5,
            "skills/get",
            &json!({ "uri": "skill://torque-check/SKILL.md" }),
        ),
        row(
            "a skill nobody has",
            6,
            "skills/get",
            &json!({ "name": "no-such-skill" }),
        ),
        row(
            "the manifest",
            7,
            "resources/read",
            &json!({ "uri": "skill://torque-check/SKILL.md" }),
        ),
        row(
            "a second file",
            8,
            "resources/read",
            &json!({ "uri": "skill://torque-check/references/values.md" }),
        ),
        row(
            "a blob",
            9,
            "resources/read",
            &json!({ "uri": "skill://torque-check/chart.png" }),
        ),
        row(
            "an unlisted file",
            10,
            "resources/read",
            &json!({ "uri": "skill://torque-check/other.md" }),
        ),
        row(
            "a path out of the root",
            11,
            "resources/read",
            &json!({ "uri": "skill://torque-check/../alignment/SKILL.md" }),
        ),
        row(
            "a skill the rules leave out",
            12,
            "resources/read",
            &json!({ "uri": "skill://escapes/SKILL.md" }),
        ),
    ]
}

/// The rows that call the tools.
fn tool_rows() -> Vec<Row> {
    vec![
        row(
            "mcp_list_skills",
            13,
            "tools/call",
            &json!({ "name": "mcp_list_skills", "arguments": {} }),
        ),
        read_tool(
            "mcp_read_skill of the manifest",
            14,
            &json!({ "name": "torque-check" }),
        ),
        read_tool(
            "mcp_read_skill of a second file",
            15,
            &json!({ "name": "torque-check", "path": "references/values.md" }),
        ),
        read_tool(
            "mcp_read_skill of a blob",
            16,
            &json!({ "name": "torque-check", "path": "chart.png" }),
        ),
        read_tool(
            "mcp_read_skill of an unknown skill",
            17,
            &json!({ "name": "no-such-skill" }),
        ),
        read_tool(
            "mcp_read_skill of an unknown file",
            18,
            &json!({ "name": "torque-check", "path": "other.md" }),
        ),
        read_tool("mcp_read_skill with no arguments", 19, &json!({})),
        read_tool(
            "mcp_read_skill of the skill of the groups",
            20,
            &json!({ "name": "mcp-tool-groups" }),
        ),
        row(
            "a tool of the service",
            21,
            "tools/call",
            &json!({ "name": "get-manual", "arguments": { "book_id": "manual-1" } }),
        ),
        row(
            "a tool of the bay",
            22,
            "tools/call",
            &json!({ "name": "get-lift", "arguments": { "book_id": "manual-1" } }),
        ),
    ]
}

/// The requests of a run, in order: each is answered for every account.
pub fn rows() -> Vec<Row> {
    let mut held = listing_rows();
    held.extend(tool_rows());
    held
}

/// Each row as an HTTP request: its headers and its body.
pub fn http_requests() -> Vec<(Vec<(String, String)>, String)> {
    rows()
        .into_iter()
        .map(|asked| {
            let message: Value = serde_json::from_str(&asked.text).unwrap();
            (headers_for(&message), asked.text)
        })
        .collect()
}

/// Holds the HTTP answers of a server, each a status and a body, to the Rust dispatcher's.
pub fn assert_http(which: &str, rust: fn(&str) -> (u16, String), answers: &[(u16, String)]) {
    let asked = rows();
    assert_eq!(answers.len(), asked.len(), "{which}");
    for (row, answered) in asked.iter().zip(answers) {
        assert_eq!(answered, &rust(&row.text), "{which}: {}", row.name);
    }
}

#[test]
fn the_rust_dispatchers_answer_every_row_and_every_answer_passes_the_schema() {
    for answering in TORQUE_ANSWERS.iter().chain(&BAY_ANSWERS) {
        for asked in rows() {
            let answered = answering(&asked.text).unwrap();
            assert_answer_valid(&super::mcp_library_rows::method_of(&asked.text), &answered);
        }
    }
}

#[test]
fn ana_lists_her_skill_with_its_manifest_and_the_rules_leave_the_others_out() {
    let listed: Value = serde_json::from_str(&torque_ana(&rows()[2].text).unwrap()).unwrap();
    let names: Vec<&str> = listed["result"]["skills"]
        .as_array()
        .unwrap()
        .iter()
        .map(|skill| skill["frontmatter"]["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["alignment", "torque-check"]);
    let bay: Value = serde_json::from_str(&bay_ana(&rows()[2].text).unwrap()).unwrap();
    assert_eq!(bay["result"]["skills"].as_array().unwrap().len(), 3);
}

#[test]
fn the_bay_memory_state_announces_a_group_turned_on() {
    use mcp_bay_dispatcher as m;
    assert_eq!(BayServiceSchema::MCP_GROUPS.len(), 1);
    let held = m::McpMemoryGroupState::new(30, |ctx: &Bench| ctx.0);
    let mut announced = held.changes(&Bench("ana"));
    ready_output(m::McpGroupState::set(&held, &Bench("ana"), "lifts", true)).unwrap();
    assert!(matches!(
        ready_output(announced.next()),
        Some(m::McpChange::ToolsListChanged)
    ));
    let timed = m::McpMemoryGroupState::with_clock(0, |ctx: &Bench| ctx.0, Fixed);
    ready_output(m::McpGroupState::seen(&timed, &Bench("ana")));
    assert!(m::McpClock::now_ms(&m::McpSystemClock::default()) < u64::MAX);
    assert!(m::McpClock::now_ms(&m::McpSystemClock::new()) < u64::MAX);
}
