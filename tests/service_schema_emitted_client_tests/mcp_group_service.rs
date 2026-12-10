//! `AtlasService` and `ChartService`, which declare groups of tools and share the group `maps`,
//! `VaultService`, which declares none, and the stand-in that answers them with a state manager
//! that writes down every call: the Rust twins the TypeScript, Dart and Kotlin servers are measured
//! against for the groups.

use super::mcp_library_service::{
    BookError, BookInfo, BookInfoDraft, BookRequest, book_info_schema, book_request_schema,
};
use alloc::sync::Arc;
use core::future::{Future, ready};
use std::sync::Mutex;
use tixschema::service_schema;

macro_rules! grouped_by {
    ($($module:ident),*) => {$(
        impl super::$module::McpGrouped for Caller {
            type State = GroupStore;

            fn group_state(&self) -> &GroupStore {
                &self.store
            }
        }

        impl super::$module::McpGroupState<Caller> for GroupStore {
            fn enabled(
                &self,
                _ctx: &Caller,
            ) -> impl Future<Output = Result<Vec<String>, super::$module::McpGroupStateFailed>> {
                self.note("enabled");
                ready(if *self.fails_enabled.lock().unwrap() {
                    Err(super::$module::McpGroupStateFailed::new())
                } else {
                    Ok(self.on.lock().unwrap().clone())
                })
            }

            fn seen(&self, _ctx: &Caller) -> impl Future<Output = ()> {
                self.note("seen");
                ready(())
            }

            fn set(
                &self,
                _ctx: &Caller,
                group: &str,
                on: bool,
            ) -> impl Future<Output = Result<(), super::$module::McpGroupStateFailed>> {
                self.note(&format!("set {group} {on}"));
                if *self.fails_set.lock().unwrap() {
                    return ready(Err(super::$module::McpGroupStateFailed::new()));
                }
                self.switch(group, on);
                ready(Ok(()))
            }
        }
    )*};
}

/// The functions that ask the dispatcher module this is expanded into (a module that brings
/// `Recorder`, `Step`, `Stand`, `http_json`, `through`, `Recorded`, `ready_output`, `VecDeque`,
/// `Value` and `json` into scope), one service alone, a request
/// over stdio and over HTTP, and answer what it wrote in the shape every language's program
/// reports.
macro_rules! driven {
    ($ctx:ty) => {
        const SETTINGS: McpHttpSettings<'static> = McpHttpSettings::new(&[], None);

        /// A script entry that is a change; an `ask` entry is the request another caller of the
        /// same server makes while the listen is in flight.
        fn change_of(spec: &Value) -> McpChange {
            match spec["kind"].as_str().unwrap() {
                "resourcesListChanged" => McpChange::ResourcesListChanged,
                "toolsListChanged" => McpChange::ToolsListChanged,
                _ => McpChange::KeepAlive,
            }
        }

        pub fn driven_http(step: &Step, ctx: &$ctx) -> Value {
            let terms = McpHttpRequest::new(
                "POST".to_owned(),
                "/mcp".to_owned(),
                step.headers.clone(),
                step.request.clone().into_bytes(),
            );
            let mut admitted = step.named.map_or_else(
                || McpAdmitted::new(ctx.clone()),
                |name| McpAdmitted::named(ctx.clone(), name.to_owned()),
            );
            if let Some(scopes) = &step.scopes {
                admitted = admitted
                    .with_scopes(scopes.iter().map(|scope| (*scope).to_owned()).collect());
            }
            let response: McpHttpResponse = through(|stream: &Recorded| match &step.script {
                None => ready_output(answer_http(
                    &terms,
                    &SETTINGS,
                    stream,
                    &Stand,
                    async |_request: &McpHttpRequest, _call: McpCall| {
                        Ok::<_, McpDenied>(admitted.clone())
                    },
                )),
                Some(script) => {
                    let mut queue: VecDeque<_> = script.iter().map(change_of).collect();
                    let mut source = async || queue.pop_front();
                    ready_output(answer_http_listening(
                        &terms,
                        &SETTINGS,
                        stream,
                        &Stand,
                        async |_request: &McpHttpRequest, _call: McpCall| {
                            Ok::<_, McpDenied>(admitted.clone())
                        },
                        &mut source,
                    ))
                }
            });
            http_json(response.body(), response.headers(), response.status())
        }

        pub fn driven_stdio(step: &Step, ctx: &$ctx) -> Value {
            let lines = if step.gone {
                Recorder::gone()
            } else {
                Recorder::default()
            };
            let in_flight = McpInFlight::default();
            let asked = std::sync::Mutex::new(Vec::<Option<String>>::new());
            let reply = match &step.script {
                None => ready_output(answer(
                    &step.request,
                    &Stand,
                    |_call| ctx.clone(),
                    &lines,
                    &in_flight,
                )),
                Some(script) => {
                    let mut queue: VecDeque<_> = script.iter().collect();
                    let mut first = true;
                    let mut source = async || {
                        loop {
                            let spec = queue.pop_front()?;
                            if spec["kind"] == "after" {
                                return None;
                            }
                            if spec["kind"] != "ask" {
                                return Some(change_of(spec));
                            }
                            if core::mem::take(&mut first) {
                                let mut waiting = true;
                                core::future::poll_fn(|cx| {
                                    if core::mem::take(&mut waiting) {
                                        cx.waker().wake_by_ref();
                                        return core::task::Poll::Pending;
                                    }
                                    core::task::Poll::Ready(())
                                })
                                .await;
                            }
                            let reply = answer(
                                spec["request"].as_str().unwrap(),
                                &Stand,
                                |_call| ctx.clone(),
                                &lines,
                                &in_flight,
                            )
                            .await;
                            asked.lock().unwrap().push(reply);
                        }
                    };
                    ready_output(answer_listening(
                        &step.request,
                        &Stand,
                        |_call| ctx.clone(),
                        &lines,
                        &in_flight,
                        &mut source,
                    ))
                }
            };
            for spec in step.script.iter().flatten().filter(|spec| spec["kind"] == "after") {
                let reply = ready_output(answer(
                    spec["request"].as_str().unwrap(),
                    &Stand,
                    |_call| ctx.clone(),
                    &lines,
                    &in_flight,
                ));
                asked.lock().unwrap().push(reply);
            }
            let mut report = json!({ "reply": reply, "written": lines.written() });
            let asked = asked.into_inner().unwrap();
            if !asked.is_empty() {
                report["asked"] = json!(asked);
            }
            report
        }
    };
}

/// Keeps maps in an atlas.
#[service_schema(transports = ["mcp"], mcp(groups(maps = "Finds a map by its identifier.")))]
pub trait AtlasService<Ctx> {
    /// Answers the map the identifier names.
    #[service_schema_op(mcp(name = "find-map", group = "maps", scopes = ["maps:read"]))]
    async fn find_map(&self, ctx: &Ctx, req: BookRequest) -> Result<BookInfo, BookError>;

    /// Answers the edition of the atlas.
    #[service_schema_op(mcp(title = "Atlas Edition", read_only))]
    async fn get_edition(&self, ctx: &Ctx, req: BookRequest) -> Result<BookInfo, BookError>;
}

/// Keeps charts in a drawer, and its own archive.
#[service_schema(transports = ["mcp"], mcp(groups(maps, archive = "Reads the archive.")))]
pub trait ChartService<Ctx> {
    /// Answers the chart the identifier names.
    #[service_schema_op(mcp(name = "find-chart", group = "maps", scopes = ["charts:read"]))]
    async fn find_chart(&self, ctx: &Ctx, req: BookRequest) -> Result<BookInfo, BookError>;

    /// Lists the charts of one drawer.
    #[service_schema_op(mcp(name = "list-charts", group = "maps"))]
    async fn list_charts(&self, ctx: &Ctx, req: BookRequest) -> Result<BookInfo, BookError>;

    /// Opens one box of the archive.
    #[service_schema_op(mcp(name = "open-archive", group = "archive", scopes = ["archive:read"]))]
    async fn open_archive(&self, ctx: &Ctx, req: BookRequest) -> Result<BookInfo, BookError>;
}

/// Keeps vaults, and declares no group.
#[service_schema(transports = ["mcp"])]
pub trait VaultService<Ctx> {
    /// Finds one vault.
    #[service_schema_op(mcp(name = "find-vault", scopes = ["vaults:read"]))]
    async fn find_vault(&self, ctx: &Ctx, req: BookRequest) -> Result<BookInfo, BookError>;

    /// Opens one vault.
    #[service_schema_op(mcp(name = "open-vault"))]
    async fn open_vault(&self, ctx: &Ctx, req: BookRequest) -> Result<BookInfo, BookError>;
}

/// Keeps the groups that are on in one list, writes down every call the dispatcher makes, and
/// fails the call a test asks it to.
#[derive(Default)]
pub struct GroupStore {
    pub calls: Mutex<Vec<String>>,
    pub fails_enabled: Mutex<bool>,
    pub fails_set: Mutex<bool>,
    pub on: Mutex<Vec<String>>,
}

impl GroupStore {
    pub fn calls(&self) -> Vec<String> {
        self.calls.lock().unwrap().clone()
    }

    pub fn groups(&self) -> Vec<String> {
        self.on.lock().unwrap().clone()
    }

    pub fn note(&self, call: &str) {
        self.calls.lock().unwrap().push(call.to_owned());
    }

    fn switch(&self, group: &str, on: bool) {
        let mut held = self.on.lock().unwrap();
        held.retain(|name| name != group);
        if on {
            held.push(group.to_owned());
        }
    }
}

/// The context of one request: it leads to the state manager.
#[derive(Clone, Default)]
pub struct Caller {
    pub store: Arc<GroupStore>,
}

grouped_by!(mcp_atlas_dispatcher, mcp_chart_dispatcher);

/// Answers every operation of the three services.
#[derive(Default)]
pub struct Stand;

impl Stand {
    fn answer(req: &BookRequest) -> Result<BookInfo, BookError> {
        if req.book_id == "book-1" {
            Ok(BookInfoDraft { pages: 7 }.into())
        } else {
            Err(BookError::NotFound)
        }
    }
}

// Every method below is synchronous work wrapped in an already-ready `Future`: nothing here waits
// on anything.
impl AtlasService<Caller> for Stand {
    fn find_map(
        &self,
        _ctx: &Caller,
        req: BookRequest,
    ) -> impl Future<Output = Result<BookInfo, BookError>> {
        ready(Self::answer(&req))
    }

    fn get_edition(
        &self,
        _ctx: &Caller,
        req: BookRequest,
    ) -> impl Future<Output = Result<BookInfo, BookError>> {
        ready(Self::answer(&req))
    }
}

impl ChartService<Caller> for Stand {
    fn find_chart(
        &self,
        _ctx: &Caller,
        req: BookRequest,
    ) -> impl Future<Output = Result<BookInfo, BookError>> {
        ready(Self::answer(&req))
    }

    fn list_charts(
        &self,
        _ctx: &Caller,
        req: BookRequest,
    ) -> impl Future<Output = Result<BookInfo, BookError>> {
        ready(Self::answer(&req))
    }

    fn open_archive(
        &self,
        _ctx: &Caller,
        req: BookRequest,
    ) -> impl Future<Output = Result<BookInfo, BookError>> {
        ready(Self::answer(&req))
    }
}

impl VaultService<()> for Stand {
    fn find_vault(
        &self,
        _ctx: &(),
        req: BookRequest,
    ) -> impl Future<Output = Result<BookInfo, BookError>> {
        ready(Self::answer(&req))
    }

    fn open_vault(
        &self,
        _ctx: &(),
        req: BookRequest,
    ) -> impl Future<Output = Result<BookInfo, BookError>> {
        ready(Self::answer(&req))
    }
}

/// A state manager that starts with `on` turned on, and fails `enabled`, `set`, or neither.
pub fn store(on: &[&str], fails_enabled: bool, fails_set: bool) -> GroupStore {
    GroupStore {
        calls: Mutex::new(Vec::new()),
        fails_enabled: Mutex::new(fails_enabled),
        fails_set: Mutex::new(fails_set),
        on: Mutex::new(on.iter().map(|group| (*group).to_owned()).collect()),
    }
}
