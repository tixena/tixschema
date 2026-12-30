#### The `mcp` Transport

`#[service_schema(transports = ["mcp"])]` asks for a Model Context Protocol server: each operation becomes one tool (unless a resource flag below makes it something else), listed in the order the trait declares them, and the trait's rustdoc becomes the server's `instructions`. It sits beside the other transports (`transports = ["mcp", "ws_rpc"]`), and every operation keeps its handler, message, success and error on each of them. The macro writes the tool list, a Rust dispatcher macro and a Rust client macro; the servers and clients of the other languages are separate parts of the transport.

```rust,ignore
/// Reads and renames documents in the caller's workspace.
#[service_schema(transports = ["mcp"])]
pub trait DocumentService<Ctx> {
    /// Answers the current version of one document.
    #[service_schema_op(mcp(title = "Current Document Version", read_only))]
    async fn get_version(&self, ctx: &Ctx, req: GetVersionRequest) -> Result<VersionResponse, VersionError>;

    /// Answers the current version of the document the identifier names.
    #[service_schema_op(mcp(name = "lookup-document"))]
    async fn lookup(&self, ctx: &Ctx, id: DocumentId) -> Result<VersionResponse, VersionError>;
}

assert_eq!(DocumentServiceSchema::mcp_tools()[0]["name"], "get-version");
assert_eq!(DocumentServiceSchema::mcp_tools()[0]["annotations"]["readOnlyHint"], true);
```

A tool takes its fields from the operation:

| Tool field | Taken from |
|---|---|
| `name` | `mcp(name = "...")`, otherwise the operation's wire name |
| `title` | `mcp(title = "...")`, otherwise the method's name in Title Case (`get_version` becomes `Get Version`) |
| `description` | the method's rustdoc, each `///` line with the space after it removed, joined with newlines |
| `inputSchema` | the arguments object, built from the JSON Schema of the message |
| `outputSchema` | the JSON Schema of the success, left out for a unit success and a one-way operation |
| `annotations` | `read_only`, `destructive = <bool>`, `idempotent` and `open_world = <bool>`: the `readOnlyHint`, `destructiveHint`, `idempotentHint` and `openWorldHint` written |
| `icons` | `icon = "<url>"` |

`header(<argument> = "<Header-Name>")` marks the property of that argument `x-mcp-header`, for an argument of a message the macro declares or one a `header_in` binds. Every other key in `mcp(...)`, and an empty `title`, `name` or `icon`, is refused naming the operation, whatever transports the service asks for.

Each `inputSchema` and `outputSchema` is a document of its own, with its own `$defs`: a named type used two or more times in it is written there once and referenced at each use, and one used once is written in place, as [Nested Types](nested-recursive-and-aliased-types.md#nested-types) says.

**The arguments object is always a JSON object.** A message that serde writes as an object is the arguments object itself. One that serde writes as anything else (a branded newtype over a `String`, a plain enum, a list) is wrapped as the property `value` of an object that allows no other property. Each `header_in` binding adds one property named by the header as written, and a message that is an operation's one argument is wrapped whenever the operation binds one. A `header_out` value is a property of the `outputSchema` beside the success, under `value`.

`#[model_schema()]` writes `needs_wrapper()` on every model type and on its `{type}_schema::Schema`, a `const fn` that answers `true` where serde writes no JSON object, and `<Service>Schema::wrapped_{operation}()` answers it for each operation. A type that writes what fills its type parameter answers `true`, which is always valid. `<Service>Schema::MCP_NAMES` lists `("tool", "<name>")` for every tool, `("resource", "<uri>")` for every resource and `("resource template", "<uri template>")` for every template, and `<Service>Schema::MCP_INSTRUCTIONS` holds the trait's rustdoc.

On a service that asks for `mcp`, the macro refuses, naming the operation: a method without rustdoc, a tool name over 128 characters or holding a character outside `A-Z`, `a-z`, `0-9`, `_`, `-` and `.`, two tools of one name, a `header_out` or `error_header_out` named `value`, a `header_in` named `value` on an operation whose message is its one argument, a `header_in` named like a key of the generated message, and an operation only `http_rest` carries (a `body = "stream"` reply or a multipart file part). Every model type a message, a `header_in` argument, a `header_out` value or a success names lists `enable = ["jsonschema"]`, as for `openapi`; the macro lists it on the messages it generates. The tool list is built at the trait's scope, so a trait that names a type declared in another module imports that module's `{type}_schema` beside the type.

**Serving tools.** `{service}_mcp_dispatcher!()` goes in a module of its own file, as the other dispatcher macros do, and emits `SERVER_NAME`, `INSTRUCTIONS`, `catalog()`, `route`, `McpEndpoint`, `serve`, `answer`, `McpHttpRequest`, `McpHttpResponse`, `McpHttpStream`, `McpEventWriter`, `serve_http` and `answer_http`. A crate that invokes it names `serde`, `serde_json`, `serde_path_to_error` and `tracing`, and reaches the service as `$crate::<Service>Schema`, so a service declared in a submodule re-exports its `<Service>Schema` at the crate root. The application owns the stdio loop and the HTTP server:

```rust,ignore
// stdio: one task per line, so a cancellation is read while a handler runs
let stdout = Lines::default();
let in_flight = document_mcp::McpInFlight::default();
while let Some(line) = lines.next_line().await? {
    let (stdout, in_flight, store) = (stdout.clone(), in_flight.clone(), store.clone());
    running.spawn_local(async move {
        let reply = document_mcp::answer(&line, &*store, |call| RequestContext { call }, &stdout, &in_flight).await;
        if let Some(reply) = reply {
            stdout.write(reply).await.ok();
        }
    });
}

// HTTP: build `McpHttpRequest::new(method, path, headers, body)` from the framework's request.
// An event-stream answer is written to the stream the host implements, and the call answers
// `None`; any other answer is a `McpHttpResponse`, read through `status()`, `headers()` and
// `body()`.
let answered = document_mcp::answer_http(&request, &settings, &stream, &documents, admit).await;
```

**Streaming over HTTP.** `McpHttpStream` is `McpEventWriter` plus `begin(status, headers)`, which the dispatcher calls once, before the first event, with `200` and the `Content-Type: text/event-stream` and `X-Accel-Buffering: no` headers. `write` then takes the text of each event, framed (`event: message\ndata: ...\n\n`), and of each comment line `:\n\n` that keeps the stream open, as soon as the transport writes it; a call that answers `Err(McpClientGone::new())` marks the request cancelled (`McpClientGone` is `#[non_exhaustive]`, so a writer in another crate builds it with `new()`), and a stream that cannot `begin` cancels it before its handler runs. When the call answers `None` the stream has received everything and the host ends its response. A host wires the stream to its framework's streaming body, here Axum:

```rust,ignore
struct Sse {
    events: mpsc::Sender<Result<String, Infallible>>,
    head: Mutex<Option<oneshot::Sender<(u16, Vec<(String, String)>)>>>,
}

impl document_mcp::McpEventWriter for Sse {
    async fn write(&self, event: String) -> Result<(), document_mcp::McpClientGone> {
        self.events.send(Ok(event)).await.map_err(|_| document_mcp::McpClientGone::new())
    }
}

impl document_mcp::McpHttpStream for Sse {
    async fn begin(&self, status: u16, headers: &[(String, String)]) -> Result<(), document_mcp::McpClientGone> {
        let head = self.head.lock().unwrap().take();
        head.ok_or(document_mcp::McpClientGone::new())?
            .send((status, headers.to_vec()))
            .map_err(|_| document_mcp::McpClientGone::new())
    }
}

async fn mcp(State(app): State<App>, request: Request) -> Response {
    let (events, body) = mpsc::channel(16);
    let (began, head) = oneshot::channel();
    let stream = Sse { events, head: Mutex::new(Some(began)) };
    let asked = mcp_request(request).await;
    let answering = tokio::spawn(async move {
        document_mcp::answer_http(&asked, &SETTINGS, &stream, &*app.documents, admit).await
    });
    tokio::select! {
        Ok((status, headers)) = head => sse_response(status, headers, Body::from_stream(ReceiverStream::new(body))),
        answered = answering => one_object_response(answered.unwrap().unwrap()),
    }
}
```

**Progress and cancellation.** `answer` and `serve` take `ctx`, a closure that builds the handler's `Ctx` from the `McpCall` of the request, a writer (`McpEventWriter`, whose `write` answers `Err(McpClientGone::new())` once the client has gone) and a `McpInFlight` table; `serve` takes the writer and the table together as `McpHost::new(in_flight, writer)`. Every request a service answers (`tools/call`, `resources/read`, `resources/list`, `prompts/get`, `completion/complete`, `skills/get`, the three task methods and `subscriptions/listen`) is built a `Ctx` this way. A handler calls `ctx.call.progress(1.0, Some(3.0), Some("exported 1 of 3 files"))`, which queues `notifications/progress` where the request carries `_meta.progressToken` and does nothing otherwise; the transport writes each between two polls of the handler, naming no async runtime. A failed write marks the call cancelled, and so does `notifications/cancelled` on stdio, which finds the request in `McpInFlight` by `requestId`; a handler reads `ctx.call.cancelled()` and stops when it chooses, and the transport drops the answer and writes nothing more for that request. A host that waits for each answer before it reads the next line never reads the cancellation, so it starts each `answer` as its own task. Over HTTP, `admit` receives the call, and a request with a `progressToken` answers an event stream written to the `McpHttpStream` as it happens: `begin`, one event per notification between two polls of the handler, then the answer; without a token the answer is returned as one JSON object and `begin` is never called. `serve`'s `route` receives the `Ctx` that `ctx` built, as `serve_http`'s receives the one `admit` answered. `McpCall::default()` is the call of a request with no `progressToken` that no client cancels: a test builds a `Ctx` that holds a call with it.

**Subscriptions.** A host keeps an old copy of a list or a resource until its `ttlMs` ends, unless the server announces the change. `answer_listening`, `serve_listening`, `answer_http_listening` and `serve_http_listening` are `answer`, `serve`, `answer_http` and `serve_http` for an application that hands in its source of changes, `changes: &mut impl McpChanges`; `serve_listening` and `serve_http_listening` take the server's `endpoint`, `instructions` and `name` together as `&McpServer`. `McpChange` is `ResourcesListChanged`, `ToolsListChanged`, `ResourceUpdated { uri }`, `Task { task_id, state }` and `KeepAlive`; the application yields `ToolsListChanged` on the stream of the caller whose tool list changed. `McpChanges` is a trait of one method, `fn next_change(&mut self) -> impl Future<Output = Option<McpChange>>`: every closure `AsyncFnMut() -> Option<McpChange>` is one, such as `async || receiver.recv().await` over a channel, and a type of the application implements it and is handed in as `&mut source`. A host that runs each request in a task of a multi-threaded runtime (`tokio::spawn`, an Axum handler) needs the future of the entry point to be `Send`, which it is where the future of `next_change` is; an `admit` closure there owns what it reads (`async move |request, call| ..` over a clone), since one that borrows a local of the task stops the build with `implementation of Send is not general enough`. A `subscriptions/listen` writes `notifications/subscriptions/acknowledged` first, carrying the subset of the client's filter the server honors (`resourcesListChanged` and `resourceSubscriptions`, where a service declares resources, `taskIds`, where the endpoint offers tasks, and `toolsListChanged`, in a module whose service declares groups of tools and whose endpoint lists them; `promptsListChanged` is never acknowledged, and neither is `toolsListChanged` in a module with no group), then each change the client asked for as `notifications/resources/list_changed`, `notifications/tools/list_changed`, `notifications/resources/updated` or `notifications/tasks`, each carrying `_meta["io.modelcontextprotocol/subscriptionId"]`, the id of the request. `KeepAlive` writes the comment line `:` on HTTP and nothing on stdio, and `McpEventWriter::keep_alive` is the place to write it elsewhere. When `changes` answers `None` the stream ends with the graceful `SubscriptionsListenResult`; a `notifications/cancelled` for the request, or a failed write, ends it with no answer. `server/discover` adds `"listChanged": true` and `"subscribe": true` to `resources`, and `"listChanged": true` to `tools` in a module whose service declares groups, only through the `_listening` functions. A `toolsListChanged` that is not a boolean answers `-32602`. A stdio entry point of a module with groups (`answer`, `answer_listening`, `serve`, `serve_listening`) also writes the line `{"jsonrpc":"2.0","method":"notifications/tools/list_changed"}`, with no `params`, ahead of the answer of a `tools/call` of `mcp_enable_group` or `mcp_disable_group` whose `set` succeeded, whatever the answer then is, unless a `subscriptions/listen` in flight in the `McpInFlight` table of that entry point was acknowledged `toolsListChanged`: that listen announces the change itself, and a host reads one notification for one change. The line is written outside revision 2026-07-28, which delivers list changes only on a listen stream, for hosts that open none; it is never written over HTTP, for `mcp_list_groups` or any other tool, for a group name the endpoint does not hold, for a `set` that failed, or by a module with no group. Over HTTP the acknowledgment and each change are written to the `McpHttpStream` as `changes` yields them, and the stream ends, with the graceful answer written last, once `changes` has answered `None`.

The server answers revision 2026-07-28 only: `server/discover`, `tools/list`, `tools/call`, `resources/list`, `resources/read`, `resources/templates/list`, `prompts/list`, `prompts/get`, `completion/complete`, `skills/list` and `skills/get`, `subscriptions/listen` where the host hands in its changes, and `tasks/get`, `tasks/cancel` and `tasks/update` where a service of the endpoint declares a task. It checks each message in this order: text that is no JSON-RPC message answers `-32600` with no `id` member, as the official schema requires; a notification answers nothing; a missing `_meta.io.modelcontextprotocol/protocolVersion` or `clientCapabilities` answers `-32602`; another version answers `-32022` naming both; an unknown method answers `-32601`. The `-32600` message is `Invalid request: ` and one detail, checked in this order on the Rust, TypeScript, Dart and Kotlin servers and written in the same bytes: ``not a JSON object``, ``` `jsonrpc` is not "2.0" ```, ``no `method` `` or ``` `id` is neither a string nor a number ```, answered to a notification that holds one of them too, and ``the body is not UTF-8 text`` for an HTTP body that is no text; only for text that is no JSON does the detail differ, each server writing its own parser's message. A call is read through the operation's `unjudged_` reader and judged by its `validated_` validator, so `preprocess`, bounds and checks run as on every other transport. A success answers `structuredContent` and the same JSON as one text block (an empty `content` list for a unit success and for a one-way operation, once its handler has returned); a declared error answers `isError: true` with its JSON as the text; arguments that are not a JSON object (`undeserializable-payload`), arguments that miss a key or hold a value of the wrong type (`failed-validation`, naming the path of the value), a key of a map keyed by a number that is no number (`undeserializable-payload`, naming no field, as **What is no document** below states), a field the validator refuses (`failed-validation`, naming the field), each naming the tool the caller called, on every server alike, a missing `header_in` property and an unknown tool answer the fault envelope `{"isServiceFault": true, "fault": ...}`, as the text of a tool error or, for an unknown tool and a handler panic, in the `data` of `-32602` and `-32603`. Every answer is compact JSON with the keys of each object in order, and every result carries `serverInfo`, the trait's name and the version of the crate that invoked the macro. `answer` and `answer_http` take a service that is `Sync` and a `Ctx` that is `Send` and `Sync`, and their futures are `Send` where those are.

**A refused `tools/call`, `prompts/get` or `resources/read` lists every problem.** Arguments, prompt arguments or a template's captured values that do not read answer one `failed-validation` fault whose `issues` lists every problem, each as `{"detail", "field"}` at its dotted path, and which carries no `detail` and no `field` of its own. The first is the problem the read refused, in its words (serde's in Rust). The Rust, Dart and Kotlin servers find the others by walking what was sent against a schema: a tool's `inputSchema`, an object of the arguments `prompts/list` gives a prompt (each a string, those it marks required required), and a template's message as `<Service>Schema::mcp_read_inputs()` writes it. They name a key that is missing, a key the schema does not declare, a value of the wrong JSON type and a value outside an `enum`, said as ``missing field `<key>` ``, ``unknown field `<key>` ``, `invalid type, expected a string` (or `an integer`, `a number`, `a boolean`, `an object`, `an array`) and `invalid value, expected one of the listed values`. A value that one alternative of an `anyOf` reads has no problem, and a `header_in` property and a form's answers are read apart from the message and are not walked. The TypeScript server reads with Zod, which reports every issue itself, and lists those that keep the value from reading, in Zod's words, a key no member declares at its own path (`{"detail":"Unrecognized key: \"subtitle\"","field":"drafts.1.subtitle"}`). A bound the validator holds is judged only once the value reads, so no server lists it beside a value that does not read. A refusal of one problem lists that one, and the walk runs only after the read refused, so a call that reads costs nothing more. With `{"drafts":[{"references":[]},{"references":[]}]}`, `check-drafts` answers this text, `"isError": true`:

```json
{"fault":{"issues":[{"detail":"missing field `title`","field":"drafts.0.title"},{"detail":"missing field `title`","field":"drafts.1.title"}],"kind":"failed-validation","operation":"check-drafts"},"isServiceFault":true}
```

A prompt or a template answers the same fault in the `data` of `-32602`. Every client keeps the list, on every transport: `fault.issues()` in Rust, a slice of `ServiceFaultIssue` read with `field()` and `detail()`, empty for a fault of any other kind; `fault.issues` in TypeScript (`issues?: Array<DocumentServiceFaultIssue>`), Dart (`List<DocumentServiceFaultIssue>?`), Kotlin (`List<DocumentServiceFaultIssue>?`) and Swift (`[DocumentServiceFaultIssue]?`). The Swift and Kotlin of `DocumentServiceFaultIssue` are written in the fault's fields' own definitions, `document_service_fault_fields_swift` and `document_service_fault_fields_kotlin`, so a bundle lists what it listed before.

**What is no document.** The Rust dispatcher reads the JSON-RPC message as a `serde_json::Value` and the arguments out of it, so three refusals answer apart from what the [`ws_rpc` dispatcher answers](ws-rpc.md), which reads the text. A number beyond an `f64`, `1e400`, anywhere in the message is no JSON serde reads, and the message answers `-32600` with no `id`. A key of a map keyed by a number, or by a brand of one, that serde refuses as text that is not the document answers `undeserializable-payload`, naming no field: one whose text opens with neither a digit nor `-`, or goes on after the number, `1x` or `1 `, with ``invalid value: expected key to be a number in quotes``, `01` with ``invalid number``, `-` with ``EOF while parsing a value`` and `1e400` with ``number out of range``; a key that reads as a float for an integer type, `1e3` or `-0`, answers `failed-validation` naming the map, and an integer beyond the type one naming the key. The Dart and Kotlin servers answer the first group by the same words as the TypeScript server does (`NOT_A_DOCUMENT_KEY`), the `detail` of `-` being ``invalid number`` there. A `Result` written as an object of other than one key is a value of the wrong kind there, and answers `failed-validation` naming the `Result`. With `tally: Result<u32, String>` and `pitches: BTreeMap<CarillonPitch, u32>` over a `#[serde(transparent)]` brand of a `u32`, `{"tally":{"Ok":4,"Err":"x"}}` and `{"tally":{}}` answer one problem at the field `tally`, ``invalid value: map, expected map with a single key`` in Rust and ``expected value`` on the TypeScript, Dart and Kotlin servers, and `{"pitches":{"3":1,"x":1}}` answers no field. The TypeScript, Dart and Kotlin servers answer each as the Rust dispatcher does, and call no handler. Every client, the Rust one among them, answers a success its read refuses, these and a value of the wrong kind alike, with `undeserializable-payload` naming no field. An integer written with a fraction or an exponent, or as `-0`, `1.0`, `1e2` or `-0`, in a tool's arguments is a float to serde, and every server answers `failed-validation` naming the member, `strokes` for a `u32` of that name and `depth` for an `i64`, and calls no handler; in a success's `structuredContent` every client answers `undeserializable-payload` naming no field. The TypeScript server and client read the envelope's own numbers (`ttlMs`, an error's `code`, a progress token) as plain numbers, and the arguments and the result from a second read of the text, which reads such a number as a float.

**Numbers serde reads apart.** serde reads `-0` as the float `-0.0`, so the Rust dispatcher refuses `-0` for an integer, as it refuses `1.0` and `1e2` for one, with `failed-validation` listing ``invalid type: floating point `-0.0`, expected u32`` at the field `strokes` for `strokes: u32`, and hands the handler `-0` for an `f64` as `-0.0`, which it answers as `-0.0`. The Dart and Kotlin servers answer each as the Rust dispatcher does, naming the field, and call no handler for one they refuse. The Rust, Dart, Kotlin and Swift clients answer a success that holds `-0`, `1.0` or `1e2` for an integer with `undeserializable-payload` naming no field. An `f32` or an `f64` that is not finite in what a handler answers, an `f32` read as an infinity among them, is written as `null` by the Rust dispatcher, as serde writes it, and so is it by the Dart and Kotlin servers: a handler that answers the message it was handed answers `{"ring":1e39}` for `ring: f32` with `"ring": null`, in `structuredContent` and in the text beside it. Each client refuses to send such a number ([The Form Each Client Sends](client-forms.md#the-form-each-client-sends)).

**The `id` of a request.** The Rust dispatcher holds the `id` as a `serde_json::Value` and answers it as serde writes that value: a number serde reads as an integer is written as its digits, and one it reads as a float, written with a fraction, an exponent or as `-0`, is written as a float, so `-0` is answered `-0.0`, `1e2` and `1E+2` are answered `100.0` and `1.0` is answered `1.0`. The TypeScript, Dart and Kotlin servers answer each as the Rust dispatcher does, and a string `id` and an integer `id` as before (`run_carillon_mcp.rs` holds each of `7`, `-5`, `-0`, `1e2`, `1E+2`, `1.0`, `0.5`, `-0.0` and `"seven"` to the Rust dispatcher's answer).

**A value inside a flattened member.** serde reads a flattened member from the keys its holder buffers, and names the holder for a value inside it that it refuses, so a text for `oak`, the member of the flattened `CarillonBeam` in `frame`, answers the field `frame`. The Dart and Kotlin servers answer the field `frame` too, where they named `frame.oak`.

`serve_http` applies, in order, the Streamable HTTP rules: a `GET` at the path of the metadata document answers it (`405` where `oauth` is `None`), `405` for a method other than `POST`, `403` for an `Origin` not in `settings.allowed_origins`, then `admit`, then `400` with `-32600` for an unreadable body, `202` for a notification, `400` with `-32020` when `MCP-Protocol-Version`, `Mcp-Method` or (for `tools/call`, `resources/read` and `prompts/get`) `Mcp-Name` is missing or differs from the body (header names compared in any case, `Mcp-Name` decoded from `=?base64?...?=`), `400` with `-32602` and `-32022` as above, `404` with `-32601` for an unknown method, and otherwise `200` with `Content-Type: application/json`, or, for a request with a `progressToken` and for a `subscriptions/listen`, the event stream written to the `McpHttpStream`, where `serve_http` answers `None`.

**Authorization.** `McpHttpSettings::new(allowed_origins, oauth)` and an `admit` closure, `async |request: &McpHttpRequest, call: McpCall| -> Result<McpAdmitted<Ctx>, McpDenied>`, replace the origins and the `Ctx` of `answer_http` and `serve_http`; `serve_http`'s `route` receives the `Ctx` `admit` answered as its first argument. tixschema checks no token: `admit` verifies the signature, expiry and audience, or the application's own headers, and answers a `McpAdmitted<Ctx>` or a denial. `McpAdmitted::new(ctx)` answers as the name of the server. `McpAdmitted::named(ctx, name)` names the server for that request: every answer of it carries `name` in `serverInfo`, and an answer that is `"cacheScope": "public"` becomes `"private"`, because another caller gets another name. A denial answers as before. A host whose server name depends on the caller reads the credentials once, in `admit`:

```rust,ignore
let server = workspace_mcp::McpServer::new(&ENDPOINT, Some(INSTRUCTIONS), "Workspace");
let answered = workspace_mcp::serve_http(
    &request,
    &settings,
    &stream,
    &server,
    async |request, _call| {
        let account = check_api_key(request).await?; // McpDenied::NoValidCredentials when it does not hold
        let name = format!("Workspace-{}", account.organization);
        Ok(workspace_mcp::McpAdmitted::named(account, name))
    },
    &route,
)
.await;
```

`McpAdmitted::with_scopes(scopes)` gives the scopes the caller holds, as a `Vec<String>`, and chains after `new` and `named`. `tools/list` over HTTP then leaves out each tool whose operation lists a scope outside them (every scope the operation lists must be in the given list, compared as text; a tool with no scope is always listed) and answers `"cacheScope": "private"` with the `ttlMs` of an unfiltered list. `with_scopes(vec![])` is a caller that holds no scope: every tool that needs one is left out. With no `with_scopes`, `tools/list` is the answer it always was, and the stdio entry points (`answer`, `answer_listening`, `serve`, `serve_listening`), which have no `admit`, list every tool. Only `tools/list` is filtered: `tools/call` is refused for a scope by `admit` alone, as before, and `prompts/list`, `resources/list`, `resources/templates/list` and `skills/list` list what they listed. In a module with groups, `mcp_list_groups` leaves the tool out of its group's tools and leaves out a group with no tool left, and the `group` enum of `mcp_enable_group` and `mcp_disable_group` holds the same groups, so a group that is left out is refused as a group the endpoint does not hold; the three tools need no scope, and are not listed for a caller with every group left out. Each service of an endpoint is filtered by the scopes of its own tools.

```rust,ignore
let scopes = account.scopes.clone();
Ok(document_mcp::McpAdmitted::new(account).with_scopes(scopes))
```

For the organization `acme`, `server/discover` answers `"name": "Workspace-acme"` and `"cacheScope": "private"`. `request.header(name)` compares names in any case, `request.bearer_token()` reads `Authorization: Bearer`, `request.mcp_name()` decodes `Mcp-Name`, and `request.path()` is the request's path. The structs the dispatcher publishes keep their fields private, as `http_rest`'s do, so a consumer that exports the module passes `clippy::exhaustive_structs`: `McpHttpRequest::new(method, path, headers, body)` with `method()`, `path()`, `headers()` and `body()`; `McpHttpResponse::new(status, headers, body)` with `status()`, `headers()` and `body()`; `McpHttpSettings::new(allowed_origins, oauth)` with `allowed_origins()` and `oauth()`; `McpOAuth::new(authorization_servers, resource, resource_metadata_url, scopes_supported)` with an accessor of each name; `McpServer::new(endpoint, instructions, name)` and `McpHost::new(in_flight, writer)`, each with an accessor of each name; and `McpEndpoint::new(names, catalogs)`, a `const fn`, with `catalogs()`. `McpDenied`, `McpChange` and `McpClientGone` are `#[non_exhaustive]`, and the closure that builds `Ctx` is a named generic parameter, so a module that exports the dispatcher and the client passes the repository's clippy table (`examples/strict_consumer_models` is linted that way). `admit` runs before the body is read, and sees `Mcp-Method` and `Mcp-Name` before the rule that holds them to the body. A denial answers: `NoValidCredentials { scope }` `401` with `WWW-Authenticate: Bearer resource_metadata="..."`, plus `scope="..."` where it names one and `error="invalid_token"` where the request carried a token; `InsufficientScope { scope }` `403` with `Bearer error="insufficient_scope", scope="...", resource_metadata="..."`; `Forbidden` `403` with no challenge. With `oauth: None` every denial answers its status with no challenge. `oauth: Some(McpOAuth { resource, resource_metadata_url, authorization_servers, scopes_supported })` publishes the protected-resource metadata document at the path of `resource_metadata_url`, leaving out `scopes_supported` where it is empty. An operation declares what it needs with `#[service_schema_op(mcp(scopes = ["documents:read"]))]`, and `<Service>Schema::mcp_scopes(method, name)` answers it for the `Mcp-Method` and decoded `Mcp-Name` of a request: a tool for `tools/call` and its name, a resource for `resources/read` and the URI the request names (a fixed URI first, then the templates in declaration order, as `resources/read` routes it), the listing operation for `resources/list`, and a completion for `completion/complete` and its template's URI (`[]` for an operation with none and for `tools/list` and `resources/templates/list`). A scope is refused at expansion when it is empty, holds a space, `"`, `\` or a control character, or is written twice on one operation.

**Several services behind one endpoint.** Each dispatcher publishes `catalog()` and a `route` that answers only what its service owns. An application declares the endpoint as a `const`, numbers its services in the same order in the endpoint and in `route`, and hands both to `serve` or `serve_http`:

```rust,ignore
const WORKSPACE: document_mcp::McpEndpoint = document_mcp::McpEndpoint::new(
    &[DocumentServiceSchema::MCP_NAMES, BillingServiceSchema::MCP_NAMES],
    &[document_mcp::catalog, billing_mcp::catalog],
);

let host = document_mcp::McpHost::new(&in_flight, &stdout);
let reply = document_mcp::serve(&text, "Workspace", None, &WORKSPACE, |call| RequestContext { call }, host, &|ctx: &RequestContext, part, method: &str, params: &Value| {
    let (documents, billing) = (documents.clone(), billing.clone());
    Box::pin(async move {
        match part {
            0 => document_mcp::route(method, params, &documents, ctx).await,
            1 => billing_mcp::route(method, params, &billing, ctx).await,
            _ => None,
        }
    })
})
.await;
```

`route` is a `&dyn Fn` that answers a boxed `Send` future, so the future of `serve` and `serve_http` can be spawned on a multi-threaded runtime (a function bounded `Future + Send + 'static`). The boxed future may borrow only its arguments, so it owns what it routes to: `documents` and `billing` here are handles that clone cheaply (an `Arc`, or a pool), and a store borrowed from the caller's stack is refused with `borrowed for 'static`. `answer` and `answer_http` take the store by reference and need no clone.

What `route` answers for a `tools/call` is for the endpoint to write, not to read: where the tool answered a value, the `Value` holds it as text under a key of its own, and `serve` and `serve_http` write that text in `content` and in `structuredContent`.

`tools/list` concatenates the catalogs in the endpoint's order, `server/discover` answers the union of their capabilities with the extensions under `capabilities.extensions`, and a `tools/call` asks each service's `route` in turn. A tool name two services share fails the build when the endpoint is a `const`: `McpEndpoint::new` panics on a name of one kind two services share (a tool and a prompt of one name do not collide), and rustc prints `error[E0080]: evaluation panicked: get-version`. Resolve it with `mcp(name = "...")` on one of the operations.

**Groups of tools.** A service that declares groups with `mcp(groups(lookups = "Finds a document by its identifier."))` and puts a tool in one with `mcp(group = "lookups")` answers a `tools/list` for each caller: a tool of a group that is off for the caller is left out, and everything else keeps its place. The dispatcher module of such a service is the grouped form. It writes `McpGroupState<Ctx>`, `McpGroupStateFailed` and `McpGrouped` into the module, and every entry point (`answer`, `serve`, `answer_http`, `serve_http` and their `_listening` forms) takes a `Ctx: McpGrouped`, with no argument added. The application keeps the groups that are on, per caller, in a state manager:

```rust,ignore
impl document_mcp::McpGrouped for RequestContext {
    type State = GroupStore;

    fn group_state(&self) -> &GroupStore {
        &self.groups
    }
}

impl document_mcp::McpGroupState<RequestContext> for GroupStore {
    async fn enabled(&self, ctx: &RequestContext) -> Result<Vec<String>, document_mcp::McpGroupStateFailed> { /* the groups on for ctx.user_id */ }
    async fn set(&self, ctx: &RequestContext, group: &str, on: bool) -> Result<(), document_mcp::McpGroupStateFailed> { /* adds or removes `group` */ }
}
```

`seen(&self, ctx)` has a default that does nothing; the dispatcher calls it once for each request that carries an `id` and passes the checks of the protocol, whatever its method, before the request is answered (a notification, and a message the protocol checks refuse, do not call it). The dispatcher also answers three tools, listed ahead of the others whenever at least one group of the endpoint holds a tool, so the first operation that joins a group adds three tools to `tools/list` and changes which tool is first: `mcp_list_groups` answers each group with its description, its tools and whether it is on for the caller, and `mcp_enable_group` and `mcp_disable_group` take `{"group": "lookups"}`, call `set`, and answer `{"on": [...]}`, the groups that are on after the call, in name order. A group name the endpoint does not hold answers `isError: true` with the `failed-validation` fault naming `group`, and calls no `set`; a `set` that fails answers `isError: true` with the text `The group could not be turned on.` or `The group could not be turned off.`, and an `enabled` that fails answers the JSON-RPC error `-32603` to `tools/list` and to `mcp_list_groups`. A name `enabled` answers that the endpoint does not hold is ignored. The list answers `"ttlMs": 0` and `"cacheScope": "private"`.

A server of one process, a stdio server for one host, names the state manager the module writes, `McpMemoryGroupState`, which keeps the groups in the memory of that process. Nothing names it for the application: a grouped module has no default state manager. `new(30, read)` builds one whose groups expire 30 minutes after the last request of their caller, and `read` answers the key of the caller from the request context (`|ctx: &RequestContext| ctx.user_id.clone()` on an HTTP server, a function that answers `()` on a stdio server). `seen` renews the time, and the dispatcher calls it on every request, so a caller that keeps asking keeps its groups; `enabled` and `set` do not renew it. Groups past their expiry are answered as off, and an expiry of 0 turns them off at the next request. `McpMemoryGroupState` is not shared between processes: a server of several processes writes its own `McpGroupState`.

```rust,ignore
type Groups = document_mcp::McpMemoryGroupState<(), fn(&RequestContext)>;

fn one_caller(_ctx: &RequestContext) {}

let groups = Arc::new(Groups::new(30, one_caller));
```

`groups.changes(&ctx)` answers the source of the caller of `ctx` for a `subscriptions/listen`: its `next()` resolves with `McpChange::ToolsListChanged` when a `set` of that caller turns a group on or off, and stays pending otherwise. A `set` of another caller, a `set` that changes nothing and the expiry of a group do not resolve it, and two changes before one poll resolve it once. It is a `McpChanges`: hand it to a listening entry point as it is, `&mut source`, which is the form that builds in a task held to `Send`. `McpMemoryGroupState::with_clock(30, read, clock)` takes a `McpClock` in place of the clock of the machine, `McpSystemClock`, so that a test moves the time by hand.

A group only decides what `tools/list` offers: a `tools/call` of a tool whose group is off runs the handler and answers what it answers, with no call to `enabled` or `set`, and the Rust client calls it with no `mcp_enable_group`. The dispatcher also answers a skill, `mcp-tool-groups` (a name no operation may take), whenever at least one group of the endpoint holds a tool. `skills/list` puts its entry first, ahead of the skills of the services, with its one file listed with the SHA-256 digest and size of the text that caller reads, and the answer is `"ttlMs": 0` and `"cacheScope": "private"`; `skills/get` answers that entry by `name` or by `uri`; and `resources/read` of `skill://mcp-tool-groups/SKILL.md` answers one `text/markdown` content, built for the caller: one row for each group `mcp_list_groups` answers for that caller, in name order, with the group's description (a `|` written `\|`, a line break a space) and its tools, so a tool the caller's scopes leave out, and a group left with none, are not in the table. Any other path under `skill://mcp-tool-groups/` answers `Resource not found`. For the sample service the text is:

```markdown
---
name: mcp-tool-groups
description: "How to find and turn on the tools of this server. Some of its tools are in groups that are off. Read this before you say that a tool is missing."
---

# Some tools of this server are in groups

Some tools of this server are always in your list. The others are in groups, and a group is off until you turn it on.

1. Call `mcp_list_groups`. It answers each group, what it holds, its tools, and whether it is on.
2. Call `mcp_enable_group` with the group you need. Its tools are then in your list of tools.
3. Call the tool.
4. Call `mcp_disable_group` when you need the group no more. A group stays on for your next conversations.

| Group | What it holds | Tools |
|---|---|---|
| `lookups` | Finds a document by its identifier. | `lookup-document` |
```

`server/discover` adds `"resources": {}` to the capabilities and `"io.modelcontextprotocol/skills": {}` to their extensions where the endpoint has this skill and no service added them; otherwise it answers as it does for a service with no group.

In an endpoint of several services a group is the union of the groups of that name: `mcp_list_groups` answers it once, with the tools of every service in the endpoint's order. `McpEndpoint::new` of a grouped module takes the groups of each service as a third argument (`&[DocumentServiceSchema::MCP_GROUPS, BillingServiceSchema::MCP_GROUPS]`) and, in a `const` endpoint, stops the build when no service writes the description of a group (`evaluation panicked: lookups`, inside `group_without_description`), when two services write different descriptions of one group (inside `group_with_two_descriptions`; the same text twice builds), and, in the `McpEndpoint::new` of a module with no group, when handed the names of a service that declares one (inside `groups_need_a_grouped_endpoint`). A service that serves alone needs no description, and its group answers with none.

A host learns that a group was turned on only from `notifications/tools/list_changed`, and what it does with the notification was measured with Claude Code 2.1.340 and goose 1.60.2 against a generated Rust stdio server, with a stand-in for the model that calls `mcp_enable_group` on the first message of the person. goose opens no `subscriptions/listen`; the line a stdio entry point writes ahead of the answer is what it reads, and it asks `tools/list` again at once: the request that follows the tool result, and the request of the second message, carry the tool of the group. It did so alike through `answer` and through `answer_listening`. Claude Code, with tool search off (`ENABLE_TOOL_SEARCH=false`), opens a `subscriptions/listen` with `toolsListChanged` only where `server/discover` offers it, which is through `answer_listening`: then the listen writes the notification, Claude Code asks `tools/list` again, and the request of the second message carries the tool. Through `answer`, Claude Code opens no listen, reads the line, does not ask `tools/list` again, and the request of the second message does not carry the tool. With tool search on, which is Claude Code's default, the tools are not in the `tools` array of the request but listed by name for the model, and a tool is loaded when the model asks `ToolSearch` for it. Through `answer_listening`, the first request of the second message names the prefixed name of the tool of the group among the deferred tools, and `ToolSearch` loads its schema. Through `answer`, no request names it, and `ToolSearch` answers `No matching deferred tools found`. So a source of changes handed to a listening entry point (`McpMemoryGroupState::changes` is the one the module writes) is what reaches Claude Code, and the line ahead of the answer is what reaches goose; an application that serves both hands in the source. Over HTTP, on two servers of an application that answer through `answer_http_listening` with their source of changes, Claude Code 2.1.345 was observed to list the tools again after each of four calls of `mcp_enable_group` or `mcp_disable_group`, and the new list reached the model with the next message of the person, not during the turn of the call. goose 1.60.2 does not ask `skills/list`. Claude Code 2.1.352, in an interactive session, asks `skills/list` once, when it connects, and not again during the session, even at `"ttlMs": 0`; it shows and loads a skill whose entry lists its files with their digests, and does not show one listed with `"resources": "dynamic"`. Claude Code loads no skill from a server in `claude -p`, with a custom `ANTHROPIC_BASE_URL`, or for a Team or Enterprise member until the organization turns server skills on, as its documentation states, and the measurements above ran in `claude -p`. The instructions of `mcp-tool-groups` also reach the model through the description of `mcp_list_groups`, which repeats them.

**Resources, templates and completion.** An operation with no flag in `mcp(...)` is a tool; a flag makes it something else, and it stays an ordinary operation on every other transport. `resource = "<uri>"` makes it one resource when the URI holds no placeholder (listed by `resources/list`) and a template when it holds a `{placeholder}` (listed by `resources/templates/list`, with the name, rustdoc and `mime_type` written). `list_resources` makes it the service's listing of resources that change, `completes(resource = "<operation>", parameter = "<placeholder>")` makes it the suggestions for one placeholder of a template, and none of the three is a tool:

```rust,ignore
#[service_schema_op(mcp(resource = "guide://configure-organization", mime_type = "text/markdown"))]
async fn configuration_guide(&self, ctx: &Ctx) -> Result<String, DocumentError>;

#[service_schema_op(mcp(list_resources))]
async fn list_documents(&self, ctx: &Ctx, cursor: Option<String>)
    -> Result<document_service_schema::McpResourcePage, DocumentError>;

#[service_schema_op(mcp(resource = "workspace://documents/{document_id}"))]
async fn document_file(&self, ctx: &Ctx, document_id: String)
    -> Result<(Vec<u8>, String), DocumentError>;

#[service_schema_op(mcp(completes(resource = "document_file", parameter = "document_id")))]
async fn suggest_documents(&self, ctx: &Ctx, typed: String, chosen: HashMap<String, String>)
    -> Result<Vec<String>, DocumentError>;
```

- A placeholder names an argument of the operation and takes one non-empty run of text up to the next `/`, as an `http(...)` path placeholder does; `resources/read` builds the message from what the URI captured (a message of several arguments gets one field per placeholder) and reads and judges it as a tool's arguments are. A fixed URI is tried ahead of a template, and templates in declaration order.
- A `String` success answers `text` with the `mime_type` written on the operation; a `(Vec<u8>, String)` success answers `blob` in base64 with the content type the pair holds. A declared error answers `-32602` with the error's JSON in `data`, a message that does not read or validate answers `-32602` with the fault envelope in `data`, and a panic answers `-32603`.
- `McpResourcePage { resources, next_cursor }` and `McpResource { uri, name, title, description, mime_type, size }` are written into the service module beside `ServiceFault`, on a service that asks for `mcp` and declares a listing. The first page of `resources/list` holds the resources with a fixed URI and the first page of the first service that lists; a cursor is `"<service>:<cursor>"`, naming the service's place in the endpoint and its own cursor, and one that names no service answers `-32602`. A service lists its resources through one operation.
- A read and a listing answer `ttlMs: 0` and `cacheScope: "private"`, because the set can vary by the caller; `ttl_ms = <number>` and `cache_scope = "public"` change that for one operation. `resources/templates/list` is fixed at compile time and answers what `tools/list` answers.
- `completion/complete` finds the operation by the template's URI and the placeholder's name, calls it with `typed` from `argument.value` and `chosen` from `context.arguments` (the operation takes those two, in that order), and answers at most 100 values; a longer list answers its first 100 with `total` and `hasMore: true`.
- `server/discover` adds `"resources": {}` where a service declares a resource, a template or a listing, and `"completions": {}` where it declares a completion. The Rust client has no method for these operations, which are not tools.
- The macro refuses, naming the operation: a placeholder that names no argument, two operations with one URI (templates that differ only in their placeholders' names included), a success a resource cannot answer (anything but a `String` or a `(Vec<u8>, String)`), a `completes` that names no resource template of the service or a placeholder it lacks, a listing or a completion of the wrong shape, an operation that is more than one of the three, and a `cache_scope` other than `"public"` or `"private"`.

**Asking the user.** A handler asks by answering an arm of its declared error, and the operation names the arm with `interview(...)`, for a form or for a link. The service macro cannot read the enum, so the arm is named by its Rust name and read from the error with `model_schema_variant()`, in any order the declarations come in, and the build stops where the enum has no such variant (an arm that asks with a link is read through the enum's draft, `DeleteErrorDraft::NeedsConfirmation { .. }`, which the module that expands the dispatcher names):

```rust
/// Deletes one document after the user confirms it.
#[service_schema_op(mcp(interview(arm = "NeedsConfirmation", answers = confirmation)))]
async fn delete_document(&self, ctx: &Ctx, document_id: String, confirmation: Option<DeleteConfirmation>)
    -> Result<(), DeleteError>;

/// Imports one file from the caller's Drive.
#[service_schema_op(mcp(interview(arm = "NeedsDriveConnection", url)))]
async fn import_from_drive(&self, ctx: &Ctx, file_id: String) -> Result<ImportedDocument, ImportError>;
```

- **A form.** `answers` names an argument of the operation, of type `Option<Form>`, where `Form` lists `enable = ["jsonschema"]`; `tools/list` leaves it out of `inputSchema`. The first call runs the handler with `None`. When the handler answers the arm and the client declared `elicitation`, the call answers `input_required` keyed by the argument's wire name, with the form's exported schema (an `Option` field is a property that is not required, and every type is written in place at each use, with no `$defs`) and the `message` key of the arm's JSON, or the operation's rustdoc where the arm has none. The retried call carries `inputResponses`: an `accept` is read as the form type (an answer that does not read answers the `failed-validation` fault as a tool execution error), judged with the message and passed to the handler as `Some`; a `decline` or `cancel` runs the handler with `None`, and its arm answers as a tool execution error. A client that did not declare `elicitation` receives the arm as the declared error, and so does a generated client, which declares no capabilities and calls again with the answer among its arguments.
- **A link.** The arm holds `url` and `message` as `String`, and `interview(arm = "...", url)` is for a secret or a sign-in to another service, which the specification keeps out of a form. A client that declared `elicitation.url` receives `input_required` in URL mode, keyed by the name serde writes the arm under (`mcp_arm_wire_{operation}()`, so `#[serde(rename)]` and `rename_all` decide it); the retried call runs the handler again, and an arm answered again asks again. A `decline` or `cancel` of the link, and a client without `elicitation.url`, receive the arm as the declared error, whose text holds the link and the message. The page behind the link and the token store are the application's.
- `interview` takes `answers` or `url`, not both, and is refused on a one way operation, on an operation that binds `error_header_out`, and for an `answers` that is no argument of the operation or is no `Option`.
- **A form that is not flat does not build.** `#[model_schema]` writes `mcp_form_value()` (true for an enum whose variants hold no data) and `mcp_form_flat()` (true for a struct whose every field is a `String`, a `bool`, an integer, a float, a `mcp_form_value()` type, a `Vec` of such a type, or an `Option` of any of these; false with a `#[serde(flatten)]` field) on every struct and enum. The service macro asserts `mcp_form_flat()` for the form's type, and rustc prints `error[E0080]: evaluation panicked: `ship_document` asks with `shipping`, whose type `ShippingForm` is not a flat form: MCP takes text, numbers, yes or no, and choices`. A type that is no model type has no `mcp_form_flat()` and fails as well. A field's type is read as the answer recorded when that type was expanded, so declare a form's enums above the form.

**Content.** `mcp(content)` makes a tool answer `content` blocks, with no `outputSchema` and no `structuredContent`. A `(Vec<u8>, String)` success answers an `image` block where the content type starts with `image/` and an `audio` block where it starts with `audio/`; any other content type answers the pair as an operation with no flag does. A `Vec<McpContent>` success answers its blocks in order; `McpContent` (`Text`, `Image`, `Audio`, `ResourceLink`, `Resource`) and `McpResourceContents` (`Text`, `Blob`) are written into the service module, on a service that declares such an operation. The Rust client reads the blocks back into the pair or the list. The macro refuses a `content` operation that is one way, that answers anything else, that binds `header_out`, or that is also a resource, a listing or a completion.

**Asking and content on the TypeScript, Dart and Kotlin servers and every client.** Each of those servers answers the bytes the Rust dispatcher answers to the same requests: the first call, the retried form call with `accept`, `decline` and `cancel`, URL mode, a client that declared no `elicitation`, and the content tools. A handler that asks answers the arm of its declared error as the language writes it (a thrown error in Dart, `Declared` in Kotlin, `{ ok: false, error }` in TypeScript), and the server finds the arm by the tag key and the name serde writes it under, which `#[model_schema]` publishes on the error enum as `mcp_variant_tag("Arm")` and the accessor writes into the text when it runs in your program, so a `#[serde(rename)]` on the arm, a `rename_all` and a tag key other than `errorCode` find the arm the Rust server finds. An error enum with no tag (`External`) holds the arm's members under its name, one tagged with a content key (`#[serde(tag = "kind", content = "data")]`) holds them under that key, which `mcp_variant_tag` answers as its third element (`mcp_arm_content_{operation}()`, empty where the enum has none), and one that is untagged has no arm the build accepts. The form's schema is `mcp_form_{operation}()`, written into the text when the accessor runs in your program. The answers of a retried form call reach the handler through the read the message has anyway, so an answer its type refuses answers a fault naming the argument, `failed-validation` or, where the language reads a wrong type as one, `undeserializable-payload`. A generated client declares no capabilities, so it receives the arm as its declared error and calls again with the argument filled.

A service with a `Vec<McpContent>` success, or a prompt that answers a `Vec<McpPromptMessage>`, also publishes the types that list is written in (`McpContent`, and with it `McpRole` and `McpPromptMessage`), once per bundle: `ts_mcp_content()` (a union of objects with the specification's `type`, the bytes a `Uint8Array`), `dart_mcp_content()` (a sealed `McpContent` with `McpContentText`, `McpContentImage`, `McpContentAudio`, `McpContentResourceLink` and `McpContentResource`; import `dart:convert` and `dart:typed_data`), `kotlin_mcp_content()` (a sealed `McpContent` serialized as the block, the bytes a `List<UByte>`) and `swift_mcp_content()` (an `enum McpContent`, the bytes a `[UInt8]`). A client reads an image or audio block back into the pair (`[Uint8Array, string]`, `(Uint8List, String)`, the tuple class `kotlin_http_client()` declares, `([UInt8], String)`) and the blocks into the list. On every other transport the service asks for (`ws_rpc`, `http_rest`, `amqp_rpc`), an operation answering `Vec<McpContent>` or `Vec<McpPromptMessage>` stays an ordinary operation with the same handler and success, written in the block form the `mcp` transport writes: `{"type": "text", "text": ...}`, `{"type": "image", "data": <base64>, "mimeType": ...}`, `{"type": "audio", ...}`, `{"type": "resource_link", ...}`, `{"type": "resource", "resource": {...}}` and, for a prompt, `{"content": <block>, "role": "user" | "assistant"}`, keys in sorted order. The service module writes `Serialize` and `Deserialize` for `McpContent`, `McpRole` and `McpPromptMessage` in that form, so the Rust dispatchers and clients of those transports need nothing more; in TypeScript the same accessor `ts_mcp_content()` also publishes `McpContent$Schema` and `McpPromptMessage$Schema` (what the clients read a reply with) and `McpContent$Wire` and `McpPromptMessage$Wire` (what the dispatcher writes a success with), and the Dart, Kotlin and Swift accessors read and write that form in their own types. Every bundle of a service with `mcp(list_resources)` includes that accessor beside its clients and servers, since it also publishes the service's page types (below). A tuple success is read by Swift's `swift_http_client()` through an unkeyed-container struct it declares, and answered as the pair. On Kotlin the tuple class is named by its shape, `kotlin_http_client()` declares it once, and `kotlin_ws_client()`, `kotlin_mcp_service()` and `kotlin_mcp_client()` name it, so a program holding the four accessors of a service with a `(Vec<u8>, String)` operation compiles with no edit, and the Kotlin server and client read and answer the pair.

**Prompts.** `mcp(prompt)` makes an operation a prompt, an entry the user picks from the host's menu. Its `name` and `title` follow a tool's rules, its `description` is the method's rustdoc, and `prompts/list` lists it where `tools/list` leaves it out. Each argument is one entry of `arguments`, named by its camelCase name and required unless its type is `Option<String>`; `server/discover` adds `"prompts": {}`. `prompts/get` reads and judges the arguments as a tool's are, and a `String` success answers one `user` message while a `Vec<McpPromptMessage>` answers its messages in order. `McpPromptMessage { role: McpRole, content: McpContent }` and `McpRole` (`User`, `Assistant`) are written into the service module, beside `McpContent`. A prompt's result has no `isError`, so every failure is a JSON-RPC error: `-32602` with the `unknown-operation`, `undeserializable-payload` or `failed-validation` fault in `data`, `-32602` with the declared error's JSON, or `-32603` with the `handler-panic` fault. `completes(prompt = "<operation>", parameter = "<argument>")` makes an operation the suggestions for one argument of a prompt, which `completion/complete` asks for with a `ref/prompt` naming the prompt and the argument by its camelCase name. `prompts/get` carries the `Mcp-Name` header over HTTP, and `scopes` on a prompt, or on its completion, reach `mcp_scopes`. The generated clients have one method per prompt: it sends `prompts/get` with the message's text members, and reads a `String` success from the text of the first message and a list into `Vec<McpPromptMessage>`; a `-32602` whose `data` holds no fault envelope is the declared error. The macro refuses a prompt argument that is not a `String` or an `Option<String>`, a success that is neither a `String` nor a `Vec<McpPromptMessage>`, a one way operation, a header binding, any key beside `prompt` but `title`, `name`, `icon` and `scopes`, a name that breaks a tool name's rules and two prompts of one name.

**Tasks.** `mcp(task(get = "export_status", cancel = "cancel_export", update = "answer_export"))` makes a tool answer the handle of a long job, and the operations it names answer `tasks/get`, `tasks/cancel` and `tasks/update`; `get` is required and the other two are optional. The application starts the work its own way and keeps the task in its own store; tixschema keeps none. The service module declares `McpTask { task_id, created_at, last_updated_at, ttl_ms, poll_interval_ms }` (the times are text the application writes, and `ttl_ms` is always written, `null` for no limit) and `McpTaskState<T>`, an enum of `Working`, `InputRequired { input_requests }`, `Completed { result }`, `Failed { error: McpTaskError { code, message, data } }` and `Cancelled`, each holding its `McpTask`. The start operation answers `Result<McpTask, E>`; the `get` operation takes the task's id as one `String` and answers `Result<McpTaskState<T>, E>`; the `cancel` operation takes the id and answers `Result<(), E>`; the `update` operation takes `task_id`, `key`, `action` (`accept`, `decline` or `cancel`) and `content: Option<String>`, the JSON text of the user's answer to the request under `key`, and answers `Result<(), E>`. A client that declared `io.modelcontextprotocol/tasks` in `_meta["io.modelcontextprotocol/clientCapabilities"].extensions` receives `resultType: "task"` with `status: "working"` and a `taskId` that carries the tool's name ahead of the application's id (`start-export:7f3a`), so `tasks/get`, which carries only the `taskId`, finds its operation with no state; any other client receives the handle as an ordinary success, with the application's own id and `status: "working"`, and `export-status`, `cancel-export` and the update operation are tools too (with no `outputSchema`). `tasks/get` answers the state with `resultType: "complete"`, the full `taskId` and, for `Completed`, a `result` that is the `CallToolResult` the starting tool would have answered; `tasks/cancel` and `tasks/update` answer an empty result, and `tasks/update` calls the operation once for each key of `inputResponses`, in key order. A declared error or a fault of the operation a task method calls is the `-32602` a prompt answers, and an id with no `:` or naming a tool that starts no task is `-32602` with the `unknown-operation` fault. `server/discover` adds `"io.modelcontextprotocol/tasks": {}` under `capabilities.extensions`; an endpoint that offers it nowhere answers the three methods as unknown (`404` over HTTP). `notifications/tasks`, whose params are the task's state under the full `taskId` (the `state` the change carries, as `McpTaskState` writes it, with a completed task's `result` as in `tasks/get`), rides on `subscriptions/listen` for each `McpChange::Task { task_id }` the application hands in whose id the client listed in `notifications.taskIds`, and the acknowledgment carries that list where the endpoint offers the extension; polling works without it. The three methods carry no `Mcp-Name` header, and `<Service>Schema::mcp_scopes("tasks/get", Some(name))` (also `tasks/cancel` and `tasks/update`) answers the `scopes` of the operation each names, `name` being the `taskId` or the tool's name alone. Every task message is held, in the tests, to the official schema of the extension, vendored as `tests/mcp_declaration_tests/mcp-tasks-schema-2026-07-28.json`. The generated clients declare no extension, so each method of the three operations reads the ordinary success into `McpTask` or `McpTaskState<T>`, which every language publishes once per bundle in its value-type accessor, `ts_mcp_content()`, `dart_mcp_content()`, `kotlin_mcp_content()` and `swift_mcp_content()`, beside the content, prompt and listing types, so a bundle names that one accessor and each type is declared once. The macro refuses a `task(...)` with no `get`, a key it does not take, a name that is no operation of the trait, an operation of the wrong shape, an `McpTask` or `McpTaskState` answered by an operation no task names, and a task start that is also a resource, a prompt, a listing, a completion, a skill or a content tool.

```rust,ignore
/// Reviews one document type against the naming guide.
#[service_schema_op(mcp(prompt))]
async fn review_document_type(&self, ctx: &Ctx, document_type: String, focus: Option<String>)
    -> Result<Vec<McpPromptMessage>, SetupError>;

/// Suggests the document types that start with what the user typed.
#[service_schema_op(mcp(completes(prompt = "review_document_type", parameter = "document_type")))]
async fn suggest_document_types(&self, ctx: &Ctx, typed: String, chosen: HashMap<String, String>)
    -> Result<Vec<String>, SetupError>;
```

**Calling tools.** `{service}_mcp_client!()` emits `Transport`, `McpMessage` and `{Service}Client<T>`, with one method per tool answering what the other Rust clients answer (`Result<Success, CallError<Error>>`, and `Result<(), ServiceFault>` for a one-way operation). `Transport::send` is handed a `McpMessage` whose `text()` is the JSON-RPC text and whose `protocol_version()`, `method()` and `name()` are the `MCP-Protocol-Version`, `Mcp-Method` and `Mcp-Name` an HTTP seam writes as headers; it answers the server's text, or `Err` for a call that did not travel. A message the validator refuses is refused before `send` is called. The client reads each answer as follows: a result with `isError: false` is the success (from `structuredContent`, or its `value` and the `header_out` properties beside it); `isError: true` with `"isServiceFault": true` is that fault; any other `isError: true` is the declared error; a JSON-RPC error that carries the fault envelope is that fault; any other JSON-RPC error and a failing `send` are a `transport-failure` fault; text that is no JSON, or a value its read refuses, a `header_out` or `error_header_out` value included, is an `undeserializable-payload` fault naming no field.

```rust,ignore
let client = DocumentServiceClient::new(HttpMcpTransport::new(url, api_key));
let request = GetVersionRequest::new("doc-1".into())?;
let version = client.get_version(request).await;
```

**TypeScript server and client.** A service that asks for `mcp` also publishes `<Service>Schema::ts_mcp_service()` and `ts_mcp_client()`, beside `ts_http_service()` and `ts_http_client()`. The server takes the `{Service}Impl<Ctx>` that `create{Service}Dispatcher` takes and calls that dispatcher, so the generated Zod reads judge every message. It answers every method the Rust server answers, with the bytes the Rust server answers: keys in order, and each tool kept as the JSON text Rust wrote, so a schema keeps its digits. An `i64` or a `u64` a handler answers, a `bigint` the dispatcher holds through `JSON.rawJSON`, is the JSON number of its digits in `structuredContent` and in the text block, as Rust writes it: `"depth":-9223372036854775808`. In a runtime without `JSON.rawJSON`, one a `number` holds exactly is that number, and the answer of any other is `-32603` with the `handler-panic` fault, as every TypeScript dispatcher answers it.

```ts
const route = createDocumentServiceMcpRoute(impl);
const workspace = documentServiceMcpEndpoint(documentServiceMcpPart, billingServiceMcpPart);
const host = {
  writer: async (message: string) => { process.stdout.write(`${message}\n`); },
  inFlight: new DocumentServiceMcpInFlight(),
};
const running: Array<Promise<void>> = [];
for await (const line of lines) {
  running.push(
    documentServiceMcpServe(line, "Workspace", undefined, workspace, (call) => ({ call }), host,
      async (ctx, part, method, params) => (part === 0 ? route(ctx, method, params) : undefined),
    ).then(async (reply) => { if (reply !== undefined) await host.writer(reply); }),
  );
}
await Promise.all(running);
```

A stdio host starts each line's answer and leaves it running, as the loop above does, because a host that waits for one answer before it reads the next line leaves a `notifications/cancelled` unread behind the handler it is meant to stop.

**Progress and cancellation on the TypeScript server.** `documentServiceMcpServe` and the dispatcher of one service take `ctx`, a function that builds the handler's `Ctx` from the `DocumentServiceMcpCall` of the request, and the writer (`(message: string) => Promise<void>`) and the `DocumentServiceMcpInFlight` table, which `serve` takes together as `{ writer, inFlight }`. A handler awaits `ctx.call.progress(1, 3, "exported 1 of 3 files")`, which writes `notifications/progress` through the writer where the request carries `_meta.progressToken` and does nothing otherwise; a write that rejects marks the call cancelled, and so does `notifications/cancelled` on stdio, which finds the request in the table by `requestId`. A handler reads `ctx.call.cancelled` and stops when it chooses, and the server drops the answer of a cancelled request. Over HTTP, `admit` receives the call, and a routed request with a `progressToken` answers an event stream written to the `stream` the host hands in, as it happens: `await stream.begin(200, headers)` once, before the first event, then `await stream.write(event)` for each notification between two steps of the handler and for the answer, where `event` is the framed text (`event: message\ndata: ...\n\n`) and the comment line `:\n\n` that keeps the stream open. A call that rejects marks the request cancelled, and a `begin` that rejects does so before the handler runs. The server writes the same messages in the same order as the Rust dispatcher, with a number written as JavaScript writes it (`1` where Rust writes `1.0`).

**Subscriptions on the TypeScript server.** `host.changes` of `serve`, the optional `changes` argument of the dispatcher of one service and the `changes` argument of the HTTP dispatcher are the application's source of changes, `() => Promise<DocumentServiceMcpChange | undefined>`: each call answers the next change, a `{ kind: "resourcesListChanged" }`, `{ kind: "toolsListChanged" }`, `{ kind: "resourceUpdated", uri }`, `{ kind: "task", taskId, state }` or `{ kind: "keepAlive" }`, and `undefined` ends the stream. Where it is handed in, `subscriptions/listen` writes the acknowledgment first, then only the changes the client asked for, and `server/discover` adds `"listChanged": true` and `"subscribe": true` to `resources`; a call that is cancelled, or whose write rejects, ends the stream with no answer, and `DocumentServiceMcpCall.stopped` resolves then. Over HTTP the acknowledgment, each change, the comment line `:` for each `keepAlive` and the end are written to the `stream` as they come. The server writes the same messages in the same order as the Rust dispatcher.

`createDocumentServiceMcpDispatcher(impl)` answers one line of stdio for the service alone, `(text, ctx, writer, inFlight) => Promise<string | undefined>`, and `createDocumentServiceMcpHttpDispatcher(impl, settings, admit)` applies the Streamable HTTP rules around it, in the order and with the answers the Rust dispatcher gives (`405` carries `Allow: POST`). It answers `(request, stream) => Promise<DocumentServiceMcpHttpResponse | undefined>`, where `stream` is a `DocumentServiceMcpHttpStream`, `{ begin(status, headers): Promise<void>, write(event): Promise<void> }`, and `undefined` means the answer went to the stream and the host ends its response. A Node host wires it to `res`:

```ts
const dispatch = createDocumentServiceMcpHttpDispatcher(impl, settings, admit);

http.createServer(async (req, res) => {
  const response = await dispatch(await mcpRequest(req), {
    async begin(status, headers) {
      res.writeHead(status, headers.map(([name, value]) => [name, value]).flat());
    },
    write: (event) =>
      new Promise((resolve, reject) => res.write(event, (error) => (error ? reject(error) : resolve()))),
  });
  if (response === undefined) res.end();
  else res.writeHead(response.status, response.headers.flat()).end(response.body);
});
```

**Groups of tools on the TypeScript server.** A service that declares groups is served by the grouped form of the TypeScript server, which answers what the grouped Rust dispatcher answers: `tools/list` for each caller, the three tools `mcp_list_groups`, `mcp_enable_group` and `mcp_disable_group`, the skill `mcp-tool-groups`, `notifications/tools/list_changed` and the `tools` capability of `server/discover`, with the same texts and bytes. The application keeps the groups that are on in a state manager, `DocumentServiceMcpGroupState<Ctx>`, and hands it in where it hands in `changes`: as `host.groups` of `documentServiceMcpServe`, as the `groups` argument of the dispatcher of one service and of the HTTP dispatcher, which takes it ahead of `changes`, and as the `groups` argument of `documentServiceMcpServeHttp`, which takes it ahead of `changes` too. It is required: leaving it out is a `tsc` error, and the server of a service with no group takes none.

```ts
type DocumentServiceMcpGroupState<Ctx> = {
  readonly enabled: (ctx: Ctx) => Promise<{ readonly ok: true; readonly value: ReadonlyArray<string> } | { readonly ok: false }>;
  readonly seen?: ((ctx: Ctx) => Promise<void>) | undefined;
  readonly set: (ctx: Ctx, group: string, on: boolean) => Promise<{ readonly ok: boolean }>;
};
```

A state manager that cannot answer answers `{ ok: false }`, as a handler answers `{ ok: true, value }` on this server, and nothing throws for it: an `enabled` that fails answers the JSON-RPC error `-32603` to `tools/list` and to `mcp_list_groups`, and a `set` that fails answers `isError: true` with the text `The group could not be turned on.` or `The group could not be turned off.`, as the Rust dispatcher does. The server calls `seen` once for each request that carries an `id` and passes the checks of the protocol, whatever its method, and calls neither `enabled` nor `set` for a `tools/call` of a service's tool: a tool of a group that is off still runs. A state manager that rejects is read as one that answers `{ ok: false }`.

`createDocumentServiceMcpMemoryGroupState<Ctx, Key>(expiryMinutes, read, clock?)` is a state manager that keeps the groups in the memory of the process, as `McpMemoryGroupState` does. The groups of a caller expire `expiryMinutes` after the caller's last request: `seen` renews the time, `enabled` and `set` do not, and an expiry of 0 turns the groups off at the next request. `read` answers the key of the caller from the context, compared as a `Map` key is, and `clock` answers milliseconds that never go back; it is the monotonic clock of the runtime (`performance.now()`) unless a test hands in its own. `changes(ctx)` answers the source of changes of the caller of `ctx`, to be handed in as `changes`: each call resolves with `{ kind: "toolsListChanged" }` once for each time a group of that caller is turned on or off before it is called again, and stays pending otherwise; a change of another caller, a `set` that changes nothing and an expiry are not announced.

```ts
const groups = createDocumentServiceMcpMemoryGroupState<RequestContext, string>(30, (ctx) => ctx.userId);
const host = {
  writer: async (message: string) => { process.stdout.write(`${message}\n`); },
  inFlight: new DocumentServiceMcpInFlight(),
  groups,
};
```

`DocumentServiceMcpChange` has the kind `{ kind: "toolsListChanged" }`, which a `subscriptions/listen` that asks for `toolsListChanged` writes as `notifications/tools/list_changed`; it is acknowledged only where the endpoint lists the tools of groups, and `server/discover` adds `"listChanged": true` to `tools` only where `changes` is handed in. A stdio entry point also writes the bare line `{"jsonrpc":"2.0","method":"notifications/tools/list_changed"}`, with no `params`, ahead of the answer of a `tools/call` of `mcp_enable_group` or `mcp_disable_group` whose state manager's `set` answered `{ ok: true }`, unless a `subscriptions/listen` in the same `DocumentServiceMcpInFlight` was acknowledged `toolsListChanged`, as the Rust dispatcher does; it is never written over HTTP, for another tool, for a refused group name or by a service with no group. A `toolsListChanged` that is not a boolean answers `-32602` from every server of this kind, grouped or not. `documentServiceMcpEndpoint(...)` joins the groups of its parts by name, as the Rust `McpEndpoint::new` does, and throws, where it throws for a tool name two parts share, for a group no part describes and for a group two parts describe with different texts; given a part that declares a group, the endpoint of a service that declares none throws too.

`admit` may answer `scopes`, `{ ctx, serverName?, scopes? }`, the scopes the caller holds. `tools/list` then leaves out each tool whose operation lists a scope outside them and answers `"cacheScope": "private"`; with `scopes` absent it is the answer it always was. In a grouped server `mcp_list_groups`, the `group` enum of the other two tools and the table of the skill leave out the same tools, and a group left with none. `tools/call` is refused for a scope by `admit` alone, as on the Rust server.

**Authorization on the TypeScript server.** `settings` is `{ allowedOrigins, oauth? }`, where `oauth` is `{ authorizationServers, resource, resourceMetadataUrl, scopesSupported }` and, absent, publishes no metadata document and writes no challenge. `admit` is `(request, call) => Promise<{ ctx, serverName?, scopes? } | { denied }>`; a `serverName` names the server for that request, so every answer of it carries the name in `serverInfo` and a `public` `cacheScope` becomes `private`, as in the Rust `McpAdmitted::named`. `denied` is `{ kind: "noValidCredentials", scope? }`, `{ kind: "insufficientScope", scope }` or `{ kind: "forbidden" }`, answered with the statuses, `WWW-Authenticate` challenges and metadata document of the Rust `McpDenied`. A `DocumentServiceMcpHttpRequest` carries `path` beside `method`, `headers` and `body`, and `documentServiceMcpHeader(request, name)`, `documentServiceMcpBearerToken(request)` and `documentServiceMcpName(request)` read it as the Rust request's helpers do. `documentServiceMcpScopes(method, name)` answers what `mcp_scopes(method, name)` answers, written at expansion from `mcp(scopes = [...])`. `call` is the `DocumentServiceMcpCall` of the request in flight. `documentServiceMcpServeHttp` takes the same `settings` and `admit` ahead of its `route`, which receives the `ctx` `admit` answered as its first argument. An endpoint of several services fails to type-check with `twoServicesShare` naming a tool, prompt or resource two parts share; a part whose names `tsc` cannot read as literals throws when the endpoint is built. The client, `createDocumentServiceMcpClient(transport)`, has one method per operation answering `{Service}{Operation}Result`; its `transport.send` is handed the JSON-RPC text and the values of the `MCP-Protocol-Version`, `Mcp-Method` and `Mcp-Name` headers, and answers the text of the reply.

##### The Dart server and client

`<Service>Schema::dart_mcp_service()` writes the Dart server, and `dart_mcp_client()` the Dart client; a service publishes both only where it asks for `mcp`. The server takes the `{Service}Handlers<Ctx>` that `dart_ws_client()` declares, reads each message with the read that attachment uses (which judges it), and answers the bytes the Rust server answers; a bundle names `dart_definition()` and `dart_ws_client()` ahead of them. An endpoint of several services is a `const`, so a tool, prompt or resource name two services share does not compile:

```dart
const workspace = DocumentServiceMcpEndpoint(
  {...documentServiceMcpNames, ...billingServiceMcpNames},
  [documentServiceMcpCatalog, billingServiceMcpCatalog],
);
final host = DocumentServiceMcpHost(
  writer: (message) async => stdout.writeln(message),
  inFlight: DocumentServiceMcpInFlight(),
);
final running = <Future<void>>[];
await for (final line in lines) {
  running.add(documentServiceMcpServe<RequestContext>(
    line, 'Workspace', null, workspace, (call) => RequestContext(call), host,
    (ctx, part, method, params) => switch (part) {
      0 => documents(ctx, method, params),
      1 => billing(ctx, method, params),
      _ => Future.value(null),
    },
  ).then((reply) async {
    if (reply != null) await host.writer(reply);
  }));
}
await Future.wait(running);
```

A stdio host leaves each line's future running, as the loop above does, because a host that waits for one answer before it reads the next line leaves a `notifications/cancelled` unread behind the handler it is meant to stop. A handler awaits `ctx.call.progress(1, total: 3, message: 'exported 1 of 3 files')`, which writes `notifications/progress` through the writer where the request carries `_meta.progressToken` and does nothing otherwise. A write that throws marks the call cancelled, and so does `notifications/cancelled`, which finds the request in the `DocumentServiceMcpInFlight` table by `requestId`; a handler reads `ctx.call.cancelled`, and the server drops the answer of a cancelled request. `DocumentServiceMcpWriter` is `Future<void> Function(String message)`. Over HTTP, `admit` receives the call, and a routed request with a `progressToken` answers an event stream written to the `DocumentServiceMcpHttpStream` the host hands in, as it happens: `begin(status, headers)` once, before the first event, then `write(event)` for each notification between two steps of the handler and for the answer, where `event` is the framed text (`event: message\ndata: ...\n\n`) and the comment line `:\n\n` that keeps the stream open. A call that throws marks the request cancelled, and a `begin` that throws does so before the handler runs.

**A one-way operation that panics.** The Rust dispatcher records the panic of a one-way handler through `tracing` and answers the empty success. The TypeScript, Dart and Kotlin servers hand the `handler-panic` fault to a callback you choose and answer the empty success: `createDocumentServiceMcpRoute(impl, onFault)`, `createDocumentServiceMcpDispatcher(impl, onFault)` and, after `changes`, `createDocumentServiceMcpHttpDispatcher(impl, settings, admit, changes, onFault)` in TypeScript; the optional last positional argument of the same functions in Dart, `void Function(DocumentServiceFaultFields)?`; and in Kotlin `createDocumentServiceMcpRoute(handlers, onFault)`, `createDocumentServiceMcpDispatcher(changes, onFault) { call -> handlers }` and `createDocumentServiceMcpHttpDispatcher(settings, changes, onFault, admit)`, where a cancelled handler is rethrown and reaches no callback. Without one the fault is written to `console.error` (TypeScript) or to standard error as JSON (Dart, Kotlin); a Dart file that holds a one-way operation imports `dart:io` for it. A replying operation's panic is still `-32603`.

A message that is a `Vec`, a `HashMap` or an `Option` of a model is read element by element with no judgement and validated element by element on every Rust transport, so an item that breaks a bound answers `failed-validation` naming the field the model's validator names under the step to the item (the list index or the map key, joined by a dot; an `Option` adds none), as an item that does not read names the path serde reached: `{"value":[{"document_id":""}]}` names `0.document_id`, and a map entry `first` names `first.document_id`. The TypeScript, Dart and Kotlin servers name the same field.

**Subscriptions on the Dart server.** `DocumentServiceMcpHost.changes`, the optional `changes` argument of the dispatcher of one service and of the HTTP dispatcher are the application's source of changes, `Future<DocumentServiceMcpChange?> Function()`: each call answers the next change, a `DocumentServiceMcpResourcesListChanged`, `DocumentServiceMcpToolsListChanged`, `DocumentServiceMcpResourceUpdated(uri)`, `DocumentServiceMcpTaskMoved(taskId, state)` or `DocumentServiceMcpKeepAlive`, and `null` ends the stream. The server names `Completer`, so the Dart file imports `dart:async`. Where it is handed in, `subscriptions/listen` writes the acknowledgment first, then only the changes the client asked for, and `server/discover` adds `"listChanged": true` and `"subscribe": true` to `resources`; a cancelled call, or a write that throws, ends the stream with no answer. Over HTTP the acknowledgment, each change, the comment line `:` for each keep-alive and the end are written to the stream as they come. The server writes the same messages in the same order as the Rust dispatcher.

`documentServiceMcpServe` answers one JSON-RPC text (or `null` for a notification), so any program that reads and writes lines hosts it over stdio; `documentServiceMcpServeHttp` adds the Streamable HTTP rules around it for a program that answers an HTTP `POST`. `createDocumentServiceMcpDispatcher(handlers)` serves the one service with `(text, ctx, writer, inFlight)`, and `createDocumentServiceMcpHttpDispatcher(handlers, settings, admit)` over HTTP, which answers `Future<DocumentServiceMcpHttpResponse?> Function(DocumentServiceMcpHttpRequest, DocumentServiceMcpHttpStream)`: `null` means the answer went to the stream and the host ends its response. A `dart:io` host wires it to the `HttpResponse`:

```dart
class Sse implements DocumentServiceMcpHttpStream {
  Sse(this.out);
  final HttpResponse out;

  @override
  Future<void> begin(int status, List<(String, String)> headers) async {
    out.statusCode = status;
    for (final (name, value) in headers) {
      out.headers.add(name, value);
    }
  }

  @override
  Future<void> write(String event) async {
    out.add(utf8.encode(event));
    await out.flush();
  }
}

final response = await dispatch(request, Sse(out));
if (response == null) {
  await out.close();
} else {
  out.statusCode = response.status;
  for (final (name, value) in response.headers) {
    out.headers.add(name, value);
  }
  out.add(response.body);
  await out.close();
}
```

**Groups of tools on the Dart server.** A service that declares groups is served by the grouped form of the Dart server, which answers what the grouped Rust dispatcher answers: `tools/list` for each caller, the three tools `mcp_list_groups`, `mcp_enable_group` and `mcp_disable_group`, the skill `mcp-tool-groups`, `notifications/tools/list_changed` and the `tools` capability of `server/discover`, with the same texts and bytes. The application keeps the groups that are on in a state manager, `DocumentServiceMcpGroupState<Ctx>`, and hands it in where it hands in `changes`, as a required named argument `groups`: of `DocumentServiceMcpHost`, of the dispatcher of one service (`createDocumentServiceMcpDispatcher(handlers)(text, ctx, writer, inFlight, groups: groups)`), of the HTTP dispatcher (`createDocumentServiceMcpHttpDispatcher(handlers, settings, admit, groups: groups)`, with `changes` and `onFault` named beside it) and of `documentServiceMcpServeHttp`. Leaving it out is an analyzer error, and the server of a service with no group takes none.

```dart
abstract interface class DocumentServiceMcpGroupState<Ctx> {
  Future<List<String>?> enabled(Ctx ctx);
  Future<void> seen(Ctx ctx);
  Future<bool> set(Ctx ctx, String group, bool on);
}
```

`enabled` answers the groups that are on for the caller of the request, and `null` where it cannot read them; `seen` is called once for each request that carries an `id` and passes the checks of the protocol, whatever its method, before it is answered; `set` turns one group on or off and answers `false` where it cannot write. Nothing throws for a state manager that cannot answer, and one that throws is read as one that cannot: an `enabled` that answers `null` answers the JSON-RPC error `-32603` to `tools/list` and to `mcp_list_groups`, and a `set` that answers `false` answers `isError: true` with the text `The group could not be turned on.` or `The group could not be turned off.`. `tools/call` of a tool of a service calls neither `enabled` nor `set`.

`DocumentServiceMcpMemoryGroupState<Ctx, Key>(expiryMinutes, read, clock: ...)` is a state manager that keeps the groups in the memory of the process, as `McpMemoryGroupState` does. The groups of a caller expire `expiryMinutes` after the caller's last request: `seen` renews the time, `enabled` and `set` do not, and an expiry of 0 turns the groups off at the next request. `read` answers the key of the caller from the context, compared by `==` and `hashCode`, and `clock` answers milliseconds that never go back; it is a `Stopwatch` started when the state manager is built unless a test hands in its own. `changes(ctx)` answers the source of changes of the caller of `ctx`, to be handed in as `changes`: each call answers a `DocumentServiceMcpToolsListChanged` once for each time a group of that caller is turned on or off before it is called again, and stays pending otherwise; a change of another caller, a `set` that changes nothing and an expiry are not announced.

```dart
final groups = DocumentServiceMcpMemoryGroupState<RequestContext, String>(30, (ctx) => ctx.userId);
final host = DocumentServiceMcpHost<RequestContext>(
  writer: (message) async => stdout.writeln(message),
  inFlight: DocumentServiceMcpInFlight(),
  groups: groups,
);
```

A `subscriptions/listen` that asks for `toolsListChanged` is acknowledged, and answered with `notifications/tools/list_changed` for each `DocumentServiceMcpToolsListChanged`, only where the endpoint lists the tools of groups; `server/discover` adds `"listChanged": true` to `tools` only where `changes` is handed in. A stdio entry point also writes the bare line `{"jsonrpc":"2.0","method":"notifications/tools/list_changed"}`, with no `params`, ahead of the answer of a `tools/call` of `mcp_enable_group` or `mcp_disable_group` whose state manager's `set` answered `true`, unless a `subscriptions/listen` in the same `DocumentServiceMcpInFlight` was acknowledged `toolsListChanged`, as the Rust dispatcher does; it is never written over HTTP, for another tool, for a refused group name or by a service with no group. A `toolsListChanged` that is not a boolean answers `-32602` from every server of this kind, grouped or not. An endpoint of several services joins the groups of its services by name, as the Rust `McpEndpoint::new` does: the names `group:...` stay out of the shared names, so two services may declare one group. The server of a grouped service throws a `StateError` when it is handed an endpoint that names a group no service describes, or that two services describe with different texts, and the server of a service that declares none throws one for an endpoint that holds a service that declares a group; it does so at the first request, where a name two services share does not compile.

`admit` answers `scopes`, `(ctx: ..., denied: null, scopes: ['documents:read'], serverName: null)`, the scopes the caller holds, or `null` where they are not known. `tools/list` then leaves out each tool whose operation lists a scope outside them and answers `"cacheScope": "private"`; with `scopes: null` it is the answer it always was. In a grouped server `mcp_list_groups`, the `group` enum of the other two tools and the table of the skill leave out the same tools, and a group left with none. `tools/call` is refused for a scope by `admit` alone, as on the Rust server.

**Authorization on the Dart server.** `settings` is `DocumentServiceMcpHttpSettings(allowedOrigins: [...], oauth: DocumentServiceMcpOAuth(authorizationServers:, resource:, resourceMetadataUrl:, scopesSupported:))`, and without `oauth` the server publishes no metadata document and writes no challenge. `admit` is a `DocumentServiceMcpAdmit<Ctx>`, `(request, call) async => (ctx: ..., denied: null, scopes: null, serverName: null)` or `(ctx: null, denied: DocumentServiceMcpNoValidCredentials(scope: ...), scopes: null, serverName: null)`; a `serverName` that is not `null` names the server for that request, so every answer of it carries the name in `serverInfo` and a `public` `cacheScope` becomes `private`, as in the Rust `McpAdmitted::named`. The other denials are `DocumentServiceMcpInsufficientScope(scope: ...)` and `DocumentServiceMcpForbidden()`; each answers the status, challenge and metadata document of the Rust `McpDenied`. `DocumentServiceMcpHttpRequest` carries `path`, and `request.header(name)`, `request.bearerToken` and `request.mcpName` read it as the Rust request's helpers do. `documentServiceMcpScopes(method, name)` answers what `mcp_scopes(method, name)` answers. `call` is the `DocumentServiceMcpCall` of the request in flight. A response now writes `Content-Type` and `Allow` in the case the Rust dispatcher writes them. Declared `final` in place of `const`, an endpoint drops a repeated name without a word, so declare it `const`.

The client is `DocumentServiceMcpClient(transport)`, with one method per operation answering the result type the other Dart clients answer. A consumer implements `DocumentServiceMcpTransport.send`, which is handed the JSON-RPC text and the values of the `MCP-Protocol-Version`, `Mcp-Method` and `Mcp-Name` headers; the URL and the credentials live in it. A success, a declared error, and a `header_out` or `error_header_out` value beside either that its read refuses answer `undeserializable-payload` naming no field, as the Rust client answers them. A one-way method throws `DocumentServiceMcpRefusal`.

##### The Kotlin server and the Kotlin and Swift clients

**On Kotlin and Swift.** On a service that asks for `mcp`, `<Service>Schema::kotlin_mcp_service()`, `kotlin_mcp_client()` and `swift_mcp_client()` publish the Kotlin server and the Kotlin and Swift clients, behind the `kotlin` and `swift` features. They read `mcp_tools()` and `wrapped_{operation}()` when the accessor runs in your program, so a tool list keeps the digits Rust wrote. A bundle names the accessor that holds the result types first: `kotlin_http_client()` and `swift_http_client()`, and for the server `kotlin_ws_client()`, which holds the `DocumentServiceHandlers` the server takes.

The Kotlin server answers the bytes the Rust dispatcher answers, with the keys of every object in order. It takes the `DocumentServiceHandlers` the WebSocket attachment takes, so a handler answers its declared error as `Declared`; a message is read with the read that attachment uses, which judges it. A message that does not read, and one the validator refuses, answer `failed-validation`, naming the field, and what is no document answers as the Rust dispatcher answers it. A message that is not a JSON-RPC request answers `-32600` with no `id`, because the official schema allows an `id` that is a string or an integer and nothing else.

```kotlin
val workspace = DocumentServiceMcpEndpoint(documentServiceMcpCatalog, billingServiceMcpCatalog)
val host = DocumentServiceMcpHost({ message -> println(message) }, DocumentServiceMcpInFlight())
coroutineScope {
    for (line in lines) {
        launch {
            val reply = documentServiceMcpServe(line, "Workspace", null, workspace, host) { call, part, method, params ->
                when (part) { 0 -> createDocumentServiceMcpRoute(DocumentHandlers(call))(method, params); else -> null }
            }
            if (reply != null) host.writer(reply)
        }
    }
}
```

A stdio host `launch`es each line's answer, as the loop above does, because a host that waits for one answer before it reads the next line leaves a `notifications/cancelled` unread behind the handler it is meant to stop. `DocumentServiceHandlers` takes no `Ctx` that could hold the call, so `route` receives the `DocumentServiceMcpCall` of the request in flight and builds its handlers from it (`createDocumentServiceMcpRoute(DocumentHandlers(call))`). A handler calls `call.progress(1.0, 3.0, "exported 1 of 3 files")`, which writes `notifications/progress` through the writer (`suspend (message: String) -> Unit`) where the request carries `_meta.progressToken` and does nothing otherwise. A write that throws marks the call cancelled, and so does `notifications/cancelled`, which finds the request in the `DocumentServiceMcpInFlight` table by `requestId`; a handler reads `call.cancelled`, and the server drops the answer of a cancelled request. Over HTTP, `admit` receives the call, and a routed request with a `progressToken` answers an event stream written to the `DocumentServiceMcpHttpStream` the host hands in, as it happens: `begin(status, headers)` once, before the first event, then `write(event)` for each notification between two steps of the handler and for the answer, where `event` is the framed text (`event: message\ndata: ...\n\n`) and the comment line `:\n\n` that keeps the stream open. A call that throws marks the request cancelled, and a `begin` that throws does so before the handler runs.

**Subscriptions on the Kotlin server.** `createDocumentServiceMcpDispatcher(changes) { call -> handlers }`, `createDocumentServiceMcpHttpDispatcher(settings, changes) { request, call -> admitted }` and `DocumentServiceMcpHost(writer, inFlight, changes)` take the application's source of changes, `suspend () -> DocumentServiceMcpChange?`: each call answers the next change, a `DocumentServiceMcpChange.ResourcesListChanged`, `ToolsListChanged`, `ResourceUpdated(uri)`, `Task(taskId, state)` or `KeepAlive`, and `null` ends the stream. The form without `changes` answers no `subscriptions/listen`. Where it is handed in, `subscriptions/listen` writes the acknowledgment first, then only the changes the client asked for, and `server/discover` adds `"listChanged": true` and `"subscribe": true` to `resources`; a cancelled call, or a write that throws, ends the stream with no answer (the wait for the next change is cancelled). Over HTTP the acknowledgment, each change, the comment line `:` for each keep-alive and the end are written to the stream as they come. The server writes the same messages in the same order as the Rust dispatcher.

`createDocumentServiceMcpDispatcher { call -> handlers }` serves one service from text, as `suspend (text, writer, inFlight) -> String?`, `createDocumentServiceMcpHttpDispatcher(settings, admit)` from `DocumentServiceMcpHttpRequest` and a `DocumentServiceMcpHttpStream` to `DocumentServiceMcpHttpResponse?` under the Streamable HTTP rules above (`null` means the answer went to the stream and the host ends its response), and `createDocumentServiceMcpRoute(handlers)` answers the requests of one service on an endpoint shared by several. Kotlin compares no list at compile time, because a `const val` holds only a primitive or a `String`: `DocumentServiceMcpEndpoint(a, b)` throws `IllegalStateException("two services share the MCP name tool:get-version")` when it is built. The answer a route gives is a `JsonObject` holding exactly one member, `result` or `error`, so a `route` over two services returns each service's answer as it is: `when (part) { 0 -> documents(method, params); 1 -> billing(method, params); else -> null }`. A route answer with neither member or with both answers `-32603` with a `handler-panic` fault naming the method.

**Groups of tools on the Kotlin server.** A service that declares groups is served by the grouped form of the Kotlin server, which answers what the grouped Rust dispatcher answers: `tools/list` for each caller, the three tools `mcp_list_groups`, `mcp_enable_group` and `mcp_disable_group`, the skill `mcp-tool-groups`, `notifications/tools/list_changed` and the `tools` capability of `server/discover`, with the same texts and bytes. This server has no request context, so the application keeps the groups that are on in a state manager it builds for each caller and hands in beside the handlers of that caller:

```kotlin
interface DocumentServiceMcpGroupState {
    suspend fun enabled(): List<String>?
    suspend fun seen() {}
    suspend fun set(group: String, on: Boolean): Boolean
}
```

It is required: `DocumentServiceMcpAdmitted.Caller(handlers, groups, serverName = null, scopes = null)` takes it as its second argument, the lambda of `createDocumentServiceMcpDispatcher` answers a `DocumentServiceMcpCaller(handlers, groups)`, and `DocumentServiceMcpHost(writer, inFlight, groups, changes)` takes `groups`, a `(DocumentServiceMcpCall) -> DocumentServiceMcpGroupState`. Leaving it out does not compile, and the server of a service with no group takes none. A state manager that cannot answer does not throw: `enabled` answers `null` and `set` answers `false`, and a `DocumentServiceMcpGroupState` that throws is read the same way. `null` from `enabled` answers the JSON-RPC error `-32603` to `tools/list` and to `mcp_list_groups`, and `false` from `set` answers `isError: true` with the text `The group could not be turned on.` or `The group could not be turned off.`, as the Rust dispatcher does. The server calls `seen` once for each request that carries an `id` and passes the checks of the protocol, whatever its method, and calls neither `enabled` nor `set` for a `tools/call` of a service's tool: a tool of a group that is off still runs.

`DocumentServiceMcpMemoryGroups<Key>(expiryMinutes, clock)` keeps the groups in the memory of the process, as `McpMemoryGroupState` does. `of(key)` answers the `DocumentServiceMcpGroupState` of one caller, compared by `equals` and `hashCode`. The groups of a caller expire `expiryMinutes` after the caller's last request: `seen` renews the time, `enabled` and `set` do not, and an expiry of 0 turns the groups off at the next request. `clock` answers milliseconds that never go back, the monotonic clock of the process unless a test hands in its own. `changes(key)` answers the source of changes of that caller, to be handed in as `changes`: each call resumes with `DocumentServiceMcpChange.ToolsListChanged` once for each time a group of that caller is turned on or off before it is called again, and is a suspension that a `set` of the same caller resumes, with no deadline; a change of another caller, a `set` that changes nothing and an expiry are not announced.

```kotlin
val memory = DocumentServiceMcpMemoryGroups<String>(30)

val dispatcher = createDocumentServiceMcpHttpDispatcher(settings, changes = null) { request, call ->
    val account = checkApiKey(request) ?: return@createDocumentServiceMcpHttpDispatcher
        DocumentServiceMcpAdmitted.Denied(DocumentServiceMcpDenied.NoValidCredentials(null))
    DocumentServiceMcpAdmitted.Caller(handlersFor(account), memory.of(account.userId), scopes = account.scopes)
}
```

`DocumentServiceMcpChange.ToolsListChanged` is written as `notifications/tools/list_changed` by a `subscriptions/listen` that asks for `toolsListChanged`; it is acknowledged only where the endpoint lists the tools of groups, and `server/discover` adds `"listChanged": true` to `tools` only where `changes` is handed in. A stdio entry point also writes the bare line `{"jsonrpc":"2.0","method":"notifications/tools/list_changed"}`, with no `params`, ahead of the answer of a `tools/call` of `mcp_enable_group` or `mcp_disable_group` whose state manager's `set` answered `true`, unless a `subscriptions/listen` in the same `DocumentServiceMcpInFlight` was acknowledged `toolsListChanged`, as the Rust dispatcher does; it is never written over HTTP, for another tool, for a refused group name or by a service with no group. A `toolsListChanged` that is not a boolean answers `-32602` from every server of this kind, grouped or not. `DocumentServiceMcpEndpoint(...)` joins the groups of its catalogs by name, as the Rust `McpEndpoint::new` does, and throws an `IllegalStateException`, where it throws for a tool name two catalogs share, for a group no catalog describes and for a group two catalogs describe with different texts; given a catalog that declares a group, the endpoint of a service that declares none throws too.

`DocumentServiceMcpAdmitted.Caller` takes `scopes: List<String>? = null` on every service, grouped or not, the scopes the caller holds. `tools/list` then leaves out each tool whose operation lists a scope outside them and answers `"cacheScope": "private"`; with `null` it is the answer it always was. In a grouped server `mcp_list_groups`, the `group` enum of the other two tools and the table of the skill leave out the same tools, and a group left with none. `tools/call` is refused for a scope by `admit` alone, as on the Rust server.

**Authorization on the Kotlin server.** `DocumentServiceMcpHttpSettings(allowedOrigins, oauth = null)` holds the origins and, for OAuth, a `DocumentServiceMcpOAuth(authorizationServers, resource, resourceMetadataUrl, scopesSupported)`; without `oauth` the server publishes no metadata document and writes no challenge. `admit` is `suspend (DocumentServiceMcpHttpRequest, DocumentServiceMcpCall) -> DocumentServiceMcpAdmitted`: `DocumentServiceMcpAdmitted.Caller(handlers)` answers the handlers built for that caller, and `DocumentServiceMcpAdmitted.Caller(handlers, serverName = "Workspace-acme")` also names the server for that request: every answer of it carries the name in `serverInfo` and a `public` `cacheScope` becomes `private`, as in the Rust `McpAdmitted::named`; and `DocumentServiceMcpAdmitted.Denied(DocumentServiceMcpDenied.NoValidCredentials(scope))`, `.InsufficientScope(scope)` or `.Forbidden` refuse it, with the status, challenge and metadata document of the Rust `McpDenied`. `DocumentServiceMcpHttpRequest(method, path, headers, body)` reads `header(name)`, `bearerToken()` and `mcpName()` as the Rust request does, and `documentServiceMcpScopes(method, name)` answers what `mcp_scopes(method, name)` answers. `call` is the `DocumentServiceMcpCall` of the request in flight, which `admit` may build its handlers from. `documentServiceMcpServeHttp` takes `settings` and `admit` ahead of its `route`, whose first argument is the handlers `admit` built for the caller.

A Ktor host bridges the stream to the response with a channel:

```kotlin
post("/mcp") {
    val head = CompletableDeferred<Pair<Int, List<Pair<String, String>>>>()
    val events = Channel<String>(Channel.UNLIMITED)
    val stream = object : DocumentServiceMcpHttpStream {
        override suspend fun begin(status: Int, headers: List<Pair<String, String>>) {
            head.complete(status to headers)
        }

        override suspend fun write(event: String) = events.send(event)
    }
    val answering = async { dispatch(documentRequest(call), stream).also { events.close(); head.cancel() } }
    val began = runCatching { head.await() }.getOrNull()
    if (began == null) {
        respondWith(call, answering.await()!!)
    } else {
        began.second.forEach { (name, value) -> call.response.headers.append(name, value, safeOnly = false) }
        call.respondTextWriter(status = HttpStatusCode.fromValue(began.first)) {
            try {
                for (event in events) {
                    write(event)
                    flush()
                }
            } finally {
                events.cancel()
            }
        }
    }
}
```

The Kotlin and Swift clients write only `send`. `DocumentServiceMcpTransport.send` is handed a `DocumentServiceMcpMessage` holding the JSON-RPC text and the `MCP-Protocol-Version`, `Mcp-Method` and `Mcp-Name` values, and answers the server's text. Each method answers the sealed result `kotlin_http_client()` declares, or `Result<Success, {Service}{Operation}Failure>` in Swift: a result with `isError: false` is the success, the declared error is `Declared` (`.declared`), a fault in the answer, a text that is no JSON and a failing `send` are the `Fault` arm (`.fault`) with the `undeserializable-payload` or `transport-failure` kind, and a one-way method throws `DocumentServiceMcpRefusal` in Kotlin and `DocumentServiceRefusal` in Swift. The Kotlin client numbers its requests under `synchronized`, and the Swift client is an actor that numbers them in its own state. `_meta` names the client as `DocumentServiceMcpClient`, with the version of the crate that declares the service.

**Resources, templates and completion on the TypeScript, Dart and Kotlin servers.** Each server answers `resources/read`, `resources/list`, `resources/templates/list` and `completion/complete` with the bytes the Rust dispatcher answers, for a service that declares resources and for one that declares none (a routed request no service owns answers `-32602` with the `unknown-operation` fault, `resources/templates/list` answers an empty list, and `resources/list` answers the fixed resources of the endpoint and no cursor). A resource or a template is an operation of the service's own handlers: its message is built from the URI as in Rust, it is read and judged as a tool's arguments are, and a declared error answers `-32602` with the error in `data`. A `String` success answers `text` with the operation's `mime_type`, a `(Vec<u8>, String)` success answers `blob` in base64 with the content type the pair holds (`Uint8Array` in TypeScript, `Uint8List` in Dart, and in Kotlin the tuple class the clients declare, whose `slot0` holds the bytes), and a completion answers at most 100 values with `total` and `hasMore`. A cursor of `resources/list` is `"<service>:<cursor>"` on every server, `mcp_tools()`, `mcp_resources()` and `mcp_resource_templates()` write the members of each entry in key order whatever `serde_json` features the application builds with, and an endpoint refuses a resource or a template two services share (`resource:<uri>` and `resource template:<uri>` are the names it compares, so a tool of the same text does not collide).

`{Service}McpResource` and `{Service}McpResourcePage` (`LibraryServiceMcpResourcePage`) are declared by the value-type accessor of a service that declares a listing, `ts_mcp_content()` as TypeScript interfaces with their Zod schemas, `dart_mcp_content()` as Dart classes with `fromJson` and `toJson`, `kotlin_mcp_content()` as `@Serializable` data classes and `swift_mcp_content()` as `Codable` structs. Each carries its service's name, so a bundle of several services may list in every language; a handler's declared success stays `McpResourcePage` in the Rust service module, and names the prefixed type in the other three. In TypeScript, `{service}McpOperations` lists each operation by `kind` (`"tool"`, `"resource"`, `"listing"` or `"completion"`). A service that declares no tool gets no `tools/call` arm. In Kotlin the `(Vec<u8>, String)` wrapper is the `KotlinTupleOf{hash}` that `kotlin_http_client()` declares.

**Skills.** A server ships skills, sets of instructions a host loads into the model's context, in two ways, each answering `skills/list`, `skills/get` and `resources/read` of `skill://<name>/<path>` on the Rust, TypeScript, Dart and Kotlin servers, with the same bytes. `server/discover` then adds `"resources": {}` and `"io.modelcontextprotocol/skills": {}` under `capabilities` and `capabilities.extensions`.

A folder named on the service holds one directory per skill, each with a `SKILL.md` and its supporting files:

```rust,ignore
#[service_schema(transports = ["mcp"], mcp(skills = "skills"))]
pub trait DocumentService<Ctx> { /* ... */ }
// skills/code-review/SKILL.md
// skills/code-review/references/checklist.md
```

The path is relative to the crate's `Cargo.toml`. The macro reads the folder when it expands, with each `SKILL.md` frontmatter (`name` and `description`, plain, quoted or `|` and `>` block scalars; any other key must be a scalar too) and the SHA-256 digest and size of every file, and embeds the files with `include_bytes!`, so cargo rebuilds when one changes. `skills/list` answers `{ uri, frontmatter, resources: [{ uri, digest, size }] }` for each skill, in name order, and a file reads as `text` when it is UTF-8 and as a base64 `blob` otherwise. The directory name is the skill's name, must follow the Agent Skills rules, and must equal `name:` in the frontmatter; a `description` is required and holds at most 1024 characters. `sha2` is a dependency of the macro alone, used at compile time; nothing reaches a consumer at run time.

An operation writes a skill at run time, for content that varies by caller:

```rust,ignore
/// Writes the release notes of the caller's workspace: "what changed", from its latest changes.
#[service_schema_op(mcp(skill = "release-notes", files = ["references/changes.md"]))]
async fn release_notes_skill(&self, ctx: &Ctx, path: String) -> Result<String, DocumentError>;
```

`files` names each file of the skill other than `SKILL.md`, by its path relative to the skill's root; with no `files`, the skill is its `SKILL.md` alone. The skill is listed with its rustdoc as the description, `ttlMs: 0` and `cacheScope: "private"`, and with each of its files, `SKILL.md` first: `skills/list` and `skills/get` call the operation once for each file, for the caller, and list the SHA-256 digest and size of the bytes `resources/read` answers for it (a text's UTF-8 bytes, a blob's raw bytes). A declared error or a panic of a read while listing answers `-32603` to `skills/list` and `skills/get`, a declared error with the message `The skills could not be read.` and the error's JSON in `data`. `resources/read` of `skill://release-notes/<path>` calls the operation with `path` relative to the skill's root (`SKILL.md` for the instructions); a path the skill does not list answers `-32602` `Skill file not found` and calls no operation. A `String` success answers `text` as `text/markdown`; a `(Vec<u8>, String)` answers a `blob` with the content type of the pair. The transport writes the frontmatter of `SKILL.md` itself, ahead of the handler's text (`name`, and `description` as a JSON string, which YAML reads as the same text), so the file a host reads always equals the entry it compares it with. A declared error answers `-32602` with the error's JSON in `data`, and a panic answers `-32603`. `skills/get` takes the skill's `name` or its `uri` and answers `{ skill: <entry> }`; a skill nobody has answers `-32602` with the `unknown-operation` fault. A listing that holds a skill an operation writes answers `ttlMs: 0` and `cacheScope: "private"`, and one of folder skills alone answers the five minutes and `public` of the other lists. In an endpoint, a service whose `route` answers nothing to `skills/list` lists the skills of its folder, and none its operations write, since reading their files needs its handlers. An operation stays an ordinary operation on every other transport, and `MCP_NAMES` holds `("skill", name)` for both kinds, so two services of one endpoint cannot share a skill name.

**Skills the application keeps outside the program.** `mcp(skill_source)` on the service lets the application list and serve skills while the server runs, each caller its own, from a database, a folder it watches or another service:

```rust,ignore
#[service_schema(transports = ["mcp"], mcp(skill_source))]
pub trait HandbookService<Ctx> { /* ... */ }

impl handbook_mcp::McpSkilled for Account {
    type Skills = SkillShelf;

    fn skill_source(&self) -> &SkillShelf {
        &self.shelf
    }
}

impl handbook_mcp::McpSkillSource<Account> for SkillShelf {
    async fn listed(&self, ctx: &Account) -> Result<Vec<handbook_mcp::McpSourcedSkill>, handbook_mcp::McpSkillSourceFailed> {
        Ok(vec![handbook_mcp::McpSourcedSkill::new(
            "torque-check".to_owned(),
            "How to check the torque of a wheel nut. Use it before a car leaves the lift.".to_owned(),
            vec!["references/values.md".to_owned()],
        )])
    }

    async fn read(&self, ctx: &Account, name: &str, path: &str) -> Result<Option<handbook_mcp::McpSkillFile>, handbook_mcp::McpSkillSourceFailed> {
        Ok(self.file(ctx, name, path).map(handbook_mcp::McpSkillFile::Text))
    }
}
```

`listed` answers the caller's skills: each one's name, description and the paths of its files other than `SKILL.md`. `read` answers one file: `McpSkillFile::Text` (for `SKILL.md`, the instructions with no frontmatter: the transport writes it, as for a skill an operation writes), `McpSkillFile::Blob { bytes, content_type }`, or `None` where the skill holds no such file. The context type implements `McpSkilled`, which every entry point of the module then asks of it. `skills/list` reads every file of each sourced skill and lists it with the digest and size of what `resources/read` answers for it, after the skills of the folder, the operations and the groups, in name order, and answers `ttlMs: 0` and `cacheScope: "private"`. `skills/get` and `resources/read` of `skill://<name>/<path>` answer a sourced skill as they answer any other.

The transport holds what `listed` answers to the rules a skill name and a description follow, and leaves out a skill that breaks one: a name outside the Agent Skills rules, `mcp-tool-groups`, a name a skill of the endpoint holds or an earlier sourced skill holds, a description that is empty or over 1024 characters, a file path that is empty, starts with `/`, holds `\` or has a segment that is empty, `.` or `..`, `SKILL.md` among the files, or a path written twice. `read` is called only for a name `listed` answered for this caller and a path that is `SKILL.md` or one of its files: any other path answers `-32602` `Skill file not found` and calls nothing. A source that fails answers `-32603` `The skills could not be read.` to the request that asked it. `skill_name_allowed` and `skill_path_allowed` in the module are the two rules, and each other server writes them as `{service}McpSkillNameAllowed` and `{service}McpSkillPathAllowed`.

A host that loads skills reads them through `skills/list`, but a host asks that once, when it connects: Claude Code 2.1 asks it once per connection, whatever `ttlMs` answers. Measured in an interactive Claude Code 2.1.352 session: a sourced skill listed at connection shows in `/skills`, loads, and has its other file read through `resources/read`; a skill the source gained during the session never shows in `/skills`, and the model reached it by calling `mcp_list_skills`, then `mcp_read_skill`. A sourced service therefore also answers those two tools, which every host calls whenever the model does: `mcp_list_skills` answers the name and description of every skill the caller may use, and `mcp_read_skill` takes a `name` and a `path` (`SKILL.md` where none is given) and answers that file of a skill as a text block, or a resource block holding the blob. They list and read every skill of the server, the folder's, the operations' and the groups' included. A name the caller holds no skill by, and a path the skill does not list, answer the `failed-validation` fault for the field `name` or `path`. `tools/list` puts the two tools after the tools of the groups and ahead of the services', and both are refused as the name of an operation's tool.

The TypeScript, Dart and Kotlin servers answer the same bytes. TypeScript takes a `{Service}McpSkillSource<Ctx>` (`listed(ctx)` answers `{ ok: true, value: [{ name, description, files }] }` or `{ ok: false }`, `read(ctx, name, path)` answers `{ ok: true, value: { text } | { bytes, contentType } | null }` or `{ ok: false }`), handed in as `skills` on the host and as the argument ahead of `changes` of each factory. Dart takes a `{Service}McpSkillSource<Ctx>` whose `listed` answers `null` and whose methods throw where they cannot answer, with `McpSkillText` and `McpSkillBlob` as the files, named `skills` on the host and the factories. Kotlin takes a `{Service}McpSkillSource` for each caller, with no context, through `{Service}McpHost(writer, inFlight, [groups,] skills, changes)`, `{Service}McpAdmitted.Caller(handlers, [groups,] skills)` and the stdio dispatcher's `{Service}McpCaller`. An endpoint that holds a sourced service is built from a sourced module: `MCP_NAMES` holds `("skill-source", <service>)`, and an endpoint of a module that declares no source refuses it.

No entry is listed with `"resources": "dynamic"`: the skills extension lets a host decline such an entry, and Claude Code does. The macro refuses, naming the operation: `files` on an operation that is no skill, a path in `files` that is empty, starts with `/`, holds `\` or has a segment that is empty, `.` or `..`, `SKILL.md` in `files`, a path written twice, a skill name outside the Agent Skills rules (1 to 64 characters of `a-z`, `0-9` and `-`, with no `-` at either end and no two together), a rustdoc over 1024 characters, a name the folder also holds or another operation writes, arguments other than one `String`, a success other than `String` or `(Vec<u8>, String)`, a one-way operation, a header binding, and `scopes` (a skill is listed and read for every caller). `mcp(skills = "...")` on a service that does not ask for `mcp`, and a folder that cannot be read, holds no skill, holds a skill without a `SKILL.md` or whose frontmatter is not flat scalars, are refused as well. The TypeScript, Dart and Kotlin servers embed the entries and the files through their accessors, which read `mcp_skills()` and `mcp_skill_files()` when they run in your program.
