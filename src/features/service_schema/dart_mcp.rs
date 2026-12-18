//! The Dart `mcp` server and client: a catalog and a route a service puts on an endpoint, the
//! function that answers one JSON-RPC message for the services of that endpoint, the HTTP rules
//! around it, and a client that calls each operation as a tool.
//!
//! Neither text names a tool list or whether a message sits under `value`: the accessors in
//! [`seam`] write those over the markers below when they run in the consuming program.

use super::dart_http_client::{dart_call, dart_parameter, fault_said};
use super::dart_ws_client::{
    dart_type_of, declared_error_decode_stmts, guarded_call, has_one_way, header_call_args,
    header_out_push_stmt, header_refused_fault, message_dart_typename, message_decode,
    message_encode, message_placing, read_text_call, read_text_fn, split_reply_record,
    success_decode_block,
};
use super::mcp_scopes::{ReadUri, ScopeTable};
use super::result::result_name;
use crate::features::dart::{dart_json_decode, dart_json_encode, quoted};
use crate::field_type::{EXPECTED_VALUE, NOT_A_DOCUMENT_KEY};
use crate::rename_rule::RenameRule;
use crate::service_schema::mcp_tools::{
    answers_key, has_tasks, is_content_list, is_content_pair, is_prompt_messages, read_apart,
};
use crate::service_schema::parse::{
    HttpShape, McpCompletesKind, McpResourceUri, OperationDef, OperationInputs, OperationOutcome,
    PathSegment, ServiceDef, is_unit_type, option_inner, wire_key, written,
};
use crate::service_schema::skills::written_frontmatter;
use crate::service_schema::support::{fault_fields_typescript_name, fault_issue_name};
use crate::service_schema::transport::mcp::groups::{
    DISABLE_GROUP_DESCRIPTION, ENABLE_GROUP_DESCRIPTION, LIST_GROUPS_DESCRIPTION,
    SKILL_DESCRIPTION, skill_head,
};
use crate::service_schema::transport::mcp::resources::Resourced;
use crate::service_schema::transport::mcp::skill_source::{
    LIST_SKILLS_DESCRIPTION, READ_SKILL_DESCRIPTION,
};
use core::fmt::Write as _;
use core::iter::once;
use proc_macro2::TokenStream;
use quote::{format_ident, quote};

/// The type an `mcp(content)` operation answers a list of, as the service module declares it in
/// Rust: one block of a tool's `content`, read and written as the specification writes it.
const CONTENT_TYPE: &str = "/// One block of a tool's `content`: what an `mcp(content)` operation answers a list of.
sealed class McpContent {
  const McpContent();

  /// Reads one block as the specification writes it.
  factory McpContent.fromJson(Object? json) {
    if (json is! Map<String, dynamic>) throw const FormatException('a block is not an object');
    String text(Map<String, dynamic> from, String key) {
      final held = from[key];
      if (held is! String) throw FormatException('a block holds no `$key`');
      return held;
    }

    switch (json['type']) {
      case 'text':
        return McpContentText(text(json, 'text'));
      case 'image':
        return McpContentImage(base64Decode(text(json, 'data')), text(json, 'mimeType'));
      case 'audio':
        return McpContentAudio(base64Decode(text(json, 'data')), text(json, 'mimeType'));
      case 'resource_link':
        return McpContentResourceLink(
          uri: text(json, 'uri'),
          name: text(json, 'name'),
          title: json['title'] as String?,
          description: json['description'] as String?,
          mimeType: json['mimeType'] as String?,
        );
      case 'resource':
        final resource = json['resource'];
        if (resource is! Map<String, dynamic>) throw const FormatException('a resource block holds no resource');
        final blob = resource['blob'];
        return McpContentResource(
          uri: text(resource, 'uri'),
          mimeType: resource['mimeType'] as String?,
          contents: blob is String ? McpResourceContentsBlob(base64Decode(blob)) : McpResourceContentsText(text(resource, 'text')),
        );
      default:
        throw const FormatException('a block of a type this client does not read');
    }
  }

  /// This block as the specification writes it.
  Map<String, dynamic> toJson();
}

/// Text.
final class McpContentText extends McpContent {
  const McpContentText(this.text);
  final String text;

  @override
  Map<String, dynamic> toJson() => <String, dynamic>{'text': text, 'type': 'text'};
}

/// An image: its bytes and its content type.
final class McpContentImage extends McpContent {
  const McpContentImage(this.data, this.mimeType);
  final Uint8List data;
  final String mimeType;

  @override
  Map<String, dynamic> toJson() =>
      <String, dynamic>{'data': base64Encode(data), 'mimeType': mimeType, 'type': 'image'};
}

/// Audio: its bytes and its content type.
final class McpContentAudio extends McpContent {
  const McpContentAudio(this.data, this.mimeType);
  final Uint8List data;
  final String mimeType;

  @override
  Map<String, dynamic> toJson() =>
      <String, dynamic>{'data': base64Encode(data), 'mimeType': mimeType, 'type': 'audio'};
}

/// A link to a resource the client can read.
final class McpContentResourceLink extends McpContent {
  const McpContentResourceLink({required this.uri, required this.name, this.title, this.description, this.mimeType});
  final String uri;
  final String name;
  final String? title;
  final String? description;
  final String? mimeType;

  @override
  Map<String, dynamic> toJson() => <String, dynamic>{
        'name': name,
        'type': 'resource_link',
        'uri': uri,
        if (title != null) 'title': title,
        if (description != null) 'description': description,
        if (mimeType != null) 'mimeType': mimeType,
      };
}

/// A resource carried in the result.
final class McpContentResource extends McpContent {
  const McpContentResource({required this.uri, this.mimeType, required this.contents});
  final String uri;
  final String? mimeType;
  final McpResourceContents contents;

  @override
  Map<String, dynamic> toJson() => <String, dynamic>{
        'resource': <String, dynamic>{
          'uri': uri,
          if (mimeType != null) 'mimeType': mimeType,
          ...switch (contents) {
            McpResourceContentsText(:final text) => <String, dynamic>{'text': text},
            McpResourceContentsBlob(:final bytes) => <String, dynamic>{'blob': base64Encode(bytes)},
          },
        },
        'type': 'resource',
      };
}

/// What an embedded resource holds.
sealed class McpResourceContents {
  const McpResourceContents();
}

/// Text.
final class McpResourceContentsText extends McpResourceContents {
  const McpResourceContentsText(this.text);
  final String text;
}

/// Bytes.
final class McpResourceContentsBlob extends McpResourceContents {
  const McpResourceContentsBlob(this.bytes);
  final Uint8List bytes;
}

/// Who a prompt's message is from.
enum McpRole { user, assistant }

/// One message of a prompt: who it is from, and the block it holds.
final class McpPromptMessage {
  const McpPromptMessage({required this.role, required this.content});

  /// Reads one message as the specification writes it.
  factory McpPromptMessage.fromJson(Object? json) {
    if (json is! Map<String, dynamic>) throw const FormatException('a message is not an object');
    final role = switch (json['role']) {
      'user' => McpRole.user,
      'assistant' => McpRole.assistant,
      _ => throw const FormatException('a message of a role this client does not read'),
    };
    return McpPromptMessage(role: role, content: McpContent.fromJson(json['content']));
  }

  final McpRole role;
  final McpContent content;

  /// This message as the specification writes it.
  Map<String, dynamic> toJson() => <String, dynamic>{'content': content.toJson(), 'role': role.name};
}";

/// The types an `mcp(task(...))` operation answers, as the service module declares them in Rust:
/// the handle of a task, and where a task stands.
const TASK_TYPE: &str = "/// The handle of a task: the id the application keeps it under, and when it started.
class McpTask {
  const McpTask({
    required this.taskId,
    required this.createdAt,
    required this.lastUpdatedAt,
    this.ttlMs,
    this.pollIntervalMs,
  });

  /// Reads a handle as the specification writes it.
  factory McpTask.fromJson(Object? json) {
    if (json is! Map<String, dynamic>) throw const FormatException('a task is not an object');
    String text(String key) {
      final held = json[key];
      if (held is! String) throw FormatException('a task holds no `$key`');
      return held;
    }

    return McpTask(
      taskId: text('taskId'),
      createdAt: text('createdAt'),
      lastUpdatedAt: text('lastUpdatedAt'),
      ttlMs: json['ttlMs'] as int?,
      pollIntervalMs: json['pollIntervalMs'] as int?,
    );
  }

  final String taskId;
  final String createdAt;
  final String lastUpdatedAt;
  final int? ttlMs;
  final int? pollIntervalMs;

  /// The handle as it travels, `working` being where every task starts.
  Map<String, dynamic> toJson() => <String, dynamic>{
        'taskId': taskId,
        'status': 'working',
        'createdAt': createdAt,
        'lastUpdatedAt': lastUpdatedAt,
        'ttlMs': ttlMs,
        if (pollIntervalMs != null) 'pollIntervalMs': pollIntervalMs,
      };
}

/// Why a task failed, as the specification writes an error.
class McpTaskError {
  const McpTaskError({required this.code, required this.message, this.data});

  /// Reads an error as the specification writes it.
  factory McpTaskError.fromJson(Object? json) {
    if (json is! Map<String, dynamic>) throw const FormatException('an error is not an object');
    final code = json['code'];
    final message = json['message'];
    if (code is! int || message is! String) throw const FormatException('an error holds no `code` or `message`');
    return McpTaskError(code: code, message: message, data: json['data']);
  }

  final int code;
  final String message;
  final Object? data;

  Map<String, dynamic> toJson() => <String, dynamic>{
        'code': code,
        'message': message,
        if (data != null) 'data': data,
      };
}

/// Where a task stands: what `tasks/get` and the operation named in `task(get = ...)` answer.
sealed class McpTaskState<T> {
  const McpTaskState(this.task);

  /// Reads where a task stands as the specification writes it; `readResult` reads the result of a
  /// completed task.
  factory McpTaskState.fromJson(Object? json, T Function(dynamic) readResult) {
    final task = McpTask.fromJson(json);
    final members = json as Map<String, dynamic>;
    switch (members['status']) {
      case 'working':
        return McpTaskWorking<T>(task);
      case 'input_required':
        final requests = members['inputRequests'];
        if (requests is! Map<String, dynamic>) throw const FormatException('a task holds no `inputRequests`');
        return McpTaskInputRequired<T>(task, requests);
      case 'completed':
        return McpTaskCompleted<T>(task, readResult(members['result']));
      case 'failed':
        return McpTaskFailed<T>(task, McpTaskError.fromJson(members['error']));
      case 'cancelled':
        return McpTaskCancelled<T>(task);
      default:
        throw FormatException('a task of a status this client does not read: ${members['status']}');
    }
  }

  final McpTask task;

  /// The state as it travels; `encodeResult` writes the result of a completed task.
  Map<String, dynamic> toJson(Object? Function(T) encodeResult);
}

/// The work goes on.
class McpTaskWorking<T> extends McpTaskState<T> {
  const McpTaskWorking(super.task);

  @override
  Map<String, dynamic> toJson(Object? Function(T) encodeResult) =>
      <String, dynamic>{...this.task.toJson(), 'status': 'working'};
}

/// The work waits for the user: each request is an `elicitation/create` request.
class McpTaskInputRequired<T> extends McpTaskState<T> {
  const McpTaskInputRequired(super.task, this.inputRequests);
  final Map<String, dynamic> inputRequests;

  @override
  Map<String, dynamic> toJson(Object? Function(T) encodeResult) =>
      <String, dynamic>{...this.task.toJson(), 'status': 'input_required', 'inputRequests': inputRequests};
}

/// The work ended: `result` is what the starting tool would have answered.
class McpTaskCompleted<T> extends McpTaskState<T> {
  const McpTaskCompleted(super.task, this.result);
  final T result;

  @override
  Map<String, dynamic> toJson(Object? Function(T) encodeResult) =>
      <String, dynamic>{...this.task.toJson(), 'status': 'completed', 'result': encodeResult(result)};
}

/// The work failed.
class McpTaskFailed<T> extends McpTaskState<T> {
  const McpTaskFailed(super.task, this.error);
  final McpTaskError error;

  @override
  Map<String, dynamic> toJson(Object? Function(T) encodeResult) =>
      <String, dynamic>{...this.task.toJson(), 'status': 'failed', 'error': error.toJson()};
}

/// The work was cancelled.
class McpTaskCancelled<T> extends McpTaskState<T> {
  const McpTaskCancelled(super.task);

  @override
  Map<String, dynamic> toJson(Object? Function(T) encodeResult) =>
      <String, dynamic>{...this.task.toJson(), 'status': 'cancelled'};
}";

const TOOLS_MARKER: &str = "@TOOLS@";
const NAMES_MARKER: &str = "@NAMES@";
const INSTRUCTIONS_MARKER: &str = "@INSTRUCTIONS@";
const VERSION_MARKER: &str = "@VERSION@";
const RESOURCES_MARKER: &str = "@RESOURCES@";
const TEMPLATES_MARKER: &str = "@TEMPLATES@";
const PROMPTS_MARKER: &str = "@PROMPTS@";
const READS_MARKER: &str = "@READS@";
const SKILLS_MARKER: &str = "@SKILLS@";
const SKILL_FILES_MARKER: &str = "@SKILLFILES@";

const SERVER_HEAD: &str = r#"/// The name `server/discover` reports this service under.
const @P@McpServerName = @NAMEQ@;

/// The version of the crate that declares this service, reported as `serverInfo.version`.
const @P@McpServerVersion = '@VERSION@';

/// The trait's rustdoc, answered as `instructions` by `server/discover`.
const String? @P@McpInstructions = @INSTRUCTIONS@;

/// Every name this service puts on an endpoint, as `kind:name`.
const @P@McpNames = <String>[@NAMES@];

/// Everything the list methods answer for this service, each item as the JSON text Rust wrote.
typedef @N@McpCatalog = ({
  List<String> tools,
  List<String> resources,
  List<String> resourceTemplates,
  List<String> prompts,
  List<String> skills,
  List<String> capabilities,
  List<(String, String?)> groups,
  Map<String, String> toolGroups,
  Map<String, List<String>> toolScopes,
});

const @N@McpCatalog @P@McpCatalog = (
  tools: <String>[@TOOLS@],
  resources: <String>[@RESOURCES@],
  resourceTemplates: <String>[@TEMPLATES@],
  prompts: <String>[@PROMPTS@],
  skills: <String>[@SKILLS@],
  capabilities: <String>[@CAPABILITIES@],
  groups: <(String, String?)>[@GROUPS@],
  toolGroups: <String, String>{@TOOLGROUPS@},
  toolScopes: <String, List<String>>{@TOOLSCOPES@},
);

@SKILLFILESDECL@
/// What a route answers: the `result` object of a message, or its JSON-RPC `error` object.
typedef @N@McpAnswer = ({Object? result, Object? error});

/// The services of one endpoint. A `const` endpoint whose services share a name does not compile.
class @N@McpEndpoint {
  const @N@McpEndpoint(this.names, this.catalogs);
  final Set<String> names;
  final List<@N@McpCatalog> catalogs;
}

/// An HTTP request in plain terms. `path` is the request's path, with or without its query.
class @N@McpHttpRequest {
  const @N@McpHttpRequest({required this.method, required this.path, required this.headers, required this.body});
  final String method;
  final String path;
  final List<(String, String)> headers;
  final List<int> body;

  /// The value of the header called `name`, whatever its case.
  String? header(String name) {
    final wanted = name.toLowerCase();
    for (final (key, value) in headers) {
      if (key.toLowerCase() == wanted) return value;
    }
    return null;
  }

  /// The token of an `Authorization: Bearer` header, whatever the case of the scheme.
  String? get bearerToken {
    final value = header('authorization');
    if (value == null) return null;
    final at = value.indexOf(' ');
    if (at < 0) return null;
    final token = value.substring(at + 1).trim();
    return value.substring(0, at).toLowerCase() == 'bearer' && token.isNotEmpty ? token : null;
  }

  /// The `Mcp-Name` header, decoded from `=?base64?...?=` where it is written so.
  String? get mcpName {
    final value = header('mcp-name');
    if (value == null || !value.startsWith('=?base64?') || !value.endsWith('?=')) return value;
    try {
      return utf8.decode(base64.decode(value.substring(9, value.length - 2)));
    } catch (_) {
      return null;
    }
  }
}

/// An HTTP response in plain terms.
class @N@McpHttpResponse {
  const @N@McpHttpResponse({required this.status, required this.headers, required this.body});
  final int status;
  final List<(String, String)> headers;
  final List<int> body;
}

/// Where an HTTP server writes an event-stream answer. `begin` is called once, before the first
/// event, with the status and headers of the answer; `write` then takes the text of each event, or
/// of the comment line that keeps the stream open. A call that throws means the client has gone. The
/// host ends its response when the server answers `null`.
abstract interface class @N@McpHttpStream {
  Future<void> begin(int status, List<(String, String)> headers);
  Future<void> write(String event);
}

/// The protected-resource metadata of a server that authorizes by OAuth.
class @N@McpOAuth {
  const @N@McpOAuth({
    required this.authorizationServers,
    required this.resource,
    required this.resourceMetadataUrl,
    required this.scopesSupported,
  });
  final List<String> authorizationServers;
  final String resource;
  final String resourceMetadataUrl;
  final List<String> scopesSupported;
}

/// What an HTTP server of this endpoint is configured with. Without `oauth` it serves no metadata
/// document and writes no challenge.
class @N@McpHttpSettings {
  const @N@McpHttpSettings({required this.allowedOrigins, this.oauth});
  final List<String> allowedOrigins;
  final @N@McpOAuth? oauth;
}

/// Why `admit` refused a request.
sealed class @N@McpDenied {
  const @N@McpDenied();
}

/// `401`: no credentials, or credentials that do not hold. `scope` names what the called operation needs.
class @N@McpNoValidCredentials extends @N@McpDenied {
  const @N@McpNoValidCredentials({this.scope});
  final String? scope;
}

/// `403` with a challenge: the credentials hold, but not the scopes `scope` names.
class @N@McpInsufficientScope extends @N@McpDenied {
  const @N@McpInsufficientScope({required this.scope});
  final String scope;
}

/// `403` with no challenge.
class @N@McpForbidden extends @N@McpDenied {
  const @N@McpForbidden();
}

/// Where the transport writes a message beyond the answer: one line on stdio, one event on HTTP. A
/// write that throws means the client has gone.
typedef @N@McpWriter = Future<void> Function(String message);

/// What the application's source of changes hands to a `subscriptions/listen` stream.
sealed class @N@McpChange {
  const @N@McpChange();
}

/// The list of resources changed.
class @N@McpResourcesListChanged extends @N@McpChange {
  const @N@McpResourcesListChanged();
}

/// The list of tools changed for the caller of the stream.
class @N@McpToolsListChanged extends @N@McpChange {
  const @N@McpToolsListChanged();
}

/// One resource changed.
class @N@McpResourceUpdated extends @N@McpChange {
  const @N@McpResourceUpdated(this.uri);
  final String uri;
}

/// One task moved: where it stands now, as `McpTaskState` writes it.
class @N@McpTaskMoved extends @N@McpChange {
  const @N@McpTaskMoved(this.taskId, this.state);
  final String taskId;
  final Map<String, dynamic> state;
}

/// Keeps an event stream open: the comment line `:` on HTTP, nothing on stdio.
class @N@McpKeepAlive extends @N@McpChange {
  const @N@McpKeepAlive();
}

/// The application's source of changes: each call answers the next change, and `null` ends the stream.
typedef @N@McpChanges = Future<@N@McpChange?> Function();

/// The request in flight, handed to `admit` and to the function that builds `Ctx`, so that a
/// handler reaches it. `token` is the request's `progressToken`, `writer` takes what it writes
/// beyond its answer, and `comment` writes the comment line that keeps an event stream open.
class @N@McpCall {
  @N@McpCall({Object? token, @N@McpWriter? writer, Future<void> Function()? comment})
      : _token = token,
        _writer = writer,
        _comment = comment;
  final Object? _token;
  final @N@McpWriter? _writer;
  final Future<void> Function()? _comment;
  final Completer<void> _stopped = Completer<void>();
  bool _gone = false;
@ANNOUNCEFIELD@
  void _cancel() {
    _gone = true;
    if (!_stopped.isCompleted) _stopped.complete();
  }

  Future<bool> _write(String message) async {
    if (_gone) return false;
    try {
      await _writer?.call(message);
      return true;
    } catch (_) {
      _cancel();
      return false;
    }
  }

  Future<bool> _keepAlive() async {
    if (_gone) return false;
    try {
      await _comment?.call();
      return true;
    } catch (_) {
      _cancel();
      return false;
    }
  }

  /// Writes `notifications/progress` where the request carries a `progressToken`, and does nothing
  /// otherwise. A write that fails cancels the call.
  Future<void> progress(num done, {num? total, String? message}) async {
    final token = _token;
    if (_writer == null || token == null) return;
    await _write(_@P@McpJson(<String, dynamic>{
      'jsonrpc': '2.0',
      'method': 'notifications/progress',
      'params': <String, dynamic>{
        'progress': done,
        'progressToken': token,
        if (total != null) 'total': total,
        if (message != null) 'message': message,
      },
    }));
  }

  /// Whether the client cancelled this request, or went away.
  bool get cancelled => _gone;
}

/// The requests a stdio host has in flight, so that `notifications/cancelled` reaches the right one.
class @N@McpInFlight {
  final Map<String, @N@McpCall> _calls = <String, @N@McpCall>{};

  void _cancel(Object? id) {
    _calls[jsonEncode(id)]?._cancel();
  }

  void Function() _enter(Object? id, @N@McpCall call) {
    final key = jsonEncode(id);
    _calls[key] = call;
    return () {
      if (identical(_calls[key], call)) _calls.remove(key);
    };
  }
}

/// What `@P@McpServe` writes to, and the requests it has in flight.
class @N@McpHost@HOSTTYPE@ {
  const @N@McpHost({required this.writer, required this.inFlight, @HOSTGROUPSARG@@HOSTSKILLSARG@this.changes});
  final @N@McpWriter writer;
  final @N@McpInFlight inFlight;@HOSTGROUPSFIELD@@HOSTSKILLSFIELD@

  /// Where `subscriptions/listen` takes its changes from; `null` where the host offers none.
  final @N@McpChanges? changes;
}

/// What `admit` answers: the context the handlers run with in `ctx` and, where the caller decides it, the name the server answers as in `serverName`, with every public answer of the request made private, the scopes the caller holds in `scopes`, which `tools/list` is held to, with `null` where they are not known, or why the request is refused in `denied`.
typedef @N@McpAdmit<Ctx> = Future<({Ctx? ctx, @N@McpDenied? denied, List<String>? scopes, String? serverName})> Function(
  @N@McpHttpRequest request,
  @N@McpCall call,
);

/// The scopes a caller needs for the request `method` and `name` name, none for any other.
List<String> @P@McpScopes(String method, String? name) {
@SCOPES@
  return const <String>[];
}

/// The name of the tool the JSON text describes.
String? _@P@McpToolName(String text) {
  final name = (jsonDecode(text) as Map<String, dynamic>)['name'];
  return name is String ? name : null;
}

/// Whether the caller holds every scope the tool described by `text` needs of `catalog`. Where `scopes` is `null` the caller's scopes are not known, and every tool is held.
bool _@P@McpToolHeld(@N@McpCatalog catalog, String text, List<String>? scopes) {
  if (scopes == null) return true;
  final name = _@P@McpToolName(text);
  final needed = name == null ? null : catalog.toolScopes[name];
  return needed == null || needed.every(scopes.contains);
}
@TOOLSLISTED@@SOURCENONE@
Object? _@P@McpSorted(Object? value) {
  if (value is Map) {
    final keys = value.keys.map((key) => '$key').toList()..sort();
    return <String, Object?>{for (final key in keys) key: _@P@McpSorted(value[key])};
  }
  if (value is List) return value.map(_@P@McpSorted).toList();
  return value;
}

String _@P@McpJson(Object? value) =>
    jsonEncode(_@P@McpSorted(jsonDecode(jsonEncode(value, toEncodable: _@P@McpEncodable))));

/// Whether the skill whose entry is the JSON `text` is built for each caller: an operation writes
/// it, and its catalog lists its files with no digest.
bool _@P@McpBuiltSkill(String text) {
  final files = (jsonDecode(text) as Map<String, dynamic>)['resources'];
  return files is List && files.any((file) => file is Map && file['digest'] == null);
}

/// What `jsonEncode` writes for a value it does not write itself: a `double` that is not finite as
/// `null`, as serde writes it, and anything else as its `toJson()`.
Object? _@P@McpEncodable(dynamic value) => value is double ? null : value.toJson();

String _@P@McpObject(Map<String, String> members) {
  final keys = members.keys.toList()..sort();
  return '{${[for (final key in keys) '${jsonEncode(key)}:${members[key]}'].join(',')}}';
}

void _@P@McpMerge(Map<String, dynamic> into, Map<String, dynamic> from) {
  from.forEach((key, value) {
    final held = into[key];
    if (held is Map<String, dynamic> && value is Map<String, dynamic>) {
      _@P@McpMerge(held, value);
    } else {
      into[key] = value;
    }
  });
}

Map<String, dynamic> _@P@McpUnknownOperation(String operation) => <String, dynamic>{
      'fault': <String, dynamic>{
        'detail': 'the service answers to no operation by that name',
        'kind': 'unknown-operation',
        'operation': operation,
      },
      'isServiceFault': true,
    };

/// A task state as a task method and a notification write it: under the full task id, with a
/// completed task's result as the `CallToolResult` the starting tool would have answered.
Map<String, dynamic> _@P@McpTaskView(String taskId, Map<String, dynamic> state) {
  final view = Map<String, dynamic>.of(state)..['taskId'] = taskId;
  if (view.containsKey('result')) {
    view['result'] = <String, dynamic>{
      'content': <Object>[<String, dynamic>{'text': _@P@McpJson(view['result']), 'type': 'text'}],
      'isError': false,
      'resultType': 'complete',
      'structuredContent': view['result'],
    };
  }
  return view;
}

const _@P@McpStopped = Object();

/// The `subscriptions/listen` of one call: the acknowledgment, then what `changes` yields that the
/// client asked for, until it yields `null` or the call is cancelled.
Future<({String? text, int status})> _@P@McpListen(
  Object? id,
  Map<String, dynamic> params,
  String info,
  @N@McpEndpoint endpoint,
  @N@McpCall call,
  @N@McpChanges changes,
) async {
  ({String? text, int status}) invalid(String detail) => (
        text: _@P@McpJson(<String, dynamic>{
          'error': <String, dynamic>{'code': -32602, 'message': 'Invalid params: $detail'},
          'id': id,
          'jsonrpc': '2.0',
        }),
        status: 200,
      );
  final filter = params['notifications'];
  if (filter is! Map<String, dynamic>) return invalid('subscriptions/listen needs `notifications`');
  final uris = filter['resourceSubscriptions'];
  if (filter.containsKey('resourcesListChanged') && filter['resourcesListChanged'] is! bool) {
    return invalid('`resourcesListChanged` is not a boolean');
  }
  if (filter.containsKey('toolsListChanged') && filter['toolsListChanged'] is! bool) {
    return invalid('`toolsListChanged` is not a boolean');
  }
  if (filter.containsKey('resourceSubscriptions') && !(uris is List && uris.every((uri) => uri is String))) {
    return invalid('`resourceSubscriptions` is not an array of strings');
  }
  final tasks = filter['taskIds'];
  if (filter.containsKey('taskIds') && !(tasks is List && tasks.every((task) => task is String))) {
    return invalid('`taskIds` is not an array of strings');
  }
  final agreed = <String, dynamic>{};
  final offersResources = endpoint.catalogs.any(
    (catalog) => catalog.capabilities.any((written) => (jsonDecode(written) as Map).containsKey('resources')),
  );
  if (offersResources) {
    if (filter['resourcesListChanged'] == true) agreed['resourcesListChanged'] = true;
    if (uris is List && uris.isNotEmpty) agreed['resourceSubscriptions'] = uris;
  }
  if (_@P@McpToolsListed(endpoint) && filter['toolsListChanged'] == true) agreed['toolsListChanged'] = true;
  if (_@P@McpTasked(endpoint) && tasks is List && tasks.isNotEmpty) agreed['taskIds'] = tasks;
  const subscription = 'io.modelcontextprotocol/subscriptionId';
  String notified(String method, Map<String, dynamic> given) => _@P@McpJson(<String, dynamic>{
        'jsonrpc': '2.0',
        'method': method,
        'params': <String, dynamic>{...given, '_meta': <String, dynamic>{subscription: id}},
      });
  final lists = agreed['resourcesListChanged'] == true;
  final tools = agreed['toolsListChanged'] == true;
@ANNOUNCELISTEN@  final watched = <String>{
    if (agreed['resourceSubscriptions'] case final List<dynamic> held) ...held.cast<String>(),
  };
  final followed = <String>{
    if (agreed['taskIds'] case final List<dynamic> held) ...held.cast<String>(),
  };
  final meta = Map<String, dynamic>.of(jsonDecode(info) as Map<String, dynamic>)..[subscription] = id;
  final ended = (
    text: _@P@McpJson(<String, dynamic>{
      'id': id,
      'jsonrpc': '2.0',
      'result': <String, dynamic>{'_meta': meta, 'resultType': 'complete'},
    }),
    status: 200,
  );
  if (!await call._write(notified('notifications/subscriptions/acknowledged', <String, dynamic>{'notifications': agreed}))) {
    return ended;
  }
  while (true) {
    final Object? change = await Future.any<Object?>(<Future<Object?>>[
      changes(),
      call._stopped.future.then<Object?>((_) => _@P@McpStopped),
    ]);
    if (call.cancelled || change == null || identical(change, _@P@McpStopped)) return ended;
    final written = switch (change) {
      @N@McpResourcesListChanged() when lists =>
        await call._write(notified('notifications/resources/list_changed', const <String, dynamic>{})),
      @N@McpToolsListChanged() when tools =>
        await call._write(notified('notifications/tools/list_changed', const <String, dynamic>{})),
      @N@McpResourceUpdated(:final uri) when watched.contains(uri) =>
        await call._write(notified('notifications/resources/updated', <String, dynamic>{'uri': uri})),
      @N@McpTaskMoved(:final taskId, :final state) when followed.contains(taskId) =>
        await call._write(notified('notifications/tasks', _@P@McpTaskView(taskId, state))),
      @N@McpKeepAlive() => await call._keepAlive(),
      _ => true,
    };
    if (!written) return ended;
  }
}

/// Whether any service of the endpoint offers the tasks extension.
bool _@P@McpTasked(@N@McpEndpoint endpoint) => endpoint.catalogs.any((catalog) => catalog.capabilities.any((written) {
      final extensions = (jsonDecode(written) as Map<String, dynamic>)['extensions'];
      return extensions is Map && extensions.containsKey('io.modelcontextprotocol/tasks');
    }));

Future<({String? text, int status})> _@P@McpRespond(
  String text,
  String serverName,
  bool callerNamed,
  String serverVersion,
  String? instructions,
  @N@McpEndpoint endpoint,
  Future<@N@McpAnswer?> Function(int part, String method, Map<String, dynamic> params) route,
  Future<({String? text, int status})> Function(Object? id, Map<String, dynamic> params, String info)? listening,
  List<String>? scopes@GROUPSPARAM@@SOURCEPARAM@,
) async {
  ({String? text, int status}) failed(Object? id, int status, int code, String message,
          [Object? data]) =>
      (
        text: _@P@McpJson(<String, dynamic>{
          'error': <String, dynamic>{'code': code, 'message': message, if (data != null) 'data': data},
          if (id != null) 'id': id,
          'jsonrpc': '2.0',
        }),
        status: status,
      );
  final Object? parsed;
  try {
    parsed = _@P@WsReadText(text, _@P@WsHeld);
  } catch (rejected) {
    return failed(null, 400, -32600, 'Invalid request: ${_@P@McpRejected(rejected)}');
  }
  final unread = _@P@McpNotARequest(parsed);
  if (unread != null || parsed is! Map<String, dynamic>) {
    return failed(null, 400, -32600, 'Invalid request: ${unread ?? 'not a JSON object'}');
  }
  if (!parsed.containsKey('id')) return (text: null, status: 202);
  final id = parsed['id'];
  final method = parsed['method'] as String;
  final given = parsed['params'];
  final params = given is Map<String, dynamic> ? given : <String, dynamic>{};
  final meta = params['_meta'];
  for (final key in const ['io.modelcontextprotocol/protocolVersion', 'io.modelcontextprotocol/clientCapabilities']) {
    if (meta is! Map || !meta.containsKey(key)) {
      return failed(id, 400, -32602, 'Missing required _meta key: $key');
    }
  }
  final version = meta['io.modelcontextprotocol/protocolVersion'];
  if (version != '2026-07-28') {
    return failed(id, 400, -32022, 'Unsupported protocol version',
        <String, dynamic>{'requested': version, 'supported': <String>['2026-07-28']});
  }
@SEEN@  final info = _@P@McpObject(<String, String>{
    'io.modelcontextprotocol/serverInfo':
        _@P@McpJson(<String, dynamic>{'name': serverName, 'version': serverVersion}),
  });
  ({String? text, int status}) answered(String result) =>
      (text: '{"id":${_@P@McpJson(id)},"jsonrpc":"2.0","result":$result}', status: 200);

  if (method == 'subscriptions/listen' && listening != null) return listening(id, params, info);

  if (method == 'server/discover') {
    final capabilities = <String, dynamic>{};
    for (final catalog in endpoint.catalogs) {
      for (final written in catalog.capabilities) {
        _@P@McpMerge(capabilities, jsonDecode(written) as Map<String, dynamic>);
      }
    }
@CAPTAUGHT@@CAPSOURCED@    final resources = capabilities['resources'];
    if (listening != null && resources is Map<String, dynamic>) {
      resources['listChanged'] = true;
      resources['subscribe'] = true;
    }
@CAPLISTENED@    return answered(_@P@McpObject(<String, String>{
      '_meta': info,
      'cacheScope': callerNamed ? '"private"' : '"public"',
      'capabilities': _@P@McpJson(capabilities),
      if (instructions != null) 'instructions': _@P@McpJson(instructions),
      'resultType': '"complete"',
      'supportedVersions': '["2026-07-28"]',
      'ttlMs': '300000',
    }));
  }

@SOURCEANSWER@@GROUPANSWER@  final catalogs = endpoint.catalogs;
  final String? field;
  final List<String> listed;
  var scope = callerNamed ? 'private' : 'public';
  var ttl = 300000;
  switch (method) {
    case 'tools/list':
      field = 'tools';
      listed = [
        @SKILLTOOLS@for (final catalog in catalogs)
          for (final tool in catalog.tools)
            if (_@P@McpToolHeld(catalog, tool, scopes)) tool,
      ];
      if (scopes != null) scope = 'private';
    case 'resources/templates/list':
      field = 'resourceTemplates';
      listed = [for (final catalog in catalogs) ...catalog.resourceTemplates];
    case 'prompts/list':
      field = 'prompts';
      listed = [for (final catalog in catalogs) ...catalog.prompts];
    default:
      field = null;
      listed = const <String>[];
  }
  if (field != null) {
    return answered(_@P@McpObject(<String, String>{
      '_meta': info,
      'cacheScope': '"$scope"',
      field: '[${listed.join(',')}]',
      'resultType': '"complete"',
      'ttlMs': '$ttl',
    }));
  }

  if (method == 'skills/list') {
    final built = catalogs.any((catalog) => catalog.skills.any(_@P@McpBuiltSkill));
    final items = <String>[@SKILLENTRY@];
    var perCaller = items.isNotEmpty;
    for (var part = 0; part < catalogs.length; part += 1) {
      final reply = built ? await route(part, 'skills/list', params) : null;
      if (reply == null) {
        items.addAll(catalogs[part].skills.where((text) => !_@P@McpBuiltSkill(text)));
        continue;
      }
      if (reply.error != null) {
        return (
          text: _@P@McpJson(<String, dynamic>{'error': reply.error, 'id': id, 'jsonrpc': '2.0'}),
          status: 200,
        );
      }
      final result = reply.result;
      if (result is Map) {
        if (result['perCaller'] == true) perCaller = true;
        final skills = result['skills'];
        if (skills is List) items.addAll(skills.map(_@P@McpJson));
      }
    }
@SKILLSSOURCED@    return answered(_@P@McpObject(<String, String>{
      '_meta': info,
      'cacheScope': perCaller || callerNamed ? '"private"' : '"public"',
      'resultType': '"complete"',
      'skills': '[${items.join(',')}]',
      'ttlMs': perCaller ? '0' : '300000',
    }));
  }

  if (method == 'resources/list') {
    final cursor = params['cursor'];
    var place = 0;
    String? inner;
    if (cursor != null) {
      if (cursor is! String) return failed(id, 200, -32602, 'Invalid cursor');
      final colon = cursor.indexOf(':');
      final written = colon < 0 ? '' : cursor.substring(0, colon);
      final at = RegExp(r'^\+?[0-9]+$').hasMatch(written) ? int.tryParse(written) : null;
      if (at == null || at >= catalogs.length) return failed(id, 200, -32602, 'Invalid cursor');
      place = at;
      final rest = cursor.substring(colon + 1);
      inner = rest.isEmpty ? null : rest;
    }
    final items = <String>[
      if (cursor == null) for (final catalog in catalogs) ...catalog.resources,
    ];
    var ttl = 0;
    var scope = 'private';
    String? next;
    for (var part = place; part < catalogs.length; part += 1) {
      final page = await route(part, 'resources/list', <String, dynamic>{
        if (part == place && inner != null) 'cursor': inner,
      });
      if (page == null) continue;
      if (page.error != null) {
        return (
          text: _@P@McpJson(<String, dynamic>{'error': page.error, 'id': id, 'jsonrpc': '2.0'}),
          status: 200,
        );
      }
      final result = page.result;
      if (result is Map) {
        final resources = result['resources'];
        if (resources is List) items.addAll(resources.map(_@P@McpJson));
        if (result['ttlMs'] is int) ttl = result['ttlMs'] as int;
        if (result['cacheScope'] is String) scope = callerNamed && result['cacheScope'] == 'public' ? 'private' : result['cacheScope'] as String;
        final following = result['nextCursor'];
        if (following is String && following.isNotEmpty) next = '$part:$following';
      }
      if (next == null && part + 1 < catalogs.length) next = '${part + 1}:';
      break;
    }
    return answered(_@P@McpObject(<String, String>{
      '_meta': info,
      'cacheScope': '"$scope"',
      if (next != null) 'nextCursor': _@P@McpJson(next),
      'resultType': '"complete"',
      'resources': '[${items.join(',')}]',
      'ttlMs': '$ttl',
    }));
  }

  const routed = <String>{
    'tools/call',
    'resources/read',
    'prompts/get',
    'completion/complete',
    'skills/get',
  };
  final taskMethod = method == 'tasks/get' || method == 'tasks/cancel' || method == 'tasks/update';
  if (!(routed.contains(method) || (taskMethod && _@P@McpTasked(endpoint)))) {
    return failed(id, 404, -32601, 'Method not found: $method');
  }
  final String? named;
  switch (method) {
    case 'tools/call':
      named = params['name'] is String ? params['name'] as String : null;
    case 'resources/read':
      named = params['uri'] is String ? params['uri'] as String : null;
    case 'prompts/get':
      named = params['name'] is String ? params['name'] as String : null;
    case 'skills/get':
      named = params['name'] is String
          ? params['name'] as String
          : params['uri'] is String
              ? params['uri'] as String
              : null;
    case 'tasks/get' || 'tasks/cancel' || 'tasks/update':
      named = params['taskId'] is String ? params['taskId'] as String : null;
    case 'completion/complete':
      final argument = params['argument'];
      final reference = params['ref'];
      final held = reference is Map ? (reference['type'] == 'ref/prompt' ? reference['name'] : reference['uri']) : null;
      named = argument is Map && argument['name'] is String && held is String ? held : null;
    default:
      named = null;
  }
  if (named == null &&
      (method == 'tools/call' ||
          method == 'resources/read' ||
          method == 'prompts/get' ||
          method == 'completion/complete' ||
          taskMethod ||
          method == 'skills/get')) {
    return failed(id, 200, -32602, 'Invalid params: $method names nothing to answer');
  }
  for (var part = 0; part < catalogs.length; part += 1) {
    final reply = await route(part, method, params);
    if (reply == null) continue;
    if (reply.error != null) {
      return (
        text: _@P@McpJson(<String, dynamic>{'error': reply.error, 'id': id, 'jsonrpc': '2.0'}),
        status: 200,
      );
    }
    final result = reply.result;
    final members = result is Map<String, dynamic> ? Map<String, dynamic>.of(result) : <String, dynamic>{};
    members.putIfAbsent('resultType', () => 'complete');
    members.putIfAbsent('_meta', () => jsonDecode(info));
    if (callerNamed && members['cacheScope'] == 'public') members['cacheScope'] = 'private';
    return answered(_@P@McpJson(members));
  }
  final asked = named ?? params['name'] ?? params['uri'] ?? method;
  final unknown = switch (method) {
    'tools/call' => 'Unknown tool',
    'resources/read' => 'Resource not found',
    'prompts/get' => 'Unknown prompt',
    'skills/get' => 'Skill not found',
    'completion/complete' => 'Unknown completion',
    'tasks/get' || 'tasks/cancel' || 'tasks/update' => 'Unknown task',
    _ => null,
  };
  return failed(
    id,
    200,
    -32602,
    unknown == null ? '$method: nothing on this endpoint answers it' : '$unknown: $asked',
    _@P@McpUnknownOperation('$asked'),
  );
}

String _@P@McpRejected(Object rejected) => rejected is FormatException ? rejected.message : '$rejected';

String? _@P@McpNotARequest(Object? parsed) {
  if (parsed is! Map<String, dynamic>) return 'not a JSON object';
  if (parsed['jsonrpc'] != '2.0') return '`jsonrpc` is not "2.0"';
  if (parsed['method'] is! String) return 'no `method`';
  if (!parsed.containsKey('id')) return null;
  final id = parsed['id'];
  return id is String || id is num || id is BigInt ? null : '`id` is neither a string nor a number';
}

Map<String, dynamic>? _@P@McpMessage(String text) {
  try {
    final parsed = _@P@WsReadText(text, _@P@WsHeld);
    return parsed is Map<String, dynamic> ? parsed : null;
  } catch (_) {
    return null;
  }
}

Object? _@P@McpToken(Map<String, dynamic>? message) {
  final params = message?['params'];
  final meta = params is Map ? params['_meta'] : null;
  final token = meta is Map ? meta['progressToken'] : null;
  return token is String || token is num ? token : null;
}

/// One JSON-RPC message in, one out, for the services of `endpoint`. `route` answers for the
/// service at that place in the endpoint, or `null` for a request it does not own, and receives
/// the `Ctx` that `ctx` built from the request in flight. A notification answers `null`, and
/// `notifications/cancelled` marks the request it names in `host.inFlight`. The answer of a
/// cancelled request is dropped. A host that hands in `host.changes` also answers
/// `subscriptions/listen`.
Future<String?> @P@McpServe<Ctx>(
  String text,
  String serverName,
  String? instructions,
  @N@McpEndpoint endpoint,
  Ctx Function(@N@McpCall call) ctx,
  @N@McpHost@HOSTTYPE@ host,
  Future<@N@McpAnswer?> Function(Ctx ctx, int part, String method, Map<String, dynamic> params) route,
) async {
@ENDPOINTCHECK@@SOURCECHECK@  final message = _@P@McpMessage(text);
  if (message != null && _@P@McpNotARequest(message) == null && !message.containsKey('id')) {
    if (message['method'] == 'notifications/cancelled') {
      final params = message['params'];
      host.inFlight._cancel(params is Map ? params['requestId'] : null);
    }
    return null;
  }
  final call = @N@McpCall(token: _@P@McpToken(message), writer: host.writer);
  void Function()? leave;
  Ctx? built;
  var building = true;
  final changes = host.changes;
@SERVECONTEXT@  try {
    final answered = await _@P@McpRespond(text, serverName, false, @P@McpServerVersion, instructions, endpoint,
        @SERVEROUTE@, changes == null
        ? null
        : (id, params, info) {
            leave = host.inFlight._enter(message?['id'], call);
            return _@P@McpListen(id, params, info, endpoint, call, changes);
          }, null@GROUPARG@@SOURCEARG@);@SERVENOTICE@
    return call.cancelled ? null : answered.text;
  } finally {
    leave?.call();
  }
}

Object? _@P@McpBodyToken(@N@McpHttpRequest request) {
  try {
    return _@P@McpToken(_@P@McpMessage(utf8.decode(request.body)));
  } catch (_) {
    return null;
  }
}

const _@P@McpEventHeaders = [('Content-Type', 'text/event-stream'), ('X-Accel-Buffering', 'no')];

/// One event of an event stream, carrying one JSON-RPC message.
String _@P@McpFrame(String message) => 'event: message\ndata: $message\n\n';

String _@P@McpUrlPath(String url) {
  final separator = url.indexOf('://');
  final after = separator < 0 ? url : url.substring(separator + 3);
  final at = after.indexOf('/');
  final fromPath = at < 0 ? '/' : after.substring(at);
  return fromPath.split(RegExp('[?#]')).first;
}

@N@McpHttpResponse _@P@McpReplied(int status, {String? body, List<(String, String)> headers = const <(String, String)>[]}) =>
    @N@McpHttpResponse(
      status: status,
      headers: body == null ? headers : const [('Content-Type', 'application/json')],
      body: body == null ? const <int>[] : utf8.encode(body),
    );

@N@McpHttpResponse _@P@McpDenial(@N@McpDenied denied, @N@McpHttpSettings settings, @N@McpHttpRequest request) {
  final oauth = settings.oauth;
  String? challenge;
  var status = 403;
  if (denied is @N@McpNoValidCredentials) {
    status = 401;
    if (oauth != null) {
      final scope = denied.scope;
      final parts = <String>[
        'resource_metadata="${oauth.resourceMetadataUrl}"',
        if (scope != null) 'scope="$scope"',
        if (request.bearerToken != null) 'error="invalid_token"',
      ];
      challenge = 'Bearer ${parts.join(', ')}';
    }
  } else if (denied is @N@McpInsufficientScope && oauth != null) {
    challenge =
        'Bearer error="insufficient_scope", scope="${denied.scope}", resource_metadata="${oauth.resourceMetadataUrl}"';
  }
  return _@P@McpReplied(status, headers: challenge == null ? const [] : [('WWW-Authenticate', challenge)]);
}

@N@McpHttpResponse _@P@McpMetadata(@N@McpOAuth oauth) => _@P@McpReplied(200, body: _@P@McpJson(<String, dynamic>{
      'authorization_servers': oauth.authorizationServers,
      'bearer_methods_supported': <String>['header'],
      'resource': oauth.resource,
      if (oauth.scopesSupported.isNotEmpty) 'scopes_supported': oauth.scopesSupported,
    }));

/// The Streamable HTTP rules around `@P@McpServe`: the metadata document, the method, the `Origin`,
/// `admit`, the body and the headers that must agree with it. `route` also receives the `Ctx` that
/// `admit` answered. A routed request that carries a `progressToken` answers an event stream written
/// to `stream` as it happens (`begin`, each notification, then the answer) and the server answers
/// `null`. So does a `subscriptions/listen` where `changes` is handed in: it ends when `changes`
/// answers `null`. Any other request answers the response, and `stream` is never begun.
Future<@N@McpHttpResponse?> @P@McpServeHttp<Ctx>(
  @N@McpHttpRequest request,
  @N@McpHttpSettings settings,
  @N@McpHttpStream stream,
  String serverName,
  String? instructions,
  @N@McpEndpoint endpoint,
  @N@McpAdmit<Ctx> admit,
  Future<@N@McpAnswer?> Function(Ctx ctx, int part, String method, Map<String, dynamic> params) route,@HTTPTAIL@) async {
@ENDPOINTCHECK@@SOURCECHECK@  @N@McpHttpResponse respond(int status, [String? body]) => _@P@McpReplied(status, body: body);
  String? header(String name) => request.header(name);

  String error(Object? id, int code, String message) => _@P@McpJson(<String, dynamic>{
        'error': <String, dynamic>{'code': code, 'message': message},
        if (id != null) 'id': id,
        'jsonrpc': '2.0',
      });
  final oauth = settings.oauth;
  if (oauth != null &&
      request.method == 'GET' &&
      request.path.split(RegExp('[?#]')).first == _@P@McpUrlPath(oauth.resourceMetadataUrl)) {
    return _@P@McpMetadata(oauth);
  }
  if (request.method.toUpperCase() != 'POST') {
    return _@P@McpReplied(405, headers: const [('Allow', 'POST')]);
  }
  final origin = header('origin');
  if (origin != null && !settings.allowedOrigins.contains(origin)) return respond(403);
  final held = <String>[];
  var live = false;
  Future<void> give(String text) async {
    if (live) return stream.write(text);
    held.add(text);
  }

  final call = @N@McpCall(
    token: _@P@McpBodyToken(request),
    writer: (event) => give(_@P@McpFrame(event)),
    comment: () => give(':\n\n'),
  );
  final admitted = await admit(request, call);
  final denied = admitted.denied;
  if (denied != null) return _@P@McpDenial(denied, settings, request);
  final ctx = admitted.ctx as Ctx;
@HTTPGROUPING@@HTTPSOURCING@  final String body;
  try {
    body = utf8.decode(request.body);
  } catch (_) {
    return respond(400, error(null, -32600, 'Invalid request: the body is not UTF-8 text'));
  }
  final Object? parsed;
  try {
    parsed = _@P@WsReadText(body, _@P@WsHeld);
  } catch (rejected) {
    return respond(400, error(null, -32600, 'Invalid request: ${_@P@McpRejected(rejected)}'));
  }
  final unread = _@P@McpNotARequest(parsed);
  if (unread != null || parsed is! Map<String, dynamic>) {
    return respond(400, error(null, -32600, 'Invalid request: ${unread ?? 'not a JSON object'}'));
  }
  if (!parsed.containsKey('id')) return respond(202);
  final id = parsed['id'];
  final method = parsed['method'] as String;
  final given = parsed['params'];
  final params = given is Map<String, dynamic> ? given : <String, dynamic>{};
  final meta = params['_meta'];
  final version = meta is Map ? meta['io.modelcontextprotocol/protocolVersion'] : null;
  final versionHeader = header('mcp-protocol-version');
  if (versionHeader == null || (version != null && versionHeader != version)) {
    return respond(400, error(id, -32020, 'Header mismatch: MCP-Protocol-Version'));
  }
  if (header('mcp-method') != method) {
    return respond(400, error(id, -32020, 'Header mismatch: Mcp-Method'));
  }
  final named = method == 'tools/call' || method == 'prompts/get'
      ? params['name']
      : method == 'resources/read'
          ? params['uri']
          : null;
  if (method == 'tools/call' || method == 'prompts/get' || method == 'resources/read') {
    final asked = request.mcpName;
    if (asked == null || asked != named) {
      return respond(400, error(id, -32020, 'Header mismatch: Mcp-Name'));
    }
  }
  final streams = _@P@McpToken(parsed) != null || method == 'subscriptions/listen';
  Future<void>? beginning;
  Future<void> begin() {
    if (!streams) return Future<void>.value();
    return beginning ??= () async {
      try {
        await stream.begin(200, _@P@McpEventHeaders);
        live = true;
        for (final text in held.toList()) {
          await stream.write(text);
        }
        held.clear();
      } catch (_) {
        call._cancel();
      }
    }();
  }

  var routed = false;
  final answered = await _@P@McpRespond(utf8.decode(request.body), admitted.serverName ?? serverName, admitted.serverName != null, @P@McpServerVersion, instructions,
      endpoint, (part, method, params) async {
    routed = true;
    await begin();
    return call.cancelled && streams ? null : route(ctx, part, method, params);
  }, changes == null
      ? null
      : (id, params, info) async {
          routed = true;
          await begin();
          return _@P@McpListen(id, params, info, endpoint, call, changes);
        }, admitted.scopes@GROUPARG@@SOURCEARG@);
  if (!routed) return respond(answered.status, answered.text);
  final written = call.cancelled ? null : answered.text;
  if (!streams) return written == null ? respond(202) : respond(answered.status, written);
  if (written != null) {
    try {
      await stream.write(_@P@McpFrame(written));
    } catch (_) {
      call._cancel();
    }
  }
  return null;
}
"#;

const CLIENT_HEAD: &str = "/// What binds a `@N@` Dart client to a real MCP transport. `send` is handed the JSON-RPC text and
/// the values of the `MCP-Protocol-Version`, `Mcp-Method` and `Mcp-Name` headers, and answers the
/// text of the reply.
abstract class @N@McpTransport {
  Future<String> send(({String text, String protocolVersion, String method, String? name}) message);
}";

const CLIENT_CALL: &str = "class _@N@McpCallFault implements Exception {
  _@N@McpCallFault(this.fault);
  final @F@ fault;
}

@F@ _@P@McpClientFault(@N@FaultKind kind, String operation, String detail) =>
    @F@(detail: detail, kind: kind, operation: operation);

@F@ _@P@McpReadFailed(String operation, String detail) =>
    _@P@McpClientFault(@N@FaultKind.undeserializablePayload, operation, detail);";

const CLIENT_PAIR: &str =
    "/// The bytes and the content type an answer's one image or audio block holds, written as the
/// structured pair, `null` where it holds none.
Object? _@P@McpPair(Object? content) {
  final block = content is List && content.isNotEmpty ? content.first : null;
  if (block is! Map<String, dynamic>) return null;
  final data = block['data'];
  final type = block['mimeType'];
  if (data is! String || type is! String) return null;
  try {
    return <Object>[base64Decode(data), type];
  } catch (_) {
    return null;
  }
}";

const CLIENT_CALL_METHOD: &str = "  int _nextId = 1;

  Future<Map<String, dynamic>> _call(
    String tool,
    String operation,
    Map<String, dynamic> arguments, {
    String method = 'tools/call',
  }) async {
    final text = jsonEncode(<String, dynamic>{
      'id': _nextId++,
      'jsonrpc': '2.0',
      'method': method,
      'params': <String, dynamic>{
        '_meta': <String, dynamic>{
          'io.modelcontextprotocol/clientCapabilities': <String, dynamic>{},
          'io.modelcontextprotocol/clientInfo': <String, dynamic>{
            'name': '@N@McpClient',
            'version': '@VERSION@',
          },
          'io.modelcontextprotocol/protocolVersion': '2026-07-28',
        },
        'arguments': arguments,
        'name': tool,
      },
    });
    final String answer;
    try {
      answer = await _transport.send(
        (text: text, protocolVersion: '2026-07-28', method: method, name: tool),
      );
    } catch (uncarried) {
      throw _@N@McpCallFault(
        _@P@McpClientFault(@N@FaultKind.transportFailure, operation, '$uncarried'),
      );
    }
    final Object? parsed;
    try {
      parsed = _@P@McpReadText(answer);
    } catch (rejected) {
      throw _@N@McpCallFault(_@P@McpReadFailed(operation, '$rejected'));
    }
    if (parsed is! Map<String, dynamic>) {
      throw _@N@McpCallFault(_@P@McpReadFailed(operation, 'the answer is not a JSON-RPC message'));
    }
    final error = parsed['error'];
    if (error is Map<String, dynamic>) {
      final data = error['data'];
      if (data is Map<String, dynamic> && data['isServiceFault'] == true) {
        final @F@ fault;
        try {
          fault = @F@.fromJson(data['fault'] as Map<String, dynamic>);
        } catch (rejected) {
          throw _@N@McpCallFault(_@P@McpReadFailed(operation, '$rejected'));
        }
        throw _@N@McpCallFault(fault);
      }
      if (method == 'prompts/get' && error['code'] == -32602 && data != null) {
        return <String, dynamic>{
          'content': <Object>[<String, dynamic>{'text': jsonEncode(data), 'type': 'text'}],
          'isError': true,
        };
      }
      throw _@N@McpCallFault(
        _@P@McpClientFault(
          @N@FaultKind.transportFailure,
          operation,
          'the server answered ${error['code']}: ${error['message']}',
        ),
      );
    }
    final result = parsed['result'];
    if (result is! Map<String, dynamic>) {
      throw _@N@McpCallFault(_@P@McpReadFailed(operation, 'the answer holds no result'));
    }
    return result;
  }";

const CLIENT_PROMPT_METHOD: &str = "  Future<Map<String, dynamic>> _prompt(
    String prompt,
    String operation,
    Map<String, dynamic> arguments,
    bool text,
  ) async {
    final result = await _call(prompt, operation, arguments, method: 'prompts/get');
    if (result['isError'] == true) return result;
    final messages = result['messages'];
    if (!text) return <String, dynamic>{'isError': false, 'structuredContent': messages};
    final first = messages is List && messages.isNotEmpty ? messages.first : null;
    final content = first is Map<String, dynamic> ? first['content'] : null;
    final held = content is Map<String, dynamic> ? content['text'] : null;
    if (held is! String) {
      throw _@N@McpCallFault(_@P@McpReadFailed(operation, 'the first message holds no text'));
    }
    return <String, dynamic>{'isError': false, 'structuredContent': held};
  }";

const CLIENT_FAULT_OF: &str = "@F@ _@P@McpFaultOf(Map<String, dynamic> result, String operation) {
  final Object? parsed;
  try {
    parsed = _@P@McpReadText(((result['content'] as List).first as Map<String, dynamic>)['text'] as String);
  } catch (rejected) {
    return _@P@McpReadFailed(operation, '$rejected');
  }
  if (parsed is Map<String, dynamic> && parsed['isServiceFault'] == true) {
    try {
      return @F@.fromJson(parsed['fault'] as Map<String, dynamic>);
    } catch (rejected) {
      return _@P@McpReadFailed(operation, '$rejected');
    }
  }
  return _@P@McpReadFailed(operation, 'a one-way operation declares no error');
}";

const SERVER_ALONE: &str = "const _@P@McpAlone = @N@McpEndpoint({...@P@McpNames}, [@P@McpCatalog]);

/// Answers the requests of this service alone, one text in and one out. Usable as is for stdio.
/// `ctx` builds the handlers' context from the request in flight, `writer` takes what the request
/// writes beyond its answer, and `inFlight` lists the requests `notifications/cancelled` can reach.
Future<String?> Function(
  String text,
  Ctx Function(@N@McpCall call) ctx,
  @N@McpWriter writer,
  @N@McpInFlight inFlight, [
  @N@McpChanges? changes,
]) create@N@McpDispatcher<Ctx>(
  @N@Handlers<Ctx> handlers, [
  void Function(@N@FaultFields fault)? onFault,
]) {
  final route = create@N@McpRoute(handlers, onFault);
  return (text, ctx, writer, inFlight, [changes]) => @P@McpServe<Ctx>(
        text,
        @P@McpServerName,
        @P@McpInstructions,
        _@P@McpAlone,
        ctx,
        @N@McpHost(writer: writer, inFlight: inFlight, changes: changes),
        (built, part, method, params) => route(built, method, params),
      );
}

/// Answers the HTTP requests of this service alone. `admit` answers the `Ctx` of a request, or why
/// it is refused. An event-stream answer is written to the stream it is handed and answers `null`.
Future<@N@McpHttpResponse?> Function(@N@McpHttpRequest, @N@McpHttpStream) create@N@McpHttpDispatcher<Ctx>(
  @N@Handlers<Ctx> handlers,
  @N@McpHttpSettings settings,
  @N@McpAdmit<Ctx> admit, [
  @N@McpChanges? changes,
  void Function(@N@FaultFields fault)? onFault,
]) {
  final route = create@N@McpRoute(handlers, onFault);
  return (request, stream) => @P@McpServeHttp<Ctx>(
        request,
        settings,
        stream,
        @P@McpServerName,
        @P@McpInstructions,
        _@P@McpAlone,
        admit,
        (ctx, part, method, params) => route(ctx, method, params),
        changes,
      );
}";

const SERVER_ALONE_GROUPED: &str = "const _@P@McpAlone = @N@McpEndpoint({...@P@McpNames}, [@P@McpCatalog]);

/// Answers the requests of this service alone, one text in and one out. Usable as is for stdio.
/// `ctx` builds the handlers' context from the request in flight, `writer` takes what the request
/// writes beyond its answer, and `inFlight` lists the requests `notifications/cancelled` can reach.
/// `groups` keeps the groups that are on for each caller.
Future<String?> Function(
  String text,
  Ctx Function(@N@McpCall call) ctx,
  @N@McpWriter writer,
  @N@McpInFlight inFlight, {
  required @N@McpGroupState<Ctx> groups,
  @N@McpChanges? changes,
}) create@N@McpDispatcher<Ctx>(
  @N@Handlers<Ctx> handlers, [
  void Function(@N@FaultFields fault)? onFault,
]) {
  final route = create@N@McpRoute(handlers, onFault);
  return (text, ctx, writer, inFlight, {required groups, changes}) => @P@McpServe<Ctx>(
        text,
        @P@McpServerName,
        @P@McpInstructions,
        _@P@McpAlone,
        ctx,
        @N@McpHost<Ctx>(writer: writer, inFlight: inFlight, groups: groups, changes: changes),
        (built, part, method, params) => route(built, method, params),
      );
}

/// Answers the HTTP requests of this service alone. `admit` answers the `Ctx` of a request, or why
/// it is refused. An event-stream answer is written to the stream it is handed and answers `null`.
Future<@N@McpHttpResponse?> Function(@N@McpHttpRequest, @N@McpHttpStream) create@N@McpHttpDispatcher<Ctx>(
  @N@Handlers<Ctx> handlers,
  @N@McpHttpSettings settings,
  @N@McpAdmit<Ctx> admit, {
  required @N@McpGroupState<Ctx> groups,
  @N@McpChanges? changes,
  void Function(@N@FaultFields fault)? onFault,
}) {
  final route = create@N@McpRoute(handlers, onFault);
  return (request, stream) => @P@McpServeHttp<Ctx>(
        request,
        settings,
        stream,
        @P@McpServerName,
        @P@McpInstructions,
        _@P@McpAlone,
        admit,
        (ctx, part, method, params) => route(ctx, method, params),
        groups: groups,
        changes: changes,
      );
}";

/// The types and functions of a server whose service declares `mcp(skill_source)`: the source the
/// application hands in, the rules a listed skill passes, and what the source answers.
const SOURCE_FUNCTIONS: &str = r#"/// One skill the source lists for a caller.
class @N@McpSourcedSkill {
  /// A skill named [name], described by [description], whose files other than `SKILL.md` are
  /// [files].
  const @N@McpSourcedSkill({required this.name, required this.description, this.files = const <String>[]});

  /// What the skill is for and when to use it, at most 1024 characters.
  final String description;

  /// The paths of the skill's files other than `SKILL.md`, relative to its root.
  final List<String> files;

  /// The skill's name, by the Agent Skills rules.
  final String name;
}

/// One file of a skill.
sealed class @N@McpSkillFile {
  const @N@McpSkillFile();
}

/// A text file: for `SKILL.md`, the instructions with no frontmatter.
final class @N@McpSkillText extends @N@McpSkillFile {
  const @N@McpSkillText(this.text);

  /// The text.
  final String text;
}

/// A file of bytes, with their content type.
final class @N@McpSkillBlob extends @N@McpSkillFile {
  const @N@McpSkillBlob(this.bytes, this.contentType);

  /// The bytes.
  final List<int> bytes;

  /// Their content type, such as `image/png`.
  final String contentType;
}

/// Lists and serves, for each caller, the skills kept outside the program. A source that throws is
/// read as one that cannot answer.
abstract interface class @N@McpSkillSource<Ctx> {
  /// The skills the caller of this request may use, or `null` where the source cannot read them.
  Future<List<@N@McpSourcedSkill>?> listed(Ctx ctx);

  /// The file at [path] of the skill [name], or `null` where the skill holds no such file. Called
  /// only for a name [listed] answered for this caller, and a path that is `SKILL.md` or one of the
  /// files [listed] gave for it.
  Future<@N@McpSkillFile?> read(Ctx ctx, String name, String path);
}

/// The source of the skills, bound to the context of one request.
class _@P@McpSourcing {
  _@P@McpSourcing(this._listed, this._read);

  final Future<List<@N@McpSourcedSkill>?> Function() _listed;
  final Future<@N@McpSkillFile?> Function(String name, String path) _read;

  /// The skills of the caller, or `null` where the source could not answer.
  Future<List<@N@McpSourcedSkill>?> listed() async {
    try {
      return await _listed();
    } catch (_) {
      return null;
    }
  }

  /// The file, or `ok: false` where the source could not answer.
  Future<({bool ok, @N@McpSkillFile? file})> read(String name, String path) async {
    try {
      return (ok: true, file: await _read(name, path));
    } catch (_) {
      return (ok: false, file: null);
    }
  }
}

/// [source] bound to the context [ctx] builds.
_@P@McpSourcing _@P@McpSourcingOf<Ctx>(@N@McpSkillSource<Ctx> source, Ctx Function() ctx) =>
    _@P@McpSourcing(() => source.listed(ctx()), (name, path) => source.read(ctx(), name, path));

/// The error of a source that could not answer.
const _@P@McpSkillsUnread = <String, dynamic>{'code': -32603, 'message': 'The skills could not be read.'};

/// The error of a file no skill of the caller holds.
const _@P@McpSkillMissing = <String, dynamic>{'code': -32602, 'message': 'Skill file not found'};

/// Whether [name] is a skill name: 1 to 64 characters of `a-z`, `0-9` and `-`, with no `-` at
/// either end and no two together.
bool @P@McpSkillNameAllowed(String name) {
  final count = name.runes.length;
  return count >= 1 &&
      count <= 64 &&
      RegExp(r'^[a-z0-9-]+$').hasMatch(name) &&
      !name.startsWith('-') &&
      !name.endsWith('-') &&
      !name.contains('--');
}

/// Whether [path] names a file inside a skill's root: not empty, no leading `/`, no `\`, and no
/// segment that is empty, `.` or `..`.
bool @P@McpSkillPathAllowed(String path) =>
    path.isNotEmpty &&
    !path.startsWith('/') &&
    !path.contains(r'\') &&
    path.split('/').every((segment) => segment.isNotEmpty && segment != '.' && segment != '..');

/// Whether the source's [skill] is listed: a skill name other than the skill of the groups', a
/// description of 1 to 1024 characters, and files whose paths are allowed, are not `SKILL.md` and
/// are not written twice.
bool _@P@McpSourcedAllowed(@N@McpSourcedSkill skill) {
  final described = skill.description.runes.length;
  return @P@McpSkillNameAllowed(skill.name) &&
      skill.name != 'mcp-tool-groups' &&
      described >= 1 &&
      described <= 1024 &&
      [
        for (var at = 0; at < skill.files.length; at += 1)
          @P@McpSkillPathAllowed(skill.files[at]) &&
              skill.files[at] != 'SKILL.md' &&
              !skill.files.sublist(0, at).contains(skill.files[at]),
      ].every((held) => held);
}

/// The names of the skills the endpoint answers itself: its folders', its operations' and the
/// skill of the groups.
List<String> _@P@McpHeldSkillNames(@N@McpEndpoint endpoint) => [
      for (final catalog in endpoint.catalogs)
        for (final text in catalog.skills)
          if ((jsonDecode(text) as Map<String, dynamic>)['frontmatter'] case {'name': final String name}) name,
      if (_@P@McpToolsListed(endpoint)) 'mcp-tool-groups',
    ];

/// The skills the source lists for the caller that the endpoint answers, in name order: each that
/// passes the rules and whose name no skill of the endpoint and no earlier one holds; `null` where
/// the source could not answer.
Future<List<@N@McpSourcedSkill>?> _@P@McpSourcedSkills(@N@McpEndpoint endpoint, _@P@McpSourcing sourcing) async {
  final listed = await sourcing.listed();
  if (listed == null) return null;
  final placed = [for (var at = 0; at < listed.length; at += 1) (at, listed[at])]
    ..sort((left, right) {
      final named = left.$2.name.compareTo(right.$2.name);
      return named != 0 ? named : left.$1.compareTo(right.$1);
    });
  final held = _@P@McpHeldSkillNames(endpoint);
  final kept = <@N@McpSourcedSkill>[];
  for (final (_, skill) in placed) {
    if (_@P@McpSourcedAllowed(skill) && !held.contains(skill.name)) {
      held.add(skill.name);
      kept.add(skill);
    }
  }
  return kept;
}

/// [text] as YAML reads it back: a JSON string.
String _@P@McpJsonString(String text) {
  final written = StringBuffer('"');
  for (final rune in text.runes) {
    final letter = String.fromCharCode(rune);
    if (letter == '"') {
      written.write(r'\"');
    } else if (letter == r'\') {
      written.write(r'\\');
    } else if (letter == '\n') {
      written.write(r'\n');
    } else if (letter == '\r') {
      written.write(r'\r');
    } else if (letter == '\t') {
      written.write(r'\t');
    } else if (rune < 0x20) {
      written.write('\\u${rune.toRadixString(16).padLeft(4, '0')}');
    } else {
      written.write(letter);
    }
  }
  written.write('"');
  return written.toString();
}

/// The frontmatter the transport writes ahead of a sourced `SKILL.md`: the name, written plain
/// where YAML reads it as text, and the description as a JSON string.
String _@P@McpSkillFrontmatter(String name, String description) {
  final readsAsText = !RegExp('^[0-9]').hasMatch(name) &&
      !const ['null', 'true', 'false', 'yes', 'no', 'on', 'off', 'y', 'n'].contains(name);
  return '---\nname: ${readsAsText ? name : _@P@McpJsonString(name)}\ndescription: ${_@P@McpJsonString(description)}\n---\n\n';
}

/// What `resources/read` answers for the file at [path] of the sourced [skill], and the bytes its
/// digest covers: `ok: false` where the source could not answer, and no `read` where it holds no
/// such file.
Future<({bool ok, ({List<int> bytes, Map<String, dynamic> content})? read})> _@P@McpSourcedFile(
  _@P@McpSourcing sourcing,
  @N@McpSourcedSkill skill,
  String path,
) async {
  final asked = await sourcing.read(skill.name, path);
  if (!asked.ok) return (ok: false, read: null);
  final uri = 'skill://${skill.name}/$path';
  return switch (asked.file) {
    null => (ok: true, read: null),
    @N@McpSkillText(:final text) => () {
        final written = path == 'SKILL.md' ? '${_@P@McpSkillFrontmatter(skill.name, skill.description)}$text' : text;
        return (
          ok: true,
          read: (bytes: utf8.encode(written), content: <String, dynamic>{'mimeType': 'text/markdown', 'text': written, 'uri': uri}),
        );
      }(),
    @N@McpSkillBlob(:final bytes, :final contentType) => (
        ok: true,
        read: (bytes: bytes, content: <String, dynamic>{'blob': base64Encode(bytes), 'mimeType': contentType, 'uri': uri}),
      ),
  };
}

/// The entry of the sourced [skill]: each of its files read, with its digest and size; `ok: false`
/// where the source could not answer, and no `entry` where it holds one of the files no more.
Future<({bool ok, Map<String, dynamic>? entry})> _@P@McpSourcedEntry(
  _@P@McpSourcing sourcing,
  @N@McpSourcedSkill skill,
) async {
  final files = <Object>[];
  for (final path in ['SKILL.md', ...skill.files]) {
    final file = await _@P@McpSourcedFile(sourcing, skill, path);
    final read = file.read;
    if (!file.ok || read == null) return (ok: file.ok, entry: null);
    files.add(<String, dynamic>{'digest': _@P@McpDigest(read.bytes), 'size': read.bytes.length, 'uri': 'skill://${skill.name}/$path'});
  }
  return (
    ok: true,
    entry: <String, dynamic>{
      'frontmatter': <String, dynamic>{'description': skill.description, 'name': skill.name},
      'resources': files,
      'uri': 'skill://${skill.name}/SKILL.md',
    },
  );
}

/// The entries of every sourced skill the caller may use, in name order, as JSON texts; `null`
/// where the source could not answer.
Future<List<String>?> _@P@McpSourcedEntries(@N@McpEndpoint endpoint, _@P@McpSourcing sourcing) async {
  final skills = await _@P@McpSourcedSkills(endpoint, sourcing);
  if (skills == null) return null;
  final entries = <String>[];
  for (final skill in skills) {
    final built = await _@P@McpSourcedEntry(sourcing, skill);
    if (!built.ok) return null;
    final entry = built.entry;
    if (entry != null) entries.add(_@P@McpJson(entry));
  }
  return entries;
}

/// `mcp_list_skills` and `mcp_read_skill`, as JSON texts.
List<String> _@P@McpSkillTools() => [
      _@P@McpJson(<String, dynamic>{
        'annotations': <String, dynamic>{'readOnlyHint': true},
        'description': @LISTSKILLSDESC@,
        'inputSchema': <String, dynamic>{
          'additionalProperties': false,
          'properties': <String, dynamic>{},
          'required': <String>[],
          'type': 'object',
        },
        'name': 'mcp_list_skills',
        'title': 'Mcp List Skills',
      }),
      _@P@McpJson(<String, dynamic>{
        'annotations': <String, dynamic>{'readOnlyHint': true},
        'description': @READSKILLDESC@,
        'inputSchema': <String, dynamic>{
          'additionalProperties': false,
          'properties': <String, dynamic>{
            'name': <String, dynamic>{'type': 'string'},
            'path': <String, dynamic>{'default': 'SKILL.md', 'type': 'string'},
          },
          'required': <String>['name'],
          'type': 'object',
        },
        'name': 'mcp_read_skill',
        'title': 'Mcp Read Skill',
      }),
    ];

/// Every skill `skills/list` answers the caller, with its description and the paths of its files,
/// in that order: the skill of the groups, the services' and the sourced ones; `null` where the
/// source could not answer.
Future<List<({String description, String name, List<String> paths})>?> _@P@McpSkillsHeld(
  @N@McpEndpoint endpoint,
  _@P@McpSourcing sourcing,
) async {
  final held = <({String description, String name, List<String> paths})>[
    if (_@P@McpToolsListed(endpoint)) (description: @GROUPSKILLDESC@, name: 'mcp-tool-groups', paths: const ['SKILL.md']),
  ];
  for (final catalog in endpoint.catalogs) {
    for (final text in catalog.skills) {
      final entry = jsonDecode(text) as Map<String, dynamic>;
      final frontmatter = entry['frontmatter'];
      final name = frontmatter is Map && frontmatter['name'] is String ? frontmatter['name'] as String : '';
      final description =
          frontmatter is Map && frontmatter['description'] is String ? frontmatter['description'] as String : '';
      final root = 'skill://$name/';
      final files = entry['resources'];
      held.add((
        description: description,
        name: name,
        paths: [
          if (files is List)
            for (final file in files)
              if (file is Map && file['uri'] is String && (file['uri'] as String).startsWith(root))
                (file['uri'] as String).substring(root.length),
        ],
      ));
    }
  }
  final sourced = await _@P@McpSourcedSkills(endpoint, sourcing);
  if (sourced == null) return null;
  for (final skill in sourced) {
    held.add((description: skill.description, name: skill.name, paths: ['SKILL.md', ...skill.files]));
  }
  return held;
}

/// The tool result of `mcp_read_skill` refused for the argument [field].
@N@McpAnswer _@P@McpSkillRefused(String field, String detail) {
  final fault = @N@FaultFields(
    issues: <@ISSUE@>[@ISSUE@(detail: detail, field: field)],
    kind: @N@FaultKind.failedValidation,
    operation: 'mcp_read_skill',
  );
  return (
    result: <String, dynamic>{
      'content': <Object>[
        <String, dynamic>{'text': _@P@McpJson(<String, dynamic>{'fault': fault.toJson(), 'isServiceFault': true}), 'type': 'text'},
      ],
      'isError': true,
      'resultType': 'complete',
    },
    error: null,
  );
}

/// The tool result of `mcp_read_skill` from the `resources/read` answer of the file: one text block
/// of the text as it is, or one resource block of the bytes.
@N@McpAnswer _@P@McpSkillRead(@N@McpAnswer read) {
  if (read.error != null) return read;
  final result = read.result;
  final contents = result is Map ? result['contents'] : null;
  final content = contents is List && contents.isNotEmpty && contents.first is Map
      ? Map<String, dynamic>.of(contents.first as Map<String, dynamic>)
      : <String, dynamic>{};
  final text = content['text'];
  final block = text is String
      ? <String, dynamic>{'text': text, 'type': 'text'}
      : <String, dynamic>{'resource': content, 'type': 'resource'};
  return (
    result: <String, dynamic>{'content': <Object>[block], 'isError': false, 'resultType': 'complete'},
    error: null,
  );
}

/// What `resources/read` answers for [uri] where it names a sourced skill; `null` for a skill the
/// endpoint answers itself, and for any other URI.
Future<@N@McpAnswer?> _@P@McpSourcedRead(Object? uri, @N@McpEndpoint endpoint, _@P@McpSourcing sourcing) async {
  if (uri is! String || !uri.startsWith('skill://')) return null;
  final rest = uri.substring('skill://'.length);
  final slash = rest.indexOf('/');
  if (slash < 0) return null;
  final name = rest.substring(0, slash);
  final path = rest.substring(slash + 1);
  if (_@P@McpHeldSkillNames(endpoint).contains(name)) return null;
  final skills = await _@P@McpSourcedSkills(endpoint, sourcing);
  if (skills == null) return (result: null, error: _@P@McpSkillsUnread);
  final skill = skills
      .where((candidate) => candidate.name == name && (path == 'SKILL.md' || candidate.files.contains(path)))
      .firstOrNull;
  if (skill == null) return (result: null, error: _@P@McpSkillMissing);
  final file = await _@P@McpSourcedFile(sourcing, skill, path);
  if (!file.ok) return (result: null, error: _@P@McpSkillsUnread);
  final read = file.read;
  if (read == null) return (result: null, error: _@P@McpSkillMissing);
  return (
    result: <String, dynamic>{
      'cacheScope': 'private',
      'contents': <Object>[read.content],
      'resultType': 'complete',
      'ttlMs': 0,
    },
    error: null,
  );
}

/// What the source answers: `mcp_list_skills`, `mcp_read_skill`, and `skills/get` and
/// `resources/read` of a sourced skill. `null` for any other request.
Future<@N@McpAnswer?> _@P@McpSourceAnswer(
  String method,
  Map<String, dynamic> params,
  @N@McpEndpoint endpoint,
  _@P@McpSourcing sourcing,
  Future<@N@McpAnswer?> Function(int part, String method, Map<String, dynamic> params) route,@SOURCEGROUPSPARAM@
) async {
  final tool = method == 'tools/call' ? params['name'] : null;
  if (tool == 'mcp_list_skills') {
    final held = await _@P@McpSkillsHeld(endpoint, sourcing);
    if (held == null) return (result: null, error: _@P@McpSkillsUnread);
    final structured = <String, dynamic>{
      'skills': <Object>[for (final skill in held) <String, dynamic>{'description': skill.description, 'name': skill.name}],
    };
    return (
      result: <String, dynamic>{
        'content': <Object>[<String, dynamic>{'text': _@P@McpJson(structured), 'type': 'text'}],
        'isError': false,
        'resultType': 'complete',
        'structuredContent': structured,
      },
      error: null,
    );
  }
  if (tool == 'mcp_read_skill') {
    final held = await _@P@McpSkillsHeld(endpoint, sourcing);
    if (held == null) return (result: null, error: _@P@McpSkillsUnread);
    final given = params['arguments'];
    final arguments = given is Map ? given : const <String, dynamic>{};
    final skill = held.where((candidate) => candidate.name == arguments['name']).firstOrNull;
    if (skill == null) return _@P@McpSkillRefused('name', 'not the name of a skill of this server');
    final path = arguments.containsKey('path') ? arguments['path'] : 'SKILL.md';
    if (path is! String || !skill.paths.contains(path)) return _@P@McpSkillRefused('path', 'not a file of the skill');
    final read = <String, dynamic>{'uri': 'skill://${skill.name}/$path'};
@SOURCEGROUPREAD@    final sourced = await _@P@McpSourcedRead(read['uri'], endpoint, sourcing);
    if (sourced != null) return _@P@McpSkillRead(sourced);
    for (var part = 0; part < endpoint.catalogs.length; part += 1) {
      final answer = await route(part, 'resources/read', read);
      if (answer != null) return _@P@McpSkillRead(answer);
    }
    return (result: null, error: _@P@McpSkillMissing);
  }
  if (method == 'skills/get' && (params['name'] is String || params['uri'] is String)) {
    bool named(String name) => params['name'] == name || params['uri'] == 'skill://$name/SKILL.md';
    if (_@P@McpHeldSkillNames(endpoint).any(named)) return null;
    final skills = await _@P@McpSourcedSkills(endpoint, sourcing);
    if (skills == null) return (result: null, error: _@P@McpSkillsUnread);
    final skill = skills.where((candidate) => named(candidate.name)).firstOrNull;
    if (skill == null) return null;
    final built = await _@P@McpSourcedEntry(sourcing, skill);
    if (!built.ok) return (result: null, error: _@P@McpSkillsUnread);
    final entry = built.entry;
    if (entry == null) return null;
    return (
      result: <String, dynamic>{'cacheScope': 'private', 'resultType': 'complete', 'skill': entry, 'ttlMs': 0},
      error: null,
    );
  }
  if (method == 'resources/read') return _@P@McpSourcedRead(params['uri'], endpoint, sourcing);
  return null;
}"#;

/// What a server whose service declares `mcp(skill_source)` answers ahead of the groups and the
/// services.
const SOURCE_ANSWER: &str = "@SOURCETOOLSLIST@  final sourced = await _@P@McpSourceAnswer(method, params, endpoint, sourcing, route@SOURCEGROUPSARG@);
  if (sourced != null) {
    final error = sourced.error;
    if (error != null) {
      return (text: _@P@McpJson(<String, dynamic>{'error': error, 'id': id, 'jsonrpc': '2.0'}), status: 200);
    }
    final members = Map<String, dynamic>.of(sourced.result as Map<String, dynamic>);
    members['_meta'] = jsonDecode(info);
    if (callerNamed && members['cacheScope'] == 'public') members['cacheScope'] = 'private';
    return answered(_@P@McpJson(members));
  }

";

/// The `tools/list` of a server with groups whose service declares `mcp(skill_source)`: the tools of
/// the groups, then the two tools of the skills, then the services'.
const SOURCE_TOOLS_LIST: &str = "  if (method == 'tools/list') {
    final listed = await _@P@McpGroupList(endpoint, scopes, groups);
    if (listed == null) {
      return (
        text: _@P@McpJson(<String, dynamic>{'error': _@P@McpGroupsUnread.error, 'id': id, 'jsonrpc': '2.0'}),
        status: 200,
      );
    }
    const grouping = ['mcp_list_groups', 'mcp_enable_group', 'mcp_disable_group'];
    final at = listed.takeWhile((text) => grouping.contains((jsonDecode(text) as Map<String, dynamic>)['name'])).length;
    final items = [...listed.sublist(0, at), ..._@P@McpSkillTools(), ...listed.sublist(at)];
    return answered(_@P@McpObject(<String, String>{
      '_meta': info,
      'cacheScope': '\"private\"',
      'resultType': '\"complete\"',
      'tools': '[${items.join(',')}]',
      'ttlMs': '0',
    }));
  }
";

/// The skills of the source at the end of a `skills/list`, which are the caller's.
const SKILLS_SOURCED: &str = "    final sourcedEntries = await _@P@McpSourcedEntries(endpoint, sourcing);
    if (sourcedEntries == null) {
      return (text: _@P@McpJson(<String, dynamic>{'error': _@P@McpSkillsUnread, 'id': id, 'jsonrpc': '2.0'}), status: 200);
    }
    items.addAll(sourcedEntries);
";

/// The capabilities a server whose service declares `mcp(skill_source)` always offers.
const CAPABILITIES_SOURCED: &str = "    capabilities.putIfAbsent('resources', () => <String, dynamic>{});
    final sourcedExtensions = capabilities['extensions'];
    final skilled = sourcedExtensions is Map<String, dynamic> ? sourcedExtensions : <String, dynamic>{};
    skilled.putIfAbsent('io.modelcontextprotocol/skills', () => <String, dynamic>{});
    capabilities['extensions'] = skilled;
";

/// The check of an endpoint of a server whose service does not declare `mcp(skill_source)`: it
/// refuses a service that does.
const SOURCE_NONE: &str = "
/// Refuses an endpoint that holds a service that declares a skill source, which this server cannot serve.
void _@P@McpSourceNone(@N@McpEndpoint endpoint) {
  for (final name in endpoint.names) {
    if (name.startsWith('skill-source:')) {
      throw StateError('this endpoint serves no skill source, and the service ${name.substring(13)} declares one');
    }
  }
}
";

/// What reading the files of a skill an operation writes needs: the bytes a read answers, and a
/// failure while a listing reads them.
const SKILL_HELPERS: &str = "/// The bytes a `resources/read` of a skill's file answers: its text in UTF-8, or its blob decoded.
List<int> _@P@McpReadBytes(Object? result) {
  final contents = result is Map ? result['contents'] : null;
  final content = contents is List && contents.isNotEmpty ? contents.first : null;
  if (content is! Map) return const <int>[];
  final text = content['text'];
  if (text is String) return utf8.encode(text);
  final blob = content['blob'];
  return blob is String ? base64Decode(blob) : const <int>[];
}

/// A failure while a listing reads a skill's files: the `-32603` of a handler that came apart as it
/// is, any other as `-32603` with its `data`.
Object? _@P@McpListingFailure(Object? error) {
  if (error is Map && error['code'] == -32603) return error;
  final data = error is Map ? error['data'] : null;
  return <String, dynamic>{
    'code': -32603,
    if (data != null) 'data': data,
    'message': 'The skills could not be read.',
  };
}";

/// `sha256:` and the SHA-256 of a skill file's bytes, which the entries of `skills/list` name each
/// file by.
const DIGEST: &str = "/// `sha256:` and the SHA-256 of `bytes` in lowercase hex.
String _@P@McpDigest(List<int> bytes) {
  const rounds = <int>[
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
  ];
  final state = <int>[0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19];
  int rotated(int word, int by) => ((word >> by) | (word << (32 - by))) & 0xffffffff;
  final length = bytes.length * 8;
  final padded = <int>[...bytes, 0x80];
  while (padded.length % 64 != 56) {
    padded.add(0);
  }
  for (var shift = 56; shift >= 0; shift -= 8) {
    padded.add((length >> shift) & 0xff);
  }
  final words = List<int>.filled(64, 0);
  for (var block = 0; block < padded.length; block += 64) {
    for (var at = 0; at < 64; at += 1) {
      if (at < 16) {
        final start = block + at * 4;
        words[at] = (padded[start] << 24) | (padded[start + 1] << 16) | (padded[start + 2] << 8) | padded[start + 3];
        continue;
      }
      final far = words[at - 15];
      final near = words[at - 2];
      final low = rotated(far, 7) ^ rotated(far, 18) ^ (far >> 3);
      final high = rotated(near, 17) ^ rotated(near, 19) ^ (near >> 10);
      words[at] = (words[at - 16] + low + words[at - 7] + high) & 0xffffffff;
    }
    var alpha = state[0], beta = state[1], gamma = state[2], delta = state[3];
    var epsilon = state[4], zeta = state[5], eta = state[6], theta = state[7];
    for (var at = 0; at < 64; at += 1) {
      final upper = rotated(epsilon, 6) ^ rotated(epsilon, 11) ^ rotated(epsilon, 25);
      final choice = (epsilon & zeta) ^ (~epsilon & 0xffffffff & eta);
      final first = (theta + upper + choice + rounds[at] + words[at]) & 0xffffffff;
      final lower = rotated(alpha, 2) ^ rotated(alpha, 13) ^ rotated(alpha, 22);
      final majority = (alpha & beta) ^ (alpha & gamma) ^ (beta & gamma);
      theta = eta;
      eta = zeta;
      zeta = epsilon;
      epsilon = (delta + first) & 0xffffffff;
      delta = gamma;
      gamma = beta;
      beta = alpha;
      alpha = (first + lower + majority) & 0xffffffff;
    }
    final worked = <int>[alpha, beta, gamma, delta, epsilon, zeta, eta, theta];
    for (var at = 0; at < 8; at += 1) {
      state[at] = (state[at] + worked[at]) & 0xffffffff;
    }
  }
  return 'sha256:${state.map((word) => word.toRadixString(16).padLeft(8, '0')).join()}';
}";

const GROUPS_NONE: &str = "
/// A service with no group never changes the list of its tools.
bool _@P@McpToolsListed(@N@McpEndpoint endpoint) => false;

/// Refuses an endpoint that holds a service that declares a group, which this server cannot keep.
void _@P@McpGroupsNone(@N@McpEndpoint endpoint) {
  for (final catalog in endpoint.catalogs) {
    if (catalog.groups.isNotEmpty) {
      throw StateError('this endpoint serves no groups, and a service declares the group `${catalog.groups.first.$1}`');
    }
  }
}
";

const SERVE_ROUTE_PLAIN: &str = "(part, method, params) {
      if (building) {
        building = false;
        leave = host.inFlight._enter(message?['id'], call);
        built = ctx(call);
      }
      return route(built as Ctx, part, method, params);
    }";

const SERVE_CONTEXT_GROUPED: &str = "  Ctx context() {
    if (building) {
      building = false;
      leave = host.inFlight._enter(message?['id'], call);
      built = ctx(call);
    }
    return built as Ctx;
  }

  final grouping = _@P@McpGrouping<Ctx>(host.groups, context);
";

/// The line of `SERVE_CONTEXT_GROUPED` that binds the groups, left out where the service declares
/// none.
const SERVE_GROUPING: &str = "  final grouping = _@P@McpGrouping<Ctx>(host.groups, context);\n";

/// The line that binds the skill source to the context of the request.
const SERVE_SOURCING: &str = "  final sourcing = _@P@McpSourcingOf<Ctx>(host.skills, context);\n";

const SERVE_NOTICE_GROUPED: &str = "
    if (grouping.turned && !host.inFlight._toolsAnnounced) {
      await call._write(_@P@McpJson(<String, dynamic>{'jsonrpc': '2.0', 'method': 'notifications/tools/list_changed'}));
    }";

const HTTP_TAIL_PLAIN: &str = " [
  @N@McpChanges? changes,
]";

const HTTP_TAIL_GROUPED: &str = " {
  required @N@McpGroupState<Ctx> groups,
  @N@McpChanges? changes,
}";

const CAPABILITIES_TAUGHT: &str = "    final taught = _@P@McpToolsListed(endpoint);
    if (taught) {
      capabilities.putIfAbsent('resources', () => <String, dynamic>{});
      final extensions = capabilities['extensions'];
      final held = extensions is Map<String, dynamic> ? extensions : <String, dynamic>{};
      held.putIfAbsent('io.modelcontextprotocol/skills', () => <String, dynamic>{});
      capabilities['extensions'] = held;
    }
";

const CAPABILITIES_LISTENED: &str = "    final tools = capabilities['tools'];
    if (listening != null && taught && tools is Map<String, dynamic>) tools['listChanged'] = true;
";

const GROUP_ANSWER: &str = "  if (method == 'tools/list') {
    final items = await _@P@McpGroupList(endpoint, scopes, groups);
    if (items == null) {
      return (
        text: _@P@McpJson(<String, dynamic>{'error': _@P@McpGroupsUnread.error, 'id': id, 'jsonrpc': '2.0'}),
        status: 200,
      );
    }
    return answered(_@P@McpObject(<String, String>{
      '_meta': info,
      'cacheScope': '\"private\"',
      'resultType': '\"complete\"',
      'tools': '[${items.join(',')}]',
      'ttlMs': '0',
    }));
  }
  final grouped = await _@P@McpGroupAnswer(method, params, endpoint, scopes, groups);
  if (grouped != null) {
    final error = grouped.error;
    if (error != null) {
      return (text: _@P@McpJson(<String, dynamic>{'error': error, 'id': id, 'jsonrpc': '2.0'}), status: 200);
    }
    final members = Map<String, dynamic>.of(grouped.result as Map<String, dynamic>);
    members['_meta'] = jsonDecode(info);
    if (callerNamed && members['cacheScope'] == 'public') members['cacheScope'] = 'private';
    return answered(_@P@McpJson(members));
  }

";

const GROUP_TYPES: &str = "/// Keeps, for each caller, the groups that are on. A state manager that cannot answer answers `null`
/// from `enabled` and `false` from `set`.
abstract interface class @N@McpGroupState<Ctx> {
  /// The groups that are on for the caller of this request, or `null` where they cannot be read.
  Future<List<String>?> enabled(Ctx ctx);

  /// The caller of this request made a request.
  Future<void> seen(Ctx ctx);

  /// Turns one group on (`true`) or off (`false`) for the caller of this request: `false` where it
  /// cannot be written.
  Future<bool> set(Ctx ctx, String group, bool on);
}

/// `left` before `right` as UTF-8 orders them, which is the order of their code points.
int _@P@McpByBytes(String left, String right) {
  final first = left.runes.toList();
  final second = right.runes.toList();
  for (var at = 0; at < first.length && at < second.length; at += 1) {
    final difference = first[at] - second[at];
    if (difference != 0) return difference;
  }
  return first.length - second.length;
}

/// The groups of one caller, and the time of the caller's last request.
class _@P@McpMemoryCaller {
  _@P@McpMemoryCaller(this.groups, this.seenAt);
  final Set<String> groups;
  int seenAt;
}

int Function() _@P@McpStopwatch() {
  final watch = Stopwatch()..start();
  return () => watch.elapsedMilliseconds;
}

/// A state manager that keeps the groups of each caller in the memory of this process. The groups
/// of a caller expire `expiryMinutes` after the caller's last request: `seen` renews the time, and
/// `enabled` and `set` do not. `read` answers the key of the caller from the request context, which
/// is compared by `==` and `hashCode`, and `clock` answers milliseconds that never go back. `changes`
/// answers the source of changes of the caller of a context, which yields `@N@McpToolsListChanged`
/// once for each time a group of that caller is turned on or off before it is asked again; an expiry
/// is not announced.
final class @N@McpMemoryGroupState<Ctx, Key> implements @N@McpGroupState<Ctx> {
  @N@McpMemoryGroupState(int expiryMinutes, Key Function(Ctx ctx) read, {int Function()? clock})
      : _expiry = expiryMinutes * 60000,
        _read = read,
        _clock = clock ?? _@P@McpStopwatch();

  final int _expiry;
  final Key Function(Ctx ctx) _read;
  final int Function() _clock;
  final Map<Key, _@P@McpMemoryCaller> _callers = <Key, _@P@McpMemoryCaller>{};
  final Map<Key, int> _changed = <Key, int>{};
  final Map<Key, Set<Completer<void>>> _waiting = <Key, Set<Completer<void>>>{};
  int _ticks = 0;

  _@P@McpMemoryCaller? _live(Key key, int now) {
    final held = _callers[key];
    if (held != null && (now > held.seenAt ? now - held.seenAt : 0) >= _expiry) {
      _callers.remove(key);
      return null;
    }
    return held;
  }

  void _announce(Key key) {
    _ticks += 1;
    _changed[key] = _ticks;
    final sources = _waiting.remove(key);
    if (sources == null) return;
    for (final wake in sources) {
      wake.complete();
    }
  }

  @override
  Future<List<String>?> enabled(Ctx ctx) async {
    final held = _live(_read(ctx), _clock());
    return held == null ? <String>[] : (held.groups.toList()..sort(_@P@McpByBytes));
  }

  @override
  Future<void> seen(Ctx ctx) async {
    final now = _clock();
    final held = _live(_read(ctx), now);
    if (held != null) held.seenAt = now;
  }

  @override
  Future<bool> set(Ctx ctx, String group, bool on) async {
    final key = _read(ctx);
    final now = _clock();
    final held = _live(key, now);
    if ((held?.groups.contains(group) ?? false) == on) return true;
    _announce(key);
    if (on) {
      if (held == null) {
        _callers[key] = _@P@McpMemoryCaller(<String>{group}, now);
      } else {
        held.groups.add(group);
      }
    } else if (held != null) {
      held.groups.remove(group);
      if (held.groups.isEmpty) _callers.remove(key);
    }
    return true;
  }

  /// The changes of the groups of the caller of `ctx`, for a `subscriptions/listen` of that caller.
  @N@McpChanges changes(Ctx ctx) {
    final key = _read(ctx);
    var heard = _ticks;
    Completer<void>? waiter;
    return () async {
      while (true) {
        final last = _changed[key] ?? 0;
        if (last > heard) {
          heard = last;
          return const @N@McpToolsListChanged();
        }
        final sources = _waiting.putIfAbsent(key, () => <Completer<void>>{});
        if (waiter != null) sources.remove(waiter);
        final next = Completer<void>();
        waiter = next;
        sources.add(next);
        await next.future;
      }
    };
  }
}";

const GROUP_FUNCTIONS: &str = "extension _@P@McpAnnouncing on @N@McpInFlight {
  /// Whether a `subscriptions/listen` in flight was acknowledged `toolsListChanged`.
  bool get _toolsAnnounced => _calls.values.any((call) => call._announcesTools);
}

/// A group of the endpoint that holds a tool: what it is described with and the tools it holds.
class _@P@McpHeldGroup {
  _@P@McpHeldGroup(this.name, this.description);
  final String name;
  String? description;
  final List<String> tools = <String>[];
}

/// What the state manager answers for the caller of the request in flight: the groups that are on,
/// or `null` where it cannot answer.
class _@P@McpGroups {
  _@P@McpGroups(this.enabled, this.seen, this.switched);
  final Future<List<String>?> Function() enabled;
  final Future<void> Function() seen;
  final Future<bool> Function(String group, bool on) switched;

  /// Whether a `switched` of this request succeeded.
  bool turned = false;
}

/// `state` asked for the caller whose context `context` builds. A state manager that throws is one
/// that cannot answer.
_@P@McpGroups _@P@McpGrouping<Ctx>(@N@McpGroupState<Ctx> state, Ctx Function() context) {
  late final _@P@McpGroups groups;
  groups = _@P@McpGroups(
      () async {
        try {
          return await state.enabled(context());
        } catch (_) {
          return null;
        }
      },
      () async {
        try {
          await state.seen(context());
        } catch (_) {
          return;
        }
      },
      (group, on) async {
        try {
          final set = await state.set(context(), group, on);
          if (set) groups.turned = true;
          return set;
        } catch (_) {
          return false;
        }
      },
    );
  return groups;
}

/// The groups of the endpoint that hold a tool, in name order: each with the one description it is
/// given and the tools of every service, in the endpoint's order. A tool that needs a scope outside
/// `scopes` is left out, and so is a group left with none.
List<_@P@McpHeldGroup> _@P@McpHeldGroups(@N@McpEndpoint endpoint, List<String>? scopes) {
  final held = <String, _@P@McpHeldGroup>{};
  for (final catalog in endpoint.catalogs) {
    for (final (name, description) in catalog.groups) {
      final entry = held[name];
      if (entry == null) {
        held[name] = _@P@McpHeldGroup(name, description);
      } else {
        entry.description ??= description;
      }
    }
    for (final text in catalog.tools) {
      final tool = _@P@McpToolName(text);
      final group = tool == null ? null : catalog.toolGroups[tool];
      if (tool != null && group != null && _@P@McpToolHeld(catalog, text, scopes)) held[group]?.tools.add(tool);
    }
  }
  return held.values.where((group) => group.tools.isNotEmpty).toList()
    ..sort((left, right) => _@P@McpByBytes(left.name, right.name));
}

/// Whether the endpoint lists the tools of groups, so that its list of tools can change.
bool _@P@McpToolsListed(@N@McpEndpoint endpoint) => _@P@McpHeldGroups(endpoint, null).isNotEmpty;

/// Refuses an endpoint that names a group no service describes, or that two services describe with
/// different texts.
void _@P@McpGroupsJoined(@N@McpEndpoint endpoint) {
  final described = <String, String>{};
  final named = <String>{};
  for (final catalog in endpoint.catalogs) {
    for (final (name, description) in catalog.groups) {
      named.add(name);
      if (description == null) continue;
      final earlier = described[name];
      if (earlier != null && earlier != description) {
        throw StateError('two services describe the group `$name` differently');
      }
      described[name] = description;
    }
  }
  for (final name in named) {
    if (!described.containsKey(name)) throw StateError('no service describes the group `$name`');
  }
}

/// The three tools that turn a group on and off, for the groups in `held`.
List<Map<String, dynamic>> _@P@McpGroupTools(List<_@P@McpHeldGroup> held) {
  final chosen = <String, dynamic>{
    'additionalProperties': false,
    'properties': <String, dynamic>{
      'group': <String, dynamic>{'enum': <String>[for (final group in held) group.name], 'type': 'string'},
    },
    'required': <String>['group'],
    'type': 'object',
  };
  return <Map<String, dynamic>>[
    <String, dynamic>{
      'annotations': <String, dynamic>{'readOnlyHint': true},
      'description': @LISTDESC@,
      'inputSchema': <String, dynamic>{
        'additionalProperties': false,
        'properties': <String, dynamic>{},
        'required': <String>[],
        'type': 'object',
      },
      'name': 'mcp_list_groups',
      'title': 'Mcp List Groups',
    },
    <String, dynamic>{
      'description': @ENABLEDESC@,
      'inputSchema': chosen,
      'name': 'mcp_enable_group',
      'title': 'Mcp Enable Group',
    },
    <String, dynamic>{
      'description': @DISABLEDESC@,
      'inputSchema': chosen,
      'name': 'mcp_disable_group',
      'title': 'Mcp Disable Group',
    },
  ];
}

const @N@McpAnswer _@P@McpGroupsUnread = (
  result: null,
  error: <String, dynamic>{'code': -32603, 'message': 'The groups that are on could not be read.'},
);

/// The result of a tool call that answered `structured`.
@N@McpAnswer _@P@McpGroupResult(Object? structured) => (
      result: <String, dynamic>{
        'content': <Object>[<String, dynamic>{'text': _@P@McpJson(structured), 'type': 'text'}],
        'isError': false,
        'resultType': 'complete',
        'structuredContent': structured,
      },
      error: null,
    );

/// The result of a tool call that failed with `text`.
@N@McpAnswer _@P@McpGroupFailure(String text) => (
      result: <String, dynamic>{
        'content': <Object>[<String, dynamic>{'text': text, 'type': 'text'}],
        'isError': true,
        'resultType': 'complete',
      },
      error: null,
    );

/// The tools of the caller: the three tools, then each tool whose group is not off for the caller,
/// in the endpoint's order, as JSON text. `null` where the groups that are on cannot be read.
Future<List<String>?> _@P@McpGroupList(@N@McpEndpoint endpoint, List<String>? scopes, _@P@McpGroups groups) async {
  final on = await groups.enabled();
  if (on == null) return null;
  final held = _@P@McpHeldGroups(endpoint, scopes);
  final items = <String>[
    if (held.isNotEmpty) for (final tool in _@P@McpGroupTools(held)) _@P@McpJson(tool),
  ];
  for (final catalog in endpoint.catalogs) {
    for (final text in catalog.tools) {
      final tool = _@P@McpToolName(text);
      final group = tool == null ? null : catalog.toolGroups[tool];
      if (_@P@McpToolHeld(catalog, text, scopes) && (group == null || on.contains(group))) items.add(text);
    }
  }
  return items;
}

/// `mcp_list_groups`: each group, what it holds, its tools and whether it is on.
Future<@N@McpAnswer> _@P@McpGroupListed(
  @N@McpEndpoint endpoint,
  List<String>? scopes,
  _@P@McpGroups groups,
) async {
  final on = await groups.enabled();
  if (on == null) return _@P@McpGroupsUnread;
  return _@P@McpGroupResult(<String, dynamic>{
    'groups': <Map<String, dynamic>>[
      for (final group in _@P@McpHeldGroups(endpoint, scopes))
        <String, dynamic>{
          if (group.description != null) 'description': group.description,
          'name': group.name,
          'on': on.contains(group.name),
          'tools': group.tools,
        },
    ],
  });
}

/// `mcp_enable_group` (`on`) or `mcp_disable_group`: the groups that are on afterwards.
Future<@N@McpAnswer> _@P@McpGroupSwitched(
  String tool,
  Object? given,
  bool on,
  @N@McpEndpoint endpoint,
  List<String>? scopes,
  _@P@McpGroups groups,
) async {
  final held = _@P@McpHeldGroups(endpoint, scopes);
  final named = given is Map ? given['group'] : null;
  final group = named is String && held.any((candidate) => candidate.name == named) ? named : null;
  if (group == null) {
    final fault = @N@FaultFields(
      issues: <@ISSUE@>[@ISSUE@(detail: 'not the name of a group of this server', field: 'group')],
      kind: @N@FaultKind.failedValidation,
      operation: tool,
    );
    return _@P@McpGroupFailure(_@P@McpJson(<String, dynamic>{'fault': fault.toJson(), 'isServiceFault': true}));
  }
  if (!await groups.switched(group, on)) {
    return _@P@McpGroupFailure(on ? 'The group could not be turned on.' : 'The group could not be turned off.');
  }
  final now = await groups.enabled();
  if (now == null) return _@P@McpGroupsUnread;
  return _@P@McpGroupResult(<String, dynamic>{
    'on': <String>[for (final candidate in held) if (now.contains(candidate.name)) candidate.name],
  });
}

/// The entry of `skills/list` for the skill that teaches the groups, to the caller whose groups are
/// `held`: its one file, with the digest and size of the text that caller reads.
Map<String, dynamic> _@P@McpGroupSkillEntry(List<_@P@McpHeldGroup> held) {
  final bytes = utf8.encode(_@P@McpGroupSkillText(held));
  return <String, dynamic>{
    'frontmatter': <String, dynamic>{'description': @SKILLDESC@, 'name': 'mcp-tool-groups'},
    'resources': <Object>[
      <String, dynamic>{'digest': _@P@McpDigest(bytes), 'size': bytes.length, 'uri': 'skill://mcp-tool-groups/SKILL.md'},
    ],
    'uri': 'skill://mcp-tool-groups/SKILL.md',
  };
}

/// A cell of the skill's table on one line, with each `|` escaped.
String _@P@McpGroupCell(String text) =>
    text.replaceAll('\\r\\n', ' ').replaceAll('\\n', ' ').replaceAll('\\r', ' ').replaceAll('|', r'\\|');

/// The text of the skill for the caller whose groups are `held`.
String _@P@McpGroupSkillText(List<_@P@McpHeldGroup> held) {
  final text = StringBuffer(@SKILLHEAD@);
  for (final group in held) {
    final tools = group.tools.map((tool) => '`$tool`').join(', ');
    text.write('| `${group.name}` | ${_@P@McpGroupCell(group.description ?? '')} | $tools |\\n');
  }
  return '$text';
}

/// What `skills/get` and `resources/read` answer for the skill of the groups, `null` for any other
/// request.
@N@McpAnswer? _@P@McpGroupSkill(
  String method,
  Map<String, dynamic> params,
  @N@McpEndpoint endpoint,
  List<String>? scopes,
) {
  if (method == 'skills/get') {
    final name = params['name'] is String
        ? params['name'] as String
        : params['uri'] is String
            ? params['uri'] as String
            : null;
    if (name != 'mcp-tool-groups' && name != 'skill://mcp-tool-groups/SKILL.md') return null;
    if (!_@P@McpToolsListed(endpoint)) return null;
    return (
      result: <String, dynamic>{
        'cacheScope': 'private',
        'resultType': 'complete',
        'skill': _@P@McpGroupSkillEntry(_@P@McpHeldGroups(endpoint, scopes)),
        'ttlMs': 0,
      },
      error: null,
    );
  }
  if (params['uri'] != 'skill://mcp-tool-groups/SKILL.md' || !_@P@McpToolsListed(endpoint)) return null;
  return (
    result: <String, dynamic>{
      'cacheScope': 'private',
      'contents': <Object>[
        <String, dynamic>{
          'mimeType': 'text/markdown',
          'text': _@P@McpGroupSkillText(_@P@McpHeldGroups(endpoint, scopes)),
          'uri': 'skill://mcp-tool-groups/SKILL.md',
        },
      ],
      'resultType': 'complete',
      'ttlMs': 0,
    },
    error: null,
  );
}

/// What the groups answer: the three tools and the skill. `null` for any other request.
Future<@N@McpAnswer?> _@P@McpGroupAnswer(
  String method,
  Map<String, dynamic> params,
  @N@McpEndpoint endpoint,
  List<String>? scopes,
  _@P@McpGroups groups,
) async {
  if (method == 'tools/call') {
    final tool = params['name'];
    if (tool == 'mcp_list_groups') return _@P@McpGroupListed(endpoint, scopes, groups);
    if (tool == 'mcp_enable_group' || tool == 'mcp_disable_group') {
      return _@P@McpGroupSwitched(tool as String, params['arguments'], tool == 'mcp_enable_group', endpoint, scopes, groups);
    }
    return null;
  }
  if (method == 'skills/get' || method == 'resources/read') return _@P@McpGroupSkill(method, params, endpoint, scopes);
  return null;
}";

const INTERVIEW_HELPERS: &str = "/// Whether the client declared the elicitation `mode`: an empty `elicitation` is a form.
bool _@P@McpElicits(Map<String, dynamic> params, String mode) {
  final meta = params['_meta'];
  final capabilities = meta is Map ? meta['io.modelcontextprotocol/clientCapabilities'] : null;
  final held = capabilities is Map ? capabilities['elicitation'] : null;
  if (held is! Map) return false;
  if (mode == 'url') return held['url'] is Map;
  return held['form'] is Map || !held.containsKey('url');
}

/// Whether the user declined or dismissed the request keyed `key`.
bool _@P@McpDismissed(Map<String, dynamic> params, String key) {
  final responses = params['inputResponses'];
  final response = responses is Map ? responses[key] : null;
  final action = response is Map ? response['action'] : null;
  return action == 'decline' || action == 'cancel';
}

/// The result that asks the client for the elicitation `request`, keyed `key`.
@N@McpAnswer _@P@McpInputRequired(String key, Map<String, dynamic> request) => (
      result: <String, dynamic>{
        'inputRequests': <String, dynamic>{
          key: <String, dynamic>{'method': 'elicitation/create', 'params': request},
        },
        'resultType': 'input_required',
      },
      error: null,
    );

/// The result that asks the user where `error` is the arm that asks and the client can be asked,
/// `null` otherwise.
@N@McpAnswer? _@P@McpAsking(
  String tag,
  String wire,
  String content,
  String? answers,
  String? form,
  String doc,
  Object? error,
  Map<String, dynamic> params,
  bool declined,
) {
  if (error is! Map<String, dynamic>) return null;
  final Object? named = tag.isEmpty ? error[wire] : (error[tag] == wire ? error : null);
  if (named is! Map<String, dynamic>) return null;
  final Object? held = content.isEmpty ? named : named[content];
  if (held is! Map<String, dynamic>) return null;
  final message = held['message'];
  if (answers != null) {
    if (declined || !_@P@McpElicits(params, 'form')) return null;
    return _@P@McpInputRequired(answers, <String, dynamic>{
      'message': message is String ? message : doc,
      'mode': 'form',
      'requestedSchema': jsonDecode(form ?? '{}'),
    });
  }
  final url = held['url'];
  if (url is! String || message is! String) return null;
  if (_@P@McpDismissed(params, wire) || !_@P@McpElicits(params, 'url')) return null;
  return _@P@McpInputRequired(wire, <String, dynamic>{'message': message, 'mode': 'url', 'url': url});
}";

const CONTENT_HELPERS: &str = "/// The result of a tool that answers blocks.
@N@McpAnswer _@P@McpBlocks(List<Object> content) => (
      result: <String, dynamic>{'content': content, 'isError': false},
      error: null,
    );";

const MEDIA_HELPER: &str =
    "/// The image or audio block of `bytes`, where `contentType` says they are one.
@N@McpAnswer? _@P@McpMedia(List<int> bytes, String contentType) {
  final kind = contentType.startsWith('image/')
      ? 'image'
      : contentType.startsWith('audio/')
          ? 'audio'
          : null;
  if (kind == null) return null;
  return _@P@McpBlocks(<Object>[
    <String, dynamic>{'data': base64Encode(bytes), 'mimeType': contentType, 'type': kind},
  ]);
}";

const CAPTURED: &str =
    "/// What each placeholder of `segments` captures in `uri`: one non-empty run of text up to the
/// next `/`.
List<String>? _@P@McpCaptured(List<(String, bool)> segments, String uri) {
  var rest = uri;
  final captured = <String>[];
  for (final (text, placeholder) in segments) {
    if (placeholder) {
      final slash = rest.indexOf('/');
      final end = slash < 0 ? rest.length : slash;
      if (end == 0) return null;
      captured.add(rest.substring(0, end));
      rest = rest.substring(end);
    } else {
      if (!rest.startsWith(text)) return null;
      rest = rest.substring(text.length);
    }
  }
  return rest.isEmpty ? captured : null;
}";

const UNREAD: &str = "/// A request that would not read, or a handler that refused it: a `-32602`.
@N@McpAnswer _@P@McpUnread(@F@ fault) => (
      result: null,
      error: <String, dynamic>{
        'code': -32602,
        'data': <String, dynamic>{'fault': fault.toJson(), 'isServiceFault': true},
        'message': 'Invalid params',
      },
    );

@N@McpAnswer _@P@McpRefused(Object? error, String refusal) => (
      result: null,
      error: <String, dynamic>{'code': -32602, 'data': error, 'message': refusal},
    );";

/// What of the answer helpers the operations of a service call, so none is left unused.
struct Calls {
    declared: bool,
    empty: bool,
    ok: bool,
}

impl Calls {
    fn of(service: &ServiceDef) -> Self {
        let mut calls = Self {
            declared: false,
            empty: false,
            ok: false,
        };
        for operation in tools_of(service) {
            match &operation.outcome {
                OperationOutcome::OneWay => calls.empty = true,
                OperationOutcome::Reply {
                    success,
                    error: _error,
                } => {
                    calls.declared = true;
                    if is_unit_type(success) {
                        calls.empty = true;
                    } else {
                        calls.ok |= !is_content_list(operation);
                    }
                }
            }
        }
        calls
    }
}

/// What the methods of both kinds share: the doc, the name, the parameters, the arguments and
/// the names the call is made under.
struct MethodHead {
    arguments: String,
    call: String,
    doc: String,
    parameters: String,
    tool: String,
    wire: String,
}

/// The schema a read's refused message is walked against, and whether every mismatch is listed
/// or the first named alone.
struct Walked<'text> {
    every: bool,
    schema: &'text str,
}

/// The operations of `service` that are tools.
fn tools_of(service: &ServiceDef) -> impl Iterator<Item = &OperationDef> {
    service
        .operations
        .iter()
        .filter(|operation| operation.is_mcp_tool())
}

/// Whether the message sits under `value`, where it does not depend on the type the operation
/// names: `None` where `wrapped_{operation}()` answers it when the accessor runs.
const fn wrapped_at_expansion(operation: &OperationDef, shape: &HttpShape) -> Option<bool> {
    match &operation.inputs {
        OperationInputs::Named(_) if shape.header_in.is_empty() => None,
        OperationInputs::Named(_) => Some(true),
        OperationInputs::Empty | OperationInputs::Generated(_) => Some(false),
    }
}

fn wrapped_marker(operation: &OperationDef) -> String {
    format!("@WRAPPED:{}@", operation.mcp_tool_name())
}

fn wrapped_table(prefix: &str, side: &str, service: &ServiceDef) -> String {
    let entries: Vec<String> = tools_of(service)
        .filter(|operation| wrapped_at_expansion(operation, &HttpShape::of(operation)).is_none())
        .map(|operation| {
            format!(
                "  {}: {},",
                quoted(operation.mcp_tool_name()),
                wrapped_marker(operation)
            )
        })
        .collect();
    if entries.is_empty() {
        return String::new();
    }
    format!(
        "const _{prefix}Mcp{side}Wrapped = <String, bool>{{\n{}\n}};\n\n",
        entries.join("\n")
    )
}

/// `template` with each place a service that declares groups writes more than one that declares
/// none filled in for the one it is.
/// The functions that answer this service alone, by the state its context leads to: the groups,
/// the skill source, both or neither.
fn server_alone(grouped: bool, sourced: bool) -> String {
    const SKILLS_DOC: &str = "/// `skills` lists and serves the skills kept outside the program.\n";
    const SKILLS_PARAMETER: &str = "  required @N@McpSkillSource<Ctx> skills,\n";
    match (grouped, sourced) {
        (false, false) => SERVER_ALONE.to_owned(),
        (true, false) => SERVER_ALONE_GROUPED.to_owned(),
        (false, true) => SERVER_ALONE_GROUPED
            .replace(
                "/// `groups` keeps the groups that are on for each caller.\n",
                SKILLS_DOC,
            )
            .replace(
                "  required @N@McpGroupState<Ctx> groups,\n",
                SKILLS_PARAMETER,
            )
            .replace("{required groups, changes}", "{required skills, changes}")
            .replace(
                "groups: groups, changes: changes",
                "skills: skills, changes: changes",
            )
            .replace(
                "        groups: groups,\n        changes: changes,",
                "        skills: skills,\n        changes: changes,",
            ),
        (true, true) => SERVER_ALONE_GROUPED
            .replace(
                "/// `groups` keeps the groups that are on for each caller.\n",
                &format!(
                    "/// `groups` keeps the groups that are on for each caller.\n{SKILLS_DOC}"
                ),
            )
            .replace(
                "  required @N@McpGroupState<Ctx> groups,\n",
                &format!("  required @N@McpGroupState<Ctx> groups,\n{SKILLS_PARAMETER}"),
            )
            .replace(
                "{required groups, changes}",
                "{required groups, required skills, changes}",
            )
            .replace(
                "groups: groups, changes: changes",
                "groups: groups, skills: skills, changes: changes",
            )
            .replace(
                "        groups: groups,\n        changes: changes,",
                "        groups: groups,\n        skills: skills,\n        changes: changes,",
            ),
    }
}

/// The types and functions of the skill source, for a service that declares `mcp(skill_source)`.
fn source_text(grouped: bool, named: &str, prefix: &str) -> String {
    let functions = SOURCE_FUNCTIONS
        .replace("@LISTSKILLSDESC@", &quoted(LIST_SKILLS_DESCRIPTION))
        .replace("@READSKILLDESC@", &quoted(READ_SKILL_DESCRIPTION))
        .replace("@GROUPSKILLDESC@", &quoted(SKILL_DESCRIPTION))
        .replace("@ISSUE@", &fault_issue_name(named))
        .replace(
            "@SOURCEGROUPSPARAM@",
            if grouped {
                "\n  List<String>? scopes,"
            } else {
                ""
            },
        )
        .replace(
            "@SOURCEGROUPREAD@",
            if grouped {
                "    final group = _@P@McpGroupSkill('resources/read', read, endpoint, scopes);\n    if (group != null) return _@P@McpSkillRead(group);\n"
            } else {
                ""
            },
        );
    filled(&functions, named, prefix)
}

/// `template` with each place a service that declares `mcp(skill_source)` writes more filled in for
/// the one it is, and nothing for one that declares none.
fn sourced_shaped(template: &str, grouped: bool, sourced: bool) -> String {
    let held = |text: &str| {
        if sourced {
            text.to_owned()
        } else {
            String::new()
        }
    };
    let answered = if sourced {
        template
            .replace("    var perCaller = items.isNotEmpty;\n", "")
            .replace(
                "        if (result['perCaller'] == true) perCaller = true;\n",
                "",
            )
            .replace(
                "perCaller || callerNamed ? '\"private\"' : '\"public\"'",
                "'\"private\"'",
            )
            .replace("perCaller ? '0' : '300000'", "'0'")
    } else {
        template.to_owned()
    };
    answered
        .replace("@HOSTSKILLSARG@", &held("required this.skills, "))
        .replace(
            "@HOSTSKILLSFIELD@",
            &held("\n\n  /// Lists and serves the skills kept outside the program.\n  final @N@McpSkillSource<Ctx> skills;"),
        )
        .replace("@SOURCEPARAM@", &held(",\n  _@P@McpSourcing sourcing"))
        .replace(
            "@SOURCEANSWER@",
            &held(
                &SOURCE_ANSWER
                    .replace("@SOURCETOOLSLIST@", if grouped { SOURCE_TOOLS_LIST } else { "" })
                    .replace("@SOURCEGROUPSARG@", if grouped { ", scopes" } else { "" }),
            ),
        )
        .replace("@SKILLTOOLS@", &held("..._@P@McpSkillTools(),\n        "))
        .replace("@SKILLSSOURCED@", &held(SKILLS_SOURCED))
        .replace("@CAPSOURCED@", &held(CAPABILITIES_SOURCED))
        .replace(
            "@SOURCECHECK@",
            if sourced { "" } else { "  _@P@McpSourceNone(endpoint);\n" },
        )
        .replace("@SOURCENONE@", if sourced { "" } else { SOURCE_NONE })
        .replace("@SOURCEARG@", &held(", sourcing"))
        .replace(
            "@HTTPSOURCING@",
            &held("  final sourcing = _@P@McpSourcingOf<Ctx>(skills, () => ctx);\n"),
        )
}

fn shaped(template: &str, grouped: bool, sourced: bool) -> String {
    sourced_shaped(
        &grouped_shaped(template, grouped, sourced),
        grouped,
        sourced,
    )
}

fn grouped_shaped(template: &str, grouped: bool, sourced: bool) -> String {
    let pick = |plain: &str, taught: &str| (if grouped { taught } else { plain }).to_owned();
    let contexted =
        |plain: &str, held: &str| (if grouped || sourced { held } else { plain }).to_owned();
    let serve_context = match (grouped, sourced) {
        (false, false) => String::new(),
        (true, false) => SERVE_CONTEXT_GROUPED.to_owned(),
        (false, true) => format!(
            "{}{SERVE_SOURCING}",
            SERVE_CONTEXT_GROUPED.replace(SERVE_GROUPING, "")
        ),
        (true, true) => format!("{SERVE_CONTEXT_GROUPED}{SERVE_SOURCING}"),
    };
    let http_tail = match (grouped, sourced) {
        (false, false) => HTTP_TAIL_PLAIN.to_owned(),
        (true, false) => HTTP_TAIL_GROUPED.to_owned(),
        (false, true) => HTTP_TAIL_GROUPED.replace(
            "  required @N@McpGroupState<Ctx> groups,\n",
            "  required @N@McpSkillSource<Ctx> skills,\n",
        ),
        (true, true) => HTTP_TAIL_GROUPED.replace(
            "  required @N@McpGroupState<Ctx> groups,\n",
            "  required @N@McpGroupState<Ctx> groups,\n  required @N@McpSkillSource<Ctx> skills,\n",
        ),
    };
    template
        .replace("@HOSTTYPE@", &contexted("", "<Ctx>"))
        .replace("@HOSTGROUPSARG@", &pick("", "required this.groups, "))
        .replace(
            "@HOSTGROUPSFIELD@",
            &pick(
                "",
                "\n\n  /// Keeps the groups that are on for each caller.\n  final @N@McpGroupState<Ctx> groups;",
            ),
        )
        .replace("@TOOLSLISTED@", &pick(GROUPS_NONE, ""))
        .replace("@GROUPSPARAM@", &pick("", ",\n  _@P@McpGroups groups"))
        .replace("@SEEN@", &pick("", "  await groups.seen();\n"))
        .replace("@CAPTAUGHT@", &pick("", CAPABILITIES_TAUGHT))
        .replace("@CAPLISTENED@", &pick("", CAPABILITIES_LISTENED))
        .replace("@GROUPANSWER@", &pick("", GROUP_ANSWER))
        .replace(
            "@SKILLENTRY@",
            &pick(
                "",
                "if (_@P@McpToolsListed(endpoint)) _@P@McpJson(_@P@McpGroupSkillEntry(_@P@McpHeldGroups(endpoint, scopes)))",
            ),
        )
        .replace(
            "@ENDPOINTCHECK@",
            &pick(
                "  _@P@McpGroupsNone(endpoint);\n",
                "  _@P@McpGroupsJoined(endpoint);\n",
            ),
        )
        .replace("@SERVECONTEXT@", &serve_context)
        .replace("@SERVENOTICE@", &pick("", SERVE_NOTICE_GROUPED))
        .replace(
            "@ANNOUNCEFIELD@",
            &pick("", "  bool _announcesTools = false;\n"),
        )
        .replace(
            "@ANNOUNCELISTEN@",
            &pick("", "  call._announcesTools = tools;\n"),
        )
        .replace(
            "@SERVEROUTE@",
            &contexted(
                SERVE_ROUTE_PLAIN,
                "(part, method, params) => route(context(), part, method, params)",
            ),
        )
        .replace("@GROUPARG@", &pick("", ", grouping"))
        .replace("@HTTPTAIL@", &http_tail)
        .replace(
            "@HTTPGROUPING@",
            &pick(
                "",
                "  final grouping = _@P@McpGrouping<Ctx>(groups, () => ctx);\n",
            ),
        )
}

/// The state manager of the groups, the memory state manager and the functions that answer for the
/// groups: what only a service that declares groups writes.
fn group_text(grouped: bool, named: &str, prefix: &str) -> String {
    if !grouped {
        return String::new();
    }
    let functions = GROUP_FUNCTIONS
        .replace("@LISTDESC@", &quoted(LIST_GROUPS_DESCRIPTION))
        .replace("@ENABLEDESC@", &quoted(ENABLE_GROUP_DESCRIPTION))
        .replace("@DISABLEDESC@", &quoted(DISABLE_GROUP_DESCRIPTION))
        .replace("@SKILLDESC@", &quoted(SKILL_DESCRIPTION))
        .replace("@SKILLHEAD@", &quoted(&skill_head()))
        .replace("@ISSUE@", &fault_issue_name(named));
    format!(
        "{}\n\n{}",
        filled(GROUP_TYPES, named, prefix),
        filled(&functions, named, prefix)
    )
}

/// The groups a service declares, and the group each tool that is in one belongs to, as the
/// members of the catalog write them.
fn group_tables(service: &ServiceDef) -> (String, String) {
    let groups = service
        .groups
        .iter()
        .map(|group| {
            format!(
                "({}, {})",
                quoted(&group.name),
                group
                    .description
                    .as_deref()
                    .map_or_else(|| "null".to_owned(), quoted)
            )
        })
        .collect::<Vec<_>>()
        .join(", ");
    let tools = tools_of(service)
        .filter_map(|operation| {
            let (group, _) = operation.mcp.group.as_ref()?;
            Some(format!(
                "{}: {}",
                quoted(operation.mcp_tool_name()),
                quoted(group)
            ))
        })
        .collect::<Vec<_>>()
        .join(", ");
    (groups, tools)
}

/// The scopes each tool that asks for one needs, as the catalog writes them.
fn tool_scope_table(service: &ServiceDef) -> String {
    ScopeTable::of(service)
        .tools
        .iter()
        .map(|(tool, needed)| {
            let scopes = needed
                .iter()
                .map(|scope| quoted(scope))
                .collect::<Vec<_>>()
                .join(", ");
            format!("{}: <String>[{scopes}]", quoted(tool))
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn filled(template: &str, named: &str, prefix: &str) -> String {
    template
        .replace("@P@", prefix)
        .replace("@N@", named)
        .replace("@NAMEQ@", &quoted(named))
}

/// The server text: the catalog, the route, the function that serves an endpoint, and its
/// dispatchers.
pub fn service_text(declared: &ServiceDef) -> String {
    let service = &declared.enveloped();
    let named = service.ident.to_string();
    let prefix = RenameRule::CamelCase.apply_to_variant(&named);
    let calls = Calls::of(service);
    let held = Resourced::of(service);
    let grouped = !service.groups.is_empty();
    let sourced = service.skill_source;
    let (groups, tool_groups) = group_tables(service);
    let mut published = vec![
        filled(&shaped(SERVER_HEAD, grouped, sourced), &named, &prefix)
            .replace("@GROUPS@", &groups)
            .replace("@TOOLGROUPS@", &tool_groups)
            .replace("@TOOLSCOPES@", &tool_scope_table(service))
            .replace(
                "@SKILLFILESDECL@\n",
                &skill_files_declaration(service, &prefix),
            )
            .replace(
                "@CAPABILITIES@",
                &capabilities_literal(service, &held, skilled(service)),
            )
            .replace("@SCOPES@\n", &scopes_table(&ScopeTable::of(service))),
        wrapped_table(&prefix, "Server", service)
            .trim_end()
            .to_owned(),
    ];
    if !service.operations.is_empty() {
        published.push(answer_helpers(&named, &prefix, &calls, &held, service));
    }
    if service
        .operations
        .iter()
        .any(|operation| operation.mcp.interview.is_some())
    {
        published.push(filled(INTERVIEW_HELPERS, &named, &prefix));
    }
    if service
        .operations
        .iter()
        .any(|operation| operation.mcp.content.is_some())
    {
        published.push(filled(CONTENT_HELPERS, &named, &prefix));
    }
    if service.operations.iter().any(is_content_pair) {
        published.push(filled(MEDIA_HELPER, &named, &prefix));
    }
    published.extend(tools_of(service).map(|operation| server_call(&named, &prefix, operation)));
    published.extend(resource_functions(service, &held, &named, &prefix));
    if service
        .operations
        .iter()
        .any(|operation| operation.mcp.task.is_some())
    {
        published.push(task_helpers(service, &named, &prefix));
    }
    published.push(route_fn(service, &held, &named, &prefix));
    published.push(group_text(grouped, &named, &prefix));
    if sourced {
        published.push(source_text(grouped, &named, &prefix));
    }
    if grouped || sourced || !dynamic_skills(service).is_empty() {
        published.push(filled(DIGEST, &named, &prefix));
    }
    published.push(filled(&server_alone(grouped, sourced), &named, &prefix));
    published
        .into_iter()
        .filter(|text| !text.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// The scopes `prompts/get` needs, by the name of the prompt.
fn prompt_scopes(table: &ScopeTable) -> String {
    if table.prompts.is_empty() {
        return String::new();
    }
    let mut text = String::from("  if (method == 'prompts/get') {\n    switch (name) {\n");
    for (prompt, scopes) in &table.prompts {
        let list = scopes
            .iter()
            .map(|scope| quoted(scope))
            .collect::<Vec<_>>()
            .join(", ");
        let _ = writeln!(
            text,
            "      case {}:\n        return const <String>[{list}];",
            quoted(prompt)
        );
    }
    text.push_str("    }\n  }\n");
    text
}

/// The scopes the task methods need, by the tool that started the task.
fn task_scopes(table: &ScopeTable) -> String {
    let list = |scopes: &[String]| {
        format!(
            "const <String>[{}]",
            scopes
                .iter()
                .map(|scope| quoted(scope))
                .collect::<Vec<_>>()
                .join(", ")
        )
    };
    let mut text = String::new();
    for (method, rows) in &table.tasks {
        let _ = writeln!(
            text,
            "  if (method == {} && name != null) {{\n    switch (name.split(':').first) {{",
            quoted(method)
        );
        for (tool, scopes) in rows {
            let _ = writeln!(
                text,
                "      case {}:\n        return {};",
                quoted(tool),
                list(scopes)
            );
        }
        text.push_str("    }\n  }\n");
    }
    text
}

fn scopes_table(table: &ScopeTable) -> String {
    let list = |scopes: &[String]| {
        format!(
            "const <String>[{}]",
            scopes
                .iter()
                .map(|scope| quoted(scope))
                .collect::<Vec<_>>()
                .join(", ")
        )
    };
    let mut text = String::new();
    if table.has_templates() {
        text.push_str(
            "  bool matches(String uri, List<(String, bool)> template) {\n    \
             var rest = uri;\n    \
             for (final (text, placeholder) in template) {\n      \
             if (placeholder) {\n        \
             final end = rest.indexOf('/');\n        \
             final stop = end < 0 ? rest.length : end;\n        \
             if (stop == 0) return false;\n        \
             rest = rest.substring(stop);\n      \
             } else if (rest.startsWith(text)) {\n        \
             rest = rest.substring(text.length);\n      \
             } else {\n        \
             return false;\n      \
             }\n    \
             }\n    \
             return rest.isEmpty;\n  \
             }\n\n",
        );
    }
    if !table.tools.is_empty() {
        text.push_str("  if (method == 'tools/call') {\n    switch (name) {\n");
        for (tool, scopes) in &table.tools {
            let _ = writeln!(
                text,
                "      case {}:\n        return {};",
                quoted(tool),
                list(scopes)
            );
        }
        text.push_str("    }\n  }\n");
    }
    text.push_str(&prompt_scopes(table));
    text.push_str(&task_scopes(table));
    if !table.reads.is_empty() {
        text.push_str("  if (method == 'resources/read' && name != null) {\n");
        for (uri, scopes) in &table.reads {
            match uri {
                ReadUri::Fixed(fixed) => {
                    let _ = writeln!(
                        text,
                        "    if (name == {}) return {};",
                        quoted(fixed),
                        list(scopes)
                    );
                }
                ReadUri::Template(parts) => {
                    let pairs: Vec<String> = parts
                        .iter()
                        .map(|(part, placeholder)| format!("({}, {placeholder})", quoted(part)))
                        .collect();
                    let _ = writeln!(
                        text,
                        "    if (matches(name, const <(String, bool)>[{}])) return {};",
                        pairs.join(", "),
                        list(scopes)
                    );
                }
            }
        }
        text.push_str("    return const <String>[];\n  }\n");
    }
    if let Some(scopes) = &table.listing {
        let _ = writeln!(
            text,
            "  if (method == 'resources/list') return {};",
            list(scopes)
        );
    }
    if !table.completions.is_empty() {
        text.push_str("  if (method == 'completion/complete' && name != null) {\n");
        for (uri, scopes) in &table.completions {
            let _ = writeln!(
                text,
                "    if (name == {}) return {};",
                quoted(uri),
                list(scopes)
            );
        }
        text.push_str("  }\n");
    }
    text
}

/// The Dart that answers the fault of a message its read refused, as the Rust dispatcher answers
/// it from the arguments read out of a value: a key of a map keyed by a number that serde refuses as
/// text that is not the document names no field, a `Result` of other than one key names the path
/// the read refused at, and every other refusal names the path of each value the message does not read at, from the JSON schema the catalog holds for it:
/// the first one, or with `every` all of them, a key of `passed` read past at the top. A refusal
/// the schema finds no such value for, `1.0` or `-0` for an integer, names the path the read
/// refused at, and one inside a flattened member names the holder the read refused at, as serde
/// does.
fn unread_helpers(named: &str, prefix: &str) -> String {
    let fields = fault_fields_typescript_name(named);
    let issue = fault_issue_name(named);
    format!(
        "{fields} _{prefix}McpUnreadFault(String operation, Object refused, Object? schema, Object? source, \
         {{List<String> passed = const <String>[], bool every = false}}) {{\n  \
         final detail = refused is FormatException ? refused.message : '$refused';\n  \
         if ({keys}.contains(detail)) return _{prefix}McpFault({named}FaultKind.undeserializablePayload, operation, detail);\n  \
         final found = <(String, String)>[];\n  \
         _{prefix}McpMismatches(schema, source, null, passed, const <String>[], found);\n  \
         final read = _{prefix}WsRefusedAt(refused);\n  \
         final holder = read != null && found.isNotEmpty && found.first.$1.startsWith('$read.');\n  \
         if (holder) found.removeWhere((entry) => entry.$1.startsWith('$read.'));\n  \
         final at = detail == '{EXPECTED_VALUE}' || found.isEmpty || holder ? read : null;\n  \
         if (at != null) found..removeWhere((entry) => entry.$1 == at)..insert(0, (at, detail));\n  \
         if (found.isEmpty || found.first.$1.isEmpty) {{\n    \
         return _{prefix}McpFailedValidation(operation, [{issue}(detail: detail)]);\n  \
         }}\n  \
         final issues = <{issue}>[{issue}(detail: detail, field: found.first.$1)];\n  \
         if (every) {{\n    \
         for (final (at, said) in found.skip(1)) {{\n      \
         issues.add({issue}(detail: said, field: at.isEmpty ? null : at));\n    \
         }}\n  \
         }}\n  \
         return _{prefix}McpFailedValidation(operation, issues);\n\
         }}\n\n\
         {walk}",
        keys = not_a_document_keys(),
        walk = mismatch_walk(prefix),
    )
}

/// The Dart that walks a JSON schema beside the value a message refused, collecting each value the
/// schema does not match.
fn mismatch_walk(prefix: &str) -> String {
    format!(
        "void _{prefix}McpMismatches(Object? schema, Object? value, Object? defs, List<String> passed, List<String> at, \
         List<(String, String)> found) {{\n  \
         if (schema is! Map) return;\n  \
         defs ??= schema['\\$defs'];\n  \
         void refuse(List<String> steps, String said) => found.add((steps.join('.'), said));\n  \
         final reference = schema['\\$ref'];\n  \
         if (reference is String) {{\n    \
         _{prefix}McpMismatches(defs is Map ? defs[reference.substring(reference.lastIndexOf('/') + 1)] : null, value, defs, passed, at, found);\n    \
         return;\n  \
         }}\n  \
         final alternatives = schema['anyOf'];\n  \
         if (alternatives is List) {{\n    \
         if (value == null) return;\n    \
         List<(String, String)>? named;\n    \
         for (final alternative in alternatives) {{\n      \
         if (alternative is Map && alternative['type'] == 'null') continue;\n      \
         final own = <(String, String)>[];\n      \
         _{prefix}McpMismatches(alternative, value, defs, passed, at, own);\n      \
         if (own.isEmpty) return;\n      \
         named ??= own;\n    \
         }}\n    \
         if (named != null) found.addAll(named);\n    \
         return;\n  \
         }}\n  \
         final allowed = schema['enum'];\n  \
         if (allowed is List && !allowed.contains(value)) {{\n    \
         refuse(at, 'invalid value, expected one of the listed values');\n    \
         return;\n  \
         }}\n  \
         switch (schema['type']) {{\n    \
         case 'object':\n      \
         if (value is! Map) {{\n        \
         refuse(at, 'invalid type, expected an object');\n        \
         return;\n      \
         }}\n      \
         final properties = schema['properties'];\n      \
         final others = schema['additionalProperties'];\n      \
         for (final entry in value.entries) {{\n        \
         final key = '${{entry.key}}';\n        \
         if (passed.contains(key)) continue;\n        \
         final declared = properties is Map && properties.containsKey(entry.key);\n        \
         if (!declared && others == false) {{\n          \
         refuse(<String>[...at, key], 'unknown field `$key`');\n          \
         continue;\n        \
         }}\n        \
         _{prefix}McpMismatches(declared ? properties[entry.key] : others, entry.value, defs, const <String>[], <String>[...at, key], found);\n      \
         }}\n      \
         final required = schema['required'];\n      \
         if (required is List) {{\n        \
         for (final key in required) {{\n          \
         if (!value.containsKey(key) && !passed.contains(key)) refuse(<String>[...at, '$key'], 'missing field `$key`');\n        \
         }}\n      \
         }}\n    \
         case 'array':\n      \
         if (value is! List) {{\n        \
         refuse(at, 'invalid type, expected an array');\n        \
         return;\n      \
         }}\n      \
         for (var index = 0; index < value.length; index += 1) {{\n        \
         _{prefix}McpMismatches(schema['items'], value[index], defs, const <String>[], <String>[...at, '$index'], found);\n      \
         }}\n    \
         case 'string':\n      \
         if (value is! String) refuse(at, 'invalid type, expected a string');\n    \
         case 'integer':\n      \
         if (!(value is int || (value is double && value == value.truncateToDouble()))) refuse(at, 'invalid type, expected an integer');\n    \
         case 'number':\n      \
         if (value is! num) refuse(at, 'invalid type, expected a number');\n    \
         case 'boolean':\n      \
         if (value is! bool) refuse(at, 'invalid type, expected a boolean');\n  \
         }}\n\
         }}",
    )
}

/// The Dart set literal of serde's words for a number map key that is text that is not the
/// document.
fn not_a_document_keys() -> String {
    let said = NOT_A_DOCUMENT_KEY
        .map(|said| format!("'{said}'"))
        .join(", ");
    format!("const <String>{{{said}}}")
}

/// The Dart that finds the JSON schema of a tool or a prompt in the catalog.
fn schema_lookups(prefix: &str, tools: bool, service: &ServiceDef) -> String {
    let mut text = String::new();
    if tools {
        let _ = write!(
            text,
            "\n\nObject? _{prefix}McpMessageSchema(String tool, bool wrapped) {{\n  \
             for (final written in {prefix}McpCatalog.tools) {{\n    \
             final parsed = jsonDecode(written);\n    \
             if (parsed is Map && parsed['name'] == tool) {{\n      \
             final schema = parsed['inputSchema'];\n      \
             if (wrapped && schema is Map && schema['properties'] is Map) {{\n        \
             final held = (schema['properties'] as Map)['value'];\n        \
             return held is Map ? <Object?, Object?>{{...held, '\\$defs': schema['\\$defs']}} : held;\n      \
             }}\n      \
             return schema;\n    \
             }}\n  \
             }}\n  \
             return null;\n\
             }}"
        );
    }
    if service.operations.iter().any(OperationDef::is_mcp_prompt) {
        let _ = write!(
            text,
            "\n\nObject? _{prefix}McpPromptSchema(String prompt) {{\n  \
             for (final written in {prefix}McpCatalog.prompts) {{\n    \
             final parsed = jsonDecode(written);\n    \
             if (parsed is Map && parsed['name'] == prompt && parsed['arguments'] is List) {{\n      \
             final arguments = (parsed['arguments'] as List).whereType<Map>().toList();\n      \
             return <String, dynamic>{{\n        \
             'type': 'object',\n        \
             'properties': <String, dynamic>{{for (final argument in arguments) '${{argument['name']}}': <String, dynamic>{{'type': 'string'}}}},\n        \
             'required': <String>[for (final argument in arguments) if (argument['required'] == true) '${{argument['name']}}'],\n      \
             }};\n    \
             }}\n  \
             }}\n  \
             return null;\n\
             }}"
        );
    }
    if reads_templates(service) {
        let _ = write!(
            text,
            "\n\n/// The schema of the message each resource template reads, as the JSON text Rust wrote.\n\
             const _{prefix}McpReadInputs = <String>[{READS_MARKER}];\n\n\
             Object? _{prefix}McpReadSchema(String operation) {{\n  \
             for (final written in _{prefix}McpReadInputs) {{\n    \
             final parsed = jsonDecode(written);\n    \
             if (parsed is Map && parsed['name'] == operation) return parsed['input'];\n  \
             }}\n  \
             return null;\n\
             }}"
        );
    }
    text
}

/// Whether a resource template of the service reads a message, which a refused read is walked
/// against.
fn reads_templates(service: &ServiceDef) -> bool {
    service.operations.iter().any(|operation| {
        operation
            .mcp
            .resource
            .as_ref()
            .is_some_and(McpResourceUri::is_template)
    })
}

fn answer_helpers(
    named: &str,
    prefix: &str,
    calls: &Calls,
    held: &Resourced<'_>,
    service: &ServiceDef,
) -> String {
    let tools = tools_of(service).next().is_some();
    let panics =
        calls.declared || held.any() || service.operations.iter().any(OperationDef::is_mcp_prompt);
    let fields = fault_fields_typescript_name(named);
    let issue = fault_issue_name(named);
    let mut text = format!(
        "{fields} _{prefix}McpFault({named}FaultKind kind, String operation, String detail) =>\n    \
         {fields}(detail: detail, kind: kind, operation: operation);\n\n\
         {fields} _{prefix}McpFailedValidation(String operation, List<{issue}> issues) =>\n    \
         {fields}(issues: issues, kind: {named}FaultKind.failedValidation, operation: operation);"
    );
    text.push_str("\n\n");
    text.push_str(&unread_helpers(named, prefix));
    text.push_str(&schema_lookups(prefix, tools, service));
    if tools {
        let _ = write!(
            text,
            "\n\n{named}McpAnswer _{prefix}McpFailed(String text) => (\n  \
             result: <String, dynamic>{{\n    \
             'content': <Object>[<String, dynamic>{{'text': text, 'type': 'text'}}],\n    \
             'isError': true,\n  \
             }},\n  \
             error: null,\n\
             );\n\n\
             {named}McpAnswer _{prefix}McpFaultResult({fields} fault) =>\n    \
             _{prefix}McpFailed(_{prefix}McpJson(<String, dynamic>{{'fault': fault.toJson(), 'isServiceFault': true}}));"
        );
    }
    if calls.empty {
        let _ = write!(
            text,
            "\n\n{named}McpAnswer _{prefix}McpEmpty() => (\n  \
             result: <String, dynamic>{{'content': <Object>[], 'isError': false}},\n  \
             error: null,\n\
             );"
        );
    }
    if tools_of(service).any(|operation| matches!(operation.outcome, OperationOutcome::OneWay)) {
        let _ = write!(
            text,
            "\n\nvoid _{prefix}McpToStderr({named}FaultFields fault) => stderr.writeln(_{prefix}McpJson(fault.toJson()));"
        );
    }
    if calls.ok {
        let _ = write!(
            text,
            "\n\n{named}McpAnswer _{prefix}McpOk(Object? structured) => (\n  \
             result: <String, dynamic>{{\n    \
             'content': <Object>[<String, dynamic>{{'text': _{prefix}McpJson(structured), 'type': 'text'}}],\n    \
             'isError': false,\n    \
             'structuredContent': structured,\n  \
             }},\n  \
             error: null,\n\
             );"
        );
    }
    if calls.declared {
        let _ = write!(
            text,
            "\n\n{named}McpAnswer _{prefix}McpDeclared(Object? error) => _{prefix}McpFailed(_{prefix}McpJson(error));"
        );
    }
    if panics {
        let _ = write!(
            text,
            "\n\n{named}McpAnswer _{prefix}McpPanic(String tool, String operation, String detail) => (\n  \
             result: null,\n  \
             error: <String, dynamic>{{\n    \
             'code': -32603,\n    \
             'data': <String, dynamic>{{\n      \
             'fault': _{prefix}McpFault({named}FaultKind.handlerPanic, operation, detail).toJson(),\n      \
             'isServiceFault': true,\n    \
             }},\n    \
             'message': '$tool: $detail',\n  \
             }},\n\
             );"
        );
    }
    text
}

fn pascal(operation: &OperationDef) -> String {
    RenameRule::PascalCase.apply_to_field(&written(&operation.ident))
}

fn source_expr(prefix: &str, operation: &OperationDef, shape: &HttpShape) -> String {
    match wrapped_at_expansion(operation, shape) {
        Some(true) => "members['value']".to_owned(),
        Some(false) if shape.header_in.is_empty() => "members".to_owned(),
        Some(false) => {
            let kept = shape
                .header_in
                .iter()
                .map(|header| format!("entry.key != {}", quoted(&header.name)))
                .collect::<Vec<_>>()
                .join(" && ");
            format!(
                "<String, dynamic>{{for (final entry in members.entries) if ({kept}) entry.key: entry.value}}"
            )
        }
        None => format!(
            "(_{prefix}McpServerWrapped[{}]! ? members['value'] : members)",
            quoted(operation.mcp_tool_name())
        ),
    }
}

/// The Dart expression telling whether the message of a tool sits under the `value` key, and the
/// statement refusing a call that holds none where it must.
fn wrapped_check(
    named: &str,
    prefix: &str,
    operation: &OperationDef,
    shape: &HttpShape,
) -> (String, String) {
    let tool = quoted(operation.mcp_tool_name());
    let known = wrapped_at_expansion(operation, shape);
    let wrapped = known.map_or_else(
        || format!("_{prefix}McpServerWrapped[{tool}]!"),
        |under| under.to_string(),
    );
    let absent = match known {
        Some(false) => return (wrapped, String::new()),
        Some(true) => "!members.containsKey('value')".to_owned(),
        None => format!("{wrapped} && !members.containsKey('value')"),
    };
    let refusal = format!(
        "if ({absent}) {{\n    \
         return _{prefix}McpFaultResult(\n      \
         _{prefix}McpFailedValidation({tool}, [{issue}(detail: 'missing field `value`', field: 'value')]),\n    \
         );\n  \
         }}\n  ",
        issue = fault_issue_name(named),
    );
    (wrapped, refusal)
}

/// The arguments of `_McpUnreadFault` that list every mismatch of a tool's message, read past the
/// keys read apart from it.
fn every_mismatch(operation: &OperationDef) -> String {
    let passed: Vec<String> = read_apart(operation)
        .iter()
        .map(|key| quoted(key))
        .collect();
    format!("passed: const <String>[{}], every: true", passed.join(", "))
}

fn server_call(named: &str, prefix: &str, operation: &OperationDef) -> String {
    let shape = HttpShape::of(operation);
    let tool = quoted(operation.mcp_tool_name());
    let call = dart_call(operation);
    let req_ty = message_dart_typename(operation);
    let source = source_expr(prefix, operation, &shape);
    let (wrapped, missing_value) = wrapped_check(named, prefix, operation, &shape);
    let decode = message_decode(operation, "source");
    let placing = message_placing(operation, "source");
    let kind = format!("{named}FaultKind");
    let mut text = format!(
        "Future<{named}McpAnswer> _{prefix}McpCall{op}<Ctx>(\n  \
         {named}Handlers<Ctx> handlers,\n  \
         Ctx ctx,\n  \
         Map<String, dynamic> params,\n  \
         Object? arguments,{fault_param}\n\
         ) async {{\n  \
         final Map<String, dynamic> members;\n  \
         if (arguments is Map<String, dynamic>) {{\n    \
         members = arguments;\n  \
         }} else if (arguments == null) {{\n    \
         members = <String, dynamic>{{}};\n  \
         }} else {{\n    \
         return _{prefix}McpFaultResult(\n      \
         _{prefix}McpFault({kind}.undeserializablePayload, {tool}, 'the arguments are not an object'),\n    \
         );\n  \
         }}\n\
         {answers}  \
         {missing_value}  \
         final dynamic source = {source};\n  \
         final {req_ty} decoded;\n  \
         try {{\n    \
         decoded = {decode};\n  \
         }} catch (rejected) {{\n    \
         final listed = _{prefix}WsRefusal(rejected);\n    \
         if (listed != null) {{\n      \
         return _{prefix}McpFaultResult(\n        \
         _{prefix}McpFailedValidation({tool}, _{prefix}WsRefusedIssues(rejected{placing})),\n      \
         );\n    \
         }}\n    \
         return _{prefix}McpFaultResult(_{prefix}McpUnreadFault({tool}, rejected, _{prefix}McpMessageSchema({tool}, {wrapped}), source, {every}));\n  \
         }}\n",
        op = pascal(operation),
        every = every_mismatch(operation),
        answers = answers_stmt(named, prefix, operation),
        fault_param = if matches!(operation.outcome, OperationOutcome::OneWay) {
            format!("\n  void Function({named}FaultFields fault)? onFault,")
        } else {
            String::new()
        },
    );
    let mut locals = Vec::new();
    for header in &shape.header_in {
        let parameter = dart_parameter(&header.parameter);
        let name = quoted(&header.name);
        let decoded = dart_json_decode(&header.ty, &format!("members[{name}]"));
        let dart_ty = dart_type_of(&header.ty);
        let _ = write!(
            text,
            "  final {dart_ty} {parameter};\n  \
             try {{\n    \
             {parameter} = {decoded};\n  \
             }} catch (rejected) {{\n    \
             return _{prefix}McpFaultResult(\n      \
             _{prefix}McpFailedValidation({tool}, [{issue}(detail: '$rejected', field: {name})]),\n    \
             );\n  \
             }}\n",
            issue = fault_issue_name(named),
        );
        locals.push(parameter);
    }
    let header_args = header_call_args(&locals);
    match &operation.outcome {
        OperationOutcome::OneWay => {
            let _ = write!(
                text,
                "  try {{\n    \
             await handlers.{call}(ctx, decoded{header_args});\n  \
             }} catch (unexpected) {{\n    \
             (onFault ?? _{prefix}McpToStderr)(\n      \
             _{prefix}McpFault({kind}.handlerPanic, {tool}, '$unexpected'),\n    \
             );\n  \
             }}\n  \
             return _{prefix}McpEmpty();\n\
             }}"
            );
        }
        OperationOutcome::Reply {
            error: _error,
            success: _success,
        } => {
            text.push_str(&reply_tail(prefix, operation, &shape, &header_args));
        }
    }
    text
}

/// The call of a reply operation's handler, and the three ways it ends: an answer, its declared
/// error, or anything else it throws.
fn reply_tail(
    prefix: &str,
    operation: &OperationDef,
    shape: &HttpShape,
    header_args: &str,
) -> String {
    let OperationOutcome::Reply { error, success } = &operation.outcome else {
        return String::new();
    };
    let tool = quoted(operation.mcp_tool_name());
    let call = dart_call(operation);
    let error_ty = dart_type_of(error);
    let unit = is_unit_type(success);
    let awaited = guarded_call(
        &call,
        error,
        &shape.error_header_out,
        &format!("ctx, decoded{header_args}"),
    );
    let call_stmt = if unit {
        format!("{awaited};")
    } else {
        format!("final answered = {awaited};")
    };
    let (value_pre, value_expr, value_headers) = if unit {
        (String::new(), "null".to_owned(), None)
    } else {
        split_reply_record(
            "answered",
            "bodyOut",
            "headersOut",
            success,
            &shape.header_out,
        )
    };
    let ok = if is_content_list(operation) {
        format!("_{prefix}McpBlocks(<Object>[for (final block in answered) block.toJson()])")
    } else if unit {
        format!("_{prefix}McpEmpty()")
    } else if let Some(headers) = value_headers {
        format!("_{prefix}McpOk(<String, dynamic>{{'value': {value_expr}, ...{headers}}})")
    } else {
        format!("_{prefix}McpOk({value_expr})")
    };
    let (error_pre, error_expr, error_headers) = split_reply_record(
        "declared",
        "declaredHead",
        "errorHeadersOut",
        error,
        &shape.error_header_out,
    );
    let declared = error_headers.map_or_else(
        || error_expr.clone(),
        |headers| format!("<String, dynamic>{{'value': {error_expr}, ...{headers}}}"),
    );
    let (asking, declared_body) = asking_stmt(prefix, operation, &declared);
    let media = if is_content_pair(operation) {
        format!(
            "    final media = _{prefix}McpMedia(answered.$1, answered.$2);\n    \
             if (media != null) return media;\n"
        )
    } else {
        String::new()
    };
    format!(
        "  try {{\n    \
         {call_stmt}\n\
{value_pre}{media}    \
         return {ok};\n  \
         }} on {error_ty} catch (declared) {{\n\
{error_pre}{asking}    \
         return _{prefix}McpDeclared({declared_body});\n  \
         }} catch (unexpected) {{\n    \
         return _{prefix}McpPanic({tool}, {tool}, '$unexpected');\n  \
         }}\n\
         }}"
    )
}

/// Stands in the emitted text for the key serde tags the arm an operation asks with, and for the
/// name it writes the arm under and the key it holds the arm's members under: `part` is `TAG`, `WIRE`
/// or `CONTENT`.
fn arm_marker(operation: &OperationDef, part: &str) -> String {
    format!("@ARM_{part}:{}@", written(&operation.ident))
}

/// One `.replace` for the tag key, the wire name and the content key of the arm each interview operation asks with.
fn arm_replacements(declared: &ServiceDef) -> Vec<TokenStream> {
    declared
        .operations
        .iter()
        .filter(|operation| operation.mcp.interview.is_some())
        .flat_map(|operation| {
            [
                ("TAG", "mcp_arm_tag"),
                ("WIRE", "mcp_arm_wire"),
                ("CONTENT", "mcp_arm_content"),
            ]
            .map(|(part, head)| {
                let marker = arm_marker(operation, part);
                let method = format_ident!(
                    "{head}_{}",
                    written(&operation.ident),
                    span = operation.ident.span()
                );
                quote! { .replace(#marker, &literal(Self::#method())) }
            })
        })
        .collect()
}

/// Stands in the emitted text for the JSON text of the form `mcp_form_{operation}()` answers.
fn form_marker(operation: &OperationDef) -> String {
    format!("@FORM:{}@", written(&operation.ident))
}

/// The statements that read the answers of a retried form call into the arguments, ahead of the
/// message's own read.
fn answers_stmt(named: &str, prefix: &str, operation: &OperationDef) -> String {
    let Some(wire) = answers_key(operation) else {
        return String::new();
    };
    let key = quoted(&wire);
    let held = match &operation.inputs {
        OperationInputs::Generated(fields) => fields
            .iter()
            .find(|(field, _)| wire_key(field) == wire)
            .and_then(|(_, ty)| option_inner(ty)),
        OperationInputs::Empty | OperationInputs::Named(_) => None,
    };
    let read = held.map_or_else(String::new, |form| {
        format!(
            "      try {{\n        \
             {};\n      \
             }} catch (rejected) {{\n        \
             return _{prefix}McpFaultResult(\n          \
             _{prefix}McpFailedValidation({}, [{issue}(detail: '$rejected', field: {key})]),\n        );\n      \
             }}\n",
            dart_json_decode(form, "content"),
            quoted(&operation.wire_name),
            issue = fault_issue_name(named),
        )
    });
    format!(
        "  var declined = false;\n  \
         final responses = params['inputResponses'];\n  \
         final response = responses is Map<String, dynamic> ? responses[{key}] : null;\n  \
         if (response is Map<String, dynamic>) {{\n    \
         if (response['action'] == 'accept') {{\n      \
         final content = response['content'] ?? <String, dynamic>{{}};\n{read}      \
         members[{key}] = content;\n    \
         }} else {{\n      \
         members.remove({key});\n      \
         declined = true;\n    \
         }}\n  \
         }}\n"
    )
}

/// The statements that answer the result that asks, where the declared error is the arm that asks,
/// and the body the declared error is answered with otherwise.
fn asking_stmt(prefix: &str, operation: &OperationDef, declared: &str) -> (String, String) {
    let Some(interview) = operation.mcp.interview.as_ref() else {
        return (String::new(), declared.to_owned());
    };
    let answers = answers_key(operation).map_or_else(|| "null".to_owned(), |key| quoted(&key));
    let form = if interview.answers.is_some() {
        form_marker(operation)
    } else {
        "null".to_owned()
    };
    let declined = if interview.answers.is_some() {
        "declined"
    } else {
        "false"
    };
    let asking = format!(
        "    final Object? declaredBody = {declared};\n    \
         final asking = _{prefix}McpAsking({}, {}, {}, {answers}, {form}, {}, declaredBody, params, {declined});\n    \
         if (asking != null) return asking;\n",
        arm_marker(operation, "TAG"),
        arm_marker(operation, "WIRE"),
        arm_marker(operation, "CONTENT"),
        quoted(operation.doc.as_deref().unwrap_or_default()),
    );
    (asking, "declaredBody".to_owned())
}

/// The statements of the tasks route that call one of the operations a task tool names.
fn task_call(
    service: &ServiceDef,
    prefix: &str,
    start: &OperationDef,
    method: &str,
) -> Option<String> {
    let task = start.mcp.task.as_ref()?;
    let wanted = match method {
        "tasks/get" => task.get.as_deref(),
        "tasks/cancel" => task.cancel.as_deref(),
        _ => task.update.as_deref(),
    }?;
    let target = service
        .operations
        .iter()
        .find(|candidate| written(&candidate.ident) == wanted)?;
    let tool = quoted(start.mcp_tool_name());
    let calling = |arguments: &str| {
        format!(
            "_{prefix}McpCall{}(handlers, ctx, params, <String, dynamic>{{{arguments}}})",
            pascal(target)
        )
    };
    let body = match method {
        "tasks/get" => format!(
            "      return _{prefix}McpTaskAnswer(\n          {},\n          '{}: the service refused the task',\n          \
             (structured) => <String, dynamic>{{\
             ..._{prefix}McpTaskView(taskId, structured as Map<String, dynamic>),\
             'resultType': 'complete',\
             }});",
            calling("'value': held"),
            start.mcp_tool_name()
        ),
        "tasks/cancel" => format!(
            "      return _{prefix}McpTaskAnswer(\n          {},\n          '{}: the service refused to cancel the task',\n          \
             (structured) => <String, dynamic>{{}});",
            calling("'value': held"),
            start.mcp_tool_name()
        ),
        _ => {
            let OperationInputs::Generated(fields) = &target.inputs else {
                return None;
            };
            let keys: Vec<String> = fields
                .iter()
                .map(|(field, _)| quoted(&wire_key(field)))
                .collect();
            let [id_key, key_key, action_key, content_key] = keys.as_slice() else {
                return None;
            };
            let arguments = format!(
                "{id_key}: held, {key_key}: key, {action_key}: given['action'] is String ? given['action'] : '', \
                 if (given.containsKey('content')) {content_key}: _{prefix}McpJson(given['content'])"
            );
            format!(
                "      final responses = params['inputResponses'];\n      \
                 if (responses is! Map<String, dynamic>) {{\n        \
                 return (result: null, error: <String, dynamic>{{'code': -32602, 'message': 'Invalid params: tasks/update needs `inputResponses`'}});\n      \
                 }}\n      \
                 for (final key in responses.keys.toList()..sort()) {{\n        \
                 final response = responses[key];\n        \
                 final given = response is Map<String, dynamic> ? response : <String, dynamic>{{}};\n        \
                 final answered = await _{prefix}McpTaskAnswer(\n            {},\n            '{}: the service refused the answer',\n            \
                 (structured) => <String, dynamic>{{}});\n        \
                 if (answered.error != null) return answered;\n      \
                 }}\n      \
                 return (result: <String, dynamic>{{}}, error: null);",
                calling(&arguments),
                start.mcp_tool_name()
            )
        }
    };
    Some(format!("    case ({}, {tool}):\n{body}\n", quoted(method)))
}

/// What the tasks route and the tool that starts a task share: whether the client declared the
/// extension, the handle a declared client receives, and the answer of a task method.
fn task_helpers(service: &ServiceDef, named: &str, prefix: &str) -> String {
    let mut cases = String::new();
    for start in service
        .operations
        .iter()
        .filter(|operation| operation.mcp.task.is_some())
    {
        for method in ["tasks/get", "tasks/cancel", "tasks/update"] {
            if let Some(text) = task_call(service, prefix, start, method) {
                cases.push_str(&text);
            }
        }
    }
    format!(
        "/// Whether the client declared the tasks extension.\n\
         bool _{prefix}McpDeclaresTasks(Map<String, dynamic> params) {{\n  \
         final meta = params['_meta'];\n  \
         final capabilities = meta is Map ? meta['io.modelcontextprotocol/clientCapabilities'] : null;\n  \
         final extensions = capabilities is Map ? capabilities['extensions'] : null;\n  \
         return extensions is Map && extensions['io.modelcontextprotocol/tasks'] is Map;\n\
         }}\n\n\
         /// The answer of the tool that starts a task: the task a declared client receives, and the\n\
         /// handle as a structured value for any other.\n\
         Future<{named}McpAnswer> _{prefix}McpTaskStart(Future<{named}McpAnswer> answering, String tool, Map<String, dynamic> params) async {{\n  \
         final answered = await answering;\n  \
         final result = answered.result;\n  \
         if (answered.error != null || result is! Map<String, dynamic> || result['isError'] == true || !_{prefix}McpDeclaresTasks(params)) {{\n    \
         return answered;\n  \
         }}\n  \
         final handle = Map<String, dynamic>.of(result['structuredContent'] as Map<String, dynamic>);\n  \
         handle['taskId'] = '$tool:${{handle['taskId']}}';\n  \
         handle['resultType'] = 'task';\n  \
         return (result: handle, error: null);\n\
         }}\n\n\
         /// The answer of a task method: what `success` makes of the structured value of the tool it\n\
         /// calls, or the `-32602` of the fault or declared error that tool answered.\n\
         Future<{named}McpAnswer> _{prefix}McpTaskAnswer(\n    \
         Future<{named}McpAnswer> answering,\n    \
         String refusal,\n    \
         Object? Function(Object? structured) success,\n\
         ) async {{\n  \
         final answered = await answering;\n  \
         final result = answered.result;\n  \
         if (answered.error != null || result is! Map<String, dynamic>) return answered;\n  \
         if (result['isError'] != true) return (result: success(result['structuredContent']), error: null);\n  \
         final parsed = jsonDecode(((result['content'] as List).first as Map<String, dynamic>)['text'] as String);\n  \
         final fault = parsed is Map<String, dynamic> && parsed['isServiceFault'] == true;\n  \
         return (\n    \
         result: null,\n    \
         error: <String, dynamic>{{'code': -32602, 'data': parsed, 'message': fault ? 'Invalid params' : refusal}},\n  \
         );\n\
         }}\n\n\
         /// Answers `tasks/get`, `tasks/cancel` and `tasks/update` for the tasks the tools of this service\n\
         /// start, and `null` for a task another tool started.\n\
         Future<{named}McpAnswer?> _{prefix}McpTasks<Ctx>(\n    \
         {named}Handlers<Ctx> handlers,\n    \
         Ctx ctx,\n    \
         String method,\n    \
         Map<String, dynamic> params,\n\
         ) async {{\n  \
         final taskId = params['taskId'];\n  \
         final colon = taskId is String ? taskId.indexOf(':') : -1;\n  \
         if (taskId is! String || colon < 0) return null;\n  \
         final tool = taskId.substring(0, colon);\n  \
         final held = taskId.substring(colon + 1);\n  \
         switch ((method, tool)) {{\n{cases}  \
         default:\n      \
         return null;\n  \
         }}\n\
         }}"
    )
}

/// `create{Service}McpRoute`: answers `tools/call` for the tool each operation names, and the
/// resource, listing and completion requests for the operations that are those.
fn route_fn(service: &ServiceDef, held: &Resourced<'_>, named: &str, prefix: &str) -> String {
    let preamble = format!(
        "/// Answers the requests of this service on an endpoint shared by several, and `null` for a\n\
         /// request it does not own.\n\
         Future<{named}McpAnswer?> Function(Ctx ctx, String method, Map<String, dynamic> params)\n    \
         create{named}McpRoute<Ctx>({named}Handlers<Ctx> handlers, [void Function({named}FaultFields fault)? onFault]) =>"
    );
    if service.operations.is_empty() {
        return format!("{preamble}\n        (ctx, method, params) async => null;");
    }
    let mut cases = String::new();
    let tools: Vec<&OperationDef> = tools_of(service).collect();
    if !tools.is_empty() {
        let mut arms = String::new();
        for operation in tools {
            let fault_argument = if matches!(operation.outcome, OperationOutcome::OneWay) {
                ", onFault"
            } else {
                ""
            };
            let call = format!(
                "_{prefix}McpCall{}(handlers, ctx, params, params['arguments']{fault_argument})",
                pascal(operation)
            );
            let returned = if operation.mcp.task.is_some() {
                format!(
                    "_{prefix}McpTaskStart({call}, {}, params)",
                    quoted(operation.mcp_tool_name())
                )
            } else {
                call
            };
            let _ = writeln!(
                arms,
                "            case {}:\n              return {returned};",
                quoted(operation.mcp_tool_name()),
            );
        }
        let _ = write!(
            cases,
            "        case 'tools/call':\n          switch (params['name']) {{\n{arms}            \
             default:\n              return null;\n          }}\n"
        );
    }
    if held.reads().next().is_some() || skilled(service) {
        let _ = write!(
            cases,
            "        case 'resources/read':\n          final uri = params['uri'];\n          \
             return uri is String ? _{prefix}McpRead<Ctx>(handlers, ctx, uri) : null;\n"
        );
    }
    if skilled(service) {
        let _ = write!(
            cases,
            "        case 'skills/get':\n          return _{prefix}McpSkillGet<Ctx>(handlers, ctx, params);\n        \
             case 'skills/list':\n          return _{prefix}McpSkillList<Ctx>(handlers, ctx);\n"
        );
    }
    if held.listing.is_some() {
        let _ = write!(
            cases,
            "        case 'resources/list':\n          \
             return _{prefix}McpList<Ctx>(handlers, ctx, params['cursor']);\n"
        );
    }
    if service
        .operations
        .iter()
        .any(|operation| operation.mcp.task.is_some())
    {
        let _ = write!(
            cases,
            "        case 'tasks/get' || 'tasks/cancel' || 'tasks/update':\n          \
             return _{prefix}McpTasks<Ctx>(handlers, ctx, method, params);\n"
        );
    }
    if service.operations.iter().any(OperationDef::is_mcp_prompt) {
        let _ = write!(
            cases,
            "        case 'prompts/get':\n          \
             return _{prefix}McpGetPrompt<Ctx>(handlers, ctx, params);\n"
        );
    }
    if !held.completions.is_empty() {
        let _ = write!(
            cases,
            "        case 'completion/complete':\n          \
             return _{prefix}McpComplete<Ctx>(handlers, ctx, params);\n"
        );
    }
    format!(
        "{preamble}\n        \
         (ctx, method, params) async {{\n      \
         switch (method) {{\n\
{cases}        \
         default:\n          \
         return null;\n      \
         }}\n    \
         }};"
    )
}

/// The `capabilities` the catalog lists, as the literals of their JSON text.
fn capabilities_literal(service: &ServiceDef, held: &Resourced<'_>, skilled: bool) -> String {
    let mut capabilities = vec![quoted("{\"tools\":{}}")];
    if service.operations.iter().any(OperationDef::is_mcp_prompt) {
        capabilities.push(quoted("{\"prompts\":{}}"));
    }
    if held.is_served() || skilled {
        capabilities.push(quoted("{\"resources\":{}}"));
    }
    if skilled {
        capabilities.push(quoted(
            "{\"extensions\":{\"io.modelcontextprotocol/skills\":{}}}",
        ));
    }
    if !held.completions.is_empty() {
        capabilities.push(quoted("{\"completions\":{}}"));
    }
    if service
        .operations
        .iter()
        .any(|operation| operation.mcp.task.is_some())
    {
        capabilities.push(quoted(
            "{\"extensions\":{\"io.modelcontextprotocol/tasks\":{}}}",
        ));
    }
    capabilities.join(", ")
}

/// Whether the service ships a skills folder or has an operation that writes a skill.
fn skilled(service: &ServiceDef) -> bool {
    service.skills.is_some() || !dynamic_skills(service).is_empty()
}

/// The operations that write a skill at run time.
fn dynamic_skills(service: &ServiceDef) -> Vec<&OperationDef> {
    service
        .operations
        .iter()
        .filter(|operation| operation.mcp.skill.is_some())
        .collect()
}

/// The constant that holds the files of the skills folder, over the marker the accessor fills.
fn skill_files_declaration(service: &ServiceDef, prefix: &str) -> String {
    if service.skills.is_none() {
        return String::new();
    }
    format!(
        "/// The content `resources/read` answers for each file of the skills folder, as JSON text, by URI.\n\
         const _{prefix}McpSkillFiles = <String, String>{{{SKILL_FILES_MARKER}}};\n\n"
    )
}

/// `McpResource` and `McpResourcePage`, which a listing answers and the Rust service module
/// declares.
pub fn page_types(service: &ServiceDef) -> String {
    if !service
        .operations
        .iter()
        .any(|operation| operation.mcp.list_resources)
    {
        return String::new();
    }
    "/// One resource of a listing, as `resources/list` writes it.
class @N@McpResource {
  @N@McpResource({required this.uri, required this.name, this.title, this.description, this.mimeType, this.size});

  factory @N@McpResource.fromJson(Map<String, dynamic> json) => @N@McpResource(
        uri: json['uri'] as String,
        name: json['name'] as String,
        title: json['title'] as String?,
        description: json['description'] as String?,
        mimeType: json['mimeType'] as String?,
        size: json['size'] as int?,
      );

  final String uri;
  final String name;
  final String? title;
  final String? description;
  final String? mimeType;
  final int? size;

  Map<String, dynamic> toJson() => <String, dynamic>{
        'uri': uri,
        'name': name,
        if (title != null) 'title': title,
        if (description != null) 'description': description,
        if (mimeType != null) 'mimeType': mimeType,
        if (size != null) 'size': size,
      };
}

/// One page of `resources/list`, with the cursor of the next where there is one.
class @N@McpResourcePage {
  @N@McpResourcePage({required this.resources, this.nextCursor});

  factory @N@McpResourcePage.fromJson(Map<String, dynamic> json) => @N@McpResourcePage(
        resources: [
          for (final resource in json['resources'] as List<dynamic>)
            @N@McpResource.fromJson(resource as Map<String, dynamic>),
        ],
        nextCursor: json['nextCursor'] as String?,
      );

  final List<@N@McpResource> resources;
  final String? nextCursor;

  Map<String, dynamic> toJson() => <String, dynamic>{
        'resources': [for (final resource in resources) resource.toJson()],
        if (nextCursor != null) 'nextCursor': nextCursor,
      };
}"
    .replace("@N@", &service.ident.to_string())
}

/// The pieces of the resource requests, one function for each operation that answers one.
fn resource_functions(
    service: &ServiceDef,
    held: &Resourced<'_>,
    named: &str,
    prefix: &str,
) -> Vec<String> {
    let prompts: Vec<&OperationDef> = service
        .operations
        .iter()
        .filter(|operation| operation.is_mcp_prompt())
        .collect();
    let dynamic = dynamic_skills(service);
    if !held.any() && prompts.is_empty() && !skilled(service) {
        return Vec::new();
    }
    let fields = fault_fields_typescript_name(named);
    let mut published = Vec::new();
    if held.any() || !prompts.is_empty() || !dynamic.is_empty() {
        published.push(filled(UNREAD, named, prefix).replace("@F@", &fields));
    }
    if !prompts.is_empty() {
        published.extend(
            prompts
                .iter()
                .map(|operation| prompt_function(named, prefix, operation)),
        );
        published.push(prompt_dispatch(&prompts, named, prefix));
    }
    if held.reads().next().is_some() {
        published.push(filled(CAPTURED, named, prefix));
        published.extend(
            held.reads()
                .map(|operation| resource_read(named, prefix, operation)),
        );
    }
    if held.reads().next().is_some() || skilled(service) {
        published.extend(
            dynamic
                .iter()
                .map(|operation| skill_read(named, prefix, operation)),
        );
        published.push(read_dispatch(service, held, named, prefix));
    }
    if skilled(service) {
        published.extend(
            dynamic
                .iter()
                .map(|operation| skill_entry(named, prefix, operation)),
        );
        if !dynamic.is_empty() {
            published.push(filled(SKILL_HELPERS, named, prefix));
        }
        published.push(skill_get(service, named, prefix));
    }
    if let Some(operation) = held.listing {
        published.push(resource_listing(named, prefix, operation));
    }
    published.extend(
        held.completions
            .iter()
            .filter_map(|operation| resource_completion(named, prefix, operation)),
    );
    if !held.completions.is_empty() {
        published.push(complete_dispatch(service, held, named, prefix));
    }
    published
}

/// The statements that read the message of `operation` from `source`, answering the request with
/// a fault where it does not read, and the call of its handler, ending in `success`, the declared
/// error `refusal` or a panic.
fn resource_body(
    prefix: &str,
    operation: &OperationDef,
    source: &str,
    walked: &Walked<'_>,
    refusal: &str,
    answer: &str,
) -> String {
    let schema = if walked.every {
        format!("{}, source, every: true", walked.schema)
    } else {
        format!("{}, source", walked.schema)
    };
    let OperationOutcome::Reply { error, success: ty } = &operation.outcome else {
        return String::new();
    };
    let wire = quoted(&operation.wire_name);
    let call = dart_call(operation);
    let req_ty = message_dart_typename(operation);
    let decode = message_decode(operation, "source");
    let error_ty = dart_type_of(error);
    let awaited = guarded_call(&call, error, &[], "ctx, decoded");
    let declared = dart_json_encode(error, "declared", true);
    let encoded = dart_json_encode(ty, "answered", true);
    let success = answer.replace("@ENCODED@", &encoded);
    format!(
        "  final dynamic source = {source};\n  \
         final {req_ty} decoded;\n  \
         try {{\n    \
         decoded = {decode};\n  \
         }} catch (rejected) {{\n    \
         final listed = _{prefix}WsRefusal(rejected);\n    \
         if (listed != null) {{\n      \
         return _{prefix}McpUnread(\n        \
         _{prefix}McpFailedValidation({wire}, [for (final line in listed) _{prefix}WsIssue(line)]),\n      \
         );\n    \
         }}\n    \
         return _{prefix}McpUnread(_{prefix}McpUnreadFault({wire}, rejected, {schema}));\n  \
         }}\n  \
         try {{\n    \
         final answered = {awaited};\n    \
         {success}\n  \
         }} on {error_ty} catch (declared) {{\n    \
         return _{prefix}McpRefused({declared}, {refusal});\n  \
         }} catch (unexpected) {{\n    \
         return _{prefix}McpPanic({wire}, {wire}, '$unexpected');\n  \
         }}\n\
         }}"
    )
}

fn resource_read(named: &str, prefix: &str, operation: &OperationDef) -> String {
    let Some(resource) = operation.mcp.resource.as_ref() else {
        return String::new();
    };
    let slots = resource.placeholder_names();
    let uses_captured = !slots.is_empty() && !matches!(operation.inputs, OperationInputs::Empty);
    let source = match &operation.inputs {
        OperationInputs::Empty => "<String, dynamic>{}".to_owned(),
        OperationInputs::Named(_) if slots.is_empty() => "null".to_owned(),
        OperationInputs::Named(_) => "captured[0]".to_owned(),
        OperationInputs::Generated(fields) => {
            let members = slots
                .iter()
                .enumerate()
                .filter_map(|(at, name)| {
                    let (field, _) = fields.iter().find(|(field, _)| written(field) == *name)?;
                    Some(format!("{}: captured[{at}]", quoted(&wire_key(field))))
                })
                .collect::<Vec<_>>()
                .join(", ");
            format!("<String, dynamic>{{{members}}}")
        }
    };
    let ttl = operation.mcp.ttl_ms.unwrap_or(0);
    let scope = operation.mcp.cache_scope.as_deref().unwrap_or("private");
    let mime = operation
        .mcp
        .mime_type
        .as_ref()
        .map(|mime| format!("'mimeType': {}, ", quoted(mime)))
        .unwrap_or_default();
    let blob = matches!(
        &operation.outcome,
        OperationOutcome::Reply { success, error: _error } if matches!(success.as_ref(), syn::Type::Tuple(_))
    );
    let content = if blob {
        "<String, dynamic>{'uri': uri, 'mimeType': answered.$2, 'blob': base64Encode(answered.$1)}"
            .to_owned()
    } else {
        format!("<String, dynamic>{{'uri': uri, {mime}'text': @ENCODED@}}")
    };
    let success = format!(
        "return (\n      result: <String, dynamic>{{\n        \
         'cacheScope': {scope},\n        \
         'contents': <Object>[{content}],\n        \
         'resultType': 'complete',\n        \
         'ttlMs': {ttl},\n      }},\n      error: null,\n    );",
        scope = quoted(scope),
    );
    let captured = if uses_captured {
        ", List<String> captured"
    } else {
        ""
    };
    let read_schema = if resource.is_template() {
        format!("_{prefix}McpReadSchema({})", quoted(&operation.wire_name))
    } else {
        "null".to_owned()
    };
    let head = format!(
        "Future<{named}McpAnswer> _{prefix}McpRead{op}<Ctx>(\n  \
         {named}Handlers<Ctx> handlers,\n  \
         Ctx ctx,\n  \
         String uri{captured},\n\
         ) async {{\n",
        op = pascal(operation),
    );
    format!(
        "{head}{}",
        resource_body(
            prefix,
            operation,
            &source,
            &Walked {
                every: resource.is_template(),
                schema: &read_schema,
            },
            "'Resource not found'",
            &success,
        )
    )
}

/// The read of a file of a skill an operation writes: the frontmatter ahead of the manifest's text.
fn skill_read(named: &str, prefix: &str, operation: &OperationDef) -> String {
    let Some((skill, _)) = operation.mcp.skill.as_ref() else {
        return String::new();
    };
    let blob = matches!(
        &operation.outcome,
        OperationOutcome::Reply { success, error: _error } if matches!(success.as_ref(), syn::Type::Tuple(_))
    );
    let content = if blob {
        "<String, dynamic>{'uri': uri, 'mimeType': answered.$2, 'blob': base64Encode(answered.$1)}"
            .to_owned()
    } else {
        let frontmatter = quoted(&written_frontmatter(
            skill,
            operation.doc.as_deref().unwrap_or_default(),
        ));
        format!(
            "<String, dynamic>{{'uri': uri, 'mimeType': 'text/markdown', \
             'text': path == 'SKILL.md' ? {frontmatter} + @ENCODED@ : @ENCODED@}}"
        )
    };
    let success = format!(
        "return (\n      result: <String, dynamic>{{\n        \
         'cacheScope': 'private',\n        \
         'contents': <Object>[{content}],\n        \
         'resultType': 'complete',\n        \
         'ttlMs': 0,\n      }},\n      error: null,\n    );"
    );
    let head = format!(
        "Future<{named}McpAnswer> _{prefix}McpReadSkill{op}<Ctx>(\n  \
         {named}Handlers<Ctx> handlers,\n  \
         Ctx ctx,\n  \
         String uri,\n  \
         String path,\n\
         ) async {{\n",
        op = pascal(operation),
    );
    format!(
        "{head}{}",
        resource_body(
            prefix,
            operation,
            "path",
            &Walked {
                every: false,
                schema: "null",
            },
            "'Skill file not found'",
            &success,
        )
    )
}

/// The `skills/get` of the service: the entry its catalog lists under the name or the URI asked,
/// and `skills/list`: every entry. A skill an operation writes is built for the caller, its files
/// read with their digests and sizes.
fn skill_get(service: &ServiceDef, named: &str, prefix: &str) -> String {
    let arms: String = dynamic_skills(service)
        .iter()
        .filter_map(|operation| {
            let (skill, _) = operation.mcp.skill.as_ref()?;
            Some(format!(
                "    case {name}:\n      return _{prefix}McpSkillEntry{op}<Ctx>(handlers, ctx, entry);\n",
                name = quoted(skill),
                op = pascal(operation),
            ))
        })
        .collect();
    let built = if arms.is_empty() {
        format!(
            "/// The entry of a skill of the service for the caller: the catalog's, which no operation writes.\n\
             Future<{named}McpAnswer?> _{prefix}McpSkillBuilt<Ctx>(\n  \
             {named}Handlers<Ctx> handlers,\n  \
             Ctx ctx,\n  \
             Map<String, dynamic> entry,\n\
             ) async => null;"
        )
    } else {
        format!(
            "/// The entry of a skill an operation writes, built for the caller; `null` for a skill of the folder.\n\
             Future<{named}McpAnswer?> _{prefix}McpSkillBuilt<Ctx>(\n  \
             {named}Handlers<Ctx> handlers,\n  \
             Ctx ctx,\n  \
             Map<String, dynamic> entry,\n\
             ) async {{\n  \
             final frontmatter = entry['frontmatter'];\n  \
             switch (frontmatter is Map ? frontmatter['name'] : null) {{\n\
             {arms}    \
             default:\n      return null;\n  }}\n}}"
        )
    };
    format!(
        "{built}\n\n\
         Future<{named}McpAnswer?> _{prefix}McpSkillGet<Ctx>(\n  \
         {named}Handlers<Ctx> handlers,\n  \
         Ctx ctx,\n  \
         Map<String, dynamic> params,\n\
         ) async {{\n  \
         final name = params['name'];\n  \
         final uri = params['uri'];\n  \
         for (final text in {prefix}McpCatalog.skills) {{\n    \
         final entry = jsonDecode(text) as Map<String, dynamic>;\n    \
         final frontmatter = entry['frontmatter'];\n    \
         final held = (name is String && frontmatter is Map && frontmatter['name'] == name) ||\n        \
         (uri is String && entry['uri'] == uri);\n    \
         if (!held) continue;\n    \
         final built = await _{prefix}McpSkillBuilt<Ctx>(handlers, ctx, entry);\n    \
         if (built != null && built.error != null) return built;\n    \
         return (\n      result: <String, dynamic>{{\n        \
         'cacheScope': built != null ? 'private' : 'public',\n        \
         'resultType': 'complete',\n        \
         'skill': built?.result ?? entry,\n        \
         'ttlMs': built != null ? 0 : 300000,\n      }},\n      error: null,\n    );\n  }}\n  \
         return null;\n}}\n\n\
         Future<{named}McpAnswer> _{prefix}McpSkillList<Ctx>({named}Handlers<Ctx> handlers, Ctx ctx) async {{\n  \
         final skills = <Object?>[];\n  \
         var perCaller = false;\n  \
         for (final text in {prefix}McpCatalog.skills) {{\n    \
         final entry = jsonDecode(text) as Map<String, dynamic>;\n    \
         final built = await _{prefix}McpSkillBuilt<Ctx>(handlers, ctx, entry);\n    \
         if (built != null && built.error != null) return built;\n    \
         if (built != null) perCaller = true;\n    \
         skills.add(built?.result ?? entry);\n  }}\n  \
         return (result: <String, dynamic>{{'perCaller': perCaller, 'skills': skills}}, error: null);\n}}"
    )
}

/// The entry of the skill an operation writes, for the caller: each of its files read, with the
/// digest and size of the bytes the read answers.
fn skill_entry(named: &str, prefix: &str, operation: &OperationDef) -> String {
    let Some((skill, _)) = operation.mcp.skill.as_ref() else {
        return String::new();
    };
    let root = format!("skill://{skill}/");
    let paths: Vec<String> = once("SKILL.md".to_owned())
        .chain(operation.mcp.files.iter().map(|(path, _)| path.clone()))
        .map(|path| quoted(&path))
        .collect();
    format!(
        "Future<{named}McpAnswer> _{prefix}McpSkillEntry{op}<Ctx>(\n  \
         {named}Handlers<Ctx> handlers,\n  \
         Ctx ctx,\n  \
         Map<String, dynamic> entry,\n\
         ) async {{\n  \
         final files = <Object>[];\n  \
         for (final path in const <String>[{paths}]) {{\n    \
         final uri = {root} + path;\n    \
         final read = await _{prefix}McpReadSkill{op}<Ctx>(handlers, ctx, uri, path);\n    \
         if (read.error != null) return (result: null, error: _{prefix}McpListingFailure(read.error));\n    \
         final bytes = _{prefix}McpReadBytes(read.result);\n    \
         files.add(<String, dynamic>{{'digest': _{prefix}McpDigest(bytes), 'size': bytes.length, 'uri': uri}});\n  }}\n  \
         return (\n    result: <String, dynamic>{{'frontmatter': entry['frontmatter'], 'resources': files, 'uri': entry['uri']}},\n    \
         error: null,\n  );\n}}",
        op = pascal(operation),
        paths = paths.join(", "),
        root = quoted(&root),
    )
}

fn read_dispatch(service: &ServiceDef, held: &Resourced<'_>, named: &str, prefix: &str) -> String {
    let mut text = format!(
        "Future<{named}McpAnswer?> _{prefix}McpRead<Ctx>({named}Handlers<Ctx> handlers, Ctx ctx, String uri) async {{\n"
    );
    if service.skills.is_some() {
        let _ = write!(
            text,
            "  final folder = _{prefix}McpSkillFiles[uri];\n  \
             if (folder != null) {{\n    \
             return (\n      result: <String, dynamic>{{\n        \
             'cacheScope': 'public',\n        \
             'contents': <Object>[jsonDecode(folder)],\n        \
             'resultType': 'complete',\n        \
             'ttlMs': 300000,\n      }},\n      error: null,\n    );\n  }}\n"
        );
    }
    for operation in dynamic_skills(service) {
        let Some((skill, _)) = operation.mcp.skill.as_ref() else {
            continue;
        };
        let root = quoted(&format!("skill://{skill}/"));
        let paths: Vec<String> = once("SKILL.md".to_owned())
            .chain(operation.mcp.files.iter().map(|(path, _)| path.clone()))
            .map(|path| quoted(&path))
            .collect();
        let _ = write!(
            text,
            "  {{\n    const root = {root};\n    \
             if (uri.startsWith(root)) {{\n      \
             final path = uri.substring(root.length);\n      \
             if (!const <String>[{paths}].contains(path)) {{\n        \
             return (result: null, error: <String, dynamic>{{'code': -32602, 'message': 'Skill file not found'}});\n      }}\n      \
             return _{prefix}McpReadSkill{op}<Ctx>(handlers, ctx, uri, path);\n    }}\n  }}\n",
            op = pascal(operation),
            paths = paths.join(", "),
        );
    }
    for operation in held.reads() {
        let Some(resource) = operation.mcp.resource.as_ref() else {
            continue;
        };
        let segments = if resource.is_template() {
            resource
                .segments
                .iter()
                .map(|segment| match segment {
                    PathSegment::Literal(literal) => format!("({}, false)", quoted(literal)),
                    PathSegment::Placeholder(name) => format!("({}, true)", quoted(name)),
                })
                .collect::<Vec<_>>()
                .join(", ")
        } else {
            format!("({}, false)", quoted(&resource.uri))
        };
        let slots = resource.placeholder_names();
        let uses_captured =
            !slots.is_empty() && !matches!(operation.inputs, OperationInputs::Empty);
        let arguments = if uses_captured {
            "handlers, ctx, uri, captured"
        } else {
            "handlers, ctx, uri"
        };
        let _ = write!(
            text,
            "  {{\n    final {local} = _{prefix}McpCaptured(<(String, bool)>[{segments}], uri);\n    \
             if ({local} != null) return _{prefix}McpRead{op}<Ctx>({arguments});\n  }}\n",
            local = if uses_captured { "captured" } else { "matched" },
            op = pascal(operation),
        );
    }
    text.push_str("  return null;\n}");
    text
}

fn resource_listing(named: &str, prefix: &str, operation: &OperationDef) -> String {
    let source = if matches!(operation.inputs, OperationInputs::Named(_)) {
        "cursor is String ? cursor : null"
    } else {
        "<String, dynamic>{}"
    };
    let ttl = operation.mcp.ttl_ms.unwrap_or(0);
    let scope = operation.mcp.cache_scope.as_deref().unwrap_or("private");
    let success = format!(
        "return (\n      result: <String, dynamic>{{\n        \
         ...(@ENCODED@),\n        \
         'cacheScope': {scope},\n        \
         'resultType': 'complete',\n        \
         'ttlMs': {ttl},\n      }},\n      error: null,\n    );",
        scope = quoted(scope),
    );
    let head = format!(
        "Future<{named}McpAnswer> _{prefix}McpList<Ctx>(\n  \
         {named}Handlers<Ctx> handlers,\n  \
         Ctx ctx,\n  \
         Object? cursor,\n\
         ) async {{\n"
    );
    format!(
        "{head}{}",
        resource_body(
            prefix,
            operation,
            source,
            &Walked {
                every: false,
                schema: "null",
            },
            "'Resources could not be listed'",
            &success,
        )
    )
}

fn resource_completion(named: &str, prefix: &str, operation: &OperationDef) -> Option<String> {
    let OperationInputs::Generated(fields) = &operation.inputs else {
        return None;
    };
    let typed_key = quoted(&wire_key(&fields.first()?.0));
    let chosen_key = quoted(&wire_key(&fields.get(1)?.0));
    let source = format!("<String, dynamic>{{{typed_key}: typed, {chosen_key}: chosen}}");
    let completion_schema = format!(
        "<String, dynamic>{{'type': 'object', 'properties': <String, dynamic>{{{typed_key}: <String, dynamic>{{'type': 'string'}}, {chosen_key}: <String, dynamic>{{'type': 'object', 'additionalProperties': <String, dynamic>{{'type': 'string'}}}}}}}}"
    );
    let success = "final suggested = <Object>[...answered];\n    \
         return (\n      result: <String, dynamic>{\n        \
         'completion': <String, dynamic>{\n          \
         'hasMore': suggested.length > 100,\n          \
         if (suggested.length > 100) 'total': suggested.length,\n          \
         'values': suggested.take(100).toList(),\n        },\n        \
         'resultType': 'complete',\n      },\n      error: null,\n    );"
        .to_owned();
    let head = format!(
        "Future<{named}McpAnswer> _{prefix}McpComplete{op}<Ctx>(\n  \
         {named}Handlers<Ctx> handlers,\n  \
         Ctx ctx,\n  \
         String typed,\n  \
         Object? chosen,\n\
         ) async {{\n",
        op = pascal(operation),
    );
    Some(format!(
        "{head}{}",
        resource_body(
            prefix,
            operation,
            &source,
            &Walked {
                every: false,
                schema: &completion_schema,
            },
            "'Completion refused'",
            &success,
        )
    ))
}

fn complete_dispatch(
    service: &ServiceDef,
    held: &Resourced<'_>,
    named: &str,
    prefix: &str,
) -> String {
    let mut text = format!(
        "Future<{named}McpAnswer?> _{prefix}McpComplete<Ctx>(\n  \
         {named}Handlers<Ctx> handlers,\n  \
         Ctx ctx,\n  \
         Map<String, dynamic> params,\n\
         ) async {{\n  \
         final reference = params['ref'];\n  \
         final argument = params['argument'];\n  \
         if (reference is! Map) return null;\n  \
         final kind = reference['type'];\n  \
         final uri = kind == 'ref/prompt' ? reference['name'] : kind == 'ref/resource' ? reference['uri'] : null;\n  \
         final parameter = argument is Map ? argument['name'] : null;\n  \
         if (uri is! String || parameter is! String) return null;\n  \
         final typed = argument is Map && argument['value'] is String ? argument['value'] as String : '';\n  \
         final context = params['context'];\n  \
         final chosen = context is Map && context.containsKey('arguments') ? context['arguments'] : <String, dynamic>{{}};\n"
    );
    for operation in &held.completions {
        let Some(completes) = operation.mcp.completes.as_ref() else {
            continue;
        };
        let Some(target) = service
            .operations
            .iter()
            .find(|candidate| written(&candidate.ident) == completes.operation)
        else {
            continue;
        };
        let (reference, name, parameter) = match completes.kind {
            McpCompletesKind::Resource => {
                let Some(resource) = target.mcp.resource.as_ref() else {
                    continue;
                };
                (
                    "ref/resource",
                    resource.uri.clone(),
                    completes.parameter.clone(),
                )
            }
            McpCompletesKind::Prompt => {
                let Some(argument) = target.mcp.prompt.as_ref().and_then(|prompt| {
                    prompt
                        .arguments
                        .iter()
                        .find(|(argument, _)| written(argument) == completes.parameter)
                }) else {
                    continue;
                };
                (
                    "ref/prompt",
                    target.mcp_tool_name().to_owned(),
                    wire_key(&argument.0),
                )
            }
        };
        let _ = writeln!(
            text,
            "  if (kind == {} && uri == {} && parameter == {}) return _{prefix}McpComplete{}<Ctx>(handlers, ctx, typed, chosen);",
            quoted(reference),
            quoted(&name),
            quoted(&parameter),
            pascal(operation),
        );
    }
    text.push_str("  return null;\n}");
    text
}

/// The prompt `operation`: reads its arguments, calls its handler and answers its messages.
fn prompt_function(named: &str, prefix: &str, operation: &OperationDef) -> String {
    let source = match &operation.inputs {
        OperationInputs::Empty => "<String, dynamic>{}".to_owned(),
        OperationInputs::Generated(_) => "arguments".to_owned(),
        OperationInputs::Named(_) => {
            format!("arguments[{}]", quoted(&prompt_argument_key(operation)))
        }
    };
    let description = quoted(operation.doc.as_deref().unwrap_or_default());
    let messages = if is_prompt_messages(operation) {
        "<Object>[for (final message in answered) message.toJson()]".to_owned()
    } else {
        "<Object>[\n          <String, dynamic>{\n            'content': <String, dynamic>{'text': answered, 'type': 'text'},\n            'role': 'user',\n          },\n        ]".to_owned()
    };
    let success = format!(
        "return (\n      result: <String, dynamic>{{\n        \
         'description': {description},\n        \
         'messages': {messages},\n        \
         'resultType': 'complete',\n      }},\n      error: null,\n    );"
    );
    let refusal = quoted(&format!(
        "{}: the service refused the prompt",
        operation.mcp_tool_name()
    ));
    let head = format!(
        "Future<{named}McpAnswer> _{prefix}McpPrompt{op}<Ctx>(\n  \
         {named}Handlers<Ctx> handlers,\n  \
         Ctx ctx,\n  \
         Map<String, dynamic> arguments,\n\
         ) async {{\n",
        op = pascal(operation),
    );
    format!(
        "{head}{}",
        resource_body(
            prefix,
            operation,
            &source,
            &Walked {
                every: true,
                schema: &format!(
                    "_{prefix}McpPromptSchema({})",
                    quoted(operation.mcp_tool_name())
                ),
            },
            &refusal,
            &success,
        )
    )
}

/// The wire key of the one argument a prompt takes as its whole message.
fn prompt_argument_key(operation: &OperationDef) -> String {
    operation
        .mcp
        .prompt
        .iter()
        .filter_map(|prompt| prompt.arguments.first())
        .map(|(argument, _)| wire_key(argument))
        .next()
        .unwrap_or_default()
}

/// `_McpGetPrompt`: finds the prompt a `prompts/get` names.
fn prompt_dispatch(prompts: &[&OperationDef], named: &str, prefix: &str) -> String {
    let mut text = format!(
        "Future<{named}McpAnswer?> _{prefix}McpGetPrompt<Ctx>(\n  \
         {named}Handlers<Ctx> handlers,\n  \
         Ctx ctx,\n  \
         Map<String, dynamic> params,\n\
         ) async {{\n  \
         final name = params['name'];\n  \
         if (name is! String) return null;\n  \
         final given = params['arguments'];\n  \
         final arguments = given is Map<String, dynamic> ? given : <String, dynamic>{{}};\n"
    );
    for operation in prompts {
        let _ = writeln!(
            text,
            "  if (name == {}) return _{prefix}McpPrompt{}<Ctx>(handlers, ctx, arguments);",
            quoted(operation.mcp_tool_name()),
            pascal(operation),
        );
    }
    text.push_str("  return null;\n}");
    text
}

/// The client text: the transport a consumer implements with one `send`, and the client with a
/// method per operation.
pub fn client_text(declared: &ServiceDef) -> String {
    let service = &declared.enveloped();
    let named = service.ident.to_string();
    let prefix = RenameRule::CamelCase.apply_to_variant(&named);
    let fields = fault_fields_typescript_name(&named);
    let with_fields = |template: &str| filled(template, &named, &prefix).replace("@F@", &fields);
    let mut published = vec![with_fields(CLIENT_HEAD)];
    if has_one_way(service) {
        published.push(format!(
            "/// What a one-way `{named}` `mcp` method throws when it cannot deliver its call.\n\
             class {named}McpRefusal implements Exception {{\n  \
             {named}McpRefusal(this.fault);\n  \
             final {fields} fault;\n  \
             @override\n  \
             String toString() =>\n      \
             '{named}McpRefusal: ${{fault.kind}} in `${{fault.operation}}`: {said}';\n\
             }}",
            said = fault_said("fault"),
        ));
    }
    if served_by_client(service).next().is_none() {
        published.push(format!(
            "/// A `{named}` caller over `mcp`.\n\
             class {named}McpClient {{\n  \
             {named}McpClient({named}McpTransport transport);\n\
             }}"
        ));
        return published.join("\n\n");
    }
    published.push(with_fields(CLIENT_CALL));
    published.push(read_text_fn(&read_text_call(&prefix, "Mcp")));
    if service.operations.iter().any(is_content_pair) {
        published.push(with_fields(CLIENT_PAIR));
    }
    let table = wrapped_table(&prefix, "Client", service);
    if !table.is_empty() {
        published.push(format!(
            "{}\nMap<String, dynamic> _{prefix}McpClientArguments(String tool, Object? sent) =>\n    \
             _{prefix}McpClientWrapped[tool]! ? <String, dynamic>{{'value': sent}} : sent as Map<String, dynamic>;",
            table.trim_end()
        ));
    }
    if has_one_way(service) {
        published.push(with_fields(CLIENT_FAULT_OF));
    }
    let methods = served_by_client(service)
        .map(|operation| client_method(&named, &prefix, operation))
        .collect::<Vec<_>>()
        .join("\n\n");
    let prompting = service.operations.iter().any(OperationDef::is_mcp_prompt);
    let prompt_call = if prompting {
        format!("{}\n\n", with_fields(CLIENT_PROMPT_METHOD))
    } else {
        String::new()
    };
    published.push(format!(
        "/// A `{named}` caller over `mcp`.\n\
         class {named}McpClient {{\n  \
         {named}McpClient(this._transport);\n  \
         final {named}McpTransport _transport;\n\n\
         {call}\n\n\
         {prompt_call}{methods}\n\
         }}",
        call = with_fields(CLIENT_CALL_METHOD),
    ));
    published.join("\n\n")
}

fn arguments_stmt(prefix: &str, operation: &OperationDef, shape: &HttpShape) -> String {
    let sent = message_encode(operation);
    let mut stmt = match wrapped_at_expansion(operation, shape) {
        Some(true) => format!("    final arguments = <String, dynamic>{{'value': {sent}}};\n"),
        Some(false) if shape.header_in.is_empty() => format!("    final arguments = {sent};\n"),
        Some(false) => format!("    final arguments = <String, dynamic>{{...{sent}}};\n"),
        None => format!(
            "    final arguments = _{prefix}McpClientArguments({}, {sent});\n",
            quoted(operation.mcp_tool_name())
        ),
    };
    for header in &shape.header_in {
        let pushed = header_out_push_stmt(
            "arguments",
            &header.name,
            &dart_parameter(&header.parameter),
            &header.ty,
        );
        for line in pushed.lines() {
            stmt.push_str(line.strip_prefix("        ").unwrap_or(line));
            stmt.push('\n');
        }
    }
    stmt
}

fn method_head(prefix: &str, operation: &OperationDef, shape: &HttpShape) -> MethodHead {
    let mut params = vec![format!("{} req", message_dart_typename(operation))];
    for header in &shape.header_in {
        params.push(format!(
            "{} {}",
            dart_type_of(&header.ty),
            dart_parameter(&header.parameter)
        ));
    }
    MethodHead {
        arguments: arguments_stmt(prefix, operation, shape),
        call: dart_call(operation),
        doc: format!(
            "  /// Calls `{}` over `mcp`.",
            super::on_one_line(&operation.wire_name)
        ),
        parameters: params.join(", "),
        tool: quoted(operation.mcp_tool_name()),
        wire: quoted(&operation.wire_name),
    }
}

/// The operations the client has a method for: the tools and the prompts.
fn served_by_client(service: &ServiceDef) -> impl Iterator<Item = &OperationDef> {
    service
        .operations
        .iter()
        .filter(|operation| operation.is_mcp_tool() || operation.is_mcp_prompt())
}

fn client_method(named: &str, prefix: &str, operation: &OperationDef) -> String {
    let shape = HttpShape::of(operation);
    let mut head = method_head(prefix, operation, &shape);
    if operation.is_mcp_prompt() {
        return prompt_method(named, prefix, operation, &shape, &mut head);
    }
    match &operation.outcome {
        OperationOutcome::OneWay => one_way_method(named, prefix, &head),
        OperationOutcome::Reply { error, success } => {
            reply_method(named, prefix, operation, &shape, &head, (success, error))
        }
    }
}

/// A prompt's method: the message's text members as the arguments, and the messages read as the
/// success its result type declares.
fn prompt_method(
    named: &str,
    prefix: &str,
    operation: &OperationDef,
    shape: &HttpShape,
    head: &mut MethodHead,
) -> String {
    let OperationOutcome::Reply { error, success } = &operation.outcome else {
        return String::new();
    };
    let sent = message_encode(operation);
    head.arguments = match &operation.inputs {
        OperationInputs::Named(_) => format!(
            "    final Object? sent = {sent};\n    \
             final arguments = <String, dynamic>{{if (sent is String) {}: sent}};\n",
            quoted(&prompt_argument_key(operation))
        ),
        OperationInputs::Empty | OperationInputs::Generated(_) => format!(
            "    final arguments = <String, dynamic>{{\n      \
             for (final entry in {sent}.entries)\n        \
             if (entry.value is String) entry.key: entry.value,\n    }};\n"
        ),
    };
    let text = if is_prompt_messages(operation) {
        "false"
    } else {
        "true"
    };
    let tool = &head.tool;
    let wire = &head.wire;
    reply_method(named, prefix, operation, shape, head, (success, error)).replace(
        &format!("result = await _call({tool}, {wire}, arguments);"),
        &format!("result = await _prompt({tool}, {wire}, arguments, {text});"),
    )
}

fn one_way_method(named: &str, prefix: &str, head: &MethodHead) -> String {
    let MethodHead {
        arguments,
        call,
        doc,
        parameters,
        tool,
        wire,
    } = head;
    format!(
        "{doc}\n  \
         Future<void> {call}({parameters}) async {{\n\
{arguments}    \
         final Map<String, dynamic> result;\n    \
         try {{\n      \
         result = await _call({tool}, {wire}, arguments);\n    \
         }} on _{named}McpCallFault catch (failure) {{\n      \
         throw {named}McpRefusal(failure.fault);\n    \
         }}\n    \
         if (result['isError'] == true) {{\n      \
         throw {named}McpRefusal(_{prefix}McpFaultOf(result, {wire}));\n    \
         }}\n  \
         }}"
    )
}

fn reply_method(
    named: &str,
    prefix: &str,
    operation: &OperationDef,
    shape: &HttpShape,
    head: &MethodHead,
    (success, error): (&syn::Type, &syn::Type),
) -> String {
    let MethodHead {
        arguments,
        call,
        doc,
        parameters,
        tool,
        wire,
    } = head;
    let result = result_name(named, operation).unwrap_or_default();
    let fields = fault_fields_typescript_name(named);
    let read_failed = format!("_{prefix}McpReadFailed");
    // The `ws_rpc` reads answer a refused read through their own classifier, and name the header
    // a refused header value was read from; this transport answers every one it reads as the
    // Rust client does, naming no field.
    let ws_refused = format!("_{prefix}WsRefused({wire}, rejected)");
    let read_refused = format!("{read_failed}({wire}, '$rejected')");
    let as_read = |block: String, headers: &[String]| {
        headers
            .iter()
            .fold(block.replace(&ws_refused, &read_refused), |read, header| {
                read.replace(&header_refused_fault(prefix, wire, header), &read_refused)
            })
    };
    let unit_ok = is_unit_type(success) && shape.header_out.is_empty();
    let success_block = as_read(
        success_decode_block(&result, prefix, wire, success, &shape.header_out),
        &shape.header_out,
    );
    let reply = if unit_ok {
        String::new()
    } else if shape.header_out.is_empty() {
        let value = if is_content_list(operation) {
            "result['content']".to_owned()
        } else if is_content_pair(operation) {
            format!("result['structuredContent'] ?? _{prefix}McpPair(result['content'])")
        } else {
            "result['structuredContent']".to_owned()
        };
        format!("      final reply = <String, dynamic>{{'value': {value}}};\n")
    } else {
        "      final structured = result['structuredContent'];\n      \
         final reply = <String, dynamic>{\n        \
         'value': structured is Map<String, dynamic> ? structured['value'] : null,\n        \
         'headers': structured is Map<String, dynamic>\n            \
         ? <String, dynamic>{\n                \
         for (final entry in structured.entries)\n                  \
         if (entry.key != 'value') entry.key: entry.value,\n              \
         }\n            \
         : <String, dynamic>{},\n      \
         };\n"
            .to_owned()
    };
    let error_block = as_read(
        declared_error_decode_stmts(&result, prefix, wire, error, &shape.error_header_out),
        &shape.error_header_out,
    );
    let error_source = if shape.error_header_out.is_empty() {
        "    final dynamic error = parsed;\n".to_owned()
    } else {
        "    final reply = <String, dynamic>{\n      \
         'headers': parsed is Map<String, dynamic>\n          \
         ? <String, dynamic>{\n              \
         for (final entry in parsed.entries)\n                \
         if (entry.key != 'value') entry.key: entry.value,\n            \
         }\n          \
         : <String, dynamic>{},\n    \
         };\n    \
         final dynamic error = parsed is Map<String, dynamic> ? parsed['value'] : null;\n"
            .to_owned()
    };
    let read_text = read_text_call(prefix, "Mcp");
    format!(
        "{doc}\n  \
         Future<{result}> {call}({parameters}) async {{\n\
{arguments}    \
         final Map<String, dynamic> result;\n    \
         try {{\n      \
         result = await _call({tool}, {wire}, arguments);\n    \
         }} on _{named}McpCallFault catch (failure) {{\n      \
         return {result}Fault(failure.fault);\n    \
         }}\n    \
         if (result['isError'] != true) {{\n\
{reply}{success_block}    \
         }}\n    \
         final Object? parsed;\n    \
         try {{\n      \
         parsed = {read_text}(((result['content'] as List).first as Map<String, dynamic>)['text'] as String);\n    \
         }} catch (rejected) {{\n      \
         return {result}Fault({read_failed}({wire}, '$rejected'));\n    \
         }}\n    \
         if (parsed is Map<String, dynamic> && parsed['isServiceFault'] == true) {{\n      \
         late final {fields} fault;\n      \
         try {{\n        \
         fault = {fields}.fromJson(parsed['fault'] as Map<String, dynamic>);\n      \
         }} catch (rejected) {{\n        \
         return {result}Fault({read_failed}({wire}, '$rejected'));\n      \
         }}\n      \
         return {result}Fault(fault);\n    \
         }}\n\
{error_source}{error_block}  \
         }}"
    )
}

/// One `.replace` per operation that asks with a form, writing `mcp_form_{operation}()` over its marker.
fn form_replacements(declared: &ServiceDef) -> Vec<TokenStream> {
    declared
        .operations
        .iter()
        .filter(|operation| {
            operation
                .mcp
                .interview
                .as_ref()
                .is_some_and(|interview| interview.answers.is_some())
        })
        .map(|operation| {
            let marker = form_marker(operation);
            let method = format_ident!(
                "mcp_form_{}",
                written(&operation.ident),
                span = operation.ident.span()
            );
            quote! { .replace(#marker, &literal(&Self::#method().to_string())) }
        })
        .collect()
}

/// The `skills` and `skill_files` literals `dart_mcp_service()` writes over their markers.
fn skill_literals() -> TokenStream {
    quote! {
        let skills = Self::mcp_skills()
            .iter()
            .map(|skill| literal(&skill.to_string()))
            .collect::<::std::vec::Vec<_>>()
            .join(", ");
        let skill_files = Self::mcp_skill_files()
            .iter()
            .map(|file| {
                ::std::format!(
                    "{}: {}",
                    literal(file["uri"].as_str().unwrap_or_default()),
                    literal(&file.to_string())
                )
            })
            .collect::<::std::vec::Vec<_>>()
            .join(", ");
    }
}

/// `dart_mcp_content()`: the value types of the service's blocks, messages, tasks and pages.
fn content_accessor(declared: &ServiceDef) -> Option<TokenStream> {
    let listed = declared
        .operations
        .iter()
        .any(|operation| is_content_list(operation) || is_prompt_messages(operation));
    let pages = page_types(declared);
    let tasked = has_tasks(declared);
    (listed || tasked || !pages.is_empty()).then(|| {
        let written = [
            listed.then(|| CONTENT_TYPE.to_owned()),
            Some(pages),
            tasked.then(|| TASK_TYPE.to_owned()),
        ]
            .into_iter()
            .flatten()
            .filter(|held| !held.is_empty())
            .collect::<Vec<_>>()
            .join("\n\n");
        quote! {
            #[doc = " The `McpContent`, `McpRole` and `McpPromptMessage` types a `List<McpContent>`"]
            #[doc = " success of an `mcp(content)` operation and a prompt's messages are written in."]
            #[doc = " A bundle names them once, and imports"]
            #[doc = " `dart:convert` and `dart:typed_data`."]
            pub fn dart_mcp_content() -> ::std::string::String {
                #written.to_owned()
            }
        }
    })
}

/// `dart_mcp_service()` and `dart_mcp_client()`, for a service that asks for `mcp`. They write the
/// tool list, the names, the instructions, the version and each `wrapped_{operation}()` over the
/// markers when they run, since only the compiled types know them.
pub fn seam(declared: &ServiceDef) -> TokenStream {
    let server = service_text(declared);
    let client = client_text(declared);
    let wrapped: Vec<TokenStream> = declared
        .enveloped()
        .operations
        .iter()
        .map(|operation| {
            let marker = wrapped_marker(operation);
            let method = format_ident!(
                "wrapped_{}",
                written(&operation.ident),
                span = operation.ident.span()
            );
            quote! { .replace(#marker, &Self::#method().to_string()) }
        })
        .collect();
    let wrapped_server = wrapped.clone();
    let forms = form_replacements(declared);
    let arms = arm_replacements(declared);
    let skill_literals = skill_literals();
    let content = content_accessor(declared);
    quote! {
        #content

        #[doc = " The service's generated Dart `mcp` server: its catalog and names, the route"]
        #[doc = " for the endpoint it sits on, the function that serves an endpoint, and the"]
        #[doc = " dispatchers over stdio and HTTP. Takes the handlers `dart_ws_client()` declares,"]
        #[doc = " so a bundle names that first."]
        pub fn dart_mcp_service() -> ::std::string::String {
            fn literal(text: &str) -> ::std::string::String {
                ::serde_json::Value::String(text.to_owned())
                    .to_string()
                    .replace('$', "\\$")
            }
            let tools = Self::mcp_tools()
                .iter()
                .map(|tool| literal(&tool.to_string()))
                .collect::<::std::vec::Vec<_>>()
                .join(", ");
            let names = Self::MCP_NAMES
                .iter()
                .filter(|(kind, _)| *kind != "group")
                .map(|(kind, name)| literal(&format!("{kind}:{name}")))
                .collect::<::std::vec::Vec<_>>()
                .join(", ");
            let resources = Self::mcp_resources()
                .iter()
                .map(|resource| literal(&resource.to_string()))
                .collect::<::std::vec::Vec<_>>()
                .join(", ");
            let templates = Self::mcp_resource_templates()
                .iter()
                .map(|template| literal(&template.to_string()))
                .collect::<::std::vec::Vec<_>>()
                .join(", ");
            let prompts = Self::mcp_prompts()
                .iter()
                .map(|prompt| literal(&prompt.to_string()))
                .collect::<::std::vec::Vec<_>>()
                .join(", ");
            let reads = Self::mcp_read_inputs()
                .into_iter()
                .map(|(name, input)| literal(&::serde_json::json!({ "input": input, "name": name }).to_string()))
                .collect::<::std::vec::Vec<_>>()
                .join(", ");
            #skill_literals
            let instructions = match Self::MCP_INSTRUCTIONS {
                ::core::option::Option::Some(text) => literal(text),
                ::core::option::Option::None => ::std::string::String::from("null"),
            };
            #server
                .replace(#TOOLS_MARKER, &tools)
                .replace(#NAMES_MARKER, &names)
                .replace(#RESOURCES_MARKER, &resources)
                .replace(#TEMPLATES_MARKER, &templates)
                .replace(#PROMPTS_MARKER, &prompts)
                .replace(#READS_MARKER, &reads)
                .replace(#SKILLS_MARKER, &skills)
                .replace(#SKILL_FILES_MARKER, &skill_files)
                .replace(#INSTRUCTIONS_MARKER, &instructions)
                .replace(#VERSION_MARKER, env!("CARGO_PKG_VERSION"))
                #(#wrapped_server)*
                #(#forms)*
                #(#arms)*
        }

        #[doc = " The service's generated Dart `mcp` client: the transport a consumer implements"]
        #[doc = " with one `send`, and the client with a method per operation. Answers the results"]
        #[doc = " `dart_definition()` declares, so a bundle names that first."]
        pub fn dart_mcp_client() -> ::std::string::String {
            #client
                .replace(#VERSION_MARKER, env!("CARGO_PKG_VERSION"))
                #(#wrapped)*
        }
    }
}
