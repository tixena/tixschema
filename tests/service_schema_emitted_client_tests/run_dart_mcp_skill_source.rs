//! The emitted Dart `mcp` servers of `TorqueService` and `BayService` run by the Dart VM, each
//! handed the skill source every server is handed: they answer the bytes the Rust dispatchers answer
//! to every row, for every account, and the text passes the analyzer.

#![cfg(feature = "dart")]

use super::mcp_library_rows::assert_answers;
use super::mcp_library_service::{book_error_dart, book_info_dart, book_request_dart};
use super::mcp_source_rows::{
    ACCOUNTS, BAY_ANSWERS, TORQUE_ANSWERS, assert_http, bay_http, http_requests, rows, torque_http,
};
use super::run_dart_validate::analyzed;
use super::runtime::ran;
use super::{BayServiceSchema, TorqueServiceSchema};
use crate::mcp_streams::dart_respond;
use serde_json::{Value, json};

const RUNTIME_VAR: &str = "TIXSCHEMA_DART";

const DRIVER: &str = r"
const torque = 'How to check the torque of a wheel nut. Use it before a car leaves the lift.';

List<(String, String, List<String>)>? listedFor(String account) {
  if (account == 'ana' || account == 'unreadable') {
    return [
      ('torque-check', torque, ['references/values.md', 'chart.png']),
      ('Bad_Name', 'Breaks the rule of a name.', <String>[]),
      ('mcp-tool-groups', 'Takes the name of the skill of the groups.', <String>[]),
      ('escapes', 'Names a file outside its root.', ['../torque-check/SKILL.md']),
      ('alignment', 'How to align the wheels.', <String>[]),
    ];
  }
  if (account == 'bob') return [];
  return null;
}

(String?, List<int>?, String?) readFor(String account, String name, String path) {
  if (account == 'unreadable') throw StateError('the shelf is unreadable');
  if (name == 'torque-check' && path == 'SKILL.md') {
    return ('# Torque check\n\n1. Set the wrench to the value in references/values.md.\n2. Tighten in a star pattern.\n', null, null);
  }
  if (name == 'torque-check' && path == 'references/values.md') return ('110 Nm\n', null, null);
  if (name == 'torque-check' && path == 'chart.png') return (null, [137, 80, 78, 71], 'image/png');
  if (name == 'alignment' && path == 'SKILL.md') return ('# Alignment\n\nSet the toe to zero.\n', null, null);
  return (null, null, null);
}

class TorqueShelf implements TorqueServiceMcpSkillSource<String> {
  @override
  Future<List<TorqueServiceMcpSourcedSkill>?> listed(String ctx) async => listedFor(ctx)
      ?.map((held) => TorqueServiceMcpSourcedSkill(name: held.$1, description: held.$2, files: held.$3))
      .toList();

  @override
  Future<TorqueServiceMcpSkillFile?> read(String ctx, String name, String path) async {
    final (text, bytes, contentType) = readFor(ctx, name, path);
    if (text != null) return TorqueServiceMcpSkillText(text);
    if (bytes != null && contentType != null) return TorqueServiceMcpSkillBlob(bytes, contentType);
    return null;
  }
}

class BayShelf implements BayServiceMcpSkillSource<String> {
  @override
  Future<List<BayServiceMcpSourcedSkill>?> listed(String ctx) async => listedFor(ctx)
      ?.map((held) => BayServiceMcpSourcedSkill(name: held.$1, description: held.$2, files: held.$3))
      .toList();

  @override
  Future<BayServiceMcpSkillFile?> read(String ctx, String name, String path) async {
    final (text, bytes, contentType) = readFor(ctx, name, path);
    if (text != null) return BayServiceMcpSkillText(text);
    if (bytes != null && contentType != null) return BayServiceMcpSkillBlob(bytes, contentType);
    return null;
  }
}

class NoGroups implements BayServiceMcpGroupState<String> {
  @override
  Future<List<String>?> enabled(String ctx) async => [];

  @override
  Future<void> seen(String ctx) async {}

  @override
  Future<bool> set(String ctx, String group, bool on) async => false;
}

Future<BookInfo> manual(String ctx, BookRequest req) async {
  if (req.book_id == 'manual-1') return BookInfoDraft(pages: 9).validate();
  throw const BookErrorNotFound();
}

void main() async {
  final input = jsonDecode(INPUT) as Map<String, dynamic>;
  final torqueServer = createTorqueServiceMcpDispatcher<String>(TorqueServiceHandlers<String>(getManual: manual));
  final bayServer = createBayServiceMcpDispatcher<String>(BayServiceHandlers<String>(getLift: manual));
  final requests = [for (final text in input['requests'] as List<dynamic>) text as String];
  final torqueAnswers = <List<String?>>[];
  final bayAnswers = <List<String?>>[];
  for (final account in input['accounts'] as List<dynamic>) {
    final named = account as String;
    torqueAnswers.add([
      for (final text in requests)
        await torqueServer(text, (call) => named, (message) async {}, TorqueServiceMcpInFlight(), skills: TorqueShelf()),
    ]);
    bayAnswers.add([
      for (final text in requests)
        await bayServer(text, (call) => named, (message) async {}, BayServiceMcpInFlight(),
            groups: NoGroups(), skills: BayShelf()),
    ]);
  }
  Future<List<Object>> posted(Future<BayServiceMcpHttpResponse?> Function(BayServiceMcpHttpRequest, BayServiceMcpHttpStream)? bay,
      Future<TorqueServiceMcpHttpResponse?> Function(TorqueServiceMcpHttpRequest, TorqueServiceMcpHttpStream)? torque) async {
    final answered = <Object>[];
    for (final held in input['http'] as List<dynamic>) {
      final pair = held as List<dynamic>;
      final headers = [for (final header in pair[0] as List<dynamic>) ((header as List<dynamic>)[0] as String, header[1] as String)];
      final body = utf8.encode(pair[1] as String);
      if (torque != null) {
        final response = await respondTorqueService(torque, TorqueServiceMcpHttpRequest(method: 'POST', path: '/mcp', headers: headers, body: body));
        answered.add([response.status, utf8.decode(response.body)]);
      } else if (bay != null) {
        final response = await respondBayService(bay, BayServiceMcpHttpRequest(method: 'POST', path: '/mcp', headers: headers, body: body));
        answered.add([response.status, utf8.decode(response.body)]);
      }
    }
    return answered;
  }

  final torqueHttp = createTorqueServiceMcpHttpDispatcher<String>(
    TorqueServiceHandlers<String>(getManual: manual),
    const TorqueServiceMcpHttpSettings(allowedOrigins: []),
    (request, call) async => (ctx: 'ana', denied: null, scopes: null, serverName: null),
    skills: TorqueShelf(),
  );
  final bayHttp = createBayServiceMcpHttpDispatcher<String>(
    BayServiceHandlers<String>(getLift: manual),
    const BayServiceMcpHttpSettings(allowedOrigins: []),
    (request, call) async => (ctx: 'ana', denied: null, scopes: null, serverName: null),
    groups: NoGroups(),
    skills: BayShelf(),
  );
  print(jsonEncode({
    'torque': torqueAnswers,
    'bay': bayAnswers,
    'torqueHttp': await posted(null, torqueHttp),
    'bayHttp': await posted(bayHttp, null),
  }));
}
";

fn module() -> String {
    let requests: Vec<String> = rows().into_iter().map(|row| row.text).collect();
    let input = json!({ "accounts": ACCOUNTS, "requests": requests, "http": http_requests() });
    let literal = Value::String(input.to_string());
    let dollar_safe = literal.to_string().replace('$', "\\$");
    [
        "import 'dart:async';".to_owned(),
        "import 'dart:convert';".to_owned(),
        book_request_dart::dart_definition(),
        book_info_dart::dart_definition(),
        book_error_dart::dart_definition(),
        TorqueServiceSchema::dart_definition(),
        TorqueServiceSchema::dart_ws_client(),
        TorqueServiceSchema::dart_mcp_service(),
        BayServiceSchema::dart_definition(),
        BayServiceSchema::dart_ws_client(),
        BayServiceSchema::dart_mcp_service(),
        dart_respond("TorqueService"),
        dart_respond("BayService"),
        format!("const INPUT = {dollar_safe};"),
        DRIVER.to_owned(),
    ]
    .join("\n\n")
}

fn texts(report: &Value) -> Vec<Option<String>> {
    report
        .as_array()
        .unwrap()
        .iter()
        .map(|answered| answered.as_str().map(str::to_owned))
        .collect()
}

#[test]
fn the_dart_servers_answer_the_bytes_the_rust_dispatchers_answer_for_every_account() {
    let Some(wrote) = ran(
        "dart",
        RUNTIME_VAR,
        "dart",
        "mcp-skill-source.dart",
        &module(),
    ) else {
        return;
    };
    let report: Value = serde_json::from_str(wrote.trim()).unwrap();
    let rows = rows();
    for (at, account) in ACCOUNTS.iter().enumerate() {
        assert_answers(
            account,
            TORQUE_ANSWERS[at],
            &texts(&report["torque"][at]),
            &rows,
        );
        assert_answers(account, BAY_ANSWERS[at], &texts(&report["bay"][at]), &rows);
    }
    assert_http("torque", torque_http, &posted(&report["torqueHttp"]));
    assert_http("bay", bay_http, &posted(&report["bayHttp"]));
}

/// Each HTTP answer of a report, a status and a body.
fn posted(report: &Value) -> Vec<(u16, String)> {
    report
        .as_array()
        .unwrap()
        .iter()
        .map(|held| {
            (
                u16::try_from(held[0].as_u64().unwrap()).unwrap(),
                held[1].as_str().unwrap().to_owned(),
            )
        })
        .collect()
}

#[test]
fn the_skill_source_text_passes_the_dart_analyzer() {
    analyzed("mcp-skill-source-analyze", &module());
}
