//! The emitted TypeScript `mcp` server run by node over groups of tools: it answers the bytes the
//! Rust dispatchers answer to every row of `mcp_group_rows`, with a state manager that writes down
//! every call, and its memory state manager keeps the groups as the cases say, reading a clock the
//! script moves.

use super::mcp_group_rows::{assert_matches, input};
use super::mcp_library_service::{BookError, BookInfo, BookRequest};
use super::runtime::{compiled_with_modules, node_modules, ran_with_modules, stand_down_modules};
use super::{AtlasServiceSchema, ChartServiceSchema, VaultServiceSchema};
use crate::mcp_streams::NODE_RESPOND;
use serde_json::Value;

/// Names the runtime to run, for a machine that has one somewhere other than `PATH`.
const RUNTIME_VAR: &str = "TIXSCHEMA_NODE";

/// Names the compiler the emitted text is type-checked with.
const COMPILER_VAR: &str = "TIXSCHEMA_TSC";

/// The one package the drivers import at runtime: `zod`, for the schemas the dispatcher judges by.
const REQUIRED_PACKAGES: &[&str] = &["zod"];

const DRIVER: &str = r#"
const nothing = {};
const found = (value) => ({ ok: true, value });
const book = async (ctx, req) => (req.book_id === "book-1" ? found({ pages: 7 }) : { ok: false, error: { errorCode: "not-found" } });
const atlas = { getEdition: book, findMap: book };
const chart = { findChart: book, listCharts: book, openArchive: book };
const vault = { findVault: book, openVault: book };
const settings = { allowedOrigins: [] };

const changesOf = (script, ask) => {
  const queue = [...script];
  return async () => {
    for (;;) {
      const next = queue.shift();
      if (next === undefined || next.kind === "after") return undefined;
      if (next.kind !== "ask") return next;
      await ask(next.request);
    }
  };
};

function lines(gone) {
  const written = [];
  return {
    written,
    write: async (message) => {
      if (gone) throw new Error("gone");
      written.push(message);
    },
  };
}

function stateOf(row) {
  const calls = [];
  let on = [...row.on];
  const state = {
    enabled: async () => {
      calls.push("enabled");
      return row.failsEnabled ? { ok: false } : { ok: true, value: [...on] };
    },
    seen: async () => { calls.push("seen"); },
    set: async (ctx, group, flag) => {
      calls.push(`set ${group} ${flag}`);
      if (row.failsSet) return { ok: false };
      on = on.filter((name) => name !== group);
      if (flag) on.push(group);
      return { ok: true };
    },
  };
  return { calls, groups: () => [...on], state };
}

const asRequest = (step) => ({ method: step.method, path: step.path, headers: step.headers, body: new TextEncoder().encode(step.request) });

const admission = (step) => async () => ({
  ctx: {},
  ...(step.scopes === null ? {} : { scopes: step.scopes }),
  ...(step.named === null ? {} : { serverName: step.named }),
});

const workspace = atlasServiceMcpEndpoint(atlasServiceMcpPart, chartServiceMcpPart);
const route = async (ctx, part, method, params) =>
  part === 0 ? atlasRoute(ctx, method, params) : part === 1 ? chartRoute(ctx, method, params) : undefined;
const atlasRoute = createAtlasServiceMcpRoute(atlas);
const chartRoute = createChartServiceMcpRoute(chart);

async function stdio(step, state) {
  const out = lines(step.gone);
  const asked = [];
  const flight = new AtlasServiceMcpInFlight();
  const atlasDispatcher = createAtlasServiceMcpDispatcher(atlas);
  const ask = async (text) => {
    asked.push((await atlasDispatcher(text, () => ({}), out.write, flight, state)) ?? null);
  };
  const changes = step.script === null ? undefined : changesOf(step.script, ask);
  let reply;
  if (step.at === "atlas") {
    reply = await atlasDispatcher(step.request, () => ({}), out.write, flight, state, changes);
  } else if (step.at === "vault") {
    reply = await createVaultServiceMcpDispatcher(vault)(step.request, () => ({}), out.write, new VaultServiceMcpInFlight(), changes);
  } else {
    reply = await atlasServiceMcpServe(step.request, "Workspace", undefined, workspace, () => ({}), { writer: out.write, inFlight: flight, groups: state }, route);
  }
  for (const spec of (step.script ?? []).filter((held) => held.kind === "after")) await ask(spec.request);
  return { reply: reply ?? null, written: out.written, ...(asked.length > 0 ? { asked } : {}) };
}

async function http(step, state) {
  const changes = step.script === null ? undefined : changesOf(step.script);
  const admit = admission(step);
  let over;
  if (step.at === "atlas") {
    over = createAtlasServiceMcpHttpDispatcher(atlas, settings, admit, state, changes);
  } else if (step.at === "vault") {
    over = createVaultServiceMcpHttpDispatcher(vault, settings, admit, changes);
  } else {
    over = (request, stream) => atlasServiceMcpServeHttp(request, settings, stream, "Workspace", undefined, workspace, admit, route, state);
  }
  const response = await respond(over, asRequest(step));
  return { status: response.status, headers: response.headers.map(([name, value]) => [name, value]), body: new TextDecoder().decode(response.body) };
}

async function row(held) {
  const kept = stateOf(held);
  const steps = [];
  for (const step of held.steps) {
    steps.push(step.via === "http" ? await http(step, kept.state) : await stdio(step, kept.state));
  }
  return { calls: kept.calls, on: kept.groups(), steps };
}

async function memory(held) {
  let now = 0;
  const state = createAtlasServiceMcpMemoryGroupState(held.expiryMinutes, (ctx) => ctx.who, () => now);
  const sources = new Map();
  const waiting = new Map();
  const answers = [];
  for (const step of held.steps) {
    const ctx = { who: step.who };
    if (step.op === "set") {
      await state.set(ctx, step.group, step.on);
    } else if (step.op === "seen") {
      await state.seen(ctx);
    } else if (step.op === "enabled") {
      const read = await state.enabled(ctx);
      answers.push(read.ok ? read.value : null);
    } else if (step.op === "forward") {
      now += step.minutes * 60000;
    } else if (step.op === "open") {
      sources.set(step.source, state.changes(ctx));
    } else {
      let call = waiting.get(step.source);
      if (call === undefined) {
        call = { settled: false, change: undefined };
        const held = call;
        sources.get(step.source)().then((change) => { held.settled = true; held.change = change; });
        waiting.set(step.source, call);
      }
      for (let turn = 0; turn < 20; turn += 1) await Promise.resolve();
      if (call.settled) {
        waiting.delete(step.source);
        answers.push(call.change !== undefined && call.change.kind === "toolsListChanged" ? "change" : "ended");
      } else {
        answers.push("pending");
      }
    }
  }
  return answers;
}

async function main() {
  const input = JSON.parse(INPUT);
  const rows = [];
  for (const held of input.rows) rows.push(await row(held));
  const cases = [];
  for (const held of input.memory) cases.push(await memory(held));
  console.log(JSON.stringify({ memory: cases, rows }));
  process.stdout.write("", () => process.exit(0));
}
main().catch((error) => { console.error(error); process.exit(1); });
"#;

const ENDPOINT_DRIVER: &str = r#"
const refused = (build) => {
  try {
    build();
    return null;
  } catch (error) {
    return error instanceof Error ? error.message : String(error);
  }
};
const other = { ...chartServiceMcpPart, groups: [["maps", "Finds a chart by its identifier."], ["archive", "Reads the archive."]] };
const same = { ...chartServiceMcpPart, groups: [["maps", "Finds a map by its identifier."], ["archive", "Reads the archive."]] };
console.log(JSON.stringify({
  joined: refused(() => atlasServiceMcpEndpoint(atlasServiceMcpPart, chartServiceMcpPart)),
  sameText: refused(() => atlasServiceMcpEndpoint(atlasServiceMcpPart, same)),
  describedByNone: refused(() => atlasServiceMcpEndpoint(chartServiceMcpPart)),
  twoDescriptions: refused(() => atlasServiceMcpEndpoint(atlasServiceMcpPart, other)),
  shared: refused(() => atlasServiceMcpEndpoint(atlasServiceMcpPart, atlasServiceMcpPart)),
  ungroupedHoldsNone: refused(() => vaultServiceMcpEndpoint(vaultServiceMcpPart)),
  ungroupedWithGroups: refused(() => vaultServiceMcpEndpoint(vaultServiceMcpPart, atlasServiceMcpPart)),
  groupedWithUngrouped: refused(() => atlasServiceMcpEndpoint(vaultServiceMcpPart, atlasServiceMcpPart)),
}));
process.stdout.write("", () => process.exit(0));
"#;

/// A caller that hands the state manager in the way a consumer does.
const USAGE_CALLER: &str = r#"import {
  atlasServiceMcpEndpoint,
  atlasServiceMcpPart,
  atlasServiceMcpServe,
  atlasServiceMcpServeHttp,
  chartServiceMcpPart,
  createAtlasServiceMcpDispatcher,
  createAtlasServiceMcpHttpDispatcher,
  createAtlasServiceMcpMemoryGroupState,
  createAtlasServiceMcpRoute,
  createVaultServiceMcpDispatcher,
  createVaultServiceMcpHttpDispatcher,
  type AtlasServiceImpl,
  type AtlasServiceMcpChange,
  type AtlasServiceMcpChanges,
  type AtlasServiceMcpGroupState,
  type AtlasServiceMcpInFlight,
  type AtlasServiceMcpWriter,
  type VaultServiceImpl,
} from "./bundle.js";

type RequestContext = { readonly userId: string };

declare const impl: AtlasServiceImpl<RequestContext>;
declare const vault: VaultServiceImpl<RequestContext>;
declare const inFlight: AtlasServiceMcpInFlight;
declare const writer: AtlasServiceMcpWriter;

const kept = new Set<string>();
export const own: AtlasServiceMcpGroupState<RequestContext> = {
  enabled: async () => ({ ok: true, value: [...kept] }),
  set: async (ctx, group, on) => {
    if (on) kept.add(group);
    else kept.delete(group);
    return { ok: ctx.userId !== "" };
  },
};
export const failing: AtlasServiceMcpGroupState<RequestContext> = {
  enabled: async () => ({ ok: false }),
  seen: async () => {},
  set: async () => ({ ok: false }),
};
const memory = createAtlasServiceMcpMemoryGroupState<RequestContext, string>(30, (ctx) => ctx.userId);
const moved = createAtlasServiceMcpMemoryGroupState<RequestContext, string>(30, (ctx) => ctx.userId, () => 0);
const change: AtlasServiceMcpChange = { kind: "toolsListChanged" };
export const changes: AtlasServiceMcpChanges = memory.changes({ userId: "ana" });
export const dispatcher: (
  text: string,
  ctx: () => RequestContext,
  writer: AtlasServiceMcpWriter,
  inFlight: AtlasServiceMcpInFlight,
  groups: AtlasServiceMcpGroupState<RequestContext>,
  changes?: AtlasServiceMcpChanges,
) => Promise<string | undefined> = createAtlasServiceMcpDispatcher(impl);
export const answered: Promise<string | undefined> = dispatcher("{}", () => ({ userId: "ana" }), writer, inFlight, memory, changes);
export const over: unknown = createAtlasServiceMcpHttpDispatcher(
  impl,
  { allowedOrigins: [] },
  async () => ({ ctx: { userId: "ana" }, scopes: ["maps:read"] }),
  moved,
  changes,
);
export const alone: unknown = createVaultServiceMcpDispatcher(vault);
export const alongside: unknown = createVaultServiceMcpHttpDispatcher(
  vault,
  { allowedOrigins: [] },
  async () => ({ ctx: { userId: "ana" }, scopes: [] }),
);
const endpoint = atlasServiceMcpEndpoint(atlasServiceMcpPart, chartServiceMcpPart);
export const served: Promise<string | undefined> = atlasServiceMcpServe(
  "{}",
  "Workspace",
  undefined,
  endpoint,
  () => ({ userId: "ana" }),
  { writer, inFlight, groups: failing },
  createAtlasRoute(),
);
export const servedOverHttp: unknown = atlasServiceMcpServeHttp;
export const kind: string = change.kind;

function createAtlasRoute(): (ctx: RequestContext, part: number, method: string, params: unknown) => Promise<{ result: unknown } | { error: unknown } | undefined> {
  const route = createAtlasServiceMcpRoute<RequestContext>(impl);
  return (ctx, part, method, params) => (part === 0 ? route(ctx, method, params) : Promise.resolve(undefined));
}
"#;

/// A caller that leaves out the state manager of a service that declares groups, which the
/// compiler refuses.
const UNGROUPED_CALLERS: [&str; 3] = [
    r#"import { createAtlasServiceMcpDispatcher, type AtlasServiceImpl, type AtlasServiceMcpInFlight, type AtlasServiceMcpWriter } from "./bundle.js";

declare const impl: AtlasServiceImpl<number>;
declare const inFlight: AtlasServiceMcpInFlight;
declare const writer: AtlasServiceMcpWriter;

export const answered: Promise<string | undefined> = createAtlasServiceMcpDispatcher(impl)("{}", () => 1, writer, inFlight);
"#,
    r#"import { createAtlasServiceMcpHttpDispatcher, type AtlasServiceImpl } from "./bundle.js";

declare const impl: AtlasServiceImpl<number>;

export const over: unknown = createAtlasServiceMcpHttpDispatcher(impl, { allowedOrigins: [] }, async () => ({ ctx: 1 }));
"#,
    r#"import { atlasServiceMcpEndpoint, atlasServiceMcpPart, atlasServiceMcpServe, type AtlasServiceMcpInFlight, type AtlasServiceMcpWriter } from "./bundle.js";

declare const inFlight: AtlasServiceMcpInFlight;
declare const writer: AtlasServiceMcpWriter;

export const served: Promise<string | undefined> = atlasServiceMcpServe(
  "{}",
  "Atlas",
  undefined,
  atlasServiceMcpEndpoint(atlasServiceMcpPart),
  () => 1,
  { writer, inFlight },
  async () => undefined,
);
"#,
];

fn bundle() -> String {
    [
        "import { z, type ZodType, type $brand } from \"zod\";".to_owned(),
        BookRequest::ts_definition(),
        BookRequest::zod_schema(),
        BookInfo::ts_definition(),
        BookInfo::zod_schema(),
        BookError::ts_definition(),
        BookError::zod_schema(),
        AtlasServiceSchema::ts_definition(),
        AtlasServiceSchema::ts_service(),
        AtlasServiceSchema::ts_mcp_service(),
        ChartServiceSchema::ts_definition(),
        ChartServiceSchema::ts_service(),
        ChartServiceSchema::ts_mcp_service(),
        VaultServiceSchema::ts_definition(),
        VaultServiceSchema::ts_service(),
        VaultServiceSchema::ts_mcp_service(),
    ]
    .join("\n\n")
}

/// The report of the one node run; `None` where no node toolchain was reachable.
fn driven() -> Option<Value> {
    let Some(modules) = node_modules(REQUIRED_PACKAGES) else {
        stand_down_modules(
            REQUIRED_PACKAGES,
            "the emitted TypeScript MCP server over groups of tools",
        );
        return None;
    };
    let literal = Value::String(input().to_string());
    let source = format!(
        "{}\n\n{}\nconst INPUT = {literal};\n{DRIVER}",
        bundle(),
        NODE_RESPOND
    );
    let wrote = ran_with_modules(
        "mcp-groups",
        RUNTIME_VAR,
        "node",
        "mcp-groups.mts",
        &source,
        &modules,
    )?;
    Some(serde_json::from_str(wrote.trim()).unwrap())
}

#[test]
fn the_typescript_server_answers_what_the_rust_dispatchers_do_for_every_row_of_the_groups() {
    let Some(report) = driven() else {
        return;
    };
    assert_matches(&report);
}

#[test]
fn the_group_text_type_checks_under_strict() {
    let Some(modules) = node_modules(REQUIRED_PACKAGES) else {
        stand_down_modules(
            REQUIRED_PACKAGES,
            "the type-check of the emitted MCP text over groups of tools",
        );
        return;
    };
    let text = bundle();
    let Some((succeeded, said)) = compiled_with_modules(
        "mcp-groups-types",
        COMPILER_VAR,
        &[("bundle.ts", &text), ("usage.ts", USAGE_CALLER)],
        &modules,
    ) else {
        return;
    };
    assert!(succeeded, "the emitted text does not type-check:\n{said}");
}

#[test]
fn a_server_of_a_service_with_groups_started_with_no_state_manager_does_not_type_check() {
    let Some(modules) = node_modules(REQUIRED_PACKAGES) else {
        stand_down_modules(
            REQUIRED_PACKAGES,
            "the type-check of a grouped server left without a state manager",
        );
        return;
    };
    let text = bundle();
    for caller in UNGROUPED_CALLERS {
        let Some((succeeded, said)) = compiled_with_modules(
            "mcp-groups-missing",
            COMPILER_VAR,
            &[("bundle.ts", &text), ("usage.ts", caller)],
            &modules,
        ) else {
            return;
        };
        assert!(
            !succeeded,
            "a server with no state manager compiled:\n{caller}"
        );
        assert!(said.contains("usage.ts"), "{said}");
    }
}

#[test]
fn the_endpoint_joins_the_groups_of_its_parts_and_refuses_what_it_cannot_answer_for() {
    let Some(modules) = node_modules(REQUIRED_PACKAGES) else {
        stand_down_modules(
            REQUIRED_PACKAGES,
            "the endpoint of services that declare groups of tools",
        );
        return;
    };
    let source = format!("{}\n{ENDPOINT_DRIVER}", bundle());
    let Some(wrote) = ran_with_modules(
        "mcp-groups-endpoint",
        RUNTIME_VAR,
        "node",
        "mcp-groups-endpoint.mts",
        &source,
        &modules,
    ) else {
        return;
    };
    let report: Value = serde_json::from_str(wrote.trim()).unwrap();
    assert_eq!(report["joined"], Value::Null, "{report:#}");
    assert_eq!(report["sameText"], Value::Null, "{report:#}");
    assert_eq!(
        report["describedByNone"],
        "no service describes the group `maps`"
    );
    assert_eq!(
        report["twoDescriptions"],
        "two services describe the group `maps` differently"
    );
    assert_eq!(
        report["shared"],
        "two services share the name `tool:find-map`"
    );
    assert_eq!(report["ungroupedHoldsNone"], Value::Null, "{report:#}");
    assert_eq!(
        report["ungroupedWithGroups"],
        "this endpoint serves no groups, and a service declares the group `maps`"
    );
    assert_eq!(report["groupedWithUngrouped"], Value::Null, "{report:#}");
}
