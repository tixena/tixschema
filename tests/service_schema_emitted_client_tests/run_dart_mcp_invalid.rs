//! The emitted Dart `mcp` server run by the Dart VM over messages that are no request: it answers
//! the bytes the Rust dispatcher answers, over stdio and over HTTP, save the text of the parser's
//! own message.

#![cfg(feature = "dart")]

use super::mcp_invalid_rows::{assert_matches, input, rust_report};
use super::mcp_library_service::{book_error_dart, book_info_dart, book_request_dart};
use super::runtime::ran;
use super::{DepotServiceSchema, LibraryServiceSchema};
use crate::mcp_streams::dart_respond;
use serde_json::Value;

const RUNTIME_VAR: &str = "TIXSCHEMA_DART";

const DRIVER: &str = "
final libraryHandlers = LibraryServiceHandlers<void>(
  getBook: (ctx, req) async => throw const BookErrorNotFound(),
  libraryGuide: (ctx, req) async => '# The library',
  bookCover: (ctx, bookId) async => throw const BookErrorNotFound(),
  listBooks: (ctx, cursor) async => throw const BookErrorNotFound(),
  suggestBooks: (ctx, req) async => throw const BookErrorNotFound(),
);

void main() async {
  final input = jsonDecode(INPUT) as Map<String, dynamic>;
  final dispatch = createLibraryServiceMcpDispatcher<void>(libraryHandlers);
  final over = createLibraryServiceMcpHttpDispatcher<void>(
    libraryHandlers,
    const LibraryServiceMcpHttpSettings(allowedOrigins: []),
    (request, call) async => (ctx: null, denied: null, scopes: null, serverName: null),
  );
  final rows = <Map<String, dynamic>>[];
  for (final held in input['rows'] as List<dynamic>) {
    final row = held as Map<String, dynamic>;
    final reply = await dispatch(row['text'] as String, (call) {}, (message) async {}, LibraryServiceMcpInFlight());
    final response = await respondLibraryService(
      over,
      LibraryServiceMcpHttpRequest(
        method: 'POST',
        path: '/mcp',
        headers: [for (final pair in row['headers'] as List<dynamic>) ((pair as List<dynamic>)[0] as String, pair[1] as String)],
        body: utf8.encode(row['text'] as String),
      ),
    );
    rows.add({'stdio': reply, 'http': {'body': utf8.decode(response.body), 'status': response.status}});
  }
  final held = await respondLibraryService(
    over,
    LibraryServiceMcpHttpRequest(
      method: 'POST',
      path: '/mcp',
      headers: [for (final pair in input['bytes']['headers'] as List<dynamic>) ((pair as List<dynamic>)[0] as String, pair[1] as String)],
      body: Uint8List.fromList((input['bytes']['body'] as List<dynamic>).cast<int>()),
    ),
  );
  print(jsonEncode({'rows': rows, 'bytes': {'body': utf8.decode(held.body), 'status': held.status}}));
}
";

fn module() -> String {
    let literal = Value::String(input().to_string());
    let dollar_safe = literal.to_string().replace('$', "\\$");
    [
        "import 'dart:async';".to_owned(),
        "import 'dart:convert';".to_owned(),
        "import 'dart:typed_data';".to_owned(),
        book_request_dart::dart_definition(),
        book_info_dart::dart_definition(),
        book_error_dart::dart_definition(),
        LibraryServiceSchema::dart_definition(),
        LibraryServiceSchema::dart_ws_client(),
        LibraryServiceSchema::dart_mcp_content(),
        LibraryServiceSchema::dart_mcp_service(),
        DepotServiceSchema::dart_definition(),
        DepotServiceSchema::dart_ws_client(),
        DepotServiceSchema::dart_mcp_content(),
        DepotServiceSchema::dart_mcp_service(),
        dart_respond("LibraryService"),
        format!("const INPUT = {dollar_safe};"),
        DRIVER.to_owned(),
    ]
    .join("\n\n")
}

#[test]
fn the_dart_server_refuses_a_message_that_is_no_request_as_the_rust_dispatcher_does() {
    let Some(wrote) = ran("dart", RUNTIME_VAR, "dart", "mcp-invalid.dart", &module()) else {
        return;
    };
    let report: Value = serde_json::from_str(wrote.trim()).unwrap();
    assert_matches(&report, &rust_report());
}
