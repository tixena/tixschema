//! The emitted Dart `mcp` server run by the Dart VM over groups of tools: it answers the bytes the
//! Rust dispatchers answer to every row of `mcp_group_rows`, with a state manager that writes down
//! every call, and its memory state manager keeps the groups as the cases say, reading a clock the
//! script moves.

#![cfg(feature = "dart")]

use super::mcp_group_rows::{assert_matches, input};
use super::mcp_library_service::{book_error_dart, book_info_dart, book_request_dart};
use super::run_dart_validate::{analyzed, dart};
use super::runtime::ran;
use super::{AtlasServiceSchema, ChartServiceSchema, VaultServiceSchema};
use crate::mcp_streams::dart_respond;
use serde_json::Value;

const RUNTIME_VAR: &str = "TIXSCHEMA_DART";

const HEAD: &str = "
Future<BookInfo> book(Object? ctx, BookRequest req) async {
  if (req.book_id == 'book-1') return BookInfoDraft(pages: 7).validate();
  throw const BookErrorNotFound();
}

final atlas = AtlasServiceHandlers<Object?>(findMap: book, getEdition: book);
final chart = ChartServiceHandlers<Object?>(findChart: book, listCharts: book, openArchive: book);
final vault = VaultServiceHandlers<Object?>(findVault: book, openVault: book);
final atlasRoute = createAtlasServiceMcpRoute<Object?>(atlas);
final chartRoute = createChartServiceMcpRoute<Object?>(chart);

const workspace = AtlasServiceMcpEndpoint(
  {...atlasServiceMcpNames, ...chartServiceMcpNames},
  [atlasServiceMcpCatalog, chartServiceMcpCatalog],
);

Future<AtlasServiceMcpAnswer?> route(Object? ctx, int part, String method, Map<String, dynamic> params) async =>
    part == 0 ? atlasRoute(ctx, method, params) : part == 1 ? chartRoute(ctx, method, params) : null;

class Recording implements AtlasServiceMcpGroupState<Object?> {
  Recording(this.failsEnabled, this.failsSet, List<String> started) : on = [...started];
  final bool failsEnabled;
  final bool failsSet;
  final List<String> on;
  final List<String> calls = <String>[];

  @override
  Future<List<String>?> enabled(Object? ctx) async {
    calls.add('enabled');
    return failsEnabled ? null : [...on];
  }

  @override
  Future<void> seen(Object? ctx) async {
    calls.add('seen');
  }

  @override
  Future<bool> set(Object? ctx, String group, bool flag) async {
    calls.add('set $group $flag');
    if (failsSet) return false;
    on.removeWhere((name) => name == group);
    if (flag) on.add(group);
    return true;
  }
}

class Throwing implements AtlasServiceMcpGroupState<Object?> {
  @override
  Future<List<String>?> enabled(Object? ctx) async => throw StateError('gone');

  @override
  Future<void> seen(Object? ctx) async => throw StateError('gone');

  @override
  Future<bool> set(Object? ctx, String group, bool flag) async => throw StateError('gone');
}
";

const DRIVER: &str = "
AtlasServiceMcpChanges atlasChangesOf(List<dynamic> script, [Future<void> Function(String)? ask]) {
  final queue = List<Map<String, dynamic>>.of([for (final spec in script) spec as Map<String, dynamic>]);
  return () async {
    while (queue.isNotEmpty) {
      final spec = queue.removeAt(0);
      switch (spec['kind']) {
        case 'after':
          return null;
        case 'ask':
          await ask!(spec['request'] as String);
        case 'toolsListChanged':
          return const AtlasServiceMcpToolsListChanged();
        case 'resourcesListChanged':
          return const AtlasServiceMcpResourcesListChanged();
        default:
          return const AtlasServiceMcpKeepAlive();
      }
    }
    return null;
  };
}

VaultServiceMcpChanges vaultChangesOf(List<dynamic> script) {
  final queue = <VaultServiceMcpChange>[
    for (final spec in script)
      switch ((spec as Map<String, dynamic>)['kind']) {
        'toolsListChanged' => const VaultServiceMcpToolsListChanged(),
        'resourcesListChanged' => const VaultServiceMcpResourcesListChanged(),
        _ => const VaultServiceMcpKeepAlive(),
      },
  ];
  return () async => queue.isEmpty ? null : queue.removeAt(0);
}

({List<String> written, Future<void> Function(String) write}) lines(bool gone) {
  final written = <String>[];
  return (
    written: written,
    write: (message) async {
      if (gone) throw StateError('gone');
      written.add(message);
    },
  );
}

Map<String, dynamic> httpReport(int status, List<(String, String)> headers, List<int> body) => {
      'status': status,
      'headers': [for (final (name, value) in headers) [name, value]],
      'body': utf8.decode(body),
    };

List<(String, String)> headersOf(Map<String, dynamic> step) =>
    [for (final pair in step['headers'] as List<dynamic>) ((pair as List<dynamic>)[0] as String, pair[1] as String)];

Future<Map<String, dynamic>> stdio(Map<String, dynamic> step, Recording state) async {
  final out = lines(step['gone'] as bool);
  final script = step['script'] as List<dynamic>?;
  final text = step['request'] as String;
  final asked = <String?>[];
  final flight = AtlasServiceMcpInFlight();
  final atlasDispatcher = createAtlasServiceMcpDispatcher<Object?>(atlas);
  Future<void> ask(String request) async {
    asked.add(await atlasDispatcher(request, (call) => null, out.write, flight, groups: state));
  }
  final String? reply;
  switch (step['at']) {
    case 'atlas':
      reply = await atlasDispatcher(
        text,
        (call) => null,
        out.write,
        flight,
        groups: state,
        changes: script == null ? null : atlasChangesOf(script, ask),
      );
    case 'vault':
      reply = await createVaultServiceMcpDispatcher<Object?>(vault)(
        text,
        (call) => null,
        out.write,
        VaultServiceMcpInFlight(),
        script == null ? null : vaultChangesOf(script),
      );
    default:
      reply = await atlasServiceMcpServe<Object?>(
        text,
        'Workspace',
        null,
        workspace,
        (call) => null,
        AtlasServiceMcpHost<Object?>(
          writer: out.write,
          inFlight: AtlasServiceMcpInFlight(),
          groups: state,
          changes: script == null ? null : atlasChangesOf(script),
        ),
        route,
      );
  }
  for (final spec in script ?? <dynamic>[]) {
    if ((spec as Map<String, dynamic>)['kind'] == 'after') await ask(spec['request'] as String);
  }
  return {'reply': reply, 'written': out.written, if (asked.isNotEmpty) 'asked': asked};
}

Future<Map<String, dynamic>> http(Map<String, dynamic> step, Recording state) async {
  final script = step['script'] as List<dynamic>?;
  final scopes = step['scopes'] == null ? null : [for (final one in step['scopes'] as List<dynamic>) one as String];
  final named = step['named'] as String?;
  final body = utf8.encode(step['request'] as String);
  final method = step['method'] as String;
  final path = step['path'] as String;
  final headers = headersOf(step);
  Future<({Object? ctx, AtlasServiceMcpDenied? denied, List<String>? scopes, String? serverName})> admit(
    AtlasServiceMcpHttpRequest request,
    AtlasServiceMcpCall call,
  ) async =>
      (ctx: null, denied: null, scopes: scopes, serverName: named);
  if (step['at'] == 'vault') {
    Future<({Object? ctx, VaultServiceMcpDenied? denied, List<String>? scopes, String? serverName})> admitVault(
      VaultServiceMcpHttpRequest request,
      VaultServiceMcpCall call,
    ) async =>
        (ctx: null, denied: null, scopes: scopes, serverName: named);
    final over = createVaultServiceMcpHttpDispatcher<Object?>(
      vault,
      const VaultServiceMcpHttpSettings(allowedOrigins: []),
      admitVault,
      script == null ? null : vaultChangesOf(script),
    );
    final response = await respondVaultService(
      over,
      VaultServiceMcpHttpRequest(method: method, path: path, headers: headers, body: body),
    );
    return httpReport(response.status, response.headers, response.body);
  }
  const settings = AtlasServiceMcpHttpSettings(allowedOrigins: []);
  final changes = script == null ? null : atlasChangesOf(script);
  final Future<AtlasServiceMcpHttpResponse?> Function(AtlasServiceMcpHttpRequest, AtlasServiceMcpHttpStream) over =
      step['at'] == 'atlas'
      ? createAtlasServiceMcpHttpDispatcher<Object?>(atlas, settings, admit, groups: state, changes: changes)
      : (AtlasServiceMcpHttpRequest request, AtlasServiceMcpHttpStream stream) => atlasServiceMcpServeHttp<Object?>(
            request,
            settings,
            stream,
            'Workspace',
            null,
            workspace,
            admit,
            route,
            groups: state,
            changes: changes,
          );
  final response = await respondAtlasService(
    over,
    AtlasServiceMcpHttpRequest(method: method, path: path, headers: headers, body: body),
  );
  return httpReport(response.status, response.headers, response.body);
}

Future<Map<String, dynamic>> row(Map<String, dynamic> held) async {
  final kept = Recording(held['failsEnabled'] as bool, held['failsSet'] as bool, [
    for (final group in held['on'] as List<dynamic>) group as String,
  ]);
  final steps = <Map<String, dynamic>>[];
  for (final one in held['steps'] as List<dynamic>) {
    final step = one as Map<String, dynamic>;
    steps.add(step['via'] == 'http' ? await http(step, kept) : await stdio(step, kept));
  }
  return {'calls': kept.calls, 'on': [...kept.on], 'steps': steps};
}

class Pending {
  bool settled = false;
  AtlasServiceMcpChange? change;
}

Future<List<Object?>> memory(Map<String, dynamic> held) async {
  var now = 0;
  final state = AtlasServiceMcpMemoryGroupState<String, String>(held['expiryMinutes'] as int, (ctx) => ctx, clock: () => now);
  final sources = <String, AtlasServiceMcpChanges>{};
  final waiting = <String, Pending>{};
  final answers = <Object?>[];
  for (final one in held['steps'] as List<dynamic>) {
    final step = one as Map<String, dynamic>;
    final who = step['who'] as String?;
    switch (step['op']) {
      case 'set':
        await state.set(who!, step['group'] as String, step['on'] as bool);
      case 'seen':
        await state.seen(who!);
      case 'enabled':
        answers.add(await state.enabled(who!));
      case 'forward':
        now += (step['minutes'] as int) * 60000;
      case 'open':
        sources[step['source'] as String] = state.changes(who!);
      default:
        final name = step['source'] as String;
        var call = waiting[name];
        if (call == null) {
          final created = Pending();
          call = created;
          sources[name]!().then((change) {
            created.settled = true;
            created.change = change;
          });
          waiting[name] = created;
        }
        for (var turn = 0; turn < 20; turn += 1) {
          await Future<void>.value();
        }
        if (call.settled) {
          waiting.remove(name);
          answers.add(call.change is AtlasServiceMcpToolsListChanged ? 'change' : 'ended');
        } else {
          answers.add('pending');
        }
    }
  }
  return answers;
}

void main() async {
  final input = jsonDecode(INPUT) as Map<String, dynamic>;
  final rows = <Map<String, dynamic>>[];
  for (final held in input['rows'] as List<dynamic>) {
    rows.add(await row(held as Map<String, dynamic>));
  }
  final cases = <List<Object?>>[];
  for (final held in input['memory'] as List<dynamic>) {
    cases.add(await memory(held as Map<String, dynamic>));
  }
  print(jsonEncode({'memory': cases, 'rows': rows}));
}
";

const ENDPOINT_DRIVER: &str = "
Future<String?> refused(AtlasServiceMcpEndpoint endpoint) async {
  try {
    await atlasServiceMcpServe<Object?>(
      '{}',
      'Workspace',
      null,
      endpoint,
      (call) => null,
      AtlasServiceMcpHost<Object?>(writer: (message) async {}, inFlight: AtlasServiceMcpInFlight(), groups: Recording(false, false, [])),
      route,
    );
    return null;
  } on StateError catch (error) {
    return error.message;
  }
}

AtlasServiceMcpEndpoint endpointOf(List<(String, String?)> groups) => AtlasServiceMcpEndpoint(
      {...atlasServiceMcpNames, ...chartServiceMcpNames},
      [
        atlasServiceMcpCatalog,
        (
          tools: chartServiceMcpCatalog.tools,
          resources: chartServiceMcpCatalog.resources,
          resourceTemplates: chartServiceMcpCatalog.resourceTemplates,
          prompts: chartServiceMcpCatalog.prompts,
          skills: chartServiceMcpCatalog.skills,
          capabilities: chartServiceMcpCatalog.capabilities,
          groups: groups,
          toolGroups: chartServiceMcpCatalog.toolGroups,
          toolScopes: chartServiceMcpCatalog.toolScopes,
        ),
      ],
    );

Future<String?> listed(AtlasServiceMcpGroupState<Object?> state) => atlasServiceMcpServe<Object?>(
      jsonEncode({
        'jsonrpc': '2.0',
        'id': 1,
        'method': 'tools/list',
        'params': {
          '_meta': {
            'io.modelcontextprotocol/protocolVersion': '2026-07-28',
            'io.modelcontextprotocol/clientCapabilities': {},
          },
        },
      }),
      'Workspace',
      null,
      workspace,
      (call) => null,
      AtlasServiceMcpHost<Object?>(writer: (message) async {}, inFlight: AtlasServiceMcpInFlight(), groups: state),
      route,
    );

void main() async {
  const vaultWorkspace = VaultServiceMcpEndpoint(
    {...vaultServiceMcpNames, ...atlasServiceMcpNames},
    [vaultServiceMcpCatalog, atlasServiceMcpCatalog],
  );
  String? vaultRefusal;
  try {
    await vaultServiceMcpServe<Object?>(
      '{}',
      'Workspace',
      null,
      vaultWorkspace,
      (call) => null,
      VaultServiceMcpHost(writer: (message) async {}, inFlight: VaultServiceMcpInFlight()),
      (ctx, part, method, params) async => null,
    );
  } on StateError catch (error) {
    vaultRefusal = error.message;
  }
  print(jsonEncode({
    'joined': await refused(workspace),
    'sameText': await refused(endpointOf([('maps', 'Finds a map by its identifier.'), ('archive', 'Reads the archive.')])),
    'describedByNone': await refused(AtlasServiceMcpEndpoint({...chartServiceMcpNames}, [chartServiceMcpCatalog])),
    'twoDescriptions': await refused(endpointOf([('maps', 'Finds a chart by its identifier.'), ('archive', 'Reads the archive.')])),
    'ungroupedWithGroups': vaultRefusal,
    'rejected': await listed(Throwing()),
    'unread': await listed(Recording(true, false, [])),
  }));
}
";

fn definitions() -> Vec<String> {
    vec![
        "import 'dart:async';".to_owned(),
        "import 'dart:convert';".to_owned(),
        book_request_dart::dart_definition(),
        book_info_dart::dart_definition(),
        book_error_dart::dart_definition(),
        AtlasServiceSchema::dart_definition(),
        AtlasServiceSchema::dart_ws_client(),
        AtlasServiceSchema::dart_mcp_service(),
        ChartServiceSchema::dart_definition(),
        ChartServiceSchema::dart_ws_client(),
        ChartServiceSchema::dart_mcp_service(),
        VaultServiceSchema::dart_definition(),
        VaultServiceSchema::dart_ws_client(),
        VaultServiceSchema::dart_mcp_service(),
        dart_respond("AtlasService"),
        dart_respond("VaultService"),
        HEAD.to_owned(),
    ]
}

fn module(driver: &str) -> String {
    let literal = Value::String(input().to_string());
    let dollar_safe = literal.to_string().replace('$', "\\$");
    let mut written = definitions();
    written.push(format!("const INPUT = {dollar_safe};"));
    written.push(driver.to_owned());
    written.join("\n\n")
}

fn driven() -> Option<Value> {
    let wrote = ran(
        "dart",
        RUNTIME_VAR,
        "dart",
        "mcp-groups.dart",
        &module(DRIVER),
    )?;
    Some(serde_json::from_str(wrote.trim()).unwrap())
}

#[test]
fn the_dart_server_answers_what_the_rust_dispatchers_do_for_every_row_of_the_groups() {
    let Some(report) = driven() else {
        return;
    };
    assert_matches(&report);
}

#[test]
fn the_group_text_passes_the_dart_analyzer() {
    analyzed("mcp-groups-analyze", &module(DRIVER));
}

#[test]
fn a_server_of_a_service_with_groups_started_with_no_state_manager_does_not_analyze() {
    let callers = [
        "final host = AtlasServiceMcpHost<Object?>(writer: (message) async {}, inFlight: AtlasServiceMcpInFlight());",
        "final dispatch = createAtlasServiceMcpDispatcher<Object?>(atlas)('{}', (call) => null, (message) async {}, AtlasServiceMcpInFlight());",
        "final over = createAtlasServiceMcpHttpDispatcher<Object?>(atlas, const AtlasServiceMcpHttpSettings(allowedOrigins: []), (request, call) async => (ctx: null, denied: null, scopes: null, serverName: null));",
        "final served = atlasServiceMcpServeHttp<Object?>(AtlasServiceMcpHttpRequest(method: 'POST', path: '/mcp', headers: [], body: []), const AtlasServiceMcpHttpSettings(allowedOrigins: []), AtlasServiceMcpHttpStream_(), 'Workspace', null, workspace, (request, call) async => (ctx: null, denied: null, scopes: null, serverName: null), route);",
    ];
    for caller in callers {
        let mut written = definitions();
        written.push(format!(
            "class AtlasServiceMcpHttpStream_ implements AtlasServiceMcpHttpStream {{\n  @override\n  Future<void> begin(int status, List<(String, String)> headers) async {{}}\n\n  @override\n  Future<void> write(String event) async {{}}\n}}\n\nvoid main() {{\n  {caller}\n}}"
        ));
        let Some((clean, said)) = dart("mcp-groups-missing", &["analyze"], &written.join("\n\n"))
        else {
            return;
        };
        assert!(!clean, "a server with no state manager analyzed:\n{caller}");
        assert!(
            said.contains("groups") && said.contains("module.dart"),
            "{said}"
        );
    }
}

#[test]
fn the_dart_endpoint_joins_the_groups_of_its_services_and_refuses_what_it_cannot_answer_for() {
    let Some(wrote) = ran(
        "dart",
        RUNTIME_VAR,
        "dart",
        "mcp-groups-endpoint.dart",
        &module(ENDPOINT_DRIVER),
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
        report["ungroupedWithGroups"],
        "this endpoint serves no groups, and a service declares the group `maps`"
    );
    assert_eq!(report["rejected"], report["unread"], "{report:#}");
    assert!(
        report["unread"]
            .as_str()
            .unwrap()
            .contains("\"code\":-32603"),
        "{report:#}"
    );
}
