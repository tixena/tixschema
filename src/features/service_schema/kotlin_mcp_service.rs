//! The Kotlin `mcp` server: the catalog of one service, the route that answers its `tools/call`,
//! the function that answers one JSON-RPC message for the services of an endpoint, and the
//! dispatchers over stdio-style text and over plain HTTP terms. It answers the bytes the Rust
//! dispatcher answers.

use super::kotlin_http_client::{kotlin_held, read_serializer};
use super::kotlin_ws_client::{
    HeaderElement, body_type, header_elements, message_serializer, message_unjudged_serializer,
};
use super::mcp_scopes::{ReadUri, ScopeTable};
use super::result::result_name;
use crate::features::kotlin::{
    TupleNaming, kotlin_declarations, kotlin_name, kotlin_quoted, kotlin_tuple_naming,
};
use crate::field_type::{EXPECTED_VALUE, NOT_A_DOCUMENT_KEY, NUMBER_OUT_OF_RANGE};
use crate::rename_rule::RenameRule;
use crate::service_schema::mcp_tools::{
    answers_key, is_content_list, is_content_pair, is_prompt_messages, read_apart, wrapped_ident,
};
use crate::service_schema::message_shape::Shape;
use crate::service_schema::parse::{
    HttpShape, McpCompletesKind, McpResourceUri, OperationDef, OperationInputs, OperationOutcome,
    PathSegment, ServiceDef, is_unit_type, option_inner, wire_key, written,
};
use crate::service_schema::skills::written_frontmatter;
use crate::service_schema::support::fault_fields_typescript_name;
use crate::service_schema::transport::mcp::groups::{
    DISABLE_GROUP_DESCRIPTION, ENABLE_GROUP_DESCRIPTION, LIST_GROUPS_DESCRIPTION,
    SKILL_DESCRIPTION, skill_head,
};
use crate::service_schema::transport::mcp::resources::Resourced;
use crate::service_schema::transport::mcp::skill_source::{
    LIST_SKILLS_DESCRIPTION, READ_SKILL_DESCRIPTION,
};
use crate::utils::ts_quoted;
use core::fmt::Write as _;
use core::iter::once;
use proc_macro2::TokenStream;
use quote::{format_ident, quote};
use syn::Type;

const CATALOG: &str = r#"const val @P@McpServerName = "@N@"

val @P@McpInstructions: String? = @MCP_INSTRUCTIONS@

val @P@McpCatalog: Map<String, List<String>> = mapOf<String, List<String>>(
  "names" to listOf<String>(@MCP_NAMES@),
  "tools" to listOf<String>(@MCP_TOOLS@),
  "resources" to listOf<String>(@MCP_RESOURCES@),
  "resourceTemplates" to listOf<String>(@MCP_TEMPLATES@),
  "prompts" to listOf<String>(@MCP_PROMPTS@),
  "skills" to listOf<String>(@MCP_SKILLS@),
  "capabilities" to listOf<String>(@MCP_CAPABILITIES@),
@MCP_GROUPING@)"#;

const SKILL_FILES: &str =
    "private val @P@McpSkillFiles: Map<String, String> = mapOf<String, String>(@MCP_SKILL_FILES@)";

const WRAPPED: &str = "private val @P@McpWrapped: Map<String, Boolean> = mapOf<String, Boolean>(
  @WRAPPED_MAP@
)";

const ENDPOINT: &str = r#"class @N@McpEndpoint(vararg catalogs: Map<String, List<String>>) {
  val catalogs: List<Map<String, List<String>>> = catalogs.toList()

  init {
    val earlier = mutableSetOf<String>()
    for (catalog in this.catalogs) {
      val names = catalog["names"].orEmpty()
      for (name in names) {
        check(@@SHARED@@name !in earlier) { "two services share the MCP name $name" }
      }
      earlier.addAll(names)
    }
@@ENDPOINT_GROUPS@@@@ENDPOINT_SOURCE@@  }
}"#;

const PROTOCOL: &str = r#"private const val @P@McpVersionText = "2026-07-28"
private const val @P@McpProtocolKey = "io.modelcontextprotocol/protocolVersion"
private const val @P@McpCapabilitiesKey = "io.modelcontextprotocol/clientCapabilities"
private const val @P@McpInfoKey = "io.modelcontextprotocol/serverInfo"
private const val @P@McpSubscriptionKey = "io.modelcontextprotocol/subscriptionId"
private const val @P@McpListedForMs = 300000
private val @P@McpMethods: Set<String> = setOf(
  "completion/complete", "prompts/get", "prompts/list", "resources/list", "resources/read",
  "resources/templates/list", "server/discover", "skills/get", "skills/list", "tools/call",
  "tools/list",
)

private fun @P@McpServeText(element: JsonElement): String {
  val into = StringBuilder()
  @P@McpServeWrite(element, into)
  return into.toString()
}

private fun @P@McpServeWrite(element: JsonElement, into: StringBuilder) {
  when (element) {
    is JsonObject -> {
      into.append('{')
      var first = true
      for (key in element.keys.sorted()) {
        if (!first) into.append(',')
        first = false
        @P@McpServeQuote(key, into)
        into.append(':')
        @P@McpServeWrite(element.getValue(key), into)
      }
      into.append('}')
    }
    is JsonArray -> {
      into.append('[')
      var first = true
      for (item in element) {
        if (!first) into.append(',')
        first = false
        @P@McpServeWrite(item, into)
      }
      into.append(']')
    }
    is JsonPrimitive -> if (element.isString) @P@McpServeQuote(element.content, into) else into.append(element.content)
  }
}

private fun @P@McpServeQuote(text: String, into: StringBuilder) {
  into.append('"')
  for (letter in text) {
    when {
      letter == '"' -> into.append("\\\"")
      letter == '\\' -> into.append("\\\\")
      letter == '\n' -> into.append("\\n")
      letter == '\r' -> into.append("\\r")
      letter == '\t' -> into.append("\\t")
      letter == '\b' -> into.append("\\b")
      letter == '\u000c' -> into.append("\\f")
      letter < ' ' -> into.append("\\u").append(letter.code.toString(16).padStart(4, '0'))
      else -> into.append(letter)
    }
  }
  into.append('"')
}

private fun @P@McpFaultObject(
  kind: String,
  operation: String,
  detail: String?,
  issues: List<Pair<String?, String>>? = null,
): JsonObject =
  buildJsonObject {
    if (detail != null) put("detail", detail)
    if (issues != null) {
      putJsonArray("issues") {
        for ((at, said) in issues) add(buildJsonObject { put("detail", said); if (at != null) put("field", at) })
      }
    }
    put("kind", kind)
    put("operation", operation)
  }

private fun @P@McpResultOf(result: JsonObject): JsonObject = buildJsonObject { put("result", result) }

private fun @P@McpErrorOf(error: JsonObject): JsonObject = buildJsonObject { put("error", error) }

private fun @P@McpDone(structured: JsonElement?, failure: String?): JsonObject {
  val text = failure ?: structured?.let { @P@McpServeText(it) }
  return @P@McpResultOf(
    buildJsonObject {
      put("resultType", "complete")
      putJsonArray("content") {
        if (text != null) add(buildJsonObject { put("type", "text"); put("text", text) })
      }
      put("isError", failure != null)
      if (failure == null && structured != null) put("structuredContent", structured)
    },
  )
}

private fun @P@McpFaulted(fault: JsonElement): JsonObject =
  @P@McpDone(null, @P@McpServeText(buildJsonObject { put("fault", fault); put("isServiceFault", true) }))

private fun @P@McpInternal(tool: String, detail: String): JsonObject =
  @P@McpErrorOf(
    buildJsonObject {
      put("code", -32603)
      put(
        "data",
        buildJsonObject {
          put("fault", @P@McpFaultObject("handler-panic", tool, detail))
          put("isServiceFault", true)
        },
      )
      put("message", "$tool: $detail")
    },
  )"#;

const PUT: &str = "private fun @P@McpPut(members: MutableMap<String, JsonElement>, name: String, value: JsonElement) {
  if (value !is JsonNull) members[name] = value
}";

const PROTOCOL_TAIL: &str = r#"private fun @P@McpErrorObject(code: Int, message: String, data: JsonElement?): JsonObject =
  buildJsonObject {
    put("code", code)
    if (data != null) put("data", data)
    put("message", message)
  }

private fun @P@McpFailed(id: JsonElement?, error: JsonObject): JsonObject =
  buildJsonObject {
    put("error", error)
    if (id != null) put("id", id)
    put("jsonrpc", "2.0")
  }

private fun @P@McpInvalid(detail: String): JsonObject =
  @P@McpFailed(null, @P@McpErrorObject(-32600, "Invalid request: $detail", null))

private fun @P@McpIsNumber(primitive: JsonPrimitive): Boolean =
  !primitive.isString && primitive.content != "null" && primitive.content != "true" && primitive.content != "false"

private fun @P@McpIsFloat(id: JsonPrimitive): Boolean =
  id.content == "-0" || (id.content.toLongOrNull() == null && id.content.toULongOrNull() == null)

private fun @P@McpReadRequest(text: String): Pair<JsonObject?, JsonObject?> {
  val parsed = try {
    Json.parseToJsonElement(text)
  } catch (rejected: Exception) {
    return null to @P@McpInvalid(rejected.message ?: rejected.toString())
  }
  if (!@P@WsHeld(parsed)) return null to @P@McpInvalid("@NUMBER_OUT_OF_RANGE@")
  if (parsed !is JsonObject) return null to @P@McpInvalid("not a JSON object")
  val version = parsed["jsonrpc"]
  if (version !is JsonPrimitive || !version.isString || version.content != "2.0") {
    return null to @P@McpInvalid("`jsonrpc` is not \"2.0\"")
  }
  val method = parsed["method"]
  if (method !is JsonPrimitive || !method.isString) return null to @P@McpInvalid("no `method`")
  val id = parsed["id"]
  if (id != null && !(id is JsonPrimitive && (id.isString || @P@McpIsNumber(id)))) {
    return null to @P@McpInvalid("`id` is neither a string nor a number")
  }
  if (id is JsonPrimitive && !id.isString && @P@McpIsFloat(id)) {
    return JsonObject(parsed + ("id" to JsonPrimitive(id.content.toDouble()))) to null
  }
  return parsed to null
}

private fun @P@McpParams(request: JsonObject): JsonObject = (request["params"] as? JsonObject) ?: JsonObject(emptyMap())

private fun @P@McpChecked(request: JsonObject): JsonObject? {
  val id = request["id"] ?: JsonNull
  val meta = @P@McpParams(request)["_meta"] as? JsonObject
  val missing = listOf(@P@McpProtocolKey, @P@McpCapabilitiesKey).firstOrNull { meta == null || it !in meta }
  if (missing != null) {
    return @P@McpFailed(id, @P@McpErrorObject(-32602, "Missing required _meta key: $missing", null))
  }
  val requested = meta?.get(@P@McpProtocolKey)
  if (!(requested is JsonPrimitive && requested.isString && requested.content == @P@McpVersionText)) {
    return @P@McpFailed(
      id,
      @P@McpErrorObject(
        -32022,
        "Unsupported protocol version",
        buildJsonObject {
          put("requested", requested ?: JsonNull)
          put("supported", buildJsonArray { add(@P@McpVersionText) })
        },
      ),
    )
  }
  return null
}

private fun @P@McpWithInfo(result: JsonObject, serverName: String, named: Boolean): JsonObject {
  val members = result.toMutableMap()
  if (named && (members["cacheScope"] as? JsonPrimitive)?.content == "public") members["cacheScope"] = JsonPrimitive("private")
  if ("resultType" !in members) members["resultType"] = JsonPrimitive("complete")
  val meta = (members["_meta"] as? JsonObject)?.toMutableMap() ?: mutableMapOf()
  meta[@P@McpInfoKey] = buildJsonObject {
    put("name", serverName)
    put("version", "@MCP_VERSION@")
  }
  members["_meta"] = JsonObject(meta)
  return JsonObject(members)
}

private fun @P@McpDiscovered(instructions: String?, endpoint: @N@McpEndpoint, listens: Boolean): JsonObject {
  val capabilities = mutableMapOf<String, JsonElement>()
  val extensions = mutableMapOf<String, JsonElement>()
  for (catalog in endpoint.catalogs) {
    for (text in catalog["capabilities"].orEmpty()) {
      val offered = Json.parseToJsonElement(text) as? JsonObject ?: continue
      for ((key, value) in offered) {
        if (key == "extensions" && value is JsonObject) {
          for ((extension, held) in value) extensions.getOrPut(extension) { held }
        } else {
          capabilities.getOrPut(key) { value }
        }
      }
    }
  }
@@DISCOVER_TAUGHT@@@@DISCOVER_SOURCED@@  if (extensions.isNotEmpty()) capabilities["extensions"] = JsonObject(extensions)
  val resources = capabilities["resources"]
  if (listens && resources is JsonObject) {
    capabilities["resources"] = JsonObject(resources + mapOf("listChanged" to JsonPrimitive(true), "subscribe" to JsonPrimitive(true)))
  }
@@DISCOVER_LISTENED@@  return buildJsonObject {
    put("cacheScope", "public")
    put("capabilities", JsonObject(capabilities))
    if (instructions != null) put("instructions", instructions)
    put("resultType", "complete")
    putJsonArray("supportedVersions") { add(@P@McpVersionText) }
    put("ttlMs", @P@McpListedForMs)
  }
}

private fun @P@McpListedItems(endpoint: @N@McpEndpoint, key: String): JsonObject =
  buildJsonObject {
    put("cacheScope", "public")
    put("resultType", "complete")
    putJsonArray(key) {
      for (catalog in endpoint.catalogs) {
        for (text in catalog[key].orEmpty()) add(Json.parseToJsonElement(text))
      }
    }
    put("ttlMs", @P@McpListedForMs)
  }

@@LISTED_SKILLS@@
private fun @P@McpListedTools(endpoint: @N@McpEndpoint, scopes: List<String>?): JsonObject =
  buildJsonObject {
    put("cacheScope", if (scopes == null) "public" else "private")
    put("resultType", "complete")
    putJsonArray("tools") {
      for (catalog in endpoint.catalogs) {
        val needed = @P@McpScopeTable(catalog)
        for (text in catalog["tools"].orEmpty()) {
          if (@P@McpToolHeld(needed, text, scopes)) add(Json.parseToJsonElement(text))
        }
      }
    }
    put("ttlMs", @P@McpListedForMs)
  }

private fun @P@McpToolName(text: String): String? =
  ((Json.parseToJsonElement(text) as? JsonObject)?.get("name") as? JsonPrimitive)?.takeIf { it.isString }?.content

/** The scopes each tool of [catalog] needs, by tool name. */
private fun @P@McpScopeTable(catalog: Map<String, List<String>>): Map<String, List<String>> =
  catalog["toolScopes"].orEmpty().associate { text ->
    val entry = Json.parseToJsonElement(text) as JsonObject
    (entry.getValue("tool") as JsonPrimitive).content to (entry.getValue("scopes") as JsonArray).map { (it as JsonPrimitive).content }
  }

/** Whether the caller holds every scope the tool described by [text] needs. Where [scopes] is `null` the caller's scopes are not known, and every tool is held. */
private fun @P@McpToolHeld(needed: Map<String, List<String>>, text: String, scopes: List<String>?): Boolean {
  if (scopes == null || needed.isEmpty()) return true
  val name = @P@McpToolName(text) ?: return true
  return needed[name]?.all { it in scopes } ?: true
}

/** Whether any service of the endpoint offers the tasks extension. */
private fun @P@McpTasked(endpoint: @N@McpEndpoint): Boolean = endpoint.catalogs.any { catalog ->
  catalog["capabilities"].orEmpty().any {
    ((Json.parseToJsonElement(it) as? JsonObject)?.get("extensions") as? JsonObject)?.containsKey("io.modelcontextprotocol/tasks") == true
  }
}

/** A task state as a task method and a notification write it: under the full task id, with a completed task's result as the `CallToolResult` the starting tool would have answered. */
private fun @P@McpTaskView(taskId: String, state: JsonObject): Map<String, JsonElement> {
  val view = state.toMutableMap()
  view["taskId"] = JsonPrimitive(taskId)
  state["result"]?.let { result ->
    view["result"] = buildJsonObject {
      put("content", buildJsonArray { add(buildJsonObject { put("text", @P@McpServeText(result)); put("type", "text") }) })
      put("isError", false)
      put("resultType", "complete")
      put("structuredContent", result)
    }
  }
  return view
}

private fun @P@McpNamed(params: JsonObject, method: String): String? {
  val written = when (method) {
    "tools/call", "prompts/get" -> params["name"]
    "resources/read" -> params["uri"]
    "skills/get" -> params["name"]?.takeIf { it is JsonPrimitive && it.isString } ?: params["uri"]
    "tasks/get", "tasks/cancel", "tasks/update" -> params["taskId"]
    else -> if (((params["argument"] as? JsonObject)?.get("name") as? JsonPrimitive)?.isString == true) {
      val reference = params["ref"] as? JsonObject
      if ((reference?.get("type") as? JsonPrimitive)?.content == "ref/prompt") reference["name"] else reference?.get("uri")
    } else {
      null
    }
  }
  return (written as? JsonPrimitive)?.takeIf { it.isString }?.content
}

private class @P@McpStart(val part: Int, val own: String?, val first: Boolean)

private fun @P@McpListingStart(request: JsonObject, services: Int): @P@McpStart? {
  val cursor = @P@McpParams(request)["cursor"]
  if (cursor == null || cursor is JsonNull) return @P@McpStart(0, null, true)
  if (cursor !is JsonPrimitive || !cursor.isString) return null
  val written = cursor.content
  val colon = written.indexOf(':')
  if (colon < 0) return null
  val digits = written.substring(0, colon).removePrefix("+")
  if (digits.isEmpty() || !digits.all { it in '0'..'9' }) return null
  val part = digits.toIntOrNull() ?: return null
  if (part >= services) return null
  val own = written.substring(colon + 1)
  return @P@McpStart(part, own.ifEmpty { null }, false)
}

private fun @P@McpListedResources(first: Boolean, endpoint: @N@McpEndpoint, page: Pair<Int, JsonObject>?): JsonObject {
  val resources = mutableListOf<JsonElement>()
  if (first) {
    for (catalog in endpoint.catalogs) {
      for (text in catalog["resources"].orEmpty()) resources.add(Json.parseToJsonElement(text))
    }
  }
  val members = mutableMapOf<String, JsonElement>(
    "cacheScope" to JsonPrimitive("private"),
    "resultType" to JsonPrimitive("complete"),
    "ttlMs" to JsonPrimitive(0),
  )
  if (page != null) {
    val (part, answer) = page
    val listed = answer["result"] as? JsonObject ?: return answer
    (listed["resources"] as? JsonArray)?.let { resources.addAll(it) }
    for (key in listOf("ttlMs", "cacheScope")) listed[key]?.let { members[key] = it }
    val own = (listed["nextCursor"] as? JsonPrimitive)?.takeIf { it.isString && it.content.isNotEmpty() }?.content
    val next = when {
      own != null -> "$part:$own"
      part + 1 < endpoint.catalogs.size -> "${part + 1}:"
      else -> null
    }
    if (next != null) members["nextCursor"] = JsonPrimitive(next)
  }
  members["resources"] = JsonArray(resources)
  return @P@McpResultOf(JsonObject(members))
}"#;

const WRITER: &str = r#"/** Where the transport writes a message beyond the answer: one line on stdio, one event on HTTP. A write that throws means the client has gone. */
typealias @N@McpWriter = suspend (message: String) -> Unit

/**
 * The request in flight, handed to `admit` and to the function that builds the handlers, so that a
 * handler reaches it. [token] is the request's `progressToken`, and [writer] takes what it writes
 * beyond its answer.
 */
class @N@McpCall(
  private val token: JsonPrimitive? = null,
  private val writer: @N@McpWriter? = null,
  private val comment: (suspend () -> Unit)? = null,
) {
  @Volatile
  private var gone = false

  /** Whether this request is a `subscriptions/listen` that was acknowledged `toolsListChanged`. */
  @Volatile
  internal var announcesTools = false

  internal val stopped = kotlinx.coroutines.CompletableDeferred<Unit>()

  /** Whether the client cancelled this request, or went away. */
  val cancelled: Boolean
    get() = gone

  /** Writes `notifications/progress` where the request carries a `progressToken`, and does nothing otherwise. A write that fails cancels the call. */
  suspend fun progress(done: Double, total: Double? = null, message: String? = null) {
    val reported = token
    if (writer == null || reported == null) return
    write(
      @P@McpServeText(
        buildJsonObject {
          put("jsonrpc", "2.0")
          put("method", "notifications/progress")
          put(
            "params",
            buildJsonObject {
              put("progress", done)
              put("progressToken", reported)
              if (total != null) put("total", total)
              if (message != null) put("message", message)
            },
          )
        },
      ),
    )
  }

  internal suspend fun write(message: String): Boolean {
    val sink = writer
    if (gone) return false
    try {
      sink?.invoke(message)
      return true
    } catch (stopped: CancellationException) {
      throw stopped
    } catch (failed: Exception) {
      cancel()
      return false
    }
  }

  internal suspend fun keepAlive(): Boolean {
    if (gone) return false
    try {
      comment?.invoke()
      return true
    } catch (stopped: CancellationException) {
      throw stopped
    } catch (failed: Exception) {
      cancel()
      return false
    }
  }

  internal fun cancel() {
    gone = true
    stopped.complete(Unit)
  }
}

/** What the application's source of changes hands to a `subscriptions/listen` stream. */
sealed interface @N@McpChange {
  /** The list of resources changed. */
  object ResourcesListChanged : @N@McpChange

  /** The list of tools changed for the caller of the stream. */
  object ToolsListChanged : @N@McpChange

  /** One resource changed. */
  data class ResourceUpdated(val uri: String) : @N@McpChange

  /** One task moved: where it stands now, as [McpTaskState] writes it. */
  data class Task(val taskId: String, val state: JsonObject) : @N@McpChange

  /** Keeps an event stream open: the comment line `:` on HTTP, nothing on stdio. */
  object KeepAlive : @N@McpChange
}

/** The application's source of changes: each call answers the next change, and `null` ends the stream. */
typealias @N@McpChanges = suspend () -> @N@McpChange?

/** The requests a stdio host has in flight, so that `notifications/cancelled` reaches the right one. */
class @N@McpInFlight {
  private val calls = java.util.concurrent.ConcurrentHashMap<String, @N@McpCall>()

  internal fun cancel(id: JsonElement?) {
    if (id != null) calls[id.toString()]?.cancel()
  }

  internal val toolsAnnounced: Boolean
    get() = calls.values.any { it.announcesTools }

  internal fun enter(id: JsonElement, call: @N@McpCall): () -> Unit {
    val key = id.toString()
    calls[key] = call
    return { calls.remove(key, call) }
  }
}

/**
 * What [@P@McpServe] writes to, and the requests it has in flight. [changes] is where
 * `subscriptions/listen` takes its changes from; `null` where the host offers none.@@HOST_DOC@@@@HOST_SKILLS_DOC@@
 */
class @N@McpHost(val writer: @N@McpWriter, val inFlight: @N@McpInFlight, @@HOST_GROUPS@@@@HOST_SKILLS@@val changes: @N@McpChanges? = null)

private fun @P@McpToken(message: JsonObject): JsonPrimitive? {
  val token = (@P@McpParams(message)["_meta"] as? JsonObject)?.get("progressToken") as? JsonPrimitive
  return token?.takeIf { it.isString || @P@McpIsNumber(it) }
}

private fun @P@McpBodyToken(request: @N@McpHttpRequest): JsonPrimitive? =
  try {
    (Json.parseToJsonElement(request.body.decodeToString()) as? JsonObject)?.let { @P@McpToken(it) }
  } catch (rejected: Exception) {
    null
  }"#;

const SERVING: &str = r#"private sealed interface @P@McpBegun {
  class Answered(val text: String?, val switched: Boolean = false) : @P@McpBegun
  class Notified(val notice: JsonObject) : @P@McpBegun
  class Routed(val request: JsonObject) : @P@McpBegun
}

private fun @P@McpResponseText(id: JsonElement, answered: JsonObject, serverName: String, named: Boolean): String =
  @P@McpServeText(
    when (val result = answered["result"]) {
      is JsonObject -> buildJsonObject {
        put("id", id)
        put("jsonrpc", "2.0")
        put("result", @P@McpWithInfo(result, serverName, named))
      }
      else -> @P@McpFailed(id, answered["error"] as JsonObject)
    },
  )

private @@SUSPEND@@fun @P@McpBegin(
  text: String,
  instructions: String?,
  endpoint: @N@McpEndpoint,
  serverName: String,
  named: Boolean,
  listens: Boolean,
  scopes: List<String>?@@BEGIN_PARAMETER@@,
): @P@McpBegun {
  val (request, refusal) = @P@McpReadRequest(text)
  if (request == null) return @P@McpBegun.Answered(@P@McpServeText(refusal ?: JsonNull))
  val id = request["id"] ?: return @P@McpBegun.Notified(request)
  val unchecked = @P@McpChecked(request)
  if (unchecked != null) return @P@McpBegun.Answered(@P@McpServeText(unchecked))
@@BEGIN_GROUPS@@  val method = (request["method"] as JsonPrimitive).content
@@GROUP_ANSWER@@  val answered: JsonObject = when (method) {
    "server/discover" -> @P@McpResultOf(@P@McpDiscovered(instructions, endpoint, listens))
    "tools/list" -> @P@McpResultOf(@P@McpListedTools(endpoint, scopes))
    "resources/templates/list" -> @P@McpResultOf(@P@McpListedItems(endpoint, "resourceTemplates"))
    "prompts/list" -> @P@McpResultOf(@P@McpListedItems(endpoint, "prompts"))
    "skills/list" -> if (@P@McpSkillsRouted(endpoint)) {
      return @P@McpBegun.Routed(request)
    } else {
      @P@McpResultOf(@P@McpListedSkills(endpoint))
    }
    "resources/list" -> return @P@McpBegun.Routed(request)
    "subscriptions/listen" -> if (listens) {
      return @P@McpBegun.Routed(request)
    } else {
      @P@McpErrorOf(@P@McpErrorObject(-32601, "Method not found: $method", null))
    }
    "tools/call", "resources/read", "prompts/get", "completion/complete", "skills/get" -> {
      if (@P@McpNamed(@P@McpParams(request), method) != null) return @P@McpBegun.Routed(request)
      @P@McpErrorOf(@P@McpErrorObject(-32602, "Invalid params: $method names nothing to answer", null))
    }
    "tasks/get", "tasks/cancel", "tasks/update" -> if (@P@McpTasked(endpoint)) {
      if (@P@McpNamed(@P@McpParams(request), method) != null) return @P@McpBegun.Routed(request)
      @P@McpErrorOf(@P@McpErrorObject(-32602, "Invalid params: $method names nothing to answer", null))
    } else {
      @P@McpErrorOf(@P@McpErrorObject(-32601, "Method not found: $method", null))
    }
    else -> @P@McpErrorOf(@P@McpErrorObject(-32601, "Method not found: $method", null))
  }
  return @P@McpBegun.Answered(@P@McpResponseText(id, answered, serverName, named))
}

private fun @P@McpRoutedText(request: JsonObject, answered: JsonObject?, serverName: String, named: Boolean): String {
  val method = (request["method"] as JsonPrimitive).content
  val name = @P@McpNamed(@P@McpParams(request), method).orEmpty()
  val unknown = when (method) {
    "tools/call" -> "Unknown tool"
    "resources/read" -> "Resource not found"
    "prompts/get" -> "Unknown prompt"
    "skills/get" -> "Skill not found"
    "tasks/get", "tasks/cancel", "tasks/update" -> "Unknown task"
    else -> "Unknown completion"
  }
  val resolved = answered ?: @P@McpErrorOf(
    @P@McpErrorObject(
      -32602,
      "$unknown: $name",
      buildJsonObject {
        put("fault", @P@McpFaultObject("unknown-operation", name, "the service answers to no operation by that name"))
        put("isServiceFault", true)
      },
    ),
  )
  return @P@McpResponseText(request["id"] ?: JsonNull, resolved, serverName, named)
}

private fun @P@McpRouted(method: String, answer: JsonObject?): JsonObject? {
  if (answer == null) return null
  val result = answer["result"]
  val error = answer["error"]
  val one = answer.size == 1 && ((result is JsonObject) != (error is JsonObject))
  return if (one) answer else @P@McpInternal(method, "the route answered with neither or both of result and error")
}

/** Asks the services of the endpoint for what the routed [request] wants, and answers its text. */
private suspend fun @P@McpAsk(
  request: JsonObject,
  endpoint: @N@McpEndpoint,
  serverName: String,
  named: Boolean,@@ASK_SCOPES@@@@ASK_SOURCE@@
  route: suspend (part: Int, method: String, params: JsonObject) -> JsonObject?,
): String {
  val method = (request["method"] as JsonPrimitive).content
@@ASK_SOURCE_ANSWER@@  if (method == "skills/list") {
    val built = endpoint.catalogs.any { catalog -> catalog["skills"].orEmpty().any { @P@McpBuiltSkill(it) } }
    val skills = mutableListOf<JsonElement>()
    var perCaller = false
@@SKILLS_FIRST@@    for (part in endpoint.catalogs.indices) {
      val answered = if (built) @P@McpRouted(method, route(part, method, @P@McpParams(request))) else null
      if (answered == null) {
        val held = endpoint.catalogs[part]["skills"].orEmpty()
        skills.addAll(held.filterNot { @P@McpBuiltSkill(it) }.map { Json.parseToJsonElement(it) })
        continue
      }
      val result = answered["result"] as? JsonObject
        ?: return @P@McpResponseText(request["id"] ?: JsonNull, answered, serverName, named)
      if (result["perCaller"]?.toString() == "true") perCaller = true
      (result["skills"] as? JsonArray)?.let { skills.addAll(it) }
    }
@@SKILLS_SOURCED@@    val listed = buildJsonObject {
      put("cacheScope", if (perCaller) "private" else "public")
      put("resultType", "complete")
      put("skills", JsonArray(skills))
      put("ttlMs", if (perCaller) 0 else @P@McpListedForMs)
    }
    return @P@McpResponseText(request["id"] ?: JsonNull, @P@McpResultOf(listed), serverName, named)
  }
  if (method == "resources/list") {
    val start = @P@McpListingStart(request, endpoint.catalogs.size)
    val listed: JsonObject = if (start == null) {
      @P@McpErrorOf(@P@McpErrorObject(-32602, "Invalid cursor", null))
    } else {
      var page: Pair<Int, JsonObject>? = null
      for (part in start.part until endpoint.catalogs.size) {
        val asked = if (part == start.part && start.own != null) {
          buildJsonObject { put("cursor", start.own) }
        } else {
          JsonObject(emptyMap())
        }
        val answered = @P@McpRouted(method, route(part, method, asked))
        if (answered != null) {
          page = part to answered
          break
        }
      }
      @P@McpListedResources(start.first, endpoint, page)
    }
    return @P@McpResponseText(request["id"] ?: JsonNull, listed, serverName, named)
  }
  var answered: JsonObject? = null
  for (part in endpoint.catalogs.indices) {
    answered = @P@McpRouted(method, route(part, method, @P@McpParams(request)))
    if (answered != null) break
  }
  return @P@McpRoutedText(request, answered, serverName, named)
}

/** The `subscriptions/listen` of one call: the acknowledgment, then what [changes] yields that the client asked for, until it yields `null` or the call is cancelled. */
private suspend fun @P@McpListen(
  request: JsonObject,
  endpoint: @N@McpEndpoint,
  call: @N@McpCall,
  changes: @N@McpChanges,
): JsonObject {
  val id = request["id"] ?: JsonNull
  val ended = @P@McpResultOf(buildJsonObject { put("_meta", buildJsonObject { put(@P@McpSubscriptionKey, id) }) })
  fun invalid(detail: String): JsonObject =
    @P@McpErrorOf(@P@McpErrorObject(-32602, "Invalid params: $detail", null))
  val filter = @P@McpParams(request)["notifications"] as? JsonObject
    ?: return invalid("subscriptions/listen needs `notifications`")
  val listed = filter["resourcesListChanged"]
  if (listed != null && !(listed is JsonPrimitive && !listed.isString && (listed.content == "true" || listed.content == "false"))) {
    return invalid("`resourcesListChanged` is not a boolean")
  }
  val toolsAsked = filter["toolsListChanged"]
  if (toolsAsked != null && !(toolsAsked is JsonPrimitive && !toolsAsked.isString && (toolsAsked.content == "true" || toolsAsked.content == "false"))) {
    return invalid("`toolsListChanged` is not a boolean")
  }
  val uris = filter["resourceSubscriptions"]
  if (uris != null && !(uris is JsonArray && uris.all { it is JsonPrimitive && it.isString })) {
    return invalid("`resourceSubscriptions` is not an array of strings")
  }
  val tasks = filter["taskIds"]
  if (tasks != null && !(tasks is JsonArray && tasks.all { it is JsonPrimitive && it.isString })) {
    return invalid("`taskIds` is not an array of strings")
  }
  val agreed = mutableMapOf<String, JsonElement>()
  val offersResources = endpoint.catalogs.any { catalog ->
    catalog["capabilities"].orEmpty().any { (Json.parseToJsonElement(it) as? JsonObject)?.containsKey("resources") == true }
  }
  if (offersResources) {
    if (listed?.toString() == "true") agreed["resourcesListChanged"] = JsonPrimitive(true)
    if (uris is JsonArray && uris.isNotEmpty()) agreed["resourceSubscriptions"] = uris
  }
@@LISTEN_TOOLS@@  if (@P@McpTasked(endpoint) && tasks is JsonArray && tasks.isNotEmpty()) agreed["taskIds"] = tasks
  fun notified(method: String, given: Map<String, JsonElement>): String =
    @P@McpServeText(
      buildJsonObject {
        put("jsonrpc", "2.0")
        put("method", method)
        put("params", JsonObject(given + mapOf("_meta" to buildJsonObject { put(@P@McpSubscriptionKey, id) })))
      },
    )
  val lists = agreed.containsKey("resourcesListChanged")
  val toolsListed = agreed.containsKey("toolsListChanged")
  call.announcesTools = toolsListed
  val watched = (agreed["resourceSubscriptions"] as? JsonArray).orEmpty().map { (it as JsonPrimitive).content }.toSet()
  val followed = (agreed["taskIds"] as? JsonArray).orEmpty().map { (it as JsonPrimitive).content }.toSet()
  if (!call.write(notified("notifications/subscriptions/acknowledged", mapOf("notifications" to JsonObject(agreed))))) return ended
  while (true) {
    val (stopped, change) = kotlinx.coroutines.coroutineScope {
      val next = async { changes() }
      val chosen = kotlinx.coroutines.selects.select<Pair<Boolean, @N@McpChange?>> {
        next.onAwait { false to it }
        call.stopped.onAwait { true to null }
      }
      next.cancel()
      chosen
    }
    if (stopped || call.cancelled || change == null) return ended
    val written = when (change) {
      is @N@McpChange.ResourcesListChanged ->
        !lists || call.write(notified("notifications/resources/list_changed", emptyMap()))
      is @N@McpChange.ToolsListChanged ->
        !toolsListed || call.write(notified("notifications/tools/list_changed", emptyMap()))
      is @N@McpChange.ResourceUpdated ->
        change.uri !in watched || call.write(notified("notifications/resources/updated", mapOf("uri" to JsonPrimitive(change.uri))))
      is @N@McpChange.KeepAlive -> call.keepAlive()
      is @N@McpChange.Task ->
        change.taskId !in followed || call.write(notified("notifications/tasks", @P@McpTaskView(change.taskId, change.state)))
    }
    if (!written) return ended
  }
}

/**
 * One JSON-RPC message in, one out, for the services of [endpoint]. [route] answers for the
 * service at that place in the endpoint, and receives the [@N@McpCall] of the request in flight
 * to build its handlers from. A notification answers `null`, `notifications/cancelled` marks the
 * request it names in [host], and the answer of a cancelled request is dropped. A host that hands
 * in [@N@McpHost.changes] also answers `subscriptions/listen`.
 */
suspend fun @P@McpServe(
  text: String,
  serverName: String,
  instructions: String?,
  endpoint: @N@McpEndpoint,
  host: @N@McpHost,
  route: suspend (call: @N@McpCall, part: Int, method: String, params: JsonObject) -> JsonObject?,
): String? {
@@SERVE_MADE@@  val request = when (val begun = @P@McpBegin(text, instructions, endpoint, serverName, false, host.changes != null, null@@SERVE_GROUPS@@)) {
    is @P@McpBegun.Answered -> @@SERVE_ANSWERED@@
    is @P@McpBegun.Notified -> {
      if ((begun.notice["method"] as JsonPrimitive).content == "notifications/cancelled") {
        host.inFlight.cancel(@P@McpParams(begun.notice)["requestId"])
      }
      return null
    }
    is @P@McpBegun.Routed -> begun.request
  }
  val call = @@SERVE_CALL@@
  val leave = host.inFlight.enter(request["id"] ?: JsonNull, call)
  try {
    val listening = host.changes
    val answered = if (listening != null && (request["method"] as JsonPrimitive).content == "subscriptions/listen") {
      @P@McpResponseText(request["id"] ?: JsonNull, @P@McpListen(request, endpoint, call, listening), serverName, false)
    } else {
      @P@McpAsk(request, endpoint, serverName, false@@ASK_STDIO_SCOPES@@@@ASK_STDIO_SOURCE@@) { part, method, params -> route(call, part, method, params) }
    }
    return if (call.cancelled) null else answered
  } finally {
    leave()
  }
}"#;

const RECEIVING: &str = "private class @P@McpRefused(val answer: JsonObject) : Exception()

private fun @P@McpRefuse(
  kind: String,
  tool: String,
  detail: String?,
  issues: List<Pair<String?, String>>? = null,
): Nothing =
  throw @P@McpRefused(@P@McpFaulted(@P@McpFaultObject(kind, tool, detail, issues)))";

const ARGUMENTS: &str = r#"private fun @P@McpArguments(tool: String, params: JsonObject): MutableMap<String, JsonElement> {
  val given = params["arguments"]
  return when (given) {
    is JsonObject -> given.toMutableMap()
    null, is JsonNull -> mutableMapOf()
    else -> @P@McpRefuse("undeserializable-payload", tool, "the arguments are not a JSON object")
  }
}

private fun @P@McpSource(tool: String, arguments: MutableMap<String, JsonElement>, wrapped: Boolean): JsonElement =
  if (wrapped) {
    arguments.remove("value") ?: @P@McpRefuse("failed-validation", tool, null, listOf("value" to "missing field `value`"))
  } else {
    JsonObject(arguments)
  }"#;

const RECEIVE: &str = r#"private fun @P@McpIssue(line: String): Pair<String?, String> {
  val closing = if (line.startsWith("'")) line.indexOf('\'', 1) else -1
  return if (closing < 0) null to line else line.substring(1, closing) to line.substring(closing + 1).removePrefix(": ")
}

private fun <T> @P@McpReceive(
  tool: String,
  serializer: DeserializationStrategy<T>,
  unjudged: DeserializationStrategy<*>,
  source: JsonElement,
  schema: JsonElement? = null,
  passed: Set<String> = emptySet(),
  every: Boolean = false,
  layers: String = "",
  leaf: DeserializationStrategy<*>? = null,
  refuse: (kind: String, detail: String?, issues: List<Pair<String?, String>>?) -> Nothing =
    { kind, detail, issues -> @P@McpRefuse(kind, tool, detail, issues) },
): T {
  try {
    return Json.decodeFromJsonElement(serializer, source)
  } catch (refused: IllegalArgumentException) {
    val listed = @P@WsRefusal(refused)
    if (listed != null) {
      val placed = if (leaf == null) emptyList() else @P@WsPlaced(source, layers, leaf)
      refuse("failed-validation", null, placed.ifEmpty { listed }.map(::@P@McpIssue))
    }
    val twin = (serializer as? Function0<*>)?.invoke() as? DeserializationStrategy<*> ?: unjudged
    val detail = refused.message ?: refused.toString()
    if (detail.startsWith("invalid type: floating point")) {
      // Read from its text, the refusal states the path of the number, which the element states none of.
      val at = runCatching { Json.decodeFromString(serializer, source.toString()) }.exceptionOrNull()?.let(::@P@WsRefusedAt)
      if (at != null) refuse("failed-validation", null, listOf(at to detail))
    }
    val said = detail.substringBefore(" at path: ")
    if (said in setOf(@NOT_A_DOCUMENT_KEY@)) refuse("undeserializable-payload", said, null)
    val found = mutableListOf<Pair<String, String>>()
    @P@McpMismatches(schema, source, null, passed, emptyList(), found)
    // Read from its text, the refusal states the path of a `Result`, of a number the schema admits and serde refuses (`1.0` or `-0` for an integer), which no schema walk finds, and of the holder of a flattened member, which the schema names by the member's own path.
    val read = runCatching { Json.decodeFromString(twin, source.toString()) }.exceptionOrNull()?.let(::@P@WsRefusedAt)
    val holder = read != null && found.firstOrNull()?.first?.startsWith("$read.") == true
    if (read != null && (said == "@EXPECTED_VALUE@" || found.isEmpty() || holder)) {
      if (holder) found.removeAll { it.first.startsWith("$read.") }
      found.removeAll { it.first == read }
      found.add(0, read to said)
    }
    val path = found.firstOrNull()?.first.orEmpty()
    if (path.isEmpty()) refuse("failed-validation", null, listOf(null to detail))
    val further = if (every) found.drop(1) else emptyList()
    refuse("failed-validation", null, listOf<Pair<String?, String>>(path to detail) + further.map { (at, said) -> at.ifEmpty { null } to said })
  }
}

private fun @P@McpMismatches(
  schema: JsonElement?,
  value: JsonElement?,
  defs: JsonObject?,
  passed: Set<String>,
  at: List<String>,
  found: MutableList<Pair<String, String>>,
) {
  if (schema !is JsonObject) return
  val held = defs ?: schema["\$defs"] as? JsonObject
  fun refuse(steps: List<String>, said: String) {
    found.add(steps.joinToString(".") to said)
  }
  val reference = (schema["\$ref"] as? JsonPrimitive)?.content
  if (reference != null) {
    @P@McpMismatches(held?.get(reference.substringAfterLast('/')), value, held, passed, at, found)
    return
  }
  val alternatives = schema["anyOf"] as? JsonArray
  if (alternatives != null) {
    if (value == null || value is JsonNull) return
    var named: List<Pair<String, String>>? = null
    for (alternative in alternatives) {
      if (((alternative as? JsonObject)?.get("type") as? JsonPrimitive)?.content == "null") continue
      val own = mutableListOf<Pair<String, String>>()
      @P@McpMismatches(alternative, value, held, passed, at, own)
      if (own.isEmpty()) return
      if (named == null) named = own
    }
    named?.let { found.addAll(it) }
    return
  }
  val allowed = schema["enum"] as? JsonArray
  if (allowed != null && value !in allowed) {
    refuse(at, "invalid value, expected one of the listed values")
    return
  }
  when ((schema["type"] as? JsonPrimitive)?.content) {
    "object" -> {
      if (value !is JsonObject) {
        refuse(at, "invalid type, expected an object")
        return
      }
      val properties = schema["properties"] as? JsonObject
      val others = schema["additionalProperties"]
      for ((key, entry) in value) {
        if (key in passed) continue
        val declared = properties?.get(key)
        if (declared == null && (others as? JsonPrimitive)?.content == "false") {
          refuse(at + key, "unknown field `$key`")
          continue
        }
        @P@McpMismatches(declared ?: others, entry, held, emptySet(), at + key, found)
      }
      for (key in schema["required"] as? JsonArray ?: JsonArray(emptyList())) {
        val name = (key as JsonPrimitive).content
        if (name !in value && name !in passed) refuse(at + name, "missing field `$name`")
      }
    }
    "array" -> {
      if (value !is JsonArray) {
        refuse(at, "invalid type, expected an array")
        return
      }
      for ((index, element) in value.withIndex()) {
        @P@McpMismatches(schema["items"], element, held, emptySet(), at + index.toString(), found)
      }
    }
    "string" -> if (!(value is JsonPrimitive && value.isString)) refuse(at, "invalid type, expected a string")
    "integer" -> if (!(value is JsonPrimitive && !value.isString && value.content.toDoubleOrNull()?.let { it == Math.floor(it) } == true)) {
      refuse(at, "invalid type, expected an integer")
    }
    "number" -> if (!(value is JsonPrimitive && !value.isString && value.content.toDoubleOrNull() != null)) {
      refuse(at, "invalid type, expected a number")
    }
    "boolean" -> if (!(value is JsonPrimitive && !value.isString && (value.content == "true" || value.content == "false"))) {
      refuse(at, "invalid type, expected a boolean")
    }
  }
}"#;

const TOOL_SCHEMA: &str = r#"private fun @P@McpToolSchema(tool: String, wrapped: Boolean): JsonElement? {
  for (text in @P@McpCatalog["tools"].orEmpty()) {
    val parsed = Json.parseToJsonElement(text) as? JsonObject ?: continue
    if ((parsed["name"] as? JsonPrimitive)?.content == tool) {
      val schema = parsed["inputSchema"] as? JsonObject
      if (!wrapped) return schema
      val held = ((schema?.get("properties") as? JsonObject)?.get("value") as? JsonObject) ?: return null
      val defs = schema["\$defs"] ?: return held
      return JsonObject(held + ("\$defs" to defs))
    }
  }
  return null
}"#;

const READ_SCHEMA: &str = r#"/** The schema of the message each resource template reads, as the JSON text Rust wrote. */
private val @P@McpReadInputs: List<String> = listOf<String>(@MCP_READS@)

private fun @P@McpReadSchema(operation: String): JsonElement? {
  for (text in @P@McpReadInputs) {
    val parsed = Json.parseToJsonElement(text) as? JsonObject ?: continue
    if ((parsed["name"] as? JsonPrimitive)?.content == operation) return parsed["input"]
  }
  return null
}"#;

const PROMPT_SCHEMA: &str = r#"private fun @P@McpPromptSchema(prompt: String): JsonElement? {
  for (text in @P@McpCatalog["prompts"].orEmpty()) {
    val parsed = Json.parseToJsonElement(text) as? JsonObject ?: continue
    val arguments = parsed["arguments"] as? JsonArray ?: continue
    if ((parsed["name"] as? JsonPrimitive)?.content != prompt) continue
    val entries = arguments.mapNotNull { it as? JsonObject }
    return buildJsonObject {
      put("type", "object")
      put("properties", buildJsonObject {
        for (entry in entries) put((entry["name"] as JsonPrimitive).content, buildJsonObject { put("type", "string") })
      })
      put("required", JsonArray(entries.filter { (it["required"] as? JsonPrimitive)?.content == "true" }.map { it["name"] as JsonPrimitive }))
    }
  }
  return null
}"#;

const HEADER: &str = r#"private fun <T> @P@McpHeader(tool: String, name: String, serializer: DeserializationStrategy<T>, raw: JsonElement?): T =
  try {
    Json.decodeFromJsonElement(serializer, raw ?: JsonNull)
  } catch (rejected: IllegalArgumentException) {
    @P@McpRefuse("failed-validation", tool, null, listOf(name to (rejected.message ?: rejected.toString())))
  }"#;

const OPTIONAL_HEADER: &str = "private fun <T : Any> @P@McpOptionalHeader(
  tool: String,
  name: String,
  serializer: DeserializationStrategy<T>,
  raw: JsonElement?,
): T? = if (raw == null || raw is JsonNull) null else @P@McpHeader(tool, name, serializer, raw)";

const INTERVIEW: &str = r#"/** Whether the client declared the elicitation [mode]: an empty `elicitation` is a form. */
private fun @P@McpElicits(params: JsonObject, mode: String): Boolean {
  val meta = params["_meta"] as? JsonObject
  val held = (meta?.get(@P@McpCapabilitiesKey) as? JsonObject)?.get("elicitation") as? JsonObject ?: return false
  if (mode == "url") return held["url"] is JsonObject
  return held["form"] is JsonObject || "url" !in held
}

/** Whether the user declined or dismissed the request keyed [key]. */
private fun @P@McpDismissed(params: JsonObject, key: String): Boolean {
  val response = (params["inputResponses"] as? JsonObject)?.get(key) as? JsonObject
  val action = (response?.get("action") as? JsonPrimitive)?.content
  return action == "decline" || action == "cancel"
}

/** The result that asks the client for the elicitation [request], keyed [key]. */
private fun @P@McpInputRequired(key: String, request: JsonObject): JsonObject =
  @P@McpResultOf(
    buildJsonObject {
      put(
        "inputRequests",
        buildJsonObject {
          put(key, buildJsonObject { put("method", "elicitation/create"); put("params", request) })
        },
      )
      put("resultType", "input_required")
    },
  )

/** The result that asks the user where [error] is the arm that asks and the client can be asked, `null` otherwise. */
private fun @P@McpAsking(
  tag: String,
  wire: String,
  content: String,
  answers: String?,
  form: String?,
  doc: String,
  error: JsonElement,
  params: JsonObject,
  declined: Boolean,
): JsonObject? {
  val written = error as? JsonObject ?: return null
  val named = if (tag.isEmpty()) written[wire] as? JsonObject else written.takeIf { (it[tag] as? JsonPrimitive)?.takeIf { held -> held.isString }?.content == wire }
  val body = if (content.isEmpty()) named else named?.get(content) as? JsonObject
  if (body == null) return null
  val message = (body["message"] as? JsonPrimitive)?.takeIf { it.isString }?.content
  if (answers != null) {
    if (declined || !@P@McpElicits(params, "form")) return null
    return @P@McpInputRequired(
      answers,
      buildJsonObject {
        put("message", message ?: doc)
        put("mode", "form")
        put("requestedSchema", Json.parseToJsonElement(form ?: "{}"))
      },
    )
  }
  val url = (body["url"] as? JsonPrimitive)?.takeIf { it.isString }?.content ?: return null
  if (message == null) return null
  if (@P@McpDismissed(params, wire) || !@P@McpElicits(params, "url")) return null
  return @P@McpInputRequired(wire, buildJsonObject { put("message", message); put("mode", "url"); put("url", url) })
}"#;

const CONTENT: &str = r#"/** The result of a tool that answers blocks. */
private fun @P@McpBlocks(content: List<JsonElement>): JsonObject =
  @P@McpResultOf(
    buildJsonObject {
      put("resultType", "complete")
      put("content", JsonArray(content))
      put("isError", false)
    },
  )"#;

const MEDIA: &str = r#"/** The image or audio block of [bytes], where [contentType] says they are one. */
private fun @P@McpMedia(bytes: List<UByte>, contentType: String): JsonObject? {
  val kind = if (contentType.startsWith("image/")) "image" else if (contentType.startsWith("audio/")) "audio" else return null
  val data = java.util.Base64.getEncoder().encodeToString(ByteArray(bytes.size) { bytes[it].toByte() })
  return @P@McpBlocks(listOf(buildJsonObject { put("data", data); put("mimeType", contentType); put("type", kind) }))
}"#;

const ROUTE_HEAD: &str = "private fun @P@McpToStderr(fault: @F@) = System.err.println(Json.encodeToString(serializer<@F@>(), fault))

/** Answers the requests of this service on an endpoint shared by several. [onFault] takes the fault of a one-way handler that threw. */
fun create@N@McpRoute(handlers: @N@Handlers, onFault: (@F@) -> Unit = ::@P@McpToStderr): suspend (method: String, params: JsonObject) -> JsonObject? =
  { mcpMethod, mcpParams -> @P@McpCall(handlers, mcpMethod, mcpParams@FAULT_PUBLIC@) }

private suspend fun @P@McpCall(handlers: @N@Handlers, mcpMethod: String, mcpParams: JsonObject@FAULT_PARAM@): JsonObject? {
  try {
    return when (mcpMethod) {
@DISPATCH@      else -> null
    }
  } catch (mcpRefused: @P@McpRefused) {
    return mcpRefused.answer
  }
}
";

const TOOL_HEAD: &str = r#"
private suspend fun @P@McpTool(handlers: @N@Handlers, mcpParams: JsonObject@FAULT_PARAM@): JsonObject? {
  val mcpNamed = mcpParams["name"]
  if (mcpNamed !is JsonPrimitive || !mcpNamed.isString) return null
  return when (mcpNamed.content) {
"#;

const TOOL_TAIL: &str = "    else -> null
  }
}";

const CAPTURED: &str = "

private fun @P@McpCaptured(segments: List<Pair<String, Boolean>>, uri: String): List<String>? {
  var rest = uri
  val captured = mutableListOf<String>()
  for ((text, placeholder) in segments) {
    if (placeholder) {
      val slash = rest.indexOf('/')
      val end = if (slash < 0) rest.length else slash
      if (end == 0) return null
      captured.add(rest.substring(0, end))
      rest = rest.substring(end)
    } else {
      if (!rest.startsWith(text)) return null
      rest = rest.substring(text.length)
    }
  }
  return if (rest.isEmpty()) captured else null
}";

const RESOURCE_SUPPORT: &str = r#"

private fun @P@McpUnread(
  operation: String,
  kind: String,
  detail: String?,
  issues: List<Pair<String?, String>>?,
): Nothing =
  throw @P@McpRefused(
    @P@McpErrorOf(
      @P@McpErrorObject(
        -32602,
        "Invalid params",
        buildJsonObject {
          put("fault", @P@McpFaultObject(kind, operation, detail, issues))
          put("isServiceFault", true)
        },
      ),
    ),
  )

private fun @P@McpDeclined(error: JsonElement, refusal: String): JsonObject =
  @P@McpErrorOf(@P@McpErrorObject(-32602, refusal, error))"#;

const ANSWER_OF: &str = r#"

private fun @P@McpAnswerOf(scope: String, ttl: Int, key: String, items: JsonElement): JsonObject =
  @P@McpResultOf(
    buildJsonObject {
      put("cacheScope", scope)
      put(key, items)
      put("resultType", "complete")
      put("ttlMs", ttl)
    },
  )"#;

const FAULTED_REQUEST: &str = r#"

private fun @P@McpFaultedRequest(fault: JsonElement): JsonObject =
  @P@McpErrorOf(
    @P@McpErrorObject(
      -32602,
      "Invalid params",
      buildJsonObject {
        put("fault", fault)
        put("isServiceFault", true)
      },
    ),
  )"#;

const DISPATCHERS: &str = "/**
 * Answers the requests of this service alone, one text in and one out. [handlers] builds the
 * handlers from the request in flight, [writer] takes what the request writes beyond its answer,
 * and [inFlight] lists the requests `notifications/cancelled` can reach.
 */
fun create@N@McpDispatcher(
  handlers: (@N@McpCall) -> @@BUILT@@,
): suspend (text: String, writer: @N@McpWriter, inFlight: @N@McpInFlight) -> String? =
  create@N@McpDispatcher(null, handlers)

/**
 * [create@N@McpDispatcher] for an application that hands in its source of changes: [changes]
 * answers `subscriptions/listen`, and `server/discover` says so.
 */
fun create@N@McpDispatcher(
  changes: @N@McpChanges?,
  handlers: (@N@McpCall) -> @@BUILT@@,
): suspend (text: String, writer: @N@McpWriter, inFlight: @N@McpInFlight) -> String? =
  create@N@McpDispatcher(changes, ::@P@McpToStderr, handlers)

/**
 * [create@N@McpDispatcher] for an application that takes the faults of a one-way handler that
 * threw: [onFault] is called once for each, and the answer is the empty success.
 */
fun create@N@McpDispatcher(
  changes: @N@McpChanges?,
  onFault: (@F@) -> Unit,
  handlers: (@N@McpCall) -> @@BUILT@@,
): suspend (text: String, writer: @N@McpWriter, inFlight: @N@McpInFlight) -> String? {
  val endpoint = @N@McpEndpoint(@P@McpCatalog)
@@DISPATCH_BODY@@}";

const HTTP: &str = r#"/** An HTTP request in plain terms. `path` is the request's path, with or without its query. */
data class @N@McpHttpRequest(val method: String, val path: String, val headers: List<Pair<String, String>>, val body: ByteArray) {
  /** The value of the header called [name], whatever its case. */
  fun header(name: String): String? = headers.firstOrNull { it.first.equals(name, ignoreCase = true) }?.second

  /** The token of an `Authorization: Bearer` header, whatever the case of the scheme. */
  fun bearerToken(): String? {
    val value = header("authorization") ?: return null
    val at = value.indexOf(' ')
    if (at < 0) return null
    val token = value.substring(at + 1).trim()
    return if (value.substring(0, at).equals("bearer", ignoreCase = true) && token.isNotEmpty()) token else null
  }

  /** The `Mcp-Name` header, decoded from `=?base64?...?=` where it is written so. */
  fun mcpName(): String? = header("mcp-name")?.let { @P@McpDecodedHeader(it) }
}

data class @N@McpHttpResponse(val status: Int, val headers: List<Pair<String, String>>, val body: ByteArray)

/**
 * Where an HTTP server writes an event-stream answer. [begin] is called once, before the first
 * event, with the status and headers of the answer; [write] then takes the text of each event, or
 * of the comment line that keeps the stream open. A call that throws means the client has gone. The
 * host ends its response when the server answers `null`.
 */
interface @N@McpHttpStream {
  suspend fun begin(status: Int, headers: List<Pair<String, String>>)

  suspend fun write(event: String)
}

/** The protected-resource metadata of a server that authorizes by OAuth. */
data class @N@McpOAuth(
  val authorizationServers: List<String>,
  val resource: String,
  val resourceMetadataUrl: String,
  val scopesSupported: List<String>,
)

/** What an HTTP server of this endpoint is configured with. Without [oauth] it serves no metadata document and writes no challenge. */
data class @N@McpHttpSettings(val allowedOrigins: List<String>, val oauth: @N@McpOAuth? = null)

/** Why `admit` refused a request. */
sealed interface @N@McpDenied {
  /** `401`: no credentials, or credentials that do not hold. [scope] names what the called operation needs. */
  data class NoValidCredentials(val scope: String? = null) : @N@McpDenied

  /** `403` with a challenge: the credentials hold, but not the scopes [scope] names. */
  data class InsufficientScope(val scope: String) : @N@McpDenied

  /** `403` with no challenge. */
  object Forbidden : @N@McpDenied
}

/** What `admit` answers: the handlers built for the caller@@ADMITTED_DOC@@@@ADMITTED_SKILLS_DOC@@ and, where the caller decides it, the name the server answers as with every public answer of the request made private and the scopes the caller holds, which `tools/list` is held to, or why the request is refused. */
sealed interface @N@McpAdmitted {
  data class Caller(val handlers: @N@Handlers, @@CALLER_GROUPS@@@@CALLER_SKILLS@@val serverName: String? = null, val scopes: List<String>? = null) : @N@McpAdmitted
  data class Denied(val denied: @N@McpDenied) : @N@McpAdmitted
}

/** The scopes a caller needs for the request [method] and [name] name, none for any other. */
fun @P@McpScopes(method: String, name: String?): List<String> {
@SCOPES@  return emptyList()
}

private fun @P@McpWithoutBody(status: Int, headers: List<Pair<String, String>> = emptyList()): @N@McpHttpResponse =
  @N@McpHttpResponse(status, headers, ByteArray(0))

private fun @P@McpJsonResponse(status: Int, body: JsonElement): @N@McpHttpResponse =
  @N@McpHttpResponse(
    status,
    listOf("Content-Type" to "application/json"),
    @P@McpServeText(body).encodeToByteArray(),
  )

private fun @P@McpDecodedHeader(value: String): String? {
  if (!value.startsWith("=?base64?") || !value.endsWith("?=")) return value
  return try {
    val decoded = java.util.Base64.getDecoder().decode(value.removePrefix("=?base64?").removeSuffix("?="))
    Charsets.UTF_8.newDecoder().decode(java.nio.ByteBuffer.wrap(decoded)).toString()
  } catch (rejected: Exception) {
    null
  }
}

private fun @P@McpHeaderMismatch(request: @N@McpHttpRequest, message: JsonObject): @N@McpHttpResponse? {
  val method = (message["method"] as JsonPrimitive).content
  val params = @P@McpParams(message)
  val named: JsonElement? = when (method) {
    "tools/call", "prompts/get" -> params["name"] ?: JsonNull
    "resources/read" -> params["uri"] ?: JsonNull
    else -> null
  }
  val mismatched = { header: String ->
    @P@McpJsonResponse(
      400,
      @P@McpFailed(message["id"], @P@McpErrorObject(-32020, "Header mismatch: $header", null)),
    )
  }
  val bodyVersion = (params["_meta"] as? JsonObject)?.get(@P@McpProtocolKey) ?: JsonNull
  val version = request.header("mcp-protocol-version")
  if (version == null || (bodyVersion !is JsonNull && (bodyVersion as? JsonPrimitive)?.takeIf { it.isString }?.content != version)) {
    return mismatched("MCP-Protocol-Version")
  }
  if (request.header("mcp-method") != method) return mismatched("Mcp-Method")
  if (named != null) {
    val header = request.header("mcp-name")?.let { @P@McpDecodedHeader(it) }
    val bodyName = (named as? JsonPrimitive)?.takeIf { it.isString }?.content
    if (header == null || header != bodyName) return mismatched("Mcp-Name")
  }
  return null
}

private fun @P@McpUrlPath(url: String): String {
  val after = url.substringAfter("://", url)
  val at = after.indexOf('/')
  val fromPath = if (at < 0) "/" else after.substring(at)
  return fromPath.split('?', '#').first()
}

private fun @P@McpDenial(denied: @N@McpDenied, settings: @N@McpHttpSettings, request: @N@McpHttpRequest): @N@McpHttpResponse {
  val oauth = settings.oauth
  val (status, challenge) = when (denied) {
    is @N@McpDenied.NoValidCredentials -> 401 to oauth?.let {
      val parts = mutableListOf("resource_metadata=\"${it.resourceMetadataUrl}\"")
      denied.scope?.let { scope -> parts.add("scope=\"$scope\"") }
      if (request.bearerToken() != null) parts.add("error=\"invalid_token\"")
      "Bearer ${parts.joinToString(", ")}"
    }
    is @N@McpDenied.InsufficientScope -> 403 to oauth?.let {
      "Bearer error=\"insufficient_scope\", scope=\"${denied.scope}\", resource_metadata=\"${it.resourceMetadataUrl}\""
    }
    is @N@McpDenied.Forbidden -> 403 to null
  }
  return @P@McpWithoutBody(status, if (challenge == null) emptyList() else listOf("WWW-Authenticate" to challenge))
}

private fun @P@McpMetadata(oauth: @N@McpOAuth): @N@McpHttpResponse =
  @P@McpJsonResponse(
    200,
    buildJsonObject {
      put("authorization_servers", JsonArray(oauth.authorizationServers.map { JsonPrimitive(it) }))
      put("bearer_methods_supported", JsonArray(listOf(JsonPrimitive("header"))))
      put("resource", oauth.resource)
      if (oauth.scopesSupported.isNotEmpty()) {
        put("scopes_supported", JsonArray(oauth.scopesSupported.map { JsonPrimitive(it) }))
      }
    },
  )

private fun @P@McpBeforeAdmit(request: @N@McpHttpRequest, settings: @N@McpHttpSettings): @N@McpHttpResponse? {
  val oauth = settings.oauth
  if (oauth != null && request.method == "GET" &&
    request.path.split('?', '#').first() == @P@McpUrlPath(oauth.resourceMetadataUrl)
  ) {
    return @P@McpMetadata(oauth)
  }
  if (request.method != "POST") return @P@McpWithoutBody(405, listOf("Allow" to "POST"))
  val origin = request.header("origin")
  if (origin != null && origin !in settings.allowedOrigins) return @P@McpWithoutBody(403)
  return null
}

private fun @P@McpAfterAdmit(request: @N@McpHttpRequest, listens: Boolean, endpoint: @N@McpEndpoint): Pair<String?, @N@McpHttpResponse?> {
  val text = try {
    Charsets.UTF_8.newDecoder().decode(java.nio.ByteBuffer.wrap(request.body)).toString()
  } catch (rejected: Exception) {
    return null to @P@McpJsonResponse(400, @P@McpInvalid("the body is not UTF-8 text"))
  }
  val (message, refusal) = @P@McpReadRequest(text)
  if (message == null) return null to @P@McpJsonResponse(400, refusal ?: JsonNull)
  if (message["id"] == null) return null to @P@McpWithoutBody(202)
  val mismatch = @P@McpHeaderMismatch(request, message)
  if (mismatch != null) return null to mismatch
  val unchecked = @P@McpChecked(message)
  if (unchecked != null) return null to @P@McpJsonResponse(400, unchecked)
  val method = (message["method"] as JsonPrimitive).content
  val known = if (method in setOf("tasks/get", "tasks/cancel", "tasks/update")) @P@McpTasked(endpoint) else method in @P@McpMethods
  if (!known && !(listens && method == "subscriptions/listen")) {
    return null to @P@McpJsonResponse(
      404,
      @P@McpFailed(message["id"], @P@McpErrorObject(-32601, "Method not found: $method", null)),
    )
  }
  return text to null
}

private val @P@McpEventHeaders = listOf("Content-Type" to "text/event-stream", "X-Accel-Buffering" to "no")

/** One event of an event stream, carrying one JSON-RPC message. */
private fun @P@McpFrame(message: String): String = "event: message\ndata: $message\n\n"

private fun @P@McpHttpAnswer(answered: String?): @N@McpHttpResponse =
  if (answered == null) {
    @P@McpWithoutBody(202)
  } else {
    @N@McpHttpResponse(200, listOf("Content-Type" to "application/json"), answered.encodeToByteArray())
  }

/**
 * The Streamable HTTP rules around `@P@McpServe`: the metadata document, the method, the `Origin`,
 * `admit`, the body and the headers that must agree with it. [route] also receives the handlers
 * that `admit` built for the caller. A routed request that carries a `progressToken` answers an
 * event stream written to [stream] as it happens ([@N@McpHttpStream.begin], each notification, then
 * the answer), and this answers `null`. So does a `subscriptions/listen` where [changes] is handed
 * in: it ends when [changes] answers `null`. Any other request answers the response, and [stream]
 * is never begun.
 */
suspend fun @P@McpServeHttp(
  request: @N@McpHttpRequest,
  settings: @N@McpHttpSettings,
  stream: @N@McpHttpStream,
  serverName: String,
  instructions: String?,
  endpoint: @N@McpEndpoint,
  admit: suspend (@N@McpHttpRequest, @N@McpCall) -> @N@McpAdmitted,
  changes: @N@McpChanges? = null,
  route: suspend (caller: @N@Handlers, part: Int, method: String, params: JsonObject) -> JsonObject?,
): @N@McpHttpResponse? {
  val before = @P@McpBeforeAdmit(request, settings)
  if (before != null) return before
  val held = java.util.concurrent.ConcurrentLinkedQueue<String>()
  val live = java.util.concurrent.atomic.AtomicBoolean(false)
  suspend fun give(text: String) {
    if (live.get()) stream.write(text) else held.add(text)
  }
  val call = @N@McpCall(@P@McpBodyToken(request), { event -> give(@P@McpFrame(event)) }, { give(":\n\n") })
  val admitted = when (val given = admit(request, call)) {
    is @N@McpAdmitted.Denied -> return @P@McpDenial(given.denied, settings, request)
    is @N@McpAdmitted.Caller -> given
  }
  val caller = admitted.handlers
  val named = admitted.serverName != null
  val answeredAs = admitted.serverName ?: serverName
  val (text, refused) = @P@McpAfterAdmit(request, changes != null, endpoint)
  if (text == null) return refused ?: @P@McpWithoutBody(400)
  val asked = when (val begun = @P@McpBegin(text, instructions, endpoint, answeredAs, named, changes != null, admitted.scopes@@HTTP_GROUPS@@)) {
    is @P@McpBegun.Answered -> return @P@McpHttpAnswer(begun.text)
    is @P@McpBegun.Notified -> return @P@McpHttpAnswer(null)
    is @P@McpBegun.Routed -> begun.request
  }
  val listens = changes != null && (asked["method"] as JsonPrimitive).content == "subscriptions/listen"
  val streams = @P@McpToken(asked) != null || listens
  if (streams) {
    try {
      stream.begin(200, @P@McpEventHeaders)
      live.set(true)
      while (true) stream.write(held.poll() ?: break)
    } catch (stopped: CancellationException) {
      throw stopped
    } catch (failed: Exception) {
      call.cancel()
      return null
    }
  }
  val answered = if (changes != null && listens) {
    @P@McpResponseText(asked["id"] ?: JsonNull, @P@McpListen(asked, endpoint, call, changes), answeredAs, named)
  } else {
    @P@McpAsk(asked, endpoint, answeredAs, named@@ASK_HTTP_SCOPES@@@@ASK_HTTP_SOURCE@@) { part, method, params -> route(caller, part, method, params) }
  }
  val written = if (call.cancelled) null else answered
  if (!streams) return @P@McpHttpAnswer(written)
  if (written != null) {
    try {
      stream.write(@P@McpFrame(written))
    } catch (stopped: CancellationException) {
      throw stopped
    } catch (failed: Exception) {
      call.cancel()
    }
  }
  return null
}

/**
 * Answers the HTTP requests of this service alone. [admit] answers the handlers built for a
 * request, or why it is refused. An event-stream answer is written to the stream it is handed, and
 * the function answers `null`.
 */
fun create@N@McpHttpDispatcher(
  settings: @N@McpHttpSettings,
  admit: suspend (@N@McpHttpRequest, @N@McpCall) -> @N@McpAdmitted,
): suspend (@N@McpHttpRequest, @N@McpHttpStream) -> @N@McpHttpResponse? = create@N@McpHttpDispatcher(settings, null, admit)

/**
 * [create@N@McpHttpDispatcher] for an application that hands in its source of changes: [changes]
 * answers `subscriptions/listen` with an event stream, and `server/discover` says so.
 */
fun create@N@McpHttpDispatcher(
  settings: @N@McpHttpSettings,
  changes: @N@McpChanges?,
  admit: suspend (@N@McpHttpRequest, @N@McpCall) -> @N@McpAdmitted,
): suspend (@N@McpHttpRequest, @N@McpHttpStream) -> @N@McpHttpResponse? =
  create@N@McpHttpDispatcher(settings, changes, ::@P@McpToStderr, admit)

/**
 * [create@N@McpHttpDispatcher] for an application that takes the faults of a one-way handler that
 * threw: [onFault] is called once for each, and the answer is the empty success.
 */
fun create@N@McpHttpDispatcher(
  settings: @N@McpHttpSettings,
  changes: @N@McpChanges?,
  onFault: (@F@) -> Unit,
  admit: suspend (@N@McpHttpRequest, @N@McpCall) -> @N@McpAdmitted,
): suspend (@N@McpHttpRequest, @N@McpHttpStream) -> @N@McpHttpResponse? {
  val endpoint = @N@McpEndpoint(@P@McpCatalog)
  return { request, stream ->
    @P@McpServeHttp(request, settings, stream, @P@McpServerName, @P@McpInstructions, endpoint, admit, changes) { caller, _, method, params ->
      create@N@McpRoute(caller, onFault)(method, params)
    }
  }
}"#;

const ENDPOINT_GROUPS_NONE: &str = r#"    for (catalog in this.catalogs) {
      for (text in catalog["groups"].orEmpty()) {
        val declared = ((Json.parseToJsonElement(text) as JsonObject).getValue("name") as JsonPrimitive).content
        throw IllegalStateException("this endpoint serves no groups, and a service declares the group `$declared`")
      }
    }
"#;

const ENDPOINT_GROUPS_JOINED: &str = r#"    val described = mutableMapOf<String, String>()
    val named = mutableSetOf<String>()
    for (catalog in this.catalogs) {
      for (text in catalog["groups"].orEmpty()) {
        val group = Json.parseToJsonElement(text) as JsonObject
        val name = (group.getValue("name") as JsonPrimitive).content
        named.add(name)
        val description = (group["description"] as? JsonPrimitive)?.takeIf { it.isString }?.content ?: continue
        val earlier = described[name]
        check(earlier == null || earlier == description) { "two services describe the group `$name` differently" }
        described[name] = description
      }
    }
    for (name in named) {
      check(name in described) { "no service describes the group `$name`" }
    }
"#;

const DISCOVER_TAUGHT: &str = r#"  if (@P@McpToolsListed(endpoint)) {
    if (capabilities["resources"] == null) capabilities["resources"] = JsonObject(emptyMap())
    extensions.getOrPut("io.modelcontextprotocol/skills") { JsonObject(emptyMap()) }
  }
"#;

const DISCOVER_LISTENED: &str = r#"  val tools = capabilities["tools"]
  if (listens && tools is JsonObject && @P@McpToolsListed(endpoint)) {
    capabilities["tools"] = JsonObject(tools + mapOf("listChanged" to JsonPrimitive(true)))
  }
"#;

const LISTED_SKILLS_PLAIN: &str = r#"private fun @P@McpListedSkills(endpoint: @N@McpEndpoint): JsonObject {
  val skills = endpoint.catalogs.flatMap { catalog -> catalog["skills"].orEmpty().map { Json.parseToJsonElement(it) } }
  return buildJsonObject {
    put("cacheScope", "public")
    put("resultType", "complete")
    put("skills", JsonArray(skills))
    put("ttlMs", @P@McpListedForMs)
  }
}

/** Whether `skills/list` asks the services: a skill of the endpoint is built for each caller. */
private fun @P@McpSkillsRouted(endpoint: @N@McpEndpoint): Boolean =
  endpoint.catalogs.any { catalog -> catalog["skills"].orEmpty().any { @P@McpBuiltSkill(it) } }
"#;

const LISTED_SKILLS_TAUGHT: &str = r#"private fun @P@McpListedSkills(endpoint: @N@McpEndpoint): JsonObject {
  val skills = endpoint.catalogs.flatMap { catalog -> catalog["skills"].orEmpty().map { Json.parseToJsonElement(it) } }
  return buildJsonObject {
    put("cacheScope", "public")
    put("resultType", "complete")
    put("skills", JsonArray(skills))
    put("ttlMs", @P@McpListedForMs)
  }
}

/** Whether `skills/list` asks the services: the endpoint lists the skill of the groups, or a skill of it is built for each caller. */
private fun @P@McpSkillsRouted(endpoint: @N@McpEndpoint): Boolean =
  @P@McpToolsListed(endpoint) || endpoint.catalogs.any { catalog -> catalog["skills"].orEmpty().any { @P@McpBuiltSkill(it) } }
"#;

/// The entry of the skill of the groups at the head of a routed `skills/list`, in a module with
/// groups.
const SKILLS_FIRST: &str = "    if (@P@McpToolsListed(endpoint)) {
      skills.add(@P@McpGroupSkillEntry(@P@McpHeldGroups(endpoint, scopes)))
      perCaller = true
    }
";

/// Whether a skill is built for each caller, which every server of the module reads.
const BUILT_SKILL: &str = r#"

/** Whether the skill whose entry is the JSON [text] is built for each caller: an operation writes it, and its catalog lists its files with no digest. */
private fun @P@McpBuiltSkill(text: String): Boolean {
  val files = (Json.parseToJsonElement(text) as? JsonObject)?.get("resources") as? JsonArray ?: return false
  return files.any { file -> (file as? JsonObject)?.containsKey("digest") != true }
}"#;

/// What reading the files of a skill an operation writes needs: the bytes a read answers, and a
/// failure while a listing reads them.
const SKILL_HELPERS: &str = r#"

/** The bytes a `resources/read` of a skill's file answers: its text in UTF-8, or its blob decoded. */
private fun @P@McpReadBytes(read: JsonObject): ByteArray {
  val content = ((read["result"] as? JsonObject)?.get("contents") as? JsonArray)?.firstOrNull() as? JsonObject
    ?: return ByteArray(0)
  val text = (content["text"] as? JsonPrimitive)?.takeIf { it.isString }?.content
  if (text != null) return text.toByteArray(Charsets.UTF_8)
  val blob = (content["blob"] as? JsonPrimitive)?.takeIf { it.isString }?.content ?: return ByteArray(0)
  return java.util.Base64.getDecoder().decode(blob)
}

/** A failure while a listing reads a skill's files: the `-32603` of a handler that came apart as it is, any other as `-32603` with its `data`. */
private fun @P@McpListingFailure(error: JsonElement): JsonObject {
  val held = error as? JsonObject
  if (held?.get("code")?.toString() == "-32603") return held
  return @P@McpErrorObject(-32603, "The skills could not be read.", held?.get("data"))
}"#;

/// `sha256:` and the SHA-256 of a skill file's bytes, which the entries of `skills/list` name each
/// file by.
const DIGEST: &str = r#"

/** `sha256:` and the SHA-256 of [bytes] in lowercase hex. */
private fun @P@McpDigest(bytes: ByteArray): String =
  "sha256:" + java.security.MessageDigest.getInstance("SHA-256").digest(bytes).joinToString("") { "%02x".format(it) }"#;

/// The types and functions of a server whose service declares `mcp(skill_source)`: the source the
/// application hands in for each caller, the rules a listed skill passes, and what the source
/// answers.
const SOURCE_FUNCTIONS: &str = r#"/** One skill the source lists for a caller: its name, what it is for, and the paths of its files other than `SKILL.md`. */
data class @N@McpSourcedSkill(val name: String, val description: String, val files: List<String> = emptyList())

/** One file of a skill. */
sealed interface @N@McpSkillFile {
  /** A text file: for `SKILL.md`, the instructions with no frontmatter. */
  data class Text(val text: String) : @N@McpSkillFile

  /** A file of bytes, with their content type. */
  class Blob(val bytes: ByteArray, val contentType: String) : @N@McpSkillFile
}

/** Lists and serves the skills kept outside the program to one caller. A source that throws, or whose [listed] answers `null`, cannot answer. */
interface @N@McpSkillSource {
  /** The skills the caller may use. */
  suspend fun listed(): List<@N@McpSourcedSkill>?

  /** The file at [path] of the skill [name], or `null` where the skill holds no such file. Called only for a name [listed] answered, and a path that is `SKILL.md` or one of the files [listed] gave for it. */
  suspend fun read(name: String, path: String): @N@McpSkillFile?
}

/** The source of the skills could not answer. */
private class @P@McpSkillsUnread : Exception()

/** The source of the caller of one request, each failure of it read as [@P@McpSkillsUnread]. */
private class @P@McpSourcing(private val source: @N@McpSkillSource) {
  suspend fun listed(): List<@N@McpSourcedSkill> =
    try {
      source.listed()
    } catch (stopped: CancellationException) {
      throw stopped
    } catch (failed: Exception) {
      null
    } ?: throw @P@McpSkillsUnread()

  suspend fun read(name: String, path: String): @N@McpSkillFile? =
    try {
      source.read(name, path)
    } catch (stopped: CancellationException) {
      throw stopped
    } catch (failed: Exception) {
      throw @P@McpSkillsUnread()
    }
}

private fun @P@McpSkillsUnreadError(): JsonObject =
  @P@McpErrorOf(@P@McpErrorObject(-32603, "The skills could not be read.", null))

private fun @P@McpSkillMissing(): JsonObject = @P@McpErrorOf(@P@McpErrorObject(-32602, "Skill file not found", null))

/** Whether [name] is a skill name: 1 to 64 characters of `a-z`, `0-9` and `-`, with no `-` at either end and no two together. */
fun @P@McpSkillNameAllowed(name: String): Boolean {
  val count = name.codePointCount(0, name.length)
  return count in 1..64 && Regex("^[a-z0-9-]+$").matches(name) && !name.startsWith("-") && !name.endsWith("-") && !name.contains("--")
}

/** Whether [path] names a file inside a skill's root: not empty, no leading `/`, no `\`, and no segment that is empty, `.` or `..`. */
fun @P@McpSkillPathAllowed(path: String): Boolean =
  path.isNotEmpty() && !path.startsWith("/") && !path.contains('\\') &&
    path.split("/").all { segment -> segment.isNotEmpty() && segment != "." && segment != ".." }

/** Whether the source's [skill] is listed: a skill name other than the skill of the groups', a description of 1 to 1024 characters, and files whose paths are allowed, are not `SKILL.md` and are not written twice. */
private fun @P@McpSourcedAllowed(skill: @N@McpSourcedSkill): Boolean =
  @P@McpSkillNameAllowed(skill.name) &&
    skill.name != "mcp-tool-groups" &&
    skill.description.codePointCount(0, skill.description.length) in 1..1024 &&
    skill.files.withIndex().all { (at, path) -> @P@McpSkillPathAllowed(path) && path != "SKILL.md" && path !in skill.files.subList(0, at) }

/** The names of the skills the endpoint answers itself: its folders', its operations' and the skill of the groups. */
private fun @P@McpHeldSkillNames(endpoint: @N@McpEndpoint): MutableList<String> {
  val names = mutableListOf<String>()
  for (catalog in endpoint.catalogs) {
    for (text in catalog["skills"].orEmpty()) {
      val frontmatter = (Json.parseToJsonElement(text) as? JsonObject)?.get("frontmatter") as? JsonObject
      (frontmatter?.get("name") as? JsonPrimitive)?.takeIf { it.isString }?.let { names.add(it.content) }
    }
  }
@GROUPHELD@  return names
}

/** The skills the source lists for the caller that the endpoint answers, in name order: each that passes the rules and whose name no skill of the endpoint and no earlier one holds. */
private suspend fun @P@McpSourcedSkills(endpoint: @N@McpEndpoint, sourcing: @P@McpSourcing): List<@N@McpSourcedSkill> {
  val held = @P@McpHeldSkillNames(endpoint)
  val kept = mutableListOf<@N@McpSourcedSkill>()
  for (skill in sourcing.listed().sortedWith(compareBy { it.name })) {
    if (@P@McpSourcedAllowed(skill) && skill.name !in held) {
      held.add(skill.name)
      kept.add(skill)
    }
  }
  return kept
}

/** [text] as YAML reads it back: a JSON string. */
private fun @P@McpJsonString(text: String): String {
  val written = StringBuilder("\"")
  for (letter in text) {
    when {
      letter == '"' -> written.append("\\\"")
      letter == '\\' -> written.append("\\\\")
      letter == '\n' -> written.append("\\n")
      letter == '\r' -> written.append("\\r")
      letter == '\t' -> written.append("\\t")
      letter < ' ' -> written.append("\\u").append(letter.code.toString(16).padStart(4, '0'))
      else -> written.append(letter)
    }
  }
  return written.append('"').toString()
}

/** The frontmatter the transport writes ahead of a sourced `SKILL.md`: the name, written plain where YAML reads it as text, and the description as a JSON string. */
private fun @P@McpSkillFrontmatter(name: String, description: String): String {
  val readsAsText = !(name.firstOrNull()?.isDigit() ?: false) &&
    name !in listOf("null", "true", "false", "yes", "no", "on", "off", "y", "n")
  return "---\nname: ${if (readsAsText) name else @P@McpJsonString(name)}\ndescription: ${@P@McpJsonString(description)}\n---\n\n"
}

/** What `resources/read` answers for the file at [path] of the sourced [skill], and the bytes its digest covers; `null` where the source holds no such file. */
private suspend fun @P@McpSourcedFile(
  sourcing: @P@McpSourcing,
  skill: @N@McpSourcedSkill,
  path: String,
): Pair<ByteArray, JsonObject>? {
  val uri = "skill://${skill.name}/$path"
  return when (val read = sourcing.read(skill.name, path)) {
    null -> null
    is @N@McpSkillFile.Text -> {
      val written = if (path == "SKILL.md") @P@McpSkillFrontmatter(skill.name, skill.description) + read.text else read.text
      written.toByteArray(Charsets.UTF_8) to buildJsonObject {
        put("mimeType", "text/markdown")
        put("text", written)
        put("uri", uri)
      }
    }
    is @N@McpSkillFile.Blob -> read.bytes to buildJsonObject {
      put("blob", java.util.Base64.getEncoder().encodeToString(read.bytes))
      put("mimeType", read.contentType)
      put("uri", uri)
    }
  }
}

/** The entry of the sourced [skill]: each of its files read, with its digest and size; `null` where the source holds one of them no more. */
private suspend fun @P@McpSourcedEntry(sourcing: @P@McpSourcing, skill: @N@McpSourcedSkill): JsonObject? {
  val files = mutableListOf<JsonElement>()
  for (path in listOf("SKILL.md") + skill.files) {
    val (bytes, _) = @P@McpSourcedFile(sourcing, skill, path) ?: return null
    files.add(buildJsonObject { put("digest", @P@McpDigest(bytes)); put("size", bytes.size); put("uri", "skill://${skill.name}/$path") })
  }
  return buildJsonObject {
    put("frontmatter", buildJsonObject { put("description", skill.description); put("name", skill.name) })
    put("resources", JsonArray(files))
    put("uri", "skill://${skill.name}/SKILL.md")
  }
}

/** The entries of every sourced skill the caller may use, in name order. */
private suspend fun @P@McpSourcedEntries(endpoint: @N@McpEndpoint, sourcing: @P@McpSourcing): List<JsonElement> =
  @P@McpSourcedSkills(endpoint, sourcing).mapNotNull { @P@McpSourcedEntry(sourcing, it) }

/** `mcp_list_skills` and `mcp_read_skill`. */
private fun @P@McpSkillTools(): List<JsonElement> =
  listOf(
    buildJsonObject {
      put("annotations", buildJsonObject { put("readOnlyHint", true) })
      put("description", @LISTSKILLSDESC@)
      put(
        "inputSchema",
        buildJsonObject {
          put("additionalProperties", false)
          put("properties", JsonObject(emptyMap()))
          put("required", JsonArray(emptyList()))
          put("type", "object")
        },
      )
      put("name", "mcp_list_skills")
      put("title", "Mcp List Skills")
    },
    buildJsonObject {
      put("annotations", buildJsonObject { put("readOnlyHint", true) })
      put("description", @READSKILLDESC@)
      put(
        "inputSchema",
        buildJsonObject {
          put("additionalProperties", false)
          put(
            "properties",
            buildJsonObject {
              put("name", buildJsonObject { put("type", "string") })
              put("path", buildJsonObject { put("default", "SKILL.md"); put("type", "string") })
            },
          )
          put("required", buildJsonArray { add("name") })
          put("type", "object")
        },
      )
      put("name", "mcp_read_skill")
      put("title", "Mcp Read Skill")
    },
  )

/** [listed], a `tools/list`, with the two tools of the skills after the tools of the groups and ahead of the services'. */
private fun @P@McpWithSkillTools(listed: JsonObject): JsonObject {
  val result = listed["result"] as? JsonObject ?: return listed
  val tools = result["tools"] as? JsonArray ?: return listed
  val grouping = listOf("mcp_list_groups", "mcp_enable_group", "mcp_disable_group")
  val at = tools.takeWhile { tool -> ((tool as? JsonObject)?.get("name") as? JsonPrimitive)?.content in grouping }.size
  return @P@McpResultOf(JsonObject(result + mapOf("tools" to JsonArray(tools.subList(0, at) + @P@McpSkillTools() + tools.subList(at, tools.size)))))
}

/** One skill `skills/list` answers the caller, with the paths of its files. */
private class @P@McpHeldSkill(val description: String, val name: String, val paths: List<String>)

/** Every skill `skills/list` answers the caller, in that order: the skill of the groups, the services' and the sourced ones. */
private suspend fun @P@McpSkillsHeld(endpoint: @N@McpEndpoint, sourcing: @P@McpSourcing): List<@P@McpHeldSkill> {
  val held = mutableListOf<@P@McpHeldSkill>()
@GROUPSKILLHELD@  for (catalog in endpoint.catalogs) {
    for (text in catalog["skills"].orEmpty()) {
      val entry = Json.parseToJsonElement(text) as? JsonObject
      val frontmatter = entry?.get("frontmatter") as? JsonObject
      val name = (frontmatter?.get("name") as? JsonPrimitive)?.takeIf { it.isString }?.content ?: ""
      val description = (frontmatter?.get("description") as? JsonPrimitive)?.takeIf { it.isString }?.content ?: ""
      val root = "skill://$name/"
      val paths = (entry?.get("resources") as? JsonArray).orEmpty().mapNotNull { file ->
        ((file as? JsonObject)?.get("uri") as? JsonPrimitive)?.takeIf { it.isString }?.content?.takeIf { it.startsWith(root) }?.substring(root.length)
      }
      held.add(@P@McpHeldSkill(description, name, paths))
    }
  }
  for (skill in @P@McpSourcedSkills(endpoint, sourcing)) held.add(@P@McpHeldSkill(skill.description, skill.name, listOf("SKILL.md") + skill.files))
  return held
}

/** The tool result of `mcp_read_skill` from the `resources/read` answer of the file: one text block of the text as it is, or one resource block of the bytes. */
private fun @P@McpSkillRead(read: JsonObject): JsonObject {
  val result = read["result"] as? JsonObject ?: return read
  val content = (result["contents"] as? JsonArray)?.firstOrNull() as? JsonObject ?: JsonObject(emptyMap())
  val text = (content["text"] as? JsonPrimitive)?.takeIf { it.isString }?.content
  val block = if (text != null) {
    buildJsonObject { put("text", text); put("type", "text") }
  } else {
    buildJsonObject { put("resource", content); put("type", "resource") }
  }
  return @P@McpResultOf(
    buildJsonObject {
      put("content", buildJsonArray { add(block) })
      put("isError", false)
      put("resultType", "complete")
    },
  )
}

/** What `resources/read` answers for [uri] where it names a sourced skill; `null` for a skill the endpoint answers itself, and for any other URI. */
private suspend fun @P@McpSourcedRead(uri: String?, endpoint: @N@McpEndpoint, sourcing: @P@McpSourcing): JsonObject? {
  if (uri == null || !uri.startsWith("skill://")) return null
  val rest = uri.substring("skill://".length)
  val slash = rest.indexOf('/')
  if (slash < 0) return null
  val name = rest.substring(0, slash)
  val path = rest.substring(slash + 1)
  if (name in @P@McpHeldSkillNames(endpoint)) return null
  val skill = @P@McpSourcedSkills(endpoint, sourcing).firstOrNull { it.name == name && (path == "SKILL.md" || path in it.files) }
    ?: return @P@McpSkillMissing()
  val (_, content) = @P@McpSourcedFile(sourcing, skill, path) ?: return @P@McpSkillMissing()
  return @P@McpResultOf(
    buildJsonObject {
      put("cacheScope", "private")
      put("contents", buildJsonArray { add(content) })
      put("resultType", "complete")
      put("ttlMs", 0)
    },
  )
}

/** What the source answers: `mcp_list_skills`, `mcp_read_skill`, and `skills/get` and `resources/read` of a sourced skill. `null` for any other request. */
private suspend fun @P@McpSourceAnswer(
  method: String,
  params: JsonObject,
  endpoint: @N@McpEndpoint,@SOURCESCOPES@
  sourcing: @P@McpSourcing,
  route: suspend (part: Int, method: String, params: JsonObject) -> JsonObject?,
): JsonObject? =
  try {
    @P@McpSourceAnswered(method, params, endpoint,@SOURCESCOPESARG@ sourcing, route)
  } catch (unread: @P@McpSkillsUnread) {
    @P@McpSkillsUnreadError()
  }

private suspend fun @P@McpSourceAnswered(
  method: String,
  params: JsonObject,
  endpoint: @N@McpEndpoint,@SOURCESCOPES@
  sourcing: @P@McpSourcing,
  route: suspend (part: Int, method: String, params: JsonObject) -> JsonObject?,
): JsonObject? {
  val tool = if (method == "tools/call") (params["name"] as? JsonPrimitive)?.takeIf { it.isString }?.content else null
  if (tool == "mcp_list_skills") {
    val held = @P@McpSkillsHeld(endpoint, sourcing)
    return @P@McpDone(
      buildJsonObject {
        put(
          "skills",
          buildJsonArray { for (skill in held) add(buildJsonObject { put("description", skill.description); put("name", skill.name) }) },
        )
      },
      null,
    )
  }
  if (tool == "mcp_read_skill") {
    val held = @P@McpSkillsHeld(endpoint, sourcing)
    val given = params["arguments"] as? JsonObject ?: JsonObject(emptyMap())
    val skill = held.firstOrNull { (given["name"] as? JsonPrimitive)?.takeIf { named -> named.isString }?.content == it.name }
      ?: return @P@McpFaulted(@P@McpFaultObject("failed-validation", "mcp_read_skill", null, listOf("name" to "not the name of a skill of this server")))
    val asked = given["path"]
    val path = if (asked == null) "SKILL.md" else (asked as? JsonPrimitive)?.takeIf { it.isString }?.content
    if (path == null || path !in skill.paths) {
      return @P@McpFaulted(@P@McpFaultObject("failed-validation", "mcp_read_skill", null, listOf("path" to "not a file of the skill")))
    }
    val read = buildJsonObject { put("uri", "skill://${skill.name}/$path") }
@SOURCEGROUPREAD@    val sourced = @P@McpSourcedRead("skill://${skill.name}/$path", endpoint, sourcing)
    if (sourced != null) return @P@McpSkillRead(sourced)
    for (part in endpoint.catalogs.indices) {
      val answer = @P@McpRouted("resources/read", route(part, "resources/read", read))
      if (answer != null) return @P@McpSkillRead(answer)
    }
    return @P@McpSkillMissing()
  }
  if (method == "skills/get") {
    fun named(name: String): Boolean =
      (params["name"] as? JsonPrimitive)?.takeIf { it.isString }?.content == name ||
        (params["uri"] as? JsonPrimitive)?.takeIf { it.isString }?.content == "skill://$name/SKILL.md"
    if (@P@McpHeldSkillNames(endpoint).any { named(it) }) return null
    val skill = @P@McpSourcedSkills(endpoint, sourcing).firstOrNull { named(it.name) } ?: return null
    val entry = @P@McpSourcedEntry(sourcing, skill) ?: return null
    return @P@McpResultOf(
      buildJsonObject {
        put("cacheScope", "private")
        put("resultType", "complete")
        put("skill", entry)
        put("ttlMs", 0)
      },
    )
  }
  if (method == "resources/read") return @P@McpSourcedRead((params["uri"] as? JsonPrimitive)?.takeIf { it.isString }?.content, endpoint, sourcing)
  return null
}"#;

/// The answer of the source, ahead of what the services answer to a routed request.
const ASK_SOURCE_ANSWER: &str = r#"  val sourced = @P@McpSourceAnswer(method, @P@McpParams(request), endpoint,@SCOPESARG@ sourcing, route)
  if (sourced != null) return @P@McpResponseText(request["id"] ?: JsonNull, sourced, serverName, named)
"#;

/// The skills of the source at the end of a `skills/list`, which are the caller's.
const SKILLS_SOURCED: &str = r#"    try {
      skills.addAll(@P@McpSourcedEntries(endpoint, sourcing))
    } catch (unread: @P@McpSkillsUnread) {
      return @P@McpResponseText(request["id"] ?: JsonNull, @P@McpSkillsUnreadError(), serverName, named)
    }
    perCaller = true
"#;

/// The capabilities a server whose service declares `mcp(skill_source)` always offers.
const DISCOVER_SOURCED: &str = r#"  if (capabilities["resources"] == null) capabilities["resources"] = JsonObject(emptyMap())
  extensions.getOrPut("io.modelcontextprotocol/skills") { JsonObject(emptyMap()) }
"#;

/// The check of an endpoint of a server whose service does not declare `mcp(skill_source)`: it
/// refuses a service that does.
const ENDPOINT_SOURCE_NONE: &str = r#"    for (catalog in this.catalogs) {
      val sourced = catalog["names"].orEmpty().firstOrNull { it.startsWith("skill-source:") }
      check(sourced == null) { "this endpoint serves no skill source, and the service ${sourced?.substring(13)} declares one" }
    }
"#;

const LISTEN_TOOLS: &str = r#"  if (@P@McpToolsListed(endpoint) && toolsAsked?.toString() == "true") agreed["toolsListChanged"] = JsonPrimitive(true)
"#;

const SERVE_ANSWERED_GROUPED: &str = r#"{
      if (begun.switched && !host.inFlight.toolsAnnounced) {
        made?.write(@P@McpServeText(buildJsonObject { put("jsonrpc", "2.0"); put("method", "notifications/tools/list_changed") }))
      }
      return if (made?.cancelled == true) null else begun.text
    }"#;

const BEGIN_GROUPS: &str = "  val grouping = @P@McpGroups(groupsOf(request))\n  grouping.seen()\n";

const GROUP_ANSWER: &str = "  val grouped = @P@McpGroupAnswer(method, @P@McpParams(request), endpoint, scopes, grouping)
  if (grouped != null) return @P@McpBegun.Answered(@P@McpResponseText(id, grouped, serverName, named), grouping.turned)
";

const DISPATCH_PLAIN: &str = "  return { text, writer, inFlight ->
    @P@McpServe(text, @P@McpServerName, @P@McpInstructions, endpoint, @N@McpHost(writer, inFlight, changes)) { call, _, method, params ->
      create@N@McpRoute(handlers(call), onFault)(method, params)
    }
  }
";

const DISPATCH_GROUPED: &str = "  return { text, writer, inFlight ->
    var built: Pair<@N@McpCall, @N@McpCaller>? = null
    val callerOf = { call: @N@McpCall ->
      val held = built
      if (held != null && held.first === call) held.second else handlers(call).also { built = call to it }
    }
    @P@McpServe(text, @P@McpServerName, @P@McpInstructions, endpoint, @N@McpHost(writer, inFlight, { call -> callerOf(call).groups }, changes)) { call, _, method, params ->
      create@N@McpRoute(callerOf(call).handlers, onFault)(method, params)
    }
  }
";

const GROUP_TYPES: &str = "/** Keeps the groups that are on for one caller. A state manager that cannot answer answers `null` or `false`; nothing throws for it. */
interface @N@McpGroupState {
  /** The groups that are on for the caller, or `null` where they cannot be read. */
  suspend fun enabled(): List<String>?

  /** The caller made a request. The default does nothing. */
  suspend fun seen() {}

  /** Turns one group on (`true`) or off (`false`) for the caller. `false` where it cannot be written. */
  suspend fun set(group: String, on: Boolean): Boolean
}

/** What the stdio dispatcher's `handlers` answers for one call: the handlers and the state manager of the caller. */
data class @N@McpCaller(val handlers: @N@Handlers, val groups: @N@McpGroupState)

/**
 * Keeps the groups of each caller in the memory of this process. The groups of a caller expire
 * [expiryMinutes] after the caller's last request: `seen` renews the time, `enabled` and `set` do
 * not. [clock] answers milliseconds that never go back. `Key` is compared by `equals` and `hashCode`.
 */
class @N@McpMemoryGroups<Key>(
  expiryMinutes: Int,
  private val clock: () -> Long = { System.nanoTime() / 1_000_000L },
) {
  private class Kept(val groups: MutableSet<String>, var seenAt: Long)

  private val expiry = expiryMinutes * 60000L
  private val lock = Any()
  private val callers = HashMap<Key, Kept>()
  private val changed = HashMap<Key, Long>()
  private val waiting = HashMap<Key, MutableSet<kotlinx.coroutines.CompletableDeferred<Unit>>>()
  private var ticks = 0L

  private fun live(key: Key, now: Long): Kept? {
    val held = callers[key]
    if (held != null && maxOf(0L, now - held.seenAt) >= expiry) {
      callers.remove(key)
      return null
    }
    return held
  }

  private fun announce(key: Key) {
    ticks += 1
    changed[key] = ticks
    waiting.remove(key)?.forEach { it.complete(Unit) }
  }

  private fun renewed(key: Key) {
    val now = clock()
    val held = live(key, now)
    if (held != null) held.seenAt = now
  }

  private fun switched(key: Key, group: String, on: Boolean) {
    val now = clock()
    val held = live(key, now)
    if ((held?.groups?.contains(group) ?: false) == on) return
    announce(key)
    if (on) {
      if (held == null) callers[key] = Kept(mutableSetOf(group), now) else held.groups.add(group)
    } else if (held != null) {
      held.groups.remove(group)
      if (held.groups.isEmpty()) callers.remove(key)
    }
  }

  /** The state manager of the caller [key]. */
  fun of(key: Key): @N@McpGroupState = object : @N@McpGroupState {
    override suspend fun enabled(): List<String>? = synchronized(lock) {
      live(key, clock())?.groups?.sortedWith(Comparator { left, right -> @P@McpByBytes(left, right) }).orEmpty()
    }

    override suspend fun seen() {
      synchronized(lock) { renewed(key) }
    }

    override suspend fun set(group: String, on: Boolean): Boolean {
      synchronized(lock) { switched(key, group, on) }
      return true
    }
  }

  /** The changes of the groups of the caller [key], for a `subscriptions/listen` of that caller: each call answers `ToolsListChanged` once for each time a group is turned on or off before it is called again, and waits otherwise. */
  fun changes(key: Key): @N@McpChanges {
    var seen = synchronized(lock) { ticks }
    return {
      var found = false
      while (!found) {
        val gate = kotlinx.coroutines.CompletableDeferred<Unit>()
        found = synchronized(lock) {
          val last = changed[key] ?: 0L
          if (last > seen) {
            seen = last
            true
          } else {
            waiting.getOrPut(key) { mutableSetOf() }.add(gate)
            false
          }
        }
        if (!found) {
          try {
            gate.await()
          } finally {
            synchronized(lock) { waiting[key]?.remove(gate) }
          }
        }
      }
      @N@McpChange.ToolsListChanged
    }
  }
}";

const GROUP_FUNCTIONS: &str = r#"private const val @P@McpGroupSkillUri = "skill://mcp-tool-groups/SKILL.md"

/** A group of the endpoint that holds a tool: what it is described with and the tools it holds. */
private class @P@McpHeld(val name: String, var description: String?, val tools: MutableList<String>)

/** The state manager of the caller of the request in flight. One that throws is one that cannot answer. */
private class @P@McpGroups(private val state: @N@McpGroupState) {
  /** Whether a [set] of this request succeeded. */
  var turned = false
    private set

  suspend fun enabled(): List<String>? =
    try {
      state.enabled()
    } catch (stopped: CancellationException) {
      throw stopped
    } catch (failed: Exception) {
      null
    }

  suspend fun seen() {
    try {
      state.seen()
    } catch (stopped: CancellationException) {
      throw stopped
    } catch (failed: Exception) {
      return
    }
  }

  suspend fun set(group: String, on: Boolean): Boolean =
    try {
      state.set(group, on).also { if (it) turned = true }
    } catch (stopped: CancellationException) {
      throw stopped
    } catch (failed: Exception) {
      false
    }
}

/** [left] before [right] as UTF-8 orders them. */
private fun @P@McpByBytes(left: String, right: String): Int {
  val first = left.encodeToByteArray()
  val second = right.encodeToByteArray()
  for (at in 0 until minOf(first.size, second.size)) {
    val difference = (first[at].toInt() and 0xff) - (second[at].toInt() and 0xff)
    if (difference != 0) return difference
  }
  return first.size - second.size
}

/** The group each tool of [catalog] that is in one belongs to, by tool name. */
private fun @P@McpToolGroups(catalog: Map<String, List<String>>): Map<String, String> =
  catalog["toolGroups"].orEmpty().associate { text ->
    val entry = Json.parseToJsonElement(text) as JsonObject
    (entry.getValue("tool") as JsonPrimitive).content to (entry.getValue("group") as JsonPrimitive).content
  }

/** The groups of the endpoint that hold a tool, in name order, each with the one description it is given and the tools of every service, in the endpoint's order. A tool that needs a scope outside [scopes] is left out, and so is a group left with none. */
private fun @P@McpHeldGroups(endpoint: @N@McpEndpoint, scopes: List<String>?): List<@P@McpHeld> {
  val held = linkedMapOf<String, @P@McpHeld>()
  for (catalog in endpoint.catalogs) {
    for (text in catalog["groups"].orEmpty()) {
      val entry = Json.parseToJsonElement(text) as JsonObject
      val name = (entry.getValue("name") as JsonPrimitive).content
      val description = (entry["description"] as? JsonPrimitive)?.takeIf { it.isString }?.content
      val earlier = held[name]
      if (earlier == null) held[name] = @P@McpHeld(name, description, mutableListOf()) else if (earlier.description == null) earlier.description = description
    }
    val grouped = @P@McpToolGroups(catalog)
    if (grouped.isEmpty()) continue
    val needed = @P@McpScopeTable(catalog)
    for (text in catalog["tools"].orEmpty()) {
      val tool = @P@McpToolName(text) ?: continue
      val group = grouped[tool] ?: continue
      if (@P@McpToolHeld(needed, text, scopes)) held[group]?.tools?.add(tool)
    }
  }
  return held.values.filter { it.tools.isNotEmpty() }.sortedWith(Comparator { left, right -> @P@McpByBytes(left.name, right.name) })
}

/** Whether the endpoint lists the tools of groups, so that its list of tools can change. */
private fun @P@McpToolsListed(endpoint: @N@McpEndpoint): Boolean = @P@McpHeldGroups(endpoint, null).isNotEmpty()

/** The three tools that turn a group on and off, for the groups in [held]. */
private fun @P@McpGroupTools(held: List<@P@McpHeld>): List<JsonElement> {
  val chosen = buildJsonObject {
    put("additionalProperties", false)
    put(
      "properties",
      buildJsonObject {
        put("group", buildJsonObject { put("enum", buildJsonArray { for (group in held) add(group.name) }); put("type", "string") })
      },
    )
    put("required", buildJsonArray { add("group") })
    put("type", "object")
  }
  return listOf(
    buildJsonObject {
      put("annotations", buildJsonObject { put("readOnlyHint", true) })
      put("description", @LIST_DESCRIPTION@)
      put(
        "inputSchema",
        buildJsonObject {
          put("additionalProperties", false)
          put("properties", buildJsonObject {})
          put("required", buildJsonArray {})
          put("type", "object")
        },
      )
      put("name", "mcp_list_groups")
      put("title", "Mcp List Groups")
    },
    buildJsonObject {
      put("description", @ENABLE_DESCRIPTION@)
      put("inputSchema", chosen)
      put("name", "mcp_enable_group")
      put("title", "Mcp Enable Group")
    },
    buildJsonObject {
      put("description", @DISABLE_DESCRIPTION@)
      put("inputSchema", chosen)
      put("name", "mcp_disable_group")
      put("title", "Mcp Disable Group")
    },
  )
}

private fun @P@McpGroupsUnread(): JsonObject =
  @P@McpErrorOf(@P@McpErrorObject(-32603, "The groups that are on could not be read.", null))

/** The `tools/list` of the caller: the three tools, then each tool whose group is not off for the caller, in the endpoint's order. */
private suspend fun @P@McpGroupList(endpoint: @N@McpEndpoint, scopes: List<String>?, groups: @P@McpGroups): JsonObject {
  val on = groups.enabled() ?: return @P@McpGroupsUnread()
  val held = @P@McpHeldGroups(endpoint, scopes)
  val items = mutableListOf<JsonElement>()
  if (held.isNotEmpty()) items.addAll(@P@McpGroupTools(held))
  for (catalog in endpoint.catalogs) {
    val grouped = @P@McpToolGroups(catalog)
    val needed = @P@McpScopeTable(catalog)
    for (text in catalog["tools"].orEmpty()) {
      val group = @P@McpToolName(text)?.let { grouped[it] }
      if (@P@McpToolHeld(needed, text, scopes) && (group == null || group in on)) items.add(Json.parseToJsonElement(text))
    }
  }
  return @P@McpResultOf(
    buildJsonObject {
      put("cacheScope", "private")
      put("resultType", "complete")
      put("tools", JsonArray(items))
      put("ttlMs", 0)
    },
  )
}

/** `mcp_list_groups`: each group, what it holds, its tools and whether it is on. */
private suspend fun @P@McpGroupListed(endpoint: @N@McpEndpoint, scopes: List<String>?, groups: @P@McpGroups): JsonObject {
  val on = groups.enabled() ?: return @P@McpGroupsUnread()
  return @P@McpDone(
    buildJsonObject {
      putJsonArray("groups") {
        for (group in @P@McpHeldGroups(endpoint, scopes)) {
          val description = group.description
          add(
            buildJsonObject {
              if (description != null) put("description", description)
              put("name", group.name)
              put("on", group.name in on)
              put("tools", buildJsonArray { for (tool in group.tools) add(tool) })
            },
          )
        }
      }
    },
    null,
  )
}

/** `mcp_enable_group` (`on`) or `mcp_disable_group`: the groups that are on afterwards. */
private suspend fun @P@McpGroupSwitched(
  tool: String,
  given: JsonElement?,
  on: Boolean,
  endpoint: @N@McpEndpoint,
  scopes: List<String>?,
  groups: @P@McpGroups,
): JsonObject {
  val held = @P@McpHeldGroups(endpoint, scopes)
  val named = ((given as? JsonObject)?.get("group") as? JsonPrimitive)?.takeIf { it.isString }?.content
  if (named == null || held.none { it.name == named }) {
    return @P@McpFaulted(@P@McpFaultObject("failed-validation", tool, null, listOf("group" to "not the name of a group of this server")))
  }
  if (!groups.set(named, on)) {
    return @P@McpDone(null, if (on) "The group could not be turned on." else "The group could not be turned off.")
  }
  val now = groups.enabled() ?: return @P@McpGroupsUnread()
  return @P@McpDone(
    buildJsonObject { put("on", buildJsonArray { for (group in held) if (group.name in now) add(group.name) }) },
    null,
  )
}

/** The entry of `skills/list` for the skill that teaches the groups, to the caller whose groups are [held]: its one file, with the digest and size of the text that caller reads. */
private fun @P@McpGroupSkillEntry(held: List<@P@McpHeld>): JsonObject {
  val bytes = @P@McpGroupSkillText(held).toByteArray(Charsets.UTF_8)
  return buildJsonObject {
    put("frontmatter", buildJsonObject { put("description", @SKILL_DESCRIPTION@); put("name", "mcp-tool-groups") })
    put(
      "resources",
      buildJsonArray {
        add(buildJsonObject { put("digest", @P@McpDigest(bytes)); put("size", bytes.size); put("uri", @P@McpGroupSkillUri) })
      },
    )
    put("uri", @P@McpGroupSkillUri)
  }
}

/** The text of the skill for the caller whose groups are [held], each `|` of a cell escaped. */
private fun @P@McpGroupSkillText(held: List<@P@McpHeld>): String {
  val text = StringBuilder(@SKILL_HEAD@)
  for (group in held) {
    val tools = group.tools.joinToString(", ") { "`$it`" }
    val cell = (group.description ?: "").replace("\r\n", " ").replace('\n', ' ').replace('\r', ' ').replace("|", "\\|")
    text.append("| `${group.name}` | $cell | $tools |\n")
  }
  return text.toString()
}

/** What `skills/get` and `resources/read` answer for the skill of the groups, `null` for any other request. */
private fun @P@McpGroupSkill(method: String, params: JsonObject, endpoint: @N@McpEndpoint, scopes: List<String>?): JsonObject? {
  if (method == "skills/get") {
    val name = @P@McpNamed(params, method)
    if (name != "mcp-tool-groups" && name != @P@McpGroupSkillUri) return null
    if (!@P@McpToolsListed(endpoint)) return null
    return @P@McpResultOf(
      buildJsonObject {
        put("cacheScope", "private")
        put("resultType", "complete")
        put("skill", @P@McpGroupSkillEntry(@P@McpHeldGroups(endpoint, scopes)))
        put("ttlMs", 0)
      },
    )
  }
  val uri = (params["uri"] as? JsonPrimitive)?.takeIf { it.isString }?.content
  if (uri != @P@McpGroupSkillUri || !@P@McpToolsListed(endpoint)) return null
  return @P@McpResultOf(
    buildJsonObject {
      put("cacheScope", "private")
      putJsonArray("contents") {
        add(
          buildJsonObject {
            put("mimeType", "text/markdown")
            put("text", @P@McpGroupSkillText(@P@McpHeldGroups(endpoint, scopes)))
            put("uri", @P@McpGroupSkillUri)
          },
        )
      }
      put("resultType", "complete")
      put("ttlMs", 0)
    },
  )
}

/** What the groups answer: `tools/list` for the caller, the three tools and the skill. `null` for any other request. */
private suspend fun @P@McpGroupAnswer(
  method: String,
  params: JsonObject,
  endpoint: @N@McpEndpoint,
  scopes: List<String>?,
  groups: @P@McpGroups,
): JsonObject? {
  if (method == "tools/list") return @P@McpGroupList(endpoint, scopes, groups)
  if (method == "tools/call") {
    return when ((params["name"] as? JsonPrimitive)?.takeIf { it.isString }?.content) {
      "mcp_list_groups" -> @P@McpGroupListed(endpoint, scopes, groups)
      "mcp_enable_group" -> @P@McpGroupSwitched("mcp_enable_group", params["arguments"], true, endpoint, scopes, groups)
      "mcp_disable_group" -> @P@McpGroupSwitched("mcp_disable_group", params["arguments"], false, endpoint, scopes, groups)
      else -> null
    }
  }
  if (method == "skills/get" || method == "resources/read") return @P@McpGroupSkill(method, params, endpoint, scopes)
  return null
}"#;

/// The types an `mcp(task(...))` operation answers, as the service module declares them in Rust:
/// the handle of a task, and where a task stands.
pub const TASK_TYPE: &str = r#"/** The handle of a task: the id the application keeps it under, and when it started. */
@Serializable(with = McpTaskSerializer::class)
data class McpTask(
  val taskId: String,
  val createdAt: String,
  val lastUpdatedAt: String,
  val ttlMs: Long? = null,
  val pollIntervalMs: Long? = null,
)

/** Why a task failed, as the specification writes an error. */
data class McpTaskError(val code: Int, val message: String, val data: JsonElement? = null)

/** Where a task stands: what `tasks/get` and the operation named in `task(get = ...)` answer. */
@Serializable(with = McpTaskStateSerializer::class)
sealed interface McpTaskState<out T> {
  val task: McpTask

  /** The work goes on. */
  data class Working(override val task: McpTask) : McpTaskState<Nothing>

  /** The work waits for the user: each request is an `elicitation/create` request. */
  data class InputRequired(override val task: McpTask, val inputRequests: Map<String, JsonElement>) : McpTaskState<Nothing>

  /** The work ended: [result] is what the starting tool would have answered. */
  data class Completed<out T>(override val task: McpTask, val result: T) : McpTaskState<T>

  /** The work failed. */
  data class Failed(override val task: McpTask, val error: McpTaskError) : McpTaskState<Nothing>

  /** The work was cancelled. */
  data class Cancelled(override val task: McpTask) : McpTaskState<Nothing>
}

/** Reads and writes a [McpTask] as the specification writes it; the handle of a task is `working`. */
object McpTaskSerializer : KSerializer<McpTask> {
  override val descriptor: SerialDescriptor = buildClassSerialDescriptor("McpTask")

  private fun text(from: JsonObject, key: String): String =
    (from[key] as? JsonPrimitive)?.takeIf { it.isString }?.content ?: throw SerializationException("a task holds no `" + key + "`")

  private fun number(from: JsonObject, key: String): Long? = (from[key] as? JsonPrimitive)?.takeIf { !it.isString }?.content?.toLongOrNull()

  override fun serialize(encoder: Encoder, value: McpTask) {
    (encoder as JsonEncoder).encodeJsonElement(
      buildJsonObject {
        put("createdAt", value.createdAt)
        put("lastUpdatedAt", value.lastUpdatedAt)
        value.pollIntervalMs?.let { put("pollIntervalMs", it) }
        put("status", "working")
        put("taskId", value.taskId)
        put("ttlMs", value.ttlMs?.let { JsonPrimitive(it) } ?: JsonNull)
      },
    )
  }

  override fun deserialize(decoder: Decoder): McpTask = read((decoder as JsonDecoder).decodeJsonElement())

  fun read(element: JsonElement): McpTask {
    val task = element as? JsonObject ?: throw SerializationException("a task is not an object")
    return McpTask(text(task, "taskId"), text(task, "createdAt"), text(task, "lastUpdatedAt"), number(task, "ttlMs"), number(task, "pollIntervalMs"))
  }
}

/** Reads and writes a [McpTaskState] as the specification writes it; [result] reads and writes a completed task's result. */
class McpTaskStateSerializer<T>(private val result: KSerializer<T>) : KSerializer<McpTaskState<T>> {
  override val descriptor: SerialDescriptor = buildClassSerialDescriptor("McpTaskState")

  override fun serialize(encoder: Encoder, value: McpTaskState<T>) {
    val output = encoder as JsonEncoder
    val members = (output.json.encodeToJsonElement(McpTaskSerializer, value.task) as JsonObject).toMutableMap()
    when (value) {
      is McpTaskState.Working -> members["status"] = JsonPrimitive("working")
      is McpTaskState.InputRequired -> {
        members["status"] = JsonPrimitive("input_required")
        members["inputRequests"] = JsonObject(value.inputRequests)
      }
      is McpTaskState.Completed -> {
        members["status"] = JsonPrimitive("completed")
        members["result"] = output.json.encodeToJsonElement(result, value.result)
      }
      is McpTaskState.Failed -> {
        members["status"] = JsonPrimitive("failed")
        members["error"] = buildJsonObject {
          put("code", value.error.code)
          value.error.data?.let { put("data", it) }
          put("message", value.error.message)
        }
      }
      is McpTaskState.Cancelled -> members["status"] = JsonPrimitive("cancelled")
    }
    output.encodeJsonElement(JsonObject(members))
  }

  override fun deserialize(decoder: Decoder): McpTaskState<T> {
    val input = decoder as JsonDecoder
    val held = input.decodeJsonElement() as? JsonObject ?: throw SerializationException("a task is not an object")
    val task = McpTaskSerializer.read(held)
    return when ((held["status"] as? JsonPrimitive)?.takeIf { it.isString }?.content) {
      "working" -> McpTaskState.Working(task)
      "input_required" -> McpTaskState.InputRequired(
        task,
        held["inputRequests"] as? JsonObject ?: throw SerializationException("a task holds no `inputRequests`"),
      )
      "completed" -> McpTaskState.Completed(
        task,
        input.json.decodeFromJsonElement(result, held["result"] ?: throw SerializationException("a task holds no `result`")),
      )
      "failed" -> {
        val error = held["error"] as? JsonObject ?: throw SerializationException("a task holds no `error`")
        McpTaskState.Failed(
          task,
          McpTaskError(
            (error["code"] as? JsonPrimitive)?.content?.toIntOrNull() ?: throw SerializationException("an error holds no `code`"),
            (error["message"] as? JsonPrimitive)?.takeIf { it.isString }?.content ?: throw SerializationException("an error holds no `message`"),
            error["data"],
          ),
        )
      }
      "cancelled" -> McpTaskState.Cancelled(task)
      else -> throw SerializationException("a task of a status this client does not read")
    }
  }
}"#;

/// The type an `mcp(content)` operation answers a list of, as the service module declares it in
/// Rust: one block of a tool's `content`, read and written as the specification writes it.
pub const CONTENT_TYPE: &str = r#"/** One block of a tool's `content`: what an `mcp(content)` operation answers a list of. */
@Serializable(with = McpContentSerializer::class)
sealed interface McpContent {
  /** Text. */
  data class Text(val text: String) : McpContent

  /** An image: its bytes and its content type. */
  data class Image(val data: List<UByte>, val mimeType: String) : McpContent

  /** Audio: its bytes and its content type. */
  data class Audio(val data: List<UByte>, val mimeType: String) : McpContent

  /** A link to a resource the client can read. */
  data class ResourceLink(
    val uri: String,
    val name: String,
    val title: String? = null,
    val description: String? = null,
    val mimeType: String? = null,
  ) : McpContent

  /** A resource carried in the result. */
  data class Resource(val uri: String, val mimeType: String? = null, val contents: McpResourceContents) : McpContent
}

/** What an embedded resource holds. */
sealed interface McpResourceContents {
  /** Text. */
  data class Text(val text: String) : McpResourceContents

  /** Bytes. */
  data class Blob(val bytes: List<UByte>) : McpResourceContents
}

/** Who a prompt's message is from. */
@Serializable
enum class McpRole {
  @SerialName("user") User,
  @SerialName("assistant") Assistant,
}

/** One message of a prompt: who it is from, and the block it holds. */
@Serializable
data class McpPromptMessage(val role: McpRole, val content: McpContent)

/** Reads and writes a [McpContent] as the block the specification writes. */
object McpContentSerializer : KSerializer<McpContent> {
  override val descriptor: SerialDescriptor = buildClassSerialDescriptor("McpContent")

  private fun encoded(bytes: List<UByte>): String =
    java.util.Base64.getEncoder().encodeToString(ByteArray(bytes.size) { bytes[it].toByte() })

  private fun decoded(from: JsonObject, key: String): List<UByte> =
    try {
      java.util.Base64.getDecoder().decode(text(from, key)).map { it.toUByte() }
    } catch (rejected: IllegalArgumentException) {
      throw SerializationException("`" + key + "` is not base64")
    }

  private fun text(from: JsonObject, key: String): String =
    optional(from, key) ?: throw SerializationException("a block holds no `" + key + "`")

  private fun optional(from: JsonObject, key: String): String? =
    (from[key] as? JsonPrimitive)?.takeIf { it.isString }?.content

  override fun serialize(encoder: Encoder, value: McpContent) {
    val output = encoder as JsonEncoder
    output.encodeJsonElement(
      when (value) {
        is McpContent.Text -> buildJsonObject { put("text", value.text); put("type", "text") }
        is McpContent.Image ->
          buildJsonObject { put("data", encoded(value.data)); put("mimeType", value.mimeType); put("type", "image") }
        is McpContent.Audio ->
          buildJsonObject { put("data", encoded(value.data)); put("mimeType", value.mimeType); put("type", "audio") }
        is McpContent.ResourceLink -> buildJsonObject {
          put("name", value.name)
          put("type", "resource_link")
          put("uri", value.uri)
          value.title?.let { put("title", it) }
          value.description?.let { put("description", it) }
          value.mimeType?.let { put("mimeType", it) }
        }
        is McpContent.Resource -> buildJsonObject {
          put(
            "resource",
            buildJsonObject {
              put("uri", value.uri)
              value.mimeType?.let { put("mimeType", it) }
              when (val held = value.contents) {
                is McpResourceContents.Text -> put("text", held.text)
                is McpResourceContents.Blob -> put("blob", encoded(held.bytes))
              }
            },
          )
          put("type", "resource")
        }
      },
    )
  }

  override fun deserialize(decoder: Decoder): McpContent {
    val block = (decoder as JsonDecoder).decodeJsonElement() as? JsonObject
      ?: throw SerializationException("a block is not an object")
    return when (optional(block, "type")) {
      "text" -> McpContent.Text(text(block, "text"))
      "image" -> McpContent.Image(decoded(block, "data"), text(block, "mimeType"))
      "audio" -> McpContent.Audio(decoded(block, "data"), text(block, "mimeType"))
      "resource_link" -> McpContent.ResourceLink(
        text(block, "uri"),
        text(block, "name"),
        optional(block, "title"),
        optional(block, "description"),
        optional(block, "mimeType"),
      )
      "resource" -> {
        val resource = block["resource"] as? JsonObject ?: throw SerializationException("a resource block holds no resource")
        McpContent.Resource(
          text(resource, "uri"),
          optional(resource, "mimeType"),
          if (resource["blob"] != null) McpResourceContents.Blob(decoded(resource, "blob")) else McpResourceContents.Text(text(resource, "text")),
        )
      }
      else -> throw SerializationException("a block of a type this client does not read")
    }
  }
}"#;

/// Where the accessor writes the tools, as the comma-joined Kotlin literals of their JSON text.
pub const TOOLS_MARKER: &str = "@MCP_TOOLS@";
/// Where the accessor writes the names, as `kind:name` Kotlin literals.
pub const NAMES_MARKER: &str = "@MCP_NAMES@";
/// Where the accessor writes the instructions: a Kotlin literal or `null`.
pub const INSTRUCTIONS_MARKER: &str = "@MCP_INSTRUCTIONS@";
/// Where the accessor writes the version of the crate that declares the service.
pub const VERSION_MARKER: &str = "@MCP_VERSION@";
/// Where the accessor writes the resources, as `Kotlin` literals of their JSON text.
pub const RESOURCES_MARKER: &str = "@MCP_RESOURCES@";
/// Where the accessor writes the resource templates, as `Kotlin` literals of their JSON text.
pub const TEMPLATES_MARKER: &str = "@MCP_TEMPLATES@";

/// Where the accessor writes the prompts, as the comma-joined Kotlin literals of their JSON text.
pub const PROMPTS_MARKER: &str = "@MCP_PROMPTS@";

/// Where the accessor writes each resource template's message schema, as Kotlin literals of
/// their JSON text.
pub const READS_MARKER: &str = "@MCP_READS@";

/// The text the accessor replaces with the skills' JSON texts, each a Kotlin literal.
pub const SKILLS_MARKER: &str = "@MCP_SKILLS@";

/// The text the accessor replaces with the files of the skills folder, each `"uri" to "json"`.
pub const SKILL_FILES_MARKER: &str = "@MCP_SKILL_FILES@";

/// Where the emitted text lists the capabilities, as Kotlin literals of their JSON text.
const CAPABILITIES_MARKER: &str = "@MCP_CAPABILITIES@";

/// A task method's case in the route of `tasks/...`, and the function it calls.
type TaskCase = (String, String);

/// The expression of the message a resource, prompt or task request carries, and the one of the
/// JSON schema its members are located by when the message does not read.
#[derive(Clone, Copy)]
struct Message<'text> {
    /// A refused read lists every mismatch the walk finds, not the first alone.
    every: bool,
    schema: &'text str,
    source: &'text str,
}

impl<'text> Message<'text> {
    const fn unschemed(source: &'text str) -> Self {
        Self {
            every: false,
            schema: "null",
            source,
        }
    }
}

/// The helpers that read a request's message, each where an arm or a prompt calls it.
fn receiving_text(service: &ServiceDef, prefix: &str, named: &str, fields: &str) -> String {
    let tools = service.operations.iter().any(OperationDef::is_mcp_tool);
    let prompts = service.operations.iter().any(OperationDef::is_mcp_prompt);
    let headers: Vec<_> = service
        .operations
        .iter()
        .filter(|operation| operation.is_mcp_tool())
        .flat_map(|operation| HttpShape::of(operation).header_in)
        .collect();
    [
        (true, RECEIVING),
        (tools, ARGUMENTS),
        (true, RECEIVE),
        (tools, TOOL_SCHEMA),
        (prompts, PROMPT_SCHEMA),
        (
            service.operations.iter().any(|operation| {
                operation
                    .mcp
                    .resource
                    .as_ref()
                    .is_some_and(McpResourceUri::is_template)
            }),
            READ_SCHEMA,
        ),
        (!headers.is_empty(), HEADER),
        (
            headers
                .iter()
                .any(|header| option_inner(&header.ty).is_some()),
            OPTIONAL_HEADER,
        ),
    ]
    .into_iter()
    .filter(|(written, _)| *written)
    .map(|(_, template)| fill(template, prefix, named, fields))
    .collect::<Vec<_>>()
    .join("\n\n")
}

/// Whether the arm of `operation` writes a header beside the value it answers.
fn puts_headers(operation: &OperationDef) -> bool {
    let shape = HttpShape::of(operation);
    !matches!(operation.outcome, OperationOutcome::OneWay)
        && ((operation.mcp.task.is_none()
            && operation.mcp.content.is_none()
            && !shape.header_out.is_empty())
            || (operation.mcp.interview.is_none() && !shape.error_header_out.is_empty()))
}

fn asking_text(service: &ServiceDef, prefix: &str, named: &str, fields: &str) -> String {
    if service
        .operations
        .iter()
        .any(|operation| operation.mcp.interview.is_some())
    {
        fill(INTERVIEW, prefix, named, fields)
    } else {
        String::new()
    }
}

fn blocks_text(service: &ServiceDef, prefix: &str, named: &str, fields: &str) -> String {
    let mut texts = Vec::new();
    if service
        .operations
        .iter()
        .any(|operation| operation.mcp.content.is_some())
    {
        texts.push(fill(CONTENT, prefix, named, fields));
    }
    if service.operations.iter().any(is_content_pair) {
        texts.push(fill(MEDIA, prefix, named, fields));
    }
    texts.join("\n\n")
}

/// Stands in the emitted text for the key serde tags the arm an operation asks with, and for the
/// name it writes the arm under and the key it holds the arm's members under: `part` is `TAG`, `WIRE`
/// or `CONTENT`.
fn arm_marker(operation: &OperationDef, part: &str) -> String {
    format!("@MCP_ARM_{part}_{}@", written(&operation.ident))
}

/// Stands in the emitted text for the JSON text of the form `mcp_form_{operation}()` answers.
pub fn form_marker(operation: &OperationDef) -> String {
    format!("@MCP_FORM_{}@", written(&operation.ident))
}

/// The statements that read the answers of a retried form call into the arguments, ahead of the
/// message's own read.
fn answers_stmt(prefix: &str, operation: &OperationDef) -> String {
    let Some(wire) = answers_key(operation) else {
        return String::new();
    };
    let key = kotlin_quoted(&wire);
    let tool = kotlin_quoted(operation.mcp_tool_name());
    let read = match &operation.inputs {
        OperationInputs::Generated(fields) => fields
            .iter()
            .find(|(field, _)| wire_key(field) == wire)
            .and_then(|(_, ty)| option_inner(ty)),
        OperationInputs::Empty | OperationInputs::Named(_) => None,
    }
    .map_or_else(String::new, |form| {
        format!(
            "          try {{\n            \
             Json.decodeFromJsonElement({}, mcpAnswered)\n          \
             }} catch (rejected: IllegalArgumentException) {{\n            \
             {prefix}McpRefuse(\"failed-validation\", {tool}, null, listOf({key} to (rejected.message ?: rejected.toString())))\n          \
             }}\n",
            read_serializer(form)
        )
    });
    format!(
        "      var mcpDeclined = false\n      \
         val mcpResponse = (mcpParams[\"inputResponses\"] as? JsonObject)?.get({key}) as? JsonObject\n      \
         if (mcpResponse != null) {{\n        \
         if ((mcpResponse[\"action\"] as? JsonPrimitive)?.content == \"accept\") {{\n          \
         val mcpAnswered = mcpResponse[\"content\"] ?: JsonObject(emptyMap())\n{read}          \
         mcpArguments[{key}] = mcpAnswered\n        \
         }} else {{\n          \
         mcpArguments.remove({key})\n          \
         mcpDeclined = true\n        \
         }}\n      \
         }}\n"
    )
}

/// The scopes `prompts/get` needs, by the name of the prompt.
fn prompt_scopes(table: &ScopeTable) -> String {
    if table.prompts.is_empty() {
        return String::new();
    }
    let mut text = String::from("  if (method == \"prompts/get\") {\n    when (name) {\n");
    for (prompt, scopes) in &table.prompts {
        let list = scopes
            .iter()
            .map(|scope| kotlin_quoted(scope))
            .collect::<Vec<_>>()
            .join(", ");
        let _ = writeln!(
            text,
            "      {} -> return listOf({list})",
            kotlin_quoted(prompt)
        );
    }
    text.push_str("    }\n  }\n");
    text
}

/// The scopes the task methods need, by the tool that started the task.
fn task_scopes(table: &ScopeTable) -> String {
    let list = |scopes: &[String]| {
        format!(
            "listOf({})",
            scopes
                .iter()
                .map(|scope| kotlin_quoted(scope))
                .collect::<Vec<_>>()
                .join(", ")
        )
    };
    let mut text = String::new();
    for (method, rows) in &table.tasks {
        let _ = writeln!(
            text,
            "  if (method == {} && name != null) {{\n    when (name.substringBefore(':')) {{",
            kotlin_quoted(method)
        );
        for (tool, scopes) in rows {
            let _ = writeln!(
                text,
                "      {} -> return {}",
                kotlin_quoted(tool),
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
            "listOf({})",
            scopes
                .iter()
                .map(|scope| kotlin_quoted(scope))
                .collect::<Vec<_>>()
                .join(", ")
        )
    };
    let mut text = String::new();
    if table.has_templates() {
        text.push_str(
            "  fun matches(uri: String, template: List<Pair<String, Boolean>>): Boolean {\n    \
             var rest = uri\n    \
             for ((text, placeholder) in template) {\n      \
             if (placeholder) {\n        \
             val slash = rest.indexOf('/')\n        \
             val end = if (slash < 0) rest.length else slash\n        \
             if (end == 0) return false\n        \
             rest = rest.substring(end)\n      \
             } else {\n        \
             if (!rest.startsWith(text)) return false\n        \
             rest = rest.substring(text.length)\n      \
             }\n    \
             }\n    \
             return rest.isEmpty()\n  \
             }\n\n",
        );
    }
    if !table.tools.is_empty() {
        text.push_str("  if (method == \"tools/call\") {\n    when (name) {\n");
        for (tool, scopes) in &table.tools {
            let _ = writeln!(
                text,
                "      {} -> return {}",
                kotlin_quoted(tool),
                list(scopes)
            );
        }
        text.push_str("    }\n  }\n");
    }
    text.push_str(&prompt_scopes(table));
    text.push_str(&task_scopes(table));
    if !table.reads.is_empty() {
        text.push_str("  if (method == \"resources/read\" && name != null) {\n");
        for (uri, scopes) in &table.reads {
            match uri {
                ReadUri::Fixed(fixed) => {
                    let _ = writeln!(
                        text,
                        "    if (name == {}) return {}",
                        kotlin_quoted(fixed),
                        list(scopes)
                    );
                }
                ReadUri::Template(parts) => {
                    let pairs: Vec<String> = parts
                        .iter()
                        .map(|(part, placeholder)| {
                            format!("{} to {placeholder}", kotlin_quoted(part))
                        })
                        .collect();
                    let _ = writeln!(
                        text,
                        "    if (matches(name, listOf({}))) return {}",
                        pairs.join(", "),
                        list(scopes)
                    );
                }
            }
        }
        text.push_str("    return emptyList()\n  }\n");
    }
    if let Some(scopes) = &table.listing {
        let _ = writeln!(
            text,
            "  if (method == \"resources/list\") return {}",
            list(scopes)
        );
    }
    if !table.completions.is_empty() {
        text.push_str("  if (method == \"completion/complete\" && name != null) {\n");
        for (uri, scopes) in &table.completions {
            let _ = writeln!(
                text,
                "    if (name == {}) return {}",
                kotlin_quoted(uri),
                list(scopes)
            );
        }
        text.push_str("  }\n");
    }
    text
}

/// One `"tool" to <marker>,` entry per tool: the accessor writes `true` or `false` over each
/// marker, from `wrapped_{operation}()`.
pub(super) fn tool_entries(service: &ServiceDef) -> String {
    service
        .operations
        .iter()
        .enumerate()
        .filter(|(_, operation)| operation.is_mcp_tool())
        .map(|(at, operation)| {
            format!(
                "{} to {},",
                kotlin_quoted(operation.mcp_tool_name()),
                wrapped_marker(at)
            )
        })
        .collect::<Vec<_>>()
        .join("\n  ")
}

/// The marker the accessor replaces with the wrapping of the operation at `at`.
pub fn wrapped_marker(at: usize) -> String {
    format!("@MCP_WRAPPED_{at}@")
}

/// `template` with the service's names, and serde's words for what is no document, written over
/// their placeholders.
fn fill(template: &str, prefix: &str, named: &str, fields: &str) -> String {
    template
        .replace("@P@", prefix)
        .replace("@N@", named)
        .replace("@F@", fields)
        .replace(
            "@NOT_A_DOCUMENT_KEY@",
            &NOT_A_DOCUMENT_KEY.map(kotlin_quoted).join(", "),
        )
        .replace("@EXPECTED_VALUE@", EXPECTED_VALUE)
        .replace("@NUMBER_OUT_OF_RANGE@", NUMBER_OUT_OF_RANGE)
}

/// One statement per interview whose answers are a form, writing its form over its marker.
fn form_replacements(service: &ServiceDef) -> Vec<TokenStream> {
    service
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
            quote! { text = text.replace(#marker, &literal(&Self::#method().to_string())); }
        })
        .collect()
}

/// One statement per interview and part, writing the tag key, the wire name and the content key of its arm.
fn arm_replacements(service: &ServiceDef) -> Vec<TokenStream> {
    service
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
                quote! { text = text.replace(#marker, &literal(Self::#method())); }
            })
        })
        .collect()
}

/// `kotlin_mcp_service()` on the service's registry: the text above, with the tools, the names and
/// the instructions, which only the compiled service can give, written over their markers when it
/// runs in the consuming program.
pub fn accessor(service: &ServiceDef) -> TokenStream {
    let text = emit(service).join("\n\n");
    let wrapped = wrapped_replacements(service);
    let literal = literal_fn();
    let forms = form_replacements(service);
    let arms = arm_replacements(service);
    quote! {
        #[doc = " The service's generated Kotlin `mcp` server: its catalog, the route that answers"]
        #[doc = " its `tools/call`, the function that answers one message for the services of an"]
        #[doc = " endpoint, and the dispatchers over text and over plain HTTP terms."]
        pub fn kotlin_mcp_service() -> ::std::string::String {
            #literal
            let tools = Self::mcp_tools()
                .iter()
                .map(|tool| literal(&::std::string::ToString::to_string(tool)))
                .collect::<::std::vec::Vec<_>>()
                .join(", ");
            let names = Self::MCP_NAMES
                .iter()
                .map(|(kind, name)| literal(&format!("{kind}:{name}")))
                .collect::<::std::vec::Vec<_>>()
                .join(", ");
            let resources = Self::mcp_resources()
                .iter()
                .map(|resource| literal(&::std::string::ToString::to_string(resource)))
                .collect::<::std::vec::Vec<_>>()
                .join(", ");
            let templates = Self::mcp_resource_templates()
                .iter()
                .map(|template| literal(&::std::string::ToString::to_string(template)))
                .collect::<::std::vec::Vec<_>>()
                .join(", ");
            let prompts = Self::mcp_prompts()
                .iter()
                .map(|prompt| literal(&::std::string::ToString::to_string(prompt)))
                .collect::<::std::vec::Vec<_>>()
                .join(", ");
            let skills = Self::mcp_skills()
                .iter()
                .map(|skill| literal(&::std::string::ToString::to_string(skill)))
                .collect::<::std::vec::Vec<_>>()
                .join(", ");
            let reads = Self::mcp_read_inputs()
                .into_iter()
                .map(|(name, input)| {
                    literal(&::std::string::ToString::to_string(
                        &::serde_json::json!({ "input": input, "name": name }),
                    ))
                })
                .collect::<::std::vec::Vec<_>>()
                .join(", ");
            let skill_files = Self::mcp_skill_files()
                .iter()
                .map(|file| {
                    format!(
                        "{} to {}",
                        literal(file["uri"].as_str().unwrap_or_default()),
                        literal(&::std::string::ToString::to_string(file))
                    )
                })
                .collect::<::std::vec::Vec<_>>()
                .join(", ");
            let instructions = Self::MCP_INSTRUCTIONS.map_or_else(|| "null".to_owned(), literal);
            let mut text = #text
                .replace(#TOOLS_MARKER, &tools)
                .replace(#RESOURCES_MARKER, &resources)
                .replace(#TEMPLATES_MARKER, &templates)
                .replace(#PROMPTS_MARKER, &prompts)
                .replace(#READS_MARKER, &reads)
                .replace(#SKILLS_MARKER, &skills)
                .replace(#SKILL_FILES_MARKER, &skill_files)
                .replace(#NAMES_MARKER, &names)
                .replace(#INSTRUCTIONS_MARKER, &instructions)
                .replace(#VERSION_MARKER, env!("CARGO_PKG_VERSION"));
            #(#wrapped)*
            #(#forms)*
            #(#arms)*
            text
        }
    }
}

/// One statement per tool that writes whether its message travels under `value`.
pub(super) fn wrapped_replacements(service: &ServiceDef) -> Vec<TokenStream> {
    service
        .enveloped()
        .operations
        .iter()
        .enumerate()
        .map(|(at, operation)| {
            let marker = wrapped_marker(at);
            let wrapped = wrapped_ident(operation);
            quote! { text = text.replace(#marker, &::std::string::ToString::to_string(&Self::#wrapped())); }
        })
        .collect()
}

/// The function that writes a text as a Kotlin string literal, in the consuming program.
fn literal_fn() -> TokenStream {
    quote! {
        fn literal(text: &str) -> ::std::string::String {
            let mut written = ::std::string::String::from("\"");
            for letter in text.chars() {
                match letter {
                    '\\' => written.push_str("\\\\"),
                    '"' => written.push_str("\\\""),
                    '$' => written.push_str("\\$"),
                    '\n' => written.push_str("\\n"),
                    '\r' => written.push_str("\\r"),
                    '\t' => written.push_str("\\t"),
                    other if other < ' ' => {
                        written.push_str(&format!("\\u{:04x}", ::core::primitive::u32::from(other)));
                    }
                    other => written.push(other),
                }
            }
            written.push('"');
            written
        }
    }
}

fn route(
    service: &ServiceDef,
    held: &Resourced<'_>,
    prefix: &str,
    named: &str,
    fields: &str,
) -> String {
    let tools: Vec<&OperationDef> = service
        .operations
        .iter()
        .filter(|operation| operation.is_mcp_tool())
        .collect();
    let mut dispatch = String::new();
    if !tools.is_empty() {
        dispatch.push_str("      \"tools/call\" -> @P@McpTool(handlers, mcpParams@FAULT_ARG@)\n");
    }
    if held.reads().next().is_some() || skilled(service) {
        dispatch.push_str("      \"resources/read\" -> @P@McpRead(handlers, mcpParams)\n");
    }
    if skilled(service) {
        if dynamic_skills(service).is_empty() {
            dispatch.push_str("      \"skills/get\" -> @P@McpSkillGet(mcpParams)\n");
            dispatch.push_str("      \"skills/list\" -> @P@McpSkillList()\n");
        } else {
            dispatch.push_str("      \"skills/get\" -> @P@McpSkillGet(handlers, mcpParams)\n");
            dispatch.push_str("      \"skills/list\" -> @P@McpSkillList(handlers)\n");
        }
    }
    if held.listing.is_some() {
        dispatch.push_str("      \"resources/list\" -> @P@McpList(handlers, mcpParams)\n");
    }
    if service.operations.iter().any(OperationDef::is_mcp_prompt) {
        dispatch.push_str("      \"prompts/get\" -> @P@McpGetPrompt(handlers, mcpParams)\n");
    }
    let tasked = service
        .operations
        .iter()
        .any(|operation| operation.mcp.task.is_some());
    if tasked {
        dispatch.push_str(
            "      \"tasks/get\", \"tasks/cancel\", \"tasks/update\" -> @P@McpTasks(handlers, mcpMethod, mcpParams)\n",
        );
    }
    if !held.completions.is_empty() {
        dispatch.push_str("      \"completion/complete\" -> @P@McpComplete(handlers, mcpParams)\n");
    }
    let one_way = tools
        .iter()
        .any(|operation| matches!(operation.outcome, OperationOutcome::OneWay));
    let carried = |text: String| {
        if one_way {
            text.replace("@FAULT_PUBLIC@", ", onFault")
                .replace("@FAULT_ARG@", ", mcpOnFault")
                .replace(
                    "@FAULT_PARAM@",
                    &format!(", mcpOnFault: ({fields}) -> Unit"),
                )
        } else {
            text.replace("@FAULT_PUBLIC@", "")
                .replace("@FAULT_ARG@", "")
                .replace("@FAULT_PARAM@", "")
        }
    };
    let mut text = carried(
        fill(ROUTE_HEAD, prefix, named, fields)
            .replace("@DISPATCH@", &fill(&dispatch, prefix, named, fields)),
    );
    if !tools.is_empty() {
        let arms = tools
            .iter()
            .map(|operation| arm(operation, prefix, named, fields))
            .collect::<Vec<_>>()
            .join("\n");
        text.push_str(&carried(fill(TOOL_HEAD, prefix, named, fields)));
        text.push_str(&arms);
        text.push('\n');
        text.push_str(TOOL_TAIL);
    }
    text.push_str(&resource_functions(service, held, prefix, named, fields));
    if tasked {
        text.push_str(&task_functions(service, prefix, named, fields));
    }
    text
}

/// The case and the function of `tasks/get` for the task tool `start`, calling `target`.
fn task_get(
    (prefix, named, fields): (&str, &str, &str),
    start: &OperationDef,
    target: &OperationDef,
) -> TaskCase {
    let tool = start.mcp_tool_name();
    let op = pascal(start);
    let success = format!(
        "        {prefix}McpResultOf(JsonObject({prefix}McpTaskView(mcpTask, mcpEncoded as JsonObject) + mapOf(\"resultType\" to JsonPrimitive(\"complete\"))))"
    );
    let refusal = kotlin_quoted(&format!("{tool}: the service refused the task"));
    let function = format!(
        "\n\nprivate suspend fun {prefix}McpTaskGet{op}(handlers: {named}Handlers, mcpTask: String, mcpHeld: String): JsonObject {{\n{}\n",
        resource_body(
            target,
            prefix,
            named,
            fields,
            Message::unschemed("JsonPrimitive(mcpHeld)"),
            &refusal,
            &success
        )
    );
    let case = format!(
        "    \"tasks/get\" to {} -> {prefix}McpTaskGet{op}(handlers, mcpTask, mcpHeld)\n",
        kotlin_quoted(tool)
    );
    (case, function)
}

/// The case and the function of `tasks/cancel` for the task tool `start`, calling `target`.
fn task_cancel(
    (prefix, named, fields): (&str, &str, &str),
    start: &OperationDef,
    target: &OperationDef,
) -> TaskCase {
    let tool = start.mcp_tool_name();
    let op = pascal(start);
    let refusal = kotlin_quoted(&format!("{tool}: the service refused to cancel the task"));
    let success = format!("        {prefix}McpResultOf(JsonObject(emptyMap()))");
    let function = format!(
        "\n\nprivate suspend fun {prefix}McpTaskCancel{op}(handlers: {named}Handlers, mcpHeld: String): JsonObject {{\n{}\n",
        resource_body(
            target,
            prefix,
            named,
            fields,
            Message::unschemed("JsonPrimitive(mcpHeld)"),
            &refusal,
            &success
        )
    );
    let case = format!(
        "    \"tasks/cancel\" to {} -> {prefix}McpTaskCancel{op}(handlers, mcpHeld)\n",
        kotlin_quoted(tool)
    );
    (case, function)
}

/// The case and the functions of `tasks/update` for the task tool `start`, calling `target`.
fn task_update(
    (prefix, named, fields): (&str, &str, &str),
    start: &OperationDef,
    target: &OperationDef,
) -> Option<TaskCase> {
    let tool = start.mcp_tool_name();
    let op = pascal(start);
    let OperationInputs::Generated(members) = &target.inputs else {
        return None;
    };
    let keys: Vec<String> = members
        .iter()
        .map(|(field, _)| kotlin_quoted(&wire_key(field)))
        .collect();
    let [id_key, key_key, action_key, content_key] = keys.as_slice() else {
        return None;
    };
    let refusal = kotlin_quoted(&format!("{tool}: the service refused the answer"));
    let success = format!("        {prefix}McpResultOf(JsonObject(emptyMap()))");
    let mut function = format!(
        "\n\nprivate suspend fun {prefix}McpTaskAnswer{op}(handlers: {named}Handlers, mcpMessage: JsonObject): JsonObject {{\n{}\n",
        resource_body(
            target,
            prefix,
            named,
            fields,
            Message::unschemed("mcpMessage"),
            &refusal,
            &success
        )
    );
    let _ = write!(
        function,
        "\n\nprivate suspend fun {prefix}McpTaskUpdate{op}(handlers: {named}Handlers, mcpHeld: String, mcpParams: JsonObject): JsonObject {{\n  \
         val mcpResponses = mcpParams[\"inputResponses\"] as? JsonObject\n    \
         ?: return {prefix}McpErrorOf({prefix}McpErrorObject(-32602, \"Invalid params: tasks/update needs `inputResponses`\", null))\n  \
         for (mcpKey in mcpResponses.keys.sorted()) {{\n    \
         val mcpResponse = mcpResponses[mcpKey] as? JsonObject\n    \
         val mcpAnswer = {prefix}McpTaskAnswer{op}(handlers, buildJsonObject {{\n      \
         put({id_key}, mcpHeld)\n      \
         put({key_key}, mcpKey)\n      \
         put({action_key}, (mcpResponse?.get(\"action\") as? JsonPrimitive)?.takeIf {{ it.isString }}?.content ?: \"\")\n      \
         mcpResponse?.get(\"content\")?.let {{ put({content_key}, {prefix}McpServeText(it)) }}\n    }})\n    \
         if (mcpAnswer[\"error\"] != null) return mcpAnswer\n  }}\n  \
         return {prefix}McpResultOf(JsonObject(emptyMap()))\n}}"
    );
    let case = format!(
        "    \"tasks/update\" to {} -> {prefix}McpTaskUpdate{op}(handlers, mcpHeld, mcpParams)\n",
        kotlin_quoted(tool)
    );
    Some((case, function))
}

/// The start of a task, and the route of `tasks/get`, `tasks/cancel` and `tasks/update`.
fn task_functions(service: &ServiceDef, prefix: &str, named: &str, fields: &str) -> String {
    let held_names = (prefix, named, fields);
    let mut text = format!(
        "\n\nprivate fun {prefix}McpDeclaresTasks(params: JsonObject): Boolean =\n  \
         ((((params[\"_meta\"] as? JsonObject)?.get({prefix}McpCapabilitiesKey) as? JsonObject)?.get(\"extensions\") as? JsonObject)\n    \
         ?.get(\"io.modelcontextprotocol/tasks\")) is JsonObject\n\n\
         private fun {prefix}McpTaskStart(handle: JsonObject, tool: String, params: JsonObject): JsonObject {{\n  \
         if (!{prefix}McpDeclaresTasks(params)) return {prefix}McpDone(handle, null)\n  \
         val held = (handle[\"taskId\"] as JsonPrimitive).content\n  \
         return {prefix}McpResultOf(JsonObject(handle + mapOf(\"resultType\" to JsonPrimitive(\"task\"), \"taskId\" to JsonPrimitive(\"$tool:$held\"))))\n}}\n\n\
         private suspend fun {prefix}McpTasks(handlers: {named}Handlers, mcpMethod: String, mcpParams: JsonObject): JsonObject? {{\n  \
         val mcpTask = (mcpParams[\"taskId\"] as? JsonPrimitive)?.takeIf {{ it.isString }}?.content ?: return null\n  \
         val mcpColon = mcpTask.indexOf(':')\n  \
         if (mcpColon < 0) return null\n  \
         val mcpTool = mcpTask.substring(0, mcpColon)\n  \
         val mcpHeld = mcpTask.substring(mcpColon + 1)\n  \
         return when (mcpMethod to mcpTool) {{\n"
    );
    let mut functions = String::new();
    for start in service
        .operations
        .iter()
        .filter(|operation| operation.mcp.task.is_some())
    {
        let Some(task) = start.mcp.task.as_ref() else {
            continue;
        };
        let find = |name: &Option<String>| {
            let wanted = name.as_deref()?;
            service
                .operations
                .iter()
                .find(|candidate| written(&candidate.ident) == wanted)
        };
        let cases = [
            find(&task.get).map(|target| task_get(held_names, start, target)),
            find(&task.cancel).map(|target| task_cancel(held_names, start, target)),
            find(&task.update).and_then(|target| task_update(held_names, start, target)),
        ];
        for (case, function) in cases.into_iter().flatten() {
            text.push_str(&case);
            functions.push_str(&function);
        }
    }
    text.push_str("    else -> null\n  }\n}");
    text.push_str(&functions);
    text
}

/// The `capabilities` the catalog lists, as the Kotlin literals of their JSON text.
fn capabilities_literal(service: &ServiceDef, held: &Resourced<'_>, skilled: bool) -> String {
    let mut capabilities = vec![kotlin_quoted("{\"tools\":{}}")];
    if service.operations.iter().any(OperationDef::is_mcp_prompt) {
        capabilities.push(kotlin_quoted("{\"prompts\":{}}"));
    }
    if held.is_served() || skilled {
        capabilities.push(kotlin_quoted("{\"resources\":{}}"));
    }
    if skilled {
        capabilities.push(kotlin_quoted(
            "{\"extensions\":{\"io.modelcontextprotocol/skills\":{}}}",
        ));
    }
    if !held.completions.is_empty() {
        capabilities.push(kotlin_quoted("{\"completions\":{}}"));
    }
    if service
        .operations
        .iter()
        .any(|operation| operation.mcp.task.is_some())
    {
        capabilities.push(kotlin_quoted(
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
    "/** One resource of a listing, as `resources/list` writes it. */
@Serializable
data class @N@McpResource(
  val uri: String,
  val name: String,
  val title: String? = null,
  val description: String? = null,
  val mimeType: String? = null,
  val size: Long? = null,
)

/** One page of `resources/list`, with the cursor of the next where there is one. */
@Serializable
data class @N@McpResourcePage(val resources: List<@N@McpResource>, val nextCursor: String? = null)"
        .replace("@N@", &service.ident.to_string())
}

/// The functions that answer the requests the resources, the listing and the completions own.
fn resource_functions(
    service: &ServiceDef,
    held: &Resourced<'_>,
    prefix: &str,
    named: &str,
    fields: &str,
) -> String {
    let prompts: Vec<&OperationDef> = service
        .operations
        .iter()
        .filter(|operation| operation.is_mcp_prompt())
        .collect();
    let tasked = service
        .operations
        .iter()
        .any(|operation| operation.mcp.task.is_some());
    if !held.any() && prompts.is_empty() && !skilled(service) && !tasked {
        return String::new();
    }
    let reads = held.reads().next().is_some();
    let mut text = String::new();
    if reads {
        text.push_str(&fill(CAPTURED, prefix, named, fields));
    }
    text.push_str(&fill(RESOURCE_SUPPORT, prefix, named, fields));
    if reads || skilled(service) {
        text.push_str(&fill(ANSWER_OF, prefix, named, fields));
    }
    text.push_str(&fill(FAULTED_REQUEST, prefix, named, fields));
    if !prompts.is_empty() {
        text.push_str(&prompt_dispatch(&prompts, prefix, named));
        for operation in &prompts {
            text.push_str(&prompt_function(operation, prefix, named, fields));
        }
    }
    if reads || skilled(service) {
        text.push_str(&read_dispatch(service, held, prefix, named));
        for operation in held.reads() {
            text.push_str(&resource_read(operation, prefix, named, fields));
        }
        for operation in dynamic_skills(service) {
            text.push_str(&skill_read(operation, prefix, named, fields));
        }
    }
    if skilled(service) {
        let dynamic = dynamic_skills(service);
        for operation in &dynamic {
            text.push_str(&skill_entry(operation, prefix, named));
        }
        if !dynamic.is_empty() {
            text.push_str(&fill(SKILL_HELPERS, prefix, named, fields));
        }
        text.push_str(&skill_get(service, prefix, named));
    }
    if let Some(operation) = held.listing {
        text.push_str(&resource_listing(operation, prefix, named, fields));
    }
    if !held.completions.is_empty() {
        text.push_str(&complete_dispatch(service, held, prefix, named));
        for operation in &held.completions {
            text.push_str(&resource_completion(operation, prefix, named, fields));
        }
    }
    text
}

/// The read of a file of a skill an operation writes: the frontmatter ahead of the manifest's text.
fn skill_read(operation: &OperationDef, prefix: &str, named: &str, fields: &str) -> String {
    let Some((skill, _)) = operation.mcp.skill.as_ref() else {
        return String::new();
    };
    let blob = matches!(
        &operation.outcome,
        OperationOutcome::Reply { success, error: _error } if matches!(success.as_ref(), Type::Tuple(_))
    );
    let content = if blob {
        "          val mcpBytes = answered.value.slot0.map { it.toByte() }.toByteArray()\n          \
         put(\"blob\", java.util.Base64.getEncoder().encodeToString(mcpBytes))\n          \
         put(\"mimeType\", answered.value.slot1)"
            .to_owned()
    } else {
        let frontmatter = kotlin_quoted(&written_frontmatter(
            skill,
            operation.doc.as_deref().unwrap_or_default(),
        ));
        format!(
            "          put(\"mimeType\", \"text/markdown\")\n          \
             put(\"text\", (if (mcpPath == \"SKILL.md\") {frontmatter} else \"\") + mcpEncoded.jsonPrimitive.content)"
        )
    };
    let success = format!(
        "        {prefix}McpAnswerOf(\n          \"private\",\n          0,\n          \"contents\",\n          \
         buildJsonArray {{\n            add(\n              buildJsonObject {{\n          put(\"uri\", mcpUri)\n{content}\n              }},\n            )\n          }},\n        )"
    );
    let head = format!(
        "\n\nprivate suspend fun {prefix}McpReadSkill{op}(handlers: {named}Handlers, mcpUri: String, mcpPath: String): JsonObject {{\n",
        op = pascal(operation),
    );
    format!(
        "{head}{}",
        resource_body(
            operation,
            prefix,
            named,
            fields,
            Message::unschemed("JsonPrimitive(mcpPath)"),
            "\"Skill file not found\"",
            &success,
        )
    )
}

/// The `skills/get` of the service: the entry its catalog lists under the name or the URI asked,
/// and `skills/list`: every entry. A skill an operation writes is built for the caller, its files
/// read with their digests and sizes.
fn skill_get(service: &ServiceDef, prefix: &str, named: &str) -> String {
    let arms: String = dynamic_skills(service)
        .iter()
        .filter_map(|operation| {
            let (skill, _) = operation.mcp.skill.as_ref()?;
            Some(format!(
                "    {name} -> {prefix}McpSkillEntry{op}(handlers, entry)\n",
                name = kotlin_quoted(skill),
                op = pascal(operation),
            ))
        })
        .collect();
    let finding = format!(
        "  val mcpName = (mcpParams[\"name\"] as? JsonPrimitive)?.takeIf {{ it.isString }}?.content\n  \
         val mcpUri = (mcpParams[\"uri\"] as? JsonPrimitive)?.takeIf {{ it.isString }}?.content\n  \
         for (text in {prefix}McpCatalog[\"skills\"].orEmpty()) {{\n    \
         val entry = Json.parseToJsonElement(text) as JsonObject\n    \
         val frontmatter = entry[\"frontmatter\"] as? JsonObject\n    \
         val held = (mcpName != null && (frontmatter?.get(\"name\") as? JsonPrimitive)?.content == mcpName) ||\n      \
         (mcpUri != null && (entry[\"uri\"] as? JsonPrimitive)?.content == mcpUri)\n    \
         if (!held) continue\n"
    );
    let answer = |skill: &str, built: &str| {
        format!(
            "    return {prefix}McpResultOf(\n      buildJsonObject {{\n        \
             put(\"cacheScope\", if ({built}) \"private\" else \"public\")\n        \
             put(\"resultType\", \"complete\")\n        \
             put(\"skill\", {skill})\n        \
             put(\"ttlMs\", if ({built}) 0 else {prefix}McpListedForMs)\n      }},\n    )\n  }}\n  \
             return null\n}}"
        )
    };
    if arms.is_empty() {
        return format!(
            "\n\nprivate fun {prefix}McpSkillGet(mcpParams: JsonObject): JsonObject? {{\n\
             {finding}{}\n\n\
             private fun {prefix}McpSkillList(): JsonObject =\n  \
             {prefix}McpResultOf(\n    buildJsonObject {{\n      \
             put(\"perCaller\", false)\n      \
             put(\"skills\", JsonArray({prefix}McpCatalog[\"skills\"].orEmpty().map {{ Json.parseToJsonElement(it) }}))\n    }},\n  )",
            answer("entry", "false"),
        );
    }
    format!(
        "\n\n/** The entry of a skill an operation writes, built for the caller; `null` for a skill of the folder. */\n\
         private suspend fun {prefix}McpSkillBuilt(handlers: {named}Handlers, entry: JsonObject): JsonObject? =\n  \
         when (((entry[\"frontmatter\"] as? JsonObject)?.get(\"name\") as? JsonPrimitive)?.content) {{\n\
         {arms}    \
         else -> null\n  }}\n\n\
         private suspend fun {prefix}McpSkillGet(handlers: {named}Handlers, mcpParams: JsonObject): JsonObject? {{\n\
         {finding}    \
         val built = {prefix}McpSkillBuilt(handlers, entry)\n    \
         if (built != null && built[\"error\"] != null) return built\n    \
         val skill = (built?.get(\"result\") as? JsonObject) ?: entry\n\
         {}\n\n\
         private suspend fun {prefix}McpSkillList(handlers: {named}Handlers): JsonObject {{\n  \
         val skills = mutableListOf<JsonElement>()\n  \
         var perCaller = false\n  \
         for (text in {prefix}McpCatalog[\"skills\"].orEmpty()) {{\n    \
         val entry = Json.parseToJsonElement(text) as JsonObject\n    \
         val built = {prefix}McpSkillBuilt(handlers, entry)\n    \
         if (built != null && built[\"error\"] != null) return built\n    \
         if (built != null) perCaller = true\n    \
         skills.add((built?.get(\"result\") as? JsonObject) ?: entry)\n  }}\n  \
         return {prefix}McpResultOf(\n    buildJsonObject {{\n      \
         put(\"perCaller\", perCaller)\n      \
         put(\"skills\", JsonArray(skills))\n    }},\n  )\n}}",
        answer("skill", "built != null"),
    )
}

/// The entry of the skill an operation writes, for the caller: each of its files read, with the
/// digest and size of the bytes the read answers.
fn skill_entry(operation: &OperationDef, prefix: &str, named: &str) -> String {
    let Some((skill, _)) = operation.mcp.skill.as_ref() else {
        return String::new();
    };
    let paths: Vec<String> = once("SKILL.md".to_owned())
        .chain(operation.mcp.files.iter().map(|(path, _)| path.clone()))
        .map(|path| kotlin_quoted(&path))
        .collect();
    format!(
        "\n\nprivate suspend fun {prefix}McpSkillEntry{op}(handlers: {named}Handlers, entry: JsonObject): JsonObject {{\n  \
         val files = mutableListOf<JsonElement>()\n  \
         for (mcpPath in listOf({paths})) {{\n    \
         val mcpUri = {root} + mcpPath\n    \
         val read = {prefix}McpReadSkill{op}(handlers, mcpUri, mcpPath)\n    \
         val error = read[\"error\"]\n    \
         if (error != null) return {prefix}McpErrorOf({prefix}McpListingFailure(error))\n    \
         val bytes = {prefix}McpReadBytes(read)\n    \
         files.add(buildJsonObject {{ put(\"digest\", {prefix}McpDigest(bytes)); put(\"size\", bytes.size); put(\"uri\", mcpUri) }})\n  }}\n  \
         return {prefix}McpResultOf(\n    buildJsonObject {{\n      \
         entry[\"frontmatter\"]?.let {{ put(\"frontmatter\", it) }}\n      \
         put(\"resources\", JsonArray(files))\n      \
         entry[\"uri\"]?.let {{ put(\"uri\", it) }}\n    }},\n  )\n}}",
        op = pascal(operation),
        paths = paths.join(", "),
        root = kotlin_quoted(&format!("skill://{skill}/")),
    )
}

fn read_dispatch(service: &ServiceDef, held: &Resourced<'_>, prefix: &str, named: &str) -> String {
    let mut text = format!(
        "\n\nprivate suspend fun {prefix}McpRead(handlers: {named}Handlers, mcpParams: JsonObject): JsonObject? {{\n  \
         val mcpUri = (mcpParams[\"uri\"] as? JsonPrimitive)?.takeIf {{ it.isString }}?.content ?: return null\n"
    );
    if service.skills.is_some() {
        let _ = write!(
            text,
            "  val mcpFolder = {prefix}McpSkillFiles[mcpUri]\n  \
             if (mcpFolder != null) {{\n    \
             return {prefix}McpAnswerOf(\"public\", {prefix}McpListedForMs, \"contents\", buildJsonArray {{ add(Json.parseToJsonElement(mcpFolder)) }})\n  }}\n"
        );
    }
    for operation in dynamic_skills(service) {
        let Some((skill, _)) = operation.mcp.skill.as_ref() else {
            continue;
        };
        let root = kotlin_quoted(&format!("skill://{skill}/"));
        let paths: Vec<String> = once("SKILL.md".to_owned())
            .chain(operation.mcp.files.iter().map(|(path, _)| path.clone()))
            .map(|path| kotlin_quoted(&path))
            .collect();
        let _ = write!(
            text,
            "  if (mcpUri.startsWith({root})) {{\n    \
             val mcpPath = mcpUri.substring({root}.length)\n    \
             if (mcpPath !in listOf({paths})) {{\n      \
             return {prefix}McpErrorOf({prefix}McpErrorObject(-32602, \"Skill file not found\", null))\n    }}\n    \
             return {prefix}McpReadSkill{op}(handlers, mcpUri, mcpPath)\n  }}\n",
            op = pascal(operation),
            paths = paths.join(", "),
        );
    }
    for (at, operation) in held.reads().enumerate() {
        let Some(resource) = operation.mcp.resource.as_ref() else {
            continue;
        };
        let segments = if resource.is_template() {
            resource
                .segments
                .iter()
                .map(|segment| match segment {
                    PathSegment::Literal(literal) => format!("{} to false", kotlin_quoted(literal)),
                    PathSegment::Placeholder(name) => format!("{} to true", kotlin_quoted(name)),
                })
                .collect::<Vec<_>>()
                .join(", ")
        } else {
            format!("{} to false", kotlin_quoted(&resource.uri))
        };
        let uses_captured = !resource.placeholder_names().is_empty()
            && !matches!(operation.inputs, OperationInputs::Empty);
        let local = if uses_captured {
            format!("mcpCaptured{at}")
        } else {
            format!("mcpMatched{at}")
        };
        let arguments = if uses_captured {
            format!("handlers, mcpUri, {local}")
        } else {
            "handlers, mcpUri".to_owned()
        };
        let _ = write!(
            text,
            "  val {local} = {prefix}McpCaptured(listOf({segments}), mcpUri)\n  \
             if ({local} != null) return {prefix}McpRead{op}({arguments})\n",
            op = pascal(operation),
        );
    }
    text.push_str("  return null\n}");
    text
}

/// `template` with each place a service that declares groups writes more than one that declares
/// none filled in for the one it is.
fn shaped(template: &str, grouped: bool, sourced: bool) -> String {
    sourced_shaped(
        &grouped_shaped(template, grouped, sourced),
        grouped,
        sourced,
    )
}

/// The types and functions of the skill source, for a service that declares `mcp(skill_source)`.
fn source_text(grouped: bool, sourced: bool, prefix: &str, named: &str, fields: &str) -> String {
    if !sourced {
        return String::new();
    }
    let held = |text: &str| {
        if grouped {
            text.to_owned()
        } else {
            String::new()
        }
    };
    let functions = SOURCE_FUNCTIONS
        .replace("@LISTSKILLSDESC@", &kotlin_quoted(LIST_SKILLS_DESCRIPTION))
        .replace("@READSKILLDESC@", &kotlin_quoted(READ_SKILL_DESCRIPTION))
        .replace(
            "@GROUPHELD@",
            &held("  if (@P@McpToolsListed(endpoint)) names.add(\"mcp-tool-groups\")\n"),
        )
        .replace(
            "@GROUPSKILLHELD@",
            &held(&format!(
                "  if (@P@McpToolsListed(endpoint)) held.add(@P@McpHeldSkill({}, \"mcp-tool-groups\", listOf(\"SKILL.md\")))\n",
                kotlin_quoted(SKILL_DESCRIPTION)
            )),
        )
        .replace("@SOURCESCOPES@", &held("\n  scopes: List<String>?,"))
        .replace("@SOURCESCOPESARG@", &held(" scopes,"))
        .replace(
            "@SOURCEGROUPREAD@",
            &held("    val group = @P@McpGroupSkill(\"resources/read\", read, endpoint, scopes)\n    if (group != null) return @P@McpSkillRead(group)\n"),
        );
    let caller = if grouped {
        String::new()
    } else {
        "/** What the stdio dispatcher's `handlers` answers for one call: the handlers and the source of the skills of the caller. */\ndata class @N@McpCaller(val handlers: @N@Handlers, val skills: @N@McpSkillSource)\n\n".to_owned()
    };
    fill(&format!("{caller}{functions}"), prefix, named, fields)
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
            .replace(
                "    \"tools/list\" -> @P@McpResultOf(@P@McpListedTools(endpoint, scopes))",
                "    \"tools/list\" -> @P@McpWithSkillTools(@P@McpResultOf(@P@McpListedTools(endpoint, scopes)))",
            )
            .replace(
                "    \"skills/list\" -> if (@P@McpSkillsRouted(endpoint)) {\n      return @P@McpBegun.Routed(request)\n    } else {\n      @P@McpResultOf(@P@McpListedSkills(endpoint))\n    }\n",
                "    \"skills/list\" -> return @P@McpBegun.Routed(request)\n",
            )
            .replace(
                "  val grouped = @P@McpGroupAnswer(method, @P@McpParams(request), endpoint, scopes, grouping)\n",
                "  val grouped = @P@McpGroupAnswer(method, @P@McpParams(request), endpoint, scopes, grouping)?.let { if (method == \"tools/list\") @P@McpWithSkillTools(it) else it }\n",
            )
            .replace(
                "data class @N@McpCaller(val handlers: @N@Handlers, val groups: @N@McpGroupState)",
                "data class @N@McpCaller(val handlers: @N@Handlers, val groups: @N@McpGroupState, val skills: @N@McpSkillSource)",
            )
            .replace(
                "{ call -> callerOf(call).groups }, changes",
                if grouped {
                    "{ call -> callerOf(call).groups }, { call -> callerOf(call).skills }, changes"
                } else {
                    "{ call -> callerOf(call).skills }, changes"
                },
            )
    } else {
        template.to_owned()
    };
    answered
        .replace(
            "@@ENDPOINT_SOURCE@@",
            if sourced { "" } else { ENDPOINT_SOURCE_NONE },
        )
        .replace("@@DISCOVER_SOURCED@@", &held(DISCOVER_SOURCED))
        .replace(
            "@@HOST_SKILLS@@",
            &held("val skills: (@N@McpCall) -> @N@McpSkillSource, "),
        )
        .replace(
            "@@HOST_SKILLS_DOC@@",
            &held("\n * [skills] answers the source of the skills of the caller of the request in flight."),
        )
        .replace("@@ASK_SOURCE@@", &held("\n  sourcing: @P@McpSourcing,"))
        .replace(
            "@@ASK_SOURCE_ANSWER@@",
            &held(&ASK_SOURCE_ANSWER.replace("@SCOPESARG@", if grouped { " scopes," } else { "" })),
        )
        .replace("@@SKILLS_SOURCED@@", &held(SKILLS_SOURCED))
        .replace(
            "@@ASK_STDIO_SOURCE@@",
            &held(", @P@McpSourcing(host.skills(call))"),
        )
        .replace(
            "@@ASK_HTTP_SOURCE@@",
            &held(", @P@McpSourcing(admitted.skills)"),
        )
        .replace("@@CALLER_SKILLS@@", &held("val skills: @N@McpSkillSource, "))
        .replace(
            "@@ADMITTED_SKILLS_DOC@@",
            &held(", the source of its skills"),
        )
}

/// `template` with each place a service that declares groups writes more than one that declares
/// none filled in for the one it is. A service that declares `mcp(skill_source)` builds its
/// caller the way a grouped one does.
fn grouped_shaped(template: &str, grouped: bool, sourced: bool) -> String {
    let pick = |plain: &str, taught: &str| (if grouped { taught } else { plain }).to_owned();
    let called =
        |plain: &str, held: &str| (if grouped || sourced { held } else { plain }).to_owned();
    template
        .replace("@@SHARED@@", &pick("", "name.startsWith(\"group:\") || "))
        .replace("@@ENDPOINT_GROUPS@@", &pick(ENDPOINT_GROUPS_NONE, ENDPOINT_GROUPS_JOINED))
        .replace("@@DISCOVER_TAUGHT@@", &pick("", DISCOVER_TAUGHT))
        .replace("@@DISCOVER_LISTENED@@", &pick("", DISCOVER_LISTENED))
        .replace(
            "@@LISTED_SKILLS@@",
            &pick(LISTED_SKILLS_PLAIN, LISTED_SKILLS_TAUGHT),
        )
        .replace("@@SKILLS_FIRST@@", &pick("", SKILLS_FIRST))
        .replace("@@ASK_SCOPES@@", &pick("", "\n  scopes: List<String>?,"))
        .replace("@@ASK_STDIO_SCOPES@@", &pick("", ", null"))
        .replace("@@ASK_HTTP_SCOPES@@", &pick("", ", admitted.scopes"))
        .replace(
            "@@HOST_GROUPS@@",
            &pick("", "val groups: (@N@McpCall) -> @N@McpGroupState, "),
        )
        .replace(
            "@@HOST_DOC@@",
            &pick(
                "",
                "\n * [groups] answers the state manager of the caller of the request in flight.",
            ),
        )
        .replace("@@SUSPEND@@", &pick("", "suspend "))
        .replace(
            "@@BEGIN_PARAMETER@@",
            &pick("", ",\n  groupsOf: (JsonObject) -> @N@McpGroupState"),
        )
        .replace(
            "@@SERVE_ANSWERED@@",
            &pick("return begun.text", SERVE_ANSWERED_GROUPED),
        )
        .replace("@@BEGIN_GROUPS@@", &pick("", BEGIN_GROUPS))
        .replace("@@GROUP_ANSWER@@", &pick("", GROUP_ANSWER))
        .replace("@@LISTEN_TOOLS@@", &pick("", LISTEN_TOOLS))
        .replace(
            "@@SERVE_MADE@@",
            &pick("", "  var made: @N@McpCall? = null\n"),
        )
        .replace(
            "@@SERVE_GROUPS@@",
            &pick(
                "",
                ", { parsed -> host.groups(@N@McpCall(@P@McpToken(parsed), host.writer).also { made = it }) }",
            ),
        )
        .replace(
            "@@SERVE_CALL@@",
            &pick(
                "@N@McpCall(@P@McpToken(request), host.writer)",
                "made ?: @N@McpCall(@P@McpToken(request), host.writer)",
            ),
        )
        .replace("@@HTTP_GROUPS@@", &pick("", ", { admitted.groups }"))
        .replace(
            "@@ADMITTED_DOC@@",
            &pick("", " and the state manager of its groups"),
        )
        .replace(
            "@@CALLER_GROUPS@@",
            &pick("", "val groups: @N@McpGroupState, "),
        )
        .replace("@@BUILT@@", &called("@N@Handlers", "@N@McpCaller"))
        .replace(
            "@@DISPATCH_BODY@@",
            &called(DISPATCH_PLAIN, DISPATCH_GROUPED),
        )
}

/// The state manager of the groups, the memory state manager and the functions that answer for the
/// groups: what only a service that declares groups writes.
fn group_text(grouped: bool, sourced: bool, prefix: &str, named: &str, fields: &str) -> String {
    if !grouped {
        return String::new();
    }
    let functions = GROUP_FUNCTIONS
        .replace(
            "@LIST_DESCRIPTION@",
            &kotlin_quoted(LIST_GROUPS_DESCRIPTION),
        )
        .replace(
            "@ENABLE_DESCRIPTION@",
            &kotlin_quoted(ENABLE_GROUP_DESCRIPTION),
        )
        .replace(
            "@DISABLE_DESCRIPTION@",
            &kotlin_quoted(DISABLE_GROUP_DESCRIPTION),
        )
        .replace("@SKILL_DESCRIPTION@", &kotlin_quoted(SKILL_DESCRIPTION))
        .replace("@SKILL_HEAD@", &kotlin_quoted(&skill_head()));
    format!(
        "{}\n\n{}",
        fill(
            &shaped(GROUP_TYPES, grouped, sourced),
            prefix,
            named,
            fields
        ),
        fill(&functions, prefix, named, fields)
    )
}

/// The members of the catalog that name the groups of a service, the group each of its tools is in
/// and the scopes each of its tools needs, one JSON text for each.
fn catalog_tables(service: &ServiceDef) -> String {
    let entries = |key: &str, texts: Vec<String>| {
        if texts.is_empty() {
            String::new()
        } else {
            format!(
                "  \"{key}\" to listOf<String>({}),\n",
                texts
                    .iter()
                    .map(|text| kotlin_quoted(text))
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        }
    };
    let groups = service
        .groups
        .iter()
        .map(|group| {
            group.description.as_ref().map_or_else(
                || format!("{{\"name\":{}}}", ts_quoted(&group.name)),
                |description| {
                    format!(
                        "{{\"description\":{},\"name\":{}}}",
                        ts_quoted(description),
                        ts_quoted(&group.name)
                    )
                },
            )
        })
        .collect();
    let tool_groups = service
        .operations
        .iter()
        .filter(|operation| operation.is_mcp_tool())
        .filter_map(|operation| {
            let (group, _) = operation.mcp.group.as_ref()?;
            Some(format!(
                "{{\"group\":{},\"tool\":{}}}",
                ts_quoted(group),
                ts_quoted(operation.mcp_tool_name())
            ))
        })
        .collect();
    let tool_scopes = ScopeTable::of(service)
        .tools
        .iter()
        .map(|(tool, scopes)| {
            format!(
                "{{\"scopes\":[{}],\"tool\":{}}}",
                scopes
                    .iter()
                    .map(|scope| ts_quoted(scope))
                    .collect::<Vec<_>>()
                    .join(","),
                ts_quoted(tool)
            )
        })
        .collect();
    format!(
        "{}{}{}",
        entries("groups", groups),
        entries("toolGroups", tool_groups),
        entries("toolScopes", tool_scopes)
    )
}

fn pascal(operation: &OperationDef) -> String {
    RenameRule::PascalCase.apply_to_field(&written(&operation.ident))
}

pub fn emit(declared: &ServiceDef) -> Vec<String> {
    kotlin_tuple_naming(TupleNaming::Named);
    let service = &declared.enveloped();
    let named = service.ident.to_string();
    let prefix = RenameRule::CamelCase.apply_to_variant(&named);
    let fields = fault_fields_typescript_name(&named);
    let held = Resourced::of(service);
    let filled_when = |written: bool, template: &str| {
        if written {
            fill(template, &prefix, &named, &fields)
        } else {
            String::new()
        }
    };
    let tools = service.operations.iter().any(OperationDef::is_mcp_tool);
    let grouped = !service.groups.is_empty();
    let sourced = service.skill_source;
    let shaped_fill = |template: &str| {
        fill(
            &shaped(template, grouped, sourced),
            &prefix,
            &named,
            &fields,
        )
    };
    let mut published = vec![
        fill(CATALOG, &prefix, &named, &fields)
            .replace(
                CAPABILITIES_MARKER,
                &capabilities_literal(service, &held, skilled(service)),
            )
            .replace("@MCP_GROUPING@", &catalog_tables(service)),
        filled_when(service.skills.is_some(), SKILL_FILES),
        filled_when(tools, WRAPPED).replace("@WRAPPED_MAP@", &tool_entries(service)),
        shaped_fill(ENDPOINT),
        shaped_fill(PROTOCOL),
        filled_when(
            service
                .operations
                .iter()
                .any(|operation| operation.is_mcp_tool() && puts_headers(operation)),
            PUT,
        ),
        shaped_fill(PROTOCOL_TAIL),
        shaped_fill(WRITER),
        shaped_fill(SERVING),
        receiving_text(service, &prefix, &named, &fields),
        asking_text(service, &prefix, &named, &fields),
        blocks_text(service, &prefix, &named, &fields),
        route(service, &held, &prefix, &named, &fields),
        shaped_fill(DISPATCHERS),
        shaped_fill(HTTP).replace("@SCOPES@", &scopes_table(&ScopeTable::of(service))),
        group_text(grouped, sourced, &prefix, &named, &fields),
        source_text(grouped, sourced, &prefix, &named, &fields),
        fill(BUILT_SKILL, &prefix, &named, &fields),
        filled_when(
            grouped || sourced || !dynamic_skills(service).is_empty(),
            DIGEST,
        ),
    ];
    published.retain(|text| !text.is_empty());
    published.extend(kotlin_declarations());
    published.retain(|text| !text.is_empty());
    published
}

/// The statements that read the message of `operation` from `mcpSource`, call its handler and
/// answer what `answered` holds through `success`, where `success` has the JSON of the answer as
/// `mcpEncoded`.
fn resource_body(
    operation: &OperationDef,
    prefix: &str,
    named: &str,
    fields: &str,
    message: Message<'_>,
    refusal: &str,
    success: &str,
) -> String {
    let Message {
        every: lists,
        schema,
        source,
    } = message;
    let every = if lists { ", every = true" } else { "" };
    let OperationOutcome::Reply { error, success: ty } = &operation.outcome else {
        return String::new();
    };
    let wire = kotlin_quoted(&operation.wire_name);
    let read_by = message_serializer(operation);
    let unjudged_by = message_unjudged_serializer(operation);
    let result = result_name(named, operation).unwrap_or_default();
    let call = format!("handlers.{}(decoded)", kotlin_name(&operation.ts_name));
    let written_error = read_serializer(error);
    let encoded = if matches!(ty.as_ref(), Type::Tuple(_)) {
        String::new()
    } else {
        format!(
            "        val mcpEncoded = {prefix}WsWritten({}, answered.value)\n",
            read_serializer(ty)
        )
    };
    format!(
        "  val mcpSource: JsonElement = {source}\n  \
         val decoded = {prefix}McpReceive({wire}, {read_by}, {unjudged_by}, mcpSource, {schema}{every}) {{ kind, detail, issues ->\n    \
         {prefix}McpUnread({wire}, kind, detail, issues)\n  }}\n  \
         val answered = try {{\n    {call}\n  }} catch (unexpected: Throwable) {{\n    \
         if (unexpected is CancellationException) throw unexpected\n    \
         throw {prefix}McpRefused({prefix}McpInternal({wire}, unexpected.message ?: unexpected.toString()))\n  }}\n  \
         return try {{\n    when (answered) {{\n      \
         is {result}.Ok -> {{\n{encoded}{success}\n      }}\n      \
         is {result}.Declared -> {prefix}McpDeclined({prefix}WsWritten({written_error}, answered.error), {refusal})\n      \
         is {result}.Fault -> {prefix}McpFaultedRequest(Json.encodeToJsonElement(serializer<{fields}>(), answered.fault))\n    \
         }}\n  }} catch (unwritten: SerializationException) {{\n    \
         throw {prefix}McpRefused({prefix}McpInternal({wire}, \"the answer would not serialize: ${{unwritten.message}}\"))\n  }}\n}}"
    )
}

fn resource_read(operation: &OperationDef, prefix: &str, named: &str, fields: &str) -> String {
    let Some(resource) = operation.mcp.resource.as_ref() else {
        return String::new();
    };
    let slots = resource.placeholder_names();
    let uses_captured = !slots.is_empty() && !matches!(operation.inputs, OperationInputs::Empty);
    let source = match &operation.inputs {
        OperationInputs::Empty => "JsonObject(emptyMap())".to_owned(),
        OperationInputs::Named(_) if slots.is_empty() => "JsonNull".to_owned(),
        OperationInputs::Named(_) => "JsonPrimitive(mcpCaptured[0])".to_owned(),
        OperationInputs::Generated(declared) => {
            let members = slots
                .iter()
                .enumerate()
                .filter_map(|(at, name)| {
                    let (field, _) = declared.iter().find(|(field, _)| written(field) == *name)?;
                    Some(format!(
                        "put({}, mcpCaptured[{at}])",
                        kotlin_quoted(&wire_key(field))
                    ))
                })
                .collect::<Vec<_>>()
                .join("; ");
            format!("buildJsonObject {{ {members} }}")
        }
    };
    let ttl = operation.mcp.ttl_ms.unwrap_or(0);
    let scope = operation.mcp.cache_scope.as_deref().unwrap_or("private");
    let blob = matches!(
        &operation.outcome,
        OperationOutcome::Reply { success, error: _error } if matches!(success.as_ref(), Type::Tuple(_))
    );
    let content = if blob {
        "          val mcpBytes = answered.value.slot0.map { it.toByte() }.toByteArray()\n          \
         put(\"blob\", java.util.Base64.getEncoder().encodeToString(mcpBytes))\n          \
         put(\"mimeType\", answered.value.slot1)"
            .to_owned()
    } else {
        let mime = operation
            .mcp
            .mime_type
            .as_ref()
            .map(|mime| format!("          put(\"mimeType\", {})\n", kotlin_quoted(mime)))
            .unwrap_or_default();
        format!("{mime}          put(\"text\", mcpEncoded.jsonPrimitive.content)")
    };
    let success = format!(
        "        {prefix}McpAnswerOf(\n          {scope},\n          {ttl},\n          \"contents\",\n          \
         buildJsonArray {{\n            add(\n              buildJsonObject {{\n          put(\"uri\", mcpUri)\n{content}\n              }},\n            )\n          }},\n        )",
        scope = kotlin_quoted(scope),
    );
    let captured = if uses_captured {
        ", mcpCaptured: List<String>"
    } else {
        ""
    };
    let read_schema = if resource.is_template() {
        format!(
            "{prefix}McpReadSchema({})",
            kotlin_quoted(&operation.wire_name)
        )
    } else {
        "null".to_owned()
    };
    let head = format!(
        "\n\nprivate suspend fun {prefix}McpRead{op}(handlers: {named}Handlers, mcpUri: String{captured}): JsonObject {{\n",
        op = pascal(operation),
    );
    format!(
        "{head}{}",
        resource_body(
            operation,
            prefix,
            named,
            fields,
            Message {
                every: resource.is_template(),
                schema: &read_schema,
                source: &source,
            },
            "\"Resource not found\"",
            &success,
        )
    )
}

fn resource_listing(operation: &OperationDef, prefix: &str, named: &str, fields: &str) -> String {
    let source = if matches!(operation.inputs, OperationInputs::Named(_)) {
        "(mcpCursor as? JsonPrimitive)?.takeIf { it.isString } ?: JsonNull"
    } else {
        "JsonObject(emptyMap())"
    };
    let ttl = operation.mcp.ttl_ms.unwrap_or(0);
    let scope = operation.mcp.cache_scope.as_deref().unwrap_or("private");
    let success = format!(
        "        {prefix}McpResultOf(\n          JsonObject(\n            mcpEncoded.jsonObject + mapOf(\n              \"cacheScope\" to JsonPrimitive({scope}),\n              \"resultType\" to JsonPrimitive(\"complete\"),\n              \"ttlMs\" to JsonPrimitive({ttl}),\n            ),\n          ),\n        )",
        scope = kotlin_quoted(scope),
    );
    let head = format!(
        "\n\nprivate suspend fun {prefix}McpList(handlers: {named}Handlers, mcpParams: JsonObject): JsonObject {{\n  \
         val mcpCursor = mcpParams[\"cursor\"]\n"
    );
    format!(
        "{head}{}",
        resource_body(
            operation,
            prefix,
            named,
            fields,
            Message::unschemed(source),
            "\"Resources could not be listed\"",
            &success,
        )
    )
}

fn resource_completion(
    operation: &OperationDef,
    prefix: &str,
    named: &str,
    fields: &str,
) -> String {
    let OperationInputs::Generated(members) = &operation.inputs else {
        return String::new();
    };
    let (Some(typed), Some(chosen)) = (members.first(), members.get(1)) else {
        return String::new();
    };
    let source = format!(
        "buildJsonObject {{ put({}, mcpTyped); put({}, mcpChosen) }}",
        kotlin_quoted(&wire_key(&typed.0)),
        kotlin_quoted(&wire_key(&chosen.0)),
    );
    let completion_schema = format!(
        "buildJsonObject {{ put(\"type\", \"object\"); put(\"properties\", buildJsonObject {{ put({typed}, buildJsonObject {{ put(\"type\", \"string\") }}); put({chosen}, buildJsonObject {{ put(\"type\", \"object\"); put(\"additionalProperties\", buildJsonObject {{ put(\"type\", \"string\") }}) }}) }}) }}",
        typed = kotlin_quoted(&wire_key(&typed.0)),
        chosen = kotlin_quoted(&wire_key(&chosen.0)),
    );
    let success = format!(
        "        val mcpSuggested = mcpEncoded.jsonArray\n        \
         {prefix}McpResultOf(\n          buildJsonObject {{\n            \
         put(\n              \"completion\",\n              buildJsonObject {{\n                \
         put(\"hasMore\", mcpSuggested.size > 100)\n                \
         if (mcpSuggested.size > 100) put(\"total\", mcpSuggested.size)\n                \
         put(\"values\", JsonArray(mcpSuggested.take(100)))\n              }},\n            )\n            \
         put(\"resultType\", \"complete\")\n          }},\n        )"
    );
    let head = format!(
        "\n\nprivate suspend fun {prefix}McpComplete{op}(handlers: {named}Handlers, mcpTyped: String, mcpChosen: JsonElement): JsonObject {{\n",
        op = pascal(operation),
    );
    format!(
        "{head}{}",
        resource_body(
            operation,
            prefix,
            named,
            fields,
            Message {
                every: false,
                schema: &completion_schema,
                source: &source,
            },
            "\"Completion refused\"",
            &success,
        )
    )
}

fn complete_dispatch(
    service: &ServiceDef,
    held: &Resourced<'_>,
    prefix: &str,
    named: &str,
) -> String {
    let mut text = format!(
        "\n\nprivate suspend fun {prefix}McpComplete(handlers: {named}Handlers, mcpParams: JsonObject): JsonObject? {{\n  \
         val mcpReference = mcpParams[\"ref\"] as? JsonObject ?: return null\n  \
         val mcpKind = (mcpReference[\"type\"] as? JsonPrimitive)?.takeIf {{ it.isString }}?.content\n  \
         val mcpUri = (mcpReference[if (mcpKind == \"ref/prompt\") \"name\" else \"uri\"] as? JsonPrimitive)?.takeIf {{ it.isString }}?.content ?: return null\n  \
         val mcpArgument = mcpParams[\"argument\"] as? JsonObject ?: return null\n  \
         val mcpParameter = (mcpArgument[\"name\"] as? JsonPrimitive)?.takeIf {{ it.isString }}?.content ?: return null\n  \
         val mcpTyped = (mcpArgument[\"value\"] as? JsonPrimitive)?.takeIf {{ it.isString }}?.content ?: \"\"\n  \
         val mcpContext = mcpParams[\"context\"] as? JsonObject\n  \
         val mcpChosen: JsonElement = if (mcpContext != null && \"arguments\" in mcpContext) mcpContext.getValue(\"arguments\") else JsonObject(emptyMap())\n"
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
            "  if (mcpKind == {} && mcpUri == {} && mcpParameter == {}) return {prefix}McpComplete{}(handlers, mcpTyped, mcpChosen)",
            kotlin_quoted(reference),
            kotlin_quoted(&name),
            kotlin_quoted(&parameter),
            pascal(operation),
        );
    }
    text.push_str("  return null\n}");
    text
}

/// The prompt `operation`: reads its arguments, calls its handler and answers its messages.
fn prompt_function(operation: &OperationDef, prefix: &str, named: &str, fields: &str) -> String {
    let source = match &operation.inputs {
        OperationInputs::Empty => "JsonObject(emptyMap())".to_owned(),
        OperationInputs::Generated(_) => "mcpArguments".to_owned(),
        OperationInputs::Named(_) => {
            format!(
                "mcpArguments[{}] ?: JsonNull",
                kotlin_quoted(&prompt_argument_key(operation))
            )
        }
    };
    let description = kotlin_quoted(operation.doc.as_deref().unwrap_or_default());
    let messages = if is_prompt_messages(operation) {
        "mcpEncoded".to_owned()
    } else {
        "buildJsonArray {\n            add(\n              buildJsonObject {\n                \
         put(\"content\", buildJsonObject { put(\"text\", mcpEncoded.jsonPrimitive.content); put(\"type\", \"text\") })\n                \
         put(\"role\", \"user\")\n              },\n            )\n          }"
            .to_owned()
    };
    let success = format!(
        "        {prefix}McpResultOf(\n          buildJsonObject {{\n            \
         put(\"description\", {description})\n            \
         put(\"messages\", {messages})\n            \
         put(\"resultType\", \"complete\")\n          }},\n        )"
    );
    let refusal = kotlin_quoted(&format!(
        "{}: the service refused the prompt",
        operation.mcp_tool_name()
    ));
    let head = format!(
        "\n\nprivate suspend fun {prefix}McpPrompt{op}(handlers: {named}Handlers, mcpArguments: JsonObject): JsonObject {{\n",
        op = pascal(operation),
    );
    format!(
        "{head}{}",
        resource_body(
            operation,
            prefix,
            named,
            fields,
            Message {
                every: true,
                schema: &format!(
                    "{prefix}McpPromptSchema({})",
                    kotlin_quoted(operation.mcp_tool_name())
                ),
                source: &source,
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

/// `McpGetPrompt`: finds the prompt a `prompts/get` names.
fn prompt_dispatch(prompts: &[&OperationDef], prefix: &str, named: &str) -> String {
    let mut text = format!(
        "\n\nprivate suspend fun {prefix}McpGetPrompt(handlers: {named}Handlers, mcpParams: JsonObject): JsonObject? {{\n  \
         val mcpName = (mcpParams[\"name\"] as? JsonPrimitive)?.takeIf {{ it.isString }}?.content ?: return null\n  \
         val mcpArguments = mcpParams[\"arguments\"] as? JsonObject ?: JsonObject(emptyMap())\n"
    );
    for operation in prompts {
        let _ = writeln!(
            text,
            "  if (mcpName == {}) return {prefix}McpPrompt{}(handlers, mcpArguments)",
            kotlin_quoted(operation.mcp_tool_name()),
            pascal(operation),
        );
    }
    text.push_str("  return null\n}");
    text
}

/// The arguments that let a refusal of one element of a collection message be placed at the step to
/// it, or nothing for a message that is no collection.
fn tool_placing(operation: &OperationDef) -> String {
    let OperationInputs::Named(declared) = &operation.inputs else {
        return String::new();
    };
    Shape::of(declared).map_or_else(String::new, |shape| {
        format!(
            ", layers = {}, leaf = {}",
            kotlin_quoted(&shape.layers()),
            read_serializer(shape.leaf())
        )
    })
}

fn arm(operation: &OperationDef, prefix: &str, named: &str, fields: &str) -> String {
    let tool = kotlin_quoted(operation.mcp_tool_name());
    let shape = HttpShape::of(operation);
    let read_by = message_serializer(operation);
    let unjudged_by = message_unjudged_serializer(operation);
    let mut text = format!(
        "    {tool} -> {{\n      \
         val mcpArguments = {prefix}McpArguments({tool}, mcpParams)\n{}",
        answers_stmt(prefix, operation)
    );
    if !shape.header_in.is_empty() {
        let header_names = shape
            .header_in
            .iter()
            .map(|header| kotlin_quoted(&header.name))
            .collect::<Vec<_>>()
            .join(", ");
        let _ = writeln!(
            text,
            "      val mcpHeaders = listOf({header_names}).associateWith {{ mcpArguments.remove(it) }}"
        );
    }
    let passed: Vec<String> = read_apart(operation)
        .iter()
        .map(|key| kotlin_quoted(key))
        .collect();
    let _ = write!(
        text,
        "      val mcpSource = {prefix}McpSource({tool}, mcpArguments, \
         {prefix}McpWrapped.getValue({tool}))\n      \
         val decoded = {prefix}McpReceive({tool}, {read_by}, {unjudged_by}, mcpSource, \
         {prefix}McpToolSchema({tool}, {prefix}McpWrapped.getValue({tool})), \
         passed = setOf({}), every = true{})\n",
        passed.join(", "),
        tool_placing(operation),
    );
    let mut call_arguments = vec!["decoded".to_owned()];
    for header in &shape.header_in {
        let held = kotlin_held(&header.parameter);
        let name = kotlin_quoted(&header.name);
        let line = option_inner(&header.ty).map_or_else(
            || {
                format!(
                    "      val {held} = {prefix}McpHeader({tool}, {name}, {}, mcpHeaders[{name}])\n",
                    read_serializer(&header.ty)
                )
            },
            |inner| {
                format!(
                    "      val {held} = {prefix}McpOptionalHeader({tool}, {name}, {}, mcpHeaders[{name}])\n",
                    read_serializer(inner)
                )
            },
        );
        text.push_str(&line);
        call_arguments.push(held);
    }
    let call = format!(
        "handlers.{}({})",
        kotlin_name(&operation.ts_name),
        call_arguments.join(", ")
    );
    match &operation.outcome {
        OperationOutcome::OneWay => {
            let _ = write!(
                text,
                "      try {{\n        {call}\n      }} catch (unexpected: Throwable) {{\n        \
                 if (unexpected is CancellationException) throw unexpected\n        \
                 mcpOnFault(Json.decodeFromJsonElement(serializer<{fields}>(), {prefix}McpFaultObject(\"handler-panic\", {tool}, unexpected.message ?: unexpected.toString())))\n      }}\n      \
                 {prefix}McpDone(null, null)\n    }}\n"
            );
        }
        OperationOutcome::Reply { error, success } => {
            let result = result_name(named, operation).unwrap_or_default();
            let ok = ok_arm(operation, &result, prefix, &shape, success);
            let declared = declared_arm(operation, &result, prefix, &shape, error);
            let _ = write!(
                text,
                "      val answered = try {{\n        {call}\n      }} catch (unexpected: Throwable) {{\n        \
                 if (unexpected is CancellationException) throw unexpected\n        \
                 throw {prefix}McpRefused({prefix}McpInternal({tool}, unexpected.message ?: unexpected.toString()))\n      }}\n      \
                 try {{\n        when (answered) {{\n{ok}{declared}          \
                 is {result}.Fault -> {prefix}McpFaulted(Json.encodeToJsonElement(serializer<{fields}>(), answered.fault))\n        \
                 }}\n      }} catch (unwritten: SerializationException) {{\n        \
                 throw {prefix}McpRefused({prefix}McpInternal({tool}, \"the answer would not serialize: ${{unwritten.message}}\"))\n      }}\n    }}\n"
            );
        }
    }
    text
}

/// The arm that answers the declared success.
fn ok_arm(
    operation: &OperationDef,
    result: &str,
    prefix: &str,
    shape: &HttpShape,
    success: &Type,
) -> String {
    if operation.mcp.task.is_some() {
        let written = read_serializer(success);
        return format!(
            "          is {result}.Ok -> {prefix}McpTaskStart({prefix}WsWritten({written}, answered.value) as JsonObject, {}, mcpParams)\n",
            kotlin_quoted(operation.mcp_tool_name())
        );
    }
    if is_content_list(operation) {
        return format!(
            "          is {result}.Ok -> {prefix}McpBlocks(answered.value.map {{ Json.encodeToJsonElement(McpContentSerializer, it) }})\n"
        );
    }
    if is_content_pair(operation) {
        return format!(
            "          is {result}.Ok -> {prefix}McpMedia(answered.value.slot0, answered.value.slot1)\n            \
             ?: {prefix}McpDone(Json.encodeToJsonElement(answered.value), null)\n"
        );
    }
    if shape.header_out.is_empty() {
        if is_unit_type(success) {
            return format!("          is {result}.Ok -> {prefix}McpDone(null, null)\n");
        }
        let written = read_serializer(success);
        return format!(
            "          is {result}.Ok -> {prefix}McpDone({prefix}WsWritten({written}, answered.value), null)\n"
        );
    }
    let extra = header_elements(&shape.header_out, success, "headerOut");
    let written = read_serializer(body_type(shape.header_out.len(), success));
    let puts = header_puts(prefix, &extra, "answered.value");
    format!(
        "          is {result}.Ok -> {{\n            \
         val members = mutableMapOf<String, JsonElement>(\"value\" to {prefix}WsWritten({written}, answered.value.value))\n\
{puts}            \
         {prefix}McpDone(JsonObject(members), null)\n          }}\n"
    )
}

/// The arm that answers the declared error.
fn declared_arm(
    operation: &OperationDef,
    result: &str,
    prefix: &str,
    shape: &HttpShape,
    error: &Type,
) -> String {
    if let Some(interview) = operation.mcp.interview.as_ref() {
        let written = read_serializer(error);
        let answers =
            answers_key(operation).map_or_else(|| "null".to_owned(), |key| kotlin_quoted(&key));
        let form = if interview.answers.is_some() {
            form_marker(operation)
        } else {
            "null".to_owned()
        };
        let declined = if interview.answers.is_some() {
            "mcpDeclined"
        } else {
            "false"
        };
        return format!(
            "          is {result}.Declared -> {{\n            \
             val mcpBody = {prefix}WsWritten({written}, answered.error)\n            \
             {prefix}McpAsking({}, {}, {}, {answers}, {form}, {}, mcpBody, mcpParams, {declined})\n              \
             ?: {prefix}McpDone(null, {prefix}McpServeText(mcpBody))\n          }}\n",
            arm_marker(operation, "TAG"),
            arm_marker(operation, "WIRE"),
            arm_marker(operation, "CONTENT"),
            kotlin_quoted(operation.doc.as_deref().unwrap_or_default()),
        );
    }
    if shape.error_header_out.is_empty() {
        let written = read_serializer(error);
        return format!(
            "          is {result}.Declared -> {prefix}McpDone(null, {prefix}McpServeText({prefix}WsWritten({written}, answered.error)))\n"
        );
    }
    let extra = header_elements(&shape.error_header_out, error, "errorHeaderOut");
    let written = read_serializer(body_type(shape.error_header_out.len(), error));
    let puts = header_puts(prefix, &extra, "answered.error");
    format!(
        "          is {result}.Declared -> {{\n            \
         val members = mutableMapOf<String, JsonElement>(\"value\" to {prefix}WsWritten({written}, answered.error.error))\n\
{puts}            \
         {prefix}McpDone(null, {prefix}McpServeText(JsonObject(members)))\n          }}\n"
    )
}

/// One statement per header written beside the value; a `null` one is left out.
fn header_puts(prefix: &str, extra: &[HeaderElement], root: &str) -> String {
    let mut text = String::new();
    for field in extra {
        let accessor = format!("{root}.{}", field.kotlin_prop);
        let name = kotlin_quoted(&field.wire_name);
        if let Some(inner) = option_inner(&field.ty) {
            let _ = writeln!(
                text,
                "            {accessor}?.let {{ {prefix}McpPut(members, {name}, {prefix}WsWritten({}, it)) }}",
                read_serializer(inner)
            );
        } else {
            let _ = writeln!(
                text,
                "            {prefix}McpPut(members, {name}, {prefix}WsWritten({}, {accessor}))",
                read_serializer(&field.ty)
            );
        }
    }
    text
}
