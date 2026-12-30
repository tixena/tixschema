# Architecture

How the macros turn a declaration into each surface, the data structures they share, the feature flags, and where each part of the source lives.

## Code Architecture

### Macro Processing Flow

1. **Entry Point** ([lib.rs](../src/lib.rs))
   - Exports two proc macros: `#[model_schema]` and `#[model_schema_prop]`
   - `model_schema` is the main macro for structs/enums/type aliases
   - `model_schema_prop` is for field-level customization
   - Exports the two initializers a crate calls once at its root, `decode_with_foundation!()` and `mongodb_foundation!()`, which [foundation.rs](../src/foundation.rs) expands: the support libraries of the recovering decode ("Recovering Decode", below)

2. **Macro Execution** ([model_schema.rs](../src/model_schema.rs))
   - `exec_model_schema()` routes to `process_struct()`, `process_enum()`, `process_type_alias()`, or `process_branded_newtype()`
   - Parses Serde attributes
   - Extracts example code from doc comments (every ` ```rust example` fence)
   - Generates methods: `ts_definition()`, `json_schema()` for a type that lists `enable = ["jsonschema"]`, optionally `schema_examples()` with `schema_example()`, and optionally `validate()`
   - `process_branded_newtype()`: handles `#[serde(transparent)]` structs serde writes as the value of one field -- a single-slot tuple struct, or a struct with named fields -- generating Zod brand schemas or `unique symbol` branded TypeScript types
   - Every struct and enum that is no brand is emitted as `{Name}Draft`, and `{Name}` is the valid type (`valid_type.rs`), but an enum that `writes_a_string_union` (every variant a unit variant, no `tag`, no `content`, no `untagged`) and names no `check`. `valid_type::record` gives each declaration an `Origin`: `Brand`, `Service`, `Plain` for that enum, and `Declared` for the rest, and only `Declared` has a draft (`has_draft()`); `Plain` and `Service` are declared as written (`is_undrafted()`), so the Rust, TypeScript, Zod, Dart, Swift and Kotlin emitters write the enum under its own name with no wrapper, no `From` and no constants, and keep `validation_issues(&self)`, answering an empty list. Every enum, drafted or not, publishes `model_schema_variant()` and `MODEL_SCHEMA_VARIANTS` (`valid_type::undrafted_variants` for an enum with no draft, `ValidType::variant_items` for one with), which the service macros read to match the variant of a fault by its name, in any order the declarations come in. The registry, the schema module, the delegates (`json_schema()`, `ts_definition()` and the rest, which sit on the valid type) and every other surface keep the declared name, and the valid type's `Serialize` and `Deserialize` word a serde message that names the draft with the declared name. `{type}_schema` holds a hidden module, `__tixschema_valid_{type}_schema`, with one generic struct `{Name}<Draft>(Draft)` whose field is private to it, `Deref`, `into_draft()` and the hidden `model_schema_wrap_unjudged()`; the author's module names it with `{vis} type {Name}<Params> = {type}_schema::__tixschema_valid_{type}_schema::{Name}<{Name}Draft<Params>>`, so a type declared in a function body is wrapped as one declared beside it. The draft gets `validation_issues(&self)`, which is the body `validate()` was (the members' rules in the order declared, then the type's checks, which take `&{Name}Draft`), and `validate(self)`. The valid type gets `Serialize` as its draft writes, `Deserialize` and `model_schema_read_unjudged` as the draft's own read followed (or not) by `validation_issues()`, `From<{Name}> for {Name}Draft`, and `validation_issues()`, which a holder's walk calls on each model it holds. `model_schema_wrap_unjudged` is a `const fn`, which lets `ValidType::constants` write a constant of the valid type for each unit variant of an enum that names no check and has no parameter (`impl {Name} { pub const {Variant}: Self = Self::model_schema_wrap_unjudged({Name}Draft::{Variant}); }`, under one `#[expect(non_upper_case_globals, ..)]` on the `impl` where a variant name is not upper case) and for a unit struct that declares no rule (`pub const {Name}: {Name} = ..` in the author's module, beside the alias, which is in the type namespace). `ValidType::conversion` writes `From<{Name}Draft> for {Name}` for a type `valid_type::declares_no_rule` answers for: no `model_schema_prop` constraint, no `check`, no string check that reaches a value, no literal, and no brand. `ValidType::constructor` writes `new` on the valid type of a struct, from the fields `valid_type::record` reads before the expansion strips their `model_schema_prop` keys (a `literal` that a field's type holds directly, read by `valid_type::fixed_value`, is written and not taken): it takes the fields in declaration order and answers what `validate()` answers, it is written for at most `MOST_PARAMETERS` parameters unless `#[model_schema(new = true)]` asks for it (then under one `#[allow(clippy::too_many_arguments)]` when it takes more), and `#[model_schema(new = false)]` writes none (`valid_type::NewBy`). The Dart, Swift and Kotlin emitters write `of` on the valid type of every struct from the same `fixed_value`, mirroring the draft's own constructor (`of_factory` in `dart.rs`, `of_function` in `swift.rs` and in `kotlin.rs`). A nested walk is not a rule, and `utils::note_rule_less` hands the answer to every surface. The TypeScript, Dart, Swift and Kotlin emitters write the same two from the same test on the type's own rules: `valid_type::settle` keeps the text a TypeScript or Zod definition wraps in `SETTLE_OPEN` and `SETTLE_CLOSE` (the constant of a unit struct) only where the type declares no rule, `validate_method` in `dart.rs` and `valid::validate_method` in `kotlin/valid.rs` add `toValid()`, and `validate::draft_method` in `swift/validate.rs` adds `valid`. A type a service writes for itself (a generated message, the fault types) carries `__tixschema_undrafted` and is declared as written, with `validation_issues()` and the `validate(&self)` it always had.
   - The TypeScript and Zod surfaces publish the same pair. `ts_draft_name` writes the declared type as `{Name}Draft`, and `ts_valid_type` writes `{Name}` beside it as `Readonly<{Name}Draft> & $brand<"{Name}">` (a `typescript` build with no `zod` writes no brand, since no schema is there to make a branded value). An untagged enum and a tuple struct whose every slot is skipped (`Declared::unwrapped`, read by `valid_type::unwrapped_draft`) are written `{Name}Draft & $brand<"{Name}">`: `Readonly<>` over a union that names a brand or the type itself is not that union. No schema freezes what it parses: the read-only is in the TypeScript type alone, and the emitted text writes no `.readonly()` and no `Object.freeze`, so code outside `tsc`, such as a MongoDB driver that writes `_id` on insert, can change a parsed value. The constants of a valid type are each its schema's `parse` of the value: `ts_valid_conversion` hands them through `SCHEMA_CONSTANTS` to `zod_schema_constants`, which `zod_valid_binding` writes after `{Name}$Schema`, the TypeScript text of an expansion being written before its Zod text. An alias of one model type writes `{Published}Draft` as the draft of its target at the same arguments (`alias_target_draft`), and `{RustIdent}Draft` beside it where the two names differ. The generated TypeScript writes no `as` and no type assertion: `tests/support/typescript_casts.rs` reads every bundle and service text with the TypeScript parser and fails on one. `zod_published_binding` writes the draft's binding through `zod_published_unit` as it always wrote the type's, and `zod_valid_binding` writes the valid type's: `{Name}$Schema` is `{Name}Draft$Schema.brand<"{Name}">()` with the draft's `.meta()` copied onto it. `ts_decode_functions` writes `decode{Name}` and `safeDecode{Name}` after it, under `typescript` and `zod`: each takes the draft, which `tsc` checks, and reads it through the schema's `parse` and `safeParse`. The schema itself keeps its type, since Zod's input parameter is `out` and the schema accepts more than the draft describes (a member's draft, a number for an `i64`, `null` for an `Option`, `unknown` under a `z.preprocess`). A generic type's functions take a `ZodType<P>` for each parameter `P` first, a brand's take the inner value, and a plain enum's take the enum. `zod_examples_injection` anchors on the schema's own statement, annotated or not, so the functions after it never take the examples. A draft that admits `null` (a newtype over an `Option`, over an alias of one, over `()` or over a model recorded by `record_null_admitting`, and an untagged enum with a variant over any of these, decided by `FieldDef::admits_null`) is written `(Readonly<NonNullable<{Name}Draft>> & $brand<"{Name}">) | null` and its schema `{Name}Draft$Schema.brand<"{Name}">().nullable()`, so the brand's output, which drops the `null`, has it added back and `parse(null)` is typed as it returns, with no assertion; the refusals are the draft's. A draft that is a type parameter or a model no earlier expansion of the crate decided (`NullAdmitted::Perhaps`: `FieldDef::null_admitted`, reading the answers `ts_valid_type` records through `record_null_decided`, and a name two items decided differently reads as undecided) is written `(Readonly<NonNullable<{Name}Draft>> & $brand<"{Name}">) | Extract<{Name}Draft, null>`, which the compiler settles from the draft itself, so an alias, a type parameter filled with an `Option`, a model declared below and a model of another crate need no registry; its schema has no `.nullable()`, since that would admit `null` where the draft refuses it. A generic type writes `zod_valid_factory`: `{Name}Draft$SchemaFactory(args).brand<"{Name}">()` behind the same memo, answering `ZodType<{Name}<...>>`. A model a struct flattens is held as its draft (`merged_draft_typename`, with `ASSUMED_DRAFTED` answering for a type declared below, whose own expansion then writes `{Name}Draft` as an alias), a union option of a model whole is `{Name}Draft$RawSchema.brand<"{Name}">()` after the union extends it (`literal_union::valid_object`). The JSON Schema is not split. Each exported binding is annotated with the type it parses to, so that `isolatedDeclarations` reads no inferred type: `ts_schema_type` writes `ZodType<{Name}Draft>` for a draft and `ZodType & { _zod: { output: {Name} } }` for a branded schema, since zod brands only the output, and a member whose key may be absent is declared `?: T | undefined` (`FieldDef::member_typescript_typename`), which `exactOptionalPropertyTypes` keeps apart from an absent key.

3. **Type Analysis** ([field_type.rs](../src/field_type.rs))
   - `FieldDef`: Core data structure representing a field's type, optionality, docs, etc.
   - `FieldDefType`: Enum categorizing Rust types (primitives, collections, custom types, ObjectId, etc.)
   - `get_field_def()`: Recursively analyzes Rust types and builds FieldDef trees
   - Handles: Option<T>, Vec<T>, HashMap<String, T>, nested types, generics

4. **Feature Modules** ([features/](../src/features/))
   - `serde.rs`: Parses Serde attributes (`rename`, `rename_all`, `tag`, etc.), and says what serde writes on the way to a member (`member_steps`, `variant_steps`, over `Tagging`)
   - `zod.rs`: Generates Zod v4 schema strings (`z.string()`, `z.union()`, etc.), embeds examples in `.meta()`
   - `jsonschema.rs`: Generates the JSON Schema document of a type that lists `enable = ["jsonschema"]`. The code compiles in every build; `ModelSchemaArgs::enable.jsonschema` decides whether a type's expansion writes it. `json_schema_within` takes the prefix its `$ref` pointers are written under, which `json_schema()` passes as `#/$defs/`, and `Schema::JSON_SCHEMA_NAME` is the key a non-generic type's definition is hoisted under. It hoists every named type it describes and answers a `$ref`: under the key, or, where another type's body holds the key when this one's body is finished, under the key followed by an FNV-1a fingerprint of its own body. A type is in flight under `concat!(module_path!(), "::", <Rust ident>)`, so two types of one published name, one holding the other, are two frames. A reference to a type in flight points at the provisional key `<key>~<identity>`, which that frame points at its settled key, in its body and in every definition, once its body is written; bodies are compared and fingerprinted with each provisional pointer read at its key. A generic type filled with a type in flight is hoisted under the key its filling reads with each provisional pointer at its key, followed by `~` and a fingerprint of the filling as written, and its name, identity, filling and the `type` of each argument that is no reference are recorded in the hoisted map under `~`. A body that reaches the provisional key of a type in flight around its frame, directly or through a definition keyed provisionally, is written under its own provisional key `<key>~<identity>`, compared with no other body, and recorded the same way, so a type of a shared name holding a type in flight never takes or overwrites the other type's key. Once a type in flight settles its key, each recorded definition whose filling or body held a pointer that moved is keyed again: from its filling with the settled pointer, under `<key>~<identity>` while its body still waits on a type in flight, and otherwise moved under the key, every reference to it re-pointed, a body identical to the one under that key merging with it and a different one taking the fingerprint. A settled frame leaves the key it settled at under its provisional key, which the refilled-cycle guard reads to compare a generic type's fillings by the types they name, so a cycle that reaches the generic filled with another type of the same published name is refused. `defs_settled` drops both entries, which no reference reaches. `settled_definitions()` is the `defs_settled` function each finished document runs: it drops the definitions nothing reaches, and writes back in place, beside the keywords its reference carried, each one referenced once, so a type used two or more times stays a definition and a cycle keeps the one it is entered at. `json_schema()`, the tools of `mcp_tools()` and `openapi()` run it; the readers that look inside a described type at expansion time (the flatten merge's `expanded_branches`, a map key's `named_key_text`, `openapi()`'s `member_schema`) follow each `$ref` through `hoisted_defs`
   - `object_id.rs`: MongoDB ObjectId type detection and schema generation
   - `recovering_decode.rs`: Generates what `#[model_schema(enable = ["decode_with"])]` adds to a type: an `impl` of the crate's `DecodeWith` trait holding `from_value_with` and `from_value_piped`, `from_bson_with` and `from_bson_piped` under `bson`, and the walker of each. It also writes the two support libraries the initializers put at a crate root, `__tixschema_decode_with` (the callback's and the resolvers' types, what one walker hands another, and under `bson` the BSON pieces) and `__tixschema_mongodb` (under `mongodb`, the query types and what the operations answer), and the re-export of both, name by name, in each `{type}_schema`. `recovering_decode/enums.rs` holds the walkers of an enum, and the names its typed paths read a variant by (`written_variants`, `tag_arms`). Under `mongodb` three more files emit, for a type that lists `"mongodb"`: `recovering_decode/query.rs` the query types into the MongoDB library (`Filter`, `ArmFilter`, `Update`, `ArmUpdate`, the path kinds, `nest`), `recovering_decode/fields.rs` the type's own typed paths into its module and onto the type (`MongoFields`, `MONGO_FIELDS`, one function per field, and one per arm of an enum under a tag), and `recovering_decode/operations.rs` the operations onto the type (`find_one`, `find`, `count`, `insert_one`, the updates and the deletes) and `Read` and `OperationError` into the library
   - `model_schema_prop.rs`: Parses field-level customization attributes (`pattern`, `minLength`, `maxLength`, `minimum`, `maximum`, `literal`, `as`, `preprocess`, `check`)

5. **Code Generation** ([src/model_schema.rs](../src/model_schema.rs))
   - `typescript.rs`: Generates TypeScript type definitions and Zod schemas
   - Combines FieldDef trees into complete type/schema strings
   - Handles discriminated unions, generics, nested types
   - Every `zod_schema()` writes `examples` into the schema's `.meta()`: `[]` as text where the type writes no block, `schema_examples()` serialized where it writes one or more
   - A type that declares no parameter writes its name as the `id` of each schema's `.meta()` (`zod_meta_id`), and its examples join that `.meta()` rather than a second one: `z.toJSONSchema` reads every link of a `.meta()` chain, and Zod carries no `id` from a link into the clone the next `.meta()` makes. `PublishedBinding::identified` is false for an alias, which writes no `id`

6. **Example Extraction** ([utils.rs](../src/utils.rs))
   - `extract_examples_tokens()`: Parses every ` ```rust example` code fence from doc comments
   - Returns each block's tokens in the order written, an empty block skipped
   - Each block's code is inserted, in a scope of its own, into the generated `schema_examples()` method
   - Compiler validates example code at compile time

7. **Service Schema Accessors** ([features/service_schema.rs](../src/features/service_schema.rs))
   - `ts_http_service()`: the TypeScript route table and request dispatcher for `http_rest`, mirroring the Rust `dispatch`/`ROUTES` pair
   - `ts_ws_server()`: the TypeScript connection-accepting WebSocket server for Node, wrapping the existing single-socket dispatcher attachment
   - `openapi()`, on a service that asks for `openapi`: the OpenAPI 3.1 document, built at run time in the consuming crate by the body `service_schema/transport/http_rest/openapi.rs` writes from each operation's `HttpShape`. Before it describes anything, it reserves the `JSON_SCHEMA_NAME` of every non-generic model type an operation names in `components.schemas`, so `json_schema_within(.., "#/components/schemas/")` writes each such type there once and every reference to it is a `$ref`; a reservation no definition filled is dropped. `defs_settled` then keeps every reserved component, and any other one the document references two or more times. The Rust `dispatch` answers `GET` at the document's path from `$crate::<Service>Schema::openapi()` ahead of every route; `ts_http_service()` holds `http_service::OPENAPI_MARKER` where the TypeScript dispatcher's document constant goes, and replaces it at run time with the text of `openapi()` quoted as a string literal, which the dispatcher answers as it is
   - `mcp_tools()`, `mcp_resources()`, `mcp_resource_templates()`, `wrapped_{operation}()`, `MCP_NAMES` and `MCP_INSTRUCTIONS`, on a service that asks for `mcp` (the three lists are returned with the members of every object in key order, by `mcp_sorted`, so the TypeScript, Dart and Kotlin servers write the bytes the Rust dispatcher's `canonical` does under any `serde_json` features): written at the trait's scope by `service_schema/mcp_tools.rs`, as `openapi()` is, so every model type resolves by the name the trait wrote. Each tool is built at run time from the operation's rustdoc, `mcp(...)` group, message and success: a model type's schema comes from `type_json_schema_value` under the pointer prefix `#/$defs/`, and the helpers written inside `mcp_tools()` settle what it hoisted and join it to the root of the `inputSchema` or `outputSchema`: the message and the success are settled before the object is built from them, so a message used once is the arguments object's own members, and the whole schema again once the properties left out of it are gone. The form an interview asks with writes each definition in place at every use, an elicitation form holding a primitive under each property. Whether a message sits under `value` is `wrapped_{operation}()`, a `const fn` read from the message type's `needs_wrapper()` (`model_schema/needs_wrapper.rs`), which each `#[model_schema()]` expansion writes on the type and on its `Schema` from what serde writes for it; the answer for a type a type names is the one recorded when that type was expanded, or `true` for one not yet met. `service_schema/mcp_refusals.rs` holds the refusals of a service that asks for `mcp`. `ts_mcp_service()` and `ts_mcp_client()` sit in the same impl: `features/service_schema/mcp_ts_service.rs` and `mcp_ts_client.rs` write their text, and each accessor replaces markers at run time with the crate version, `MCP_INSTRUCTIONS`, each tool as a JSON string literal of `mcp_tools()`, and each `wrapped_{operation}()` answer. `dart_mcp_service()` and `dart_mcp_client()` sit in the same impl: `features/service_schema/dart_mcp.rs` writes their text (see [dart-client.md](dart-client.md)).
   - `{service}_mcp_dispatcher!()` and `{service}_mcp_client!()`, on a service that asks for `mcp`: written by `service_schema/transport/mcp.rs` and the files of `service_schema/transport/mcp/`, which split an operation's success and declared error into the value and the `header_out` / `error_header_out` values beside it (`Carried`). `serve` is split into `begun`/`started`, which answer every message but a routed one (`tools/call`, `resources/read`, `resources/list`, `prompts/get`, `completion/complete`, `skills/get`, the three task methods and `subscriptions/listen`) (a `notifications/cancelled` marks its request in `McpInFlight`), and `put_to_services`, which asks the endpoint's services for a routed request (a `resources/list` pages across them by `"<service>:<cursor>"`), so every routed method is built a `Ctx` from its `McpCall`, driven by `Driven` and answered through `finished` the way `tools/call` is. `serve` and `serve_http` take `route` as a `&dyn for<'request> Fn(&'request Ctx, usize, &'request str, &'request Value) -> Pin<Box<dyn Future + Send + 'request>> + Sync`, which is what makes their futures `Send` (a future that awaits an `AsyncFn` closure is not provably `Send`, with a borrowed or an owned store); the boxed future owns the store it routes to. `answer` and `answer_http` call their own `route` through `put_to_service` instead, so their futures are `Send` with no boxing. `mcp/listen.rs` emits `McpChange`, the acknowledgment and the loop of `subscriptions/listen` (`listening`, run by `Driven` like any handler, queueing each notification on the call and racing the source of changes against the call's cancellation), and `dispatcher.rs` adds `answer_listening`, `serve_listening`, `answer_http_listening` and `serve_http_listening` beside the four entry points, each a thin wrapper of the same private core with `listens` set, so `begun` answers `server/discover` with `listChanged` and `subscribe`, and a `subscriptions/listen` where no changes are handed in is `-32601` (`404` over HTTP); `McpServer` carries the name, instructions and endpoint those two take. `mcp/writer.rs` emits the writer: `McpCall` (progress queue, cancelled flag, waker), `McpInFlight`, `McpEventWriter` and `Driven`, a hand-written future that polls the handler and writes the queued progress between two polls with no runtime named. `serve_http` and `answer_http` write an event-stream answer to the `McpHttpStream` the host hands in (`begin` once, then each event framed by `Framed`, which `http_answer` wraps around it) and answer `None`; a failed `begin` or write cancels the call, and a one-object answer is returned with `begin` never called. `serve_http` and `answer_http` run `before_admit` (the metadata document, the method, the `Origin`), the application's `admit`, then `admitted` (the body rules); `denial_response` writes each challenge. `mcp_tools.rs` also writes `<Service>Schema::mcp_scopes()` from `mcp(scopes = [...])`, which `mcp_refusals.rs` checks. Every text the server writes goes through `canonical`, which orders the keys of each object whatever `serde_json` feature the invoking crate turned on. `mcp/client.rs` emits `Transport`, `McpMessage` and the client; a method packs its message as `route` unpacks it (flat, or under `value` where `wrapped_{operation}()` says so, each `header_in` argument beside it), and `read_answer` sorts an answer into the success value, the declared error or the fault, reading a fault through the mirror `amqp_rpc::fault_wire_types` emits. `tests/mcp_dispatch_tests/` drives both against the vendored 2026-07-28 schema, `tests/mcp_client_tests/` builds a declaring crate and a calling crate apart, and `tests/foundation_refusals/mcp_shared_tool_name.rs` holds what rustc prints for an endpoint whose services share a tool name. `mcp/interview.rs` writes the elicitation flows: before the handler it reads a form's `inputResponses` into the arguments, and around the declared error's arm it answers `input_required` (a form keyed by the argument's wire name, a link keyed by the name serde writes the arm under, `mcp_arm_wire_{operation}()`) when the client declared the mode; the arm itself, the link, the form's schema and the read of its answer are `mcp_asks_{operation}`, `mcp_form_{operation}` and `mcp_read_form_{operation}` on `<Service>Schema`, written at the trait's scope by `mcp_tools.rs` because only there the error and form types resolve, beside a `const` assertion of `mcp_form_flat()` (`model_schema/mcp_form.rs`, which records `mcp_form_value()` per type as `needs_wrapper.rs` records its answer). A message that is a `Vec`, a `HashMap` or an `Option` of a model is read element by element through `Held`, a local type whose `Deserialize` asks the model's unjudged read, and validated element by element: `service_schema/message_shape.rs` reads the layers off the declared type, and `support.rs` writes `unjudged_{operation}` and `validated_{operation}` from them for every transport; the validator's lines are placed under the step to the item (`place_line` and `step_into` in `support.rs`), as the TypeScript server's Zod path already is, and the Dart and Kotlin servers and attachments find the broken item again through `WsPlaced`, from the layers `Shape::layers` reads off the declared type. Every Rust reader of a message (`amqp_rpc`, `ws_rpc`, `http_rest` and `mcp`, and a client's `read_reply`) runs the read through `read_tracked`, which wraps the deserializer in `serde_path_to_error` and keeps the path in the form `validate()` writes; `refused_payload` answers `failed-validation` naming it, and where the refusal's own words already name a field (the sentence a held model's hook writes, which knows no list index or map key), `refused_at` in `support.rs` places that name at the tracked path and lists each line of the refusal as an issue of its own, so `'shipment.tags'` raised at `shipment.tags.1` names `shipment.tags.1`; a validator's report is listed the same way, line by line, by `violation_issues` (`tests/service_schema_refusal_path_tests/` holds both forms); and the `mcp` dispatcher answers that kind for every refusal of the arguments but arguments that are no JSON object. Once the read of a tool's arguments, a prompt's arguments or a template's message has refused, `mcp/mismatches.rs` writes `listed_refusal`, which walks what was sent (`mismatches` and `object_mismatches`) and lists every other problem beside serde's in the fault's `issues`: against the tool's `inputSchema` from `mcp_tools()` past the keys `mcp_tools::read_apart` names (`refused_arguments`), against an object of the prompt's string arguments from `mcp_prompts()` (`prompt_input`), and against the template's message schema from `mcp_tools.rs`'s `mcp_read_inputs()` (`read_input`). The Dart and Kotlin servers get the first path, and the others, by the same walk of the same schemas, which their texts embed. The fault's fields are declared in a module of their own inside the service module (`support.rs`), so that the `_fault_fields_swift` and `_fault_fields_kotlin` modules beside it can write the issue type's definition ahead of the fields'. The TypeScript, Dart and Kotlin servers hand the `handler-panic` fault of a one-way handler to `onFault`. `mcp/content.rs` writes the blocks of an `mcp(content)` operation, and `mcp/client.rs` reads them back through `read_pair` and `read_blocks`; `base64_encoded` is shared by resources and content.
   - Skills, on a service that asks for `mcp`: `mcp(skills = "...")` is read by `transport::parse_arguments` into `ServiceArguments::skills`, and `service_schema/skills.rs` reads the folder at expansion into `ServiceDef::skills` (a directory per skill, `SKILL.md` first, each file's SHA-256 digest through `sha2` and size, the frontmatter as flat scalars) before the refusals run. `mcp(skill = "...")` on an operation sets `McpDirective::skill`, which makes `is_mcp_tool()` false and keeps the operation out of `Resourced`, and `files = [...]` sets `McpDirective::files`; `mcp_refusals.rs` holds their rules, and `skills::path_problem` the rule of a path. `mcp_tools.rs` writes `mcp_skills()` (the entries, folder skills first, then the operations', whose files it lists by URI with no digest and no size), `mcp_skill_file(uri)` and `mcp_skill_files()` (the content `resources/read` answers, from `include_bytes!` of each file) and adds `("skill", name)` to `MCP_NAMES`. `mcp/skills.rs` writes, for each operation skill, `skill_file_{operation}` (one read, with the bytes its digest covers) and `skill_entry_{operation}` (the entry built for the caller), the `skills/list` and `skills/get` arms and the `resources/read` blocks of the Rust dispatcher, and `skill_digest`, a SHA-256 written into the module because the consumer's crate has none to call. `catalog()` lists the entries and the `io.modelcontextprotocol/skills` extension. `settled` answers `skills/list` from the catalogs through `listed` unless `skills_per_caller` finds an entry with no digest, or a grouped endpoint lists the skill of the groups; then it routes the request, and `put_to_services` asks each service's `route` and joins the answers in `skills_answered`, taking `complete_skills` of the catalog of a service the route skips. The TypeScript, Dart and Kotlin servers do the same, each with its own SHA-256 (Kotlin through `java.security.MessageDigest`). An operation skill's frontmatter is `skills::written_frontmatter(name, description)`, computed once at expansion and written into every server's text, so the four servers write one prefix. The TypeScript, Dart and Kotlin servers receive `mcp_skills()` and `mcp_skill_files()` over the `SKILLS` and `SKILL_FILES` markers, as they receive resources. `mcp_lesson_service.rs` holds `LessonService`, its Rust dispatcher and the rows `run_node_mcp_skills.rs`, `run_dart_mcp_skills.rs` and `run_kotlin_mcp_skills.rs` compare with what the Rust dispatcher answers; the folder they read is `tests/mcp_skills/`, and `tests/mcp_skills_refused/` holds the folders the unit tests of `skill_tests.rs` refuse.
   - Skills from a run-time source: `mcp(skill_source)` is read by `transport::parse_arguments` into `ServiceArguments::skill_source`, and `service_schema.rs` sets `ServiceDef::skill_source`; `mcp_refusals.rs` refuses `mcp_list_skills` and `mcp_read_skill` as a tool's name, and `mcp_tools.rs` adds `("skill-source", service)` to `MCP_NAMES`. `mcp/skill_source.rs` writes the source's types (`McpSkillSource`, `McpSkilled`, `McpSourcedSkill`, `McpSkillFile`, `McpSkillSourceFailed`), the rules a listed skill passes (`skill_name_allowed`, `skill_path_allowed`, `sourced_skill_allowed`), the reads that build a sourced entry with its digests, the two tools and `put_to_sourced`, which answers them and `skills/get` and `resources/read` of a sourced skill ahead of the services. `dispatcher.rs` bounds every entry point's context by `McpSkilled` when the service is sourced, always routes `skills/list` and appends the sourced entries to it, and refuses a `skill-source` name on an endpoint of a module with no source. The TypeScript, Dart and Kotlin servers do the same: TypeScript and Dart bind the source to the request's context (`McpSourcing`), Kotlin takes a source for each caller. `mcp_source_rows.rs` holds `TorqueService` and `BayService`, their Rust dispatchers, the source every server is handed and the rows `run_node_mcp_skill_source.rs`, `run_dart_mcp_skill_source.rs` and `run_kotlin_mcp_skill_source.rs` compare with what the Rust dispatchers answer, for four accounts and over HTTP; `tests/mcp_dispatch_tests/skill_source_tests.rs` holds the Rust dispatcher's own tests.
   - `kotlin_mcp_service()`, `kotlin_mcp_client()` and `swift_mcp_client()`, on a service that asks for `mcp`: the text lives in `features/service_schema/kotlin_mcp_service.rs`, `kotlin_mcp_client.rs` and `swift_mcp_client.rs`, and `mcp_seam` publishes the accessors beside `mcp_tools()`. Each accessor writes over a marker, when it runs in the consuming program, what only the compiled service knows: `@MCP_TOOLS@` (one Kotlin literal per tool, escaped by a function the accessor writes itself, since no support crate is named), `@MCP_RESOURCES@` and `@MCP_TEMPLATES@` (the same, from `mcp_resources()` and `mcp_resource_templates()`), `@MCP_NAMES@`, `@MCP_INSTRUCTIONS@`, `@MCP_VERSION@` (`env!("CARGO_PKG_VERSION")`, the crate that declares the service) and `@MCP_WRAPPED_n@` (`wrapped_{operation}()`). The route sends `tools/call` to `{p}McpTool` and the resource, listing and completion requests to `{p}McpRead`, `{p}McpList` and `{p}McpComplete`, which read a message with `{p}McpReceive` and answer a `-32602` through `{p}McpUnread` where a tool answers a tool error; a `(Vec<u8>, String)` success is read through the tuple wrapper's `slot0` and `slot1`, so no serializer of a per-accessor wrapper is named. A local the route, the Kotlin client or the Swift client writes is in the `TAKEN_BY_A_METHOD` list of `kotlin_http_client.rs` or `swift_http_client.rs`, and a class member is reached as `this.transport`, so an argument named after either keeps its name. A content operation's success is written as blocks by `{p}McpBlocks` and `{p}McpMedia`, and the `McpContent` type each language reads and writes comes from `ts_mcp_content()`, `dart_mcp_content()`, `kotlin_mcp_content()` and `swift_mcp_content()`, which `mcp_content_accessor` (and `dart_mcp.rs`) publish only for a service with a list of blocks, a prompt that answers messages, a listing or a task. Each client reads the blocks back (the TypeScript `{p}PairSource` and `{p}Blocks`, the Dart `_{p}McpPair`, the Kotlin `{p}McpCallPair`, the Swift `McpPair` and `McpBlocks`); the Kotlin server and client name the pair's tuple class by its shape (`TupleNaming`), which `kotlin_http_client()` declares. The TypeScript (`mcp_ts_service.rs`), Dart (`dart_mcp.rs`) and Kotlin servers carry the writer the Rust dispatcher has, in each language's form: `McpWriter`, `McpCall`, `McpInFlight` and `McpHost`, where `progress` writes the notification itself and is awaited (a failed write marks the call cancelled), `serve` lists a routed request (`tools/call`, `resources/read`, `resources/list`, `prompts/get`, `completion/complete`, `skills/get`, the three task methods and `subscriptions/listen`) in the table and drops its answer once it is cancelled, and a request with a `progressToken` answers an event stream over HTTP. Each server answers a `<Service>McpScopes` function for the scopes `tools/call`, `resources/read` (a fixed URI first, then the templates in declaration order), `resources/list` and `completion/complete` need, as `mcp_scopes` does; `features/service_schema/mcp_scopes.rs` reads that table once from the declaration for the three languages. `mcp_stacks_service.rs` holds `StacksService`, whose resources, listing and completion declare scopes, and `run_node_mcp_scopes.rs`, `run_dart_mcp_scopes.rs` and `run_kotlin_mcp_scopes.rs` hold each server to the Rust answers. Kotlin builds its handlers per call, because `Handlers` takes no `Ctx`. `mcp_writer_rows.rs` holds `WriterService`, its Rust dispatcher and the rows (the three lines of a stdio host, a write that fails and the HTTP requests) that `run_node_mcp.rs`, `run_dart_mcp.rs` and `run_kotlin_mcp.rs` compare with what the Rust dispatcher writes. `tests/service_schema_emitted_client_tests/run_kotlin_mcp.rs` and `run_swift_mcp.rs` compile the emitted text and hold it to the Rust dispatcher; `mcp_mobile_service.rs` holds the services and `mcp_mobile_rows.rs` and `mcp_mobile_server_rows.rs` the requests. `mcp_library_service.rs` holds the services of the resource runs of all three servers (`run_node_mcp_resources.rs`, `run_dart_mcp_resources.rs` and `run_kotlin_mcp_resources.rs`), `mcp_library_rows.rs` their requests and the answers the Rust dispatcher gives. Subscriptions are one `listen` function per server (`__p__McpListen`, `_@P@McpListen`, `@P@McpListen`) that the server's `serve`, `serveHttp` and `Respond` call in place of a route: the call gains a `stopped` future (a promise in TypeScript, a `Completer` in Dart, a `CompletableDeferred` in Kotlin, raced against the source with `Promise.race`, `Future.any` and `select`), a `write` and a `keepAlive`; an HTTP event is the string `write` receives framed as `event: message`, and a keep-alive is the comment line `:` written to the same stream. TypeScript and Dart hold what a call writes ahead of `begin` (from `admit`) and write it once the stream has begun; Kotlin begins the stream before it asks the handlers. `mcp_listen_rows.rs` holds the requests, the changes and the Rust dispatcher's answers that `run_node_mcp_listen.rs`, `run_dart_mcp_listen.rs` and `run_kotlin_mcp_listen.rs` compare byte for byte, and `rust_listens_alike!` (`mcp_auth_rows.rs`) runs the four Rust entry points on every dispatcher the binary expands. The Kotlin server follows `mcp/dispatcher.rs` function for function, with `canonical` as `{p}McpServeText`; a handler's message is read with `{p}McpReceive`, which takes the judged serializer and the unjudged one the emitter writes beside it (`message_unjudged_serializer`: a list, map or optional of models composes each model's `{Type}Unjudged`) and tells a read that failed from a validator that refused by reading the source with the unjudged one, and throws the `{p}McpRefused` the route catches. A Kotlin route answers a `JsonObject` holding one member, `result` or `error` (`{p}McpResultOf`, `{p}McpErrorOf`), so the routes of several services share one type with no declaration per service; `{p}McpRouted` answers `-32603` for an answer with neither member or with both. `with_page_named` renames the page a listing answers to `{Service}McpResourcePage` for every language but Rust. Prompts: `mcp/prompts.rs` writes the Rust catalog entry, the `prompts/get` arm of `route` and the `ref/prompt` arm of `completion/complete`; `mcp(prompt)` stores the operation's arguments in `McpDirective::prompt`, because `OperationInputs::Named` boxes away the name of a lone argument. The TypeScript (`prompt` rows), Dart (`prompt_function`, `_McpGetPrompt`) and Kotlin (`prompt_function`, `McpGetPrompt`) servers read the arguments as a resource reads its placeholders and answer the same `-32602` and `-32603` errors, each embedding the entries `mcp_prompts()` writes over a prompts marker; `ScopeTable::prompts` carries the scopes of `prompts/get`, and a completion of a prompt is keyed by the prompt's name. Each client sends `prompts/get` (`Mcp-Name` is the prompt) with only the text members of the message, and a client has a method for the tools and the prompts alone. `McpRole` and `McpPromptMessage` are published beside `McpContent` by the same accessors (`ts_mcp_content()`, `dart_mcp_content()`, `kotlin_mcp_content()`, `swift_mcp_content()`), for a service with a content list or a prompt that answers messages. `mcp_guide_rows.rs` holds `GuideService` and its Rust dispatcher, and `run_node_mcp_guide.rs`, `run_dart_mcp_guide.rs`, `run_kotlin_mcp_guide.rs` and `run_swift_mcp_guide.rs` hold each server and client to the Rust answers. The TypeScript (`mcp_ts_service.rs`), Dart (`dart_mcp.rs`) and Kotlin servers carry the elicitation flows and the content blocks of `mcp/interview.rs` and `mcp/content.rs` in each language's form: the operation row (TypeScript) or the arm of the route (Dart, Kotlin) reads `inputResponses` into the arguments ahead of the message's read, and, around the declared error, answers `input_required` when the error holds the arm under the tag key and the name `mcp_arm_tag_{operation}()`, `mcp_arm_wire_{operation}()` and `mcp_arm_content_{operation}()` answer (the last is the content key of an adjacently tagged enum, where the arm's `message` and `url` are read), which the accessor writes over `ARM_TAG`, `ARM_WIRE` and `ARM_CONTENT` markers from `mcp_variant_tag` (a `const fn` `model_schema/mcp_form.rs` writes on every enum from the variants serde writes, and a `const` assertion in `form_assertions` refuses an arm it has none for), and the request declared the mode; the form's schema is `mcp_form_{operation}()`, written over a marker when the accessor runs.
   - Tasks, on a service that asks for `mcp`: `mcp(task(get, cancel, update))` is read by `parse::read_mcp_task` into `McpTask`, and `mcp_refusals::task_refusals` holds each named operation to its shape. `support::task_types` writes `McpTask` and `McpTaskState<T>` (serde types) into the service module. The Rust dispatcher's `transport/mcp/tasks.rs` writes the start tool's success arm (the task for a client that declared the extension, the handle as a structured value otherwise) and the `tasks/get`, `tasks/cancel` and `tasks/update` arms of `route`, which call the named operations through the same `reading` a prompt uses; `begun`, `admitted` and `listening` ask `tasked(endpoint)`, which reads the `io.modelcontextprotocol/tasks` extension out of the catalogs. The TypeScript, Dart and Kotlin servers hold the same rules in `mcp_ts_service.rs` (`TASK_START`, `TASKING`), `dart_mcp.rs` (`task_helpers`) and `kotlin_mcp_service.rs` (`task_functions`), and `mcp_tools::task_scope_rows` is the one table of the scopes of the three methods. Each language publishes `McpTask` and `McpTaskState` once per bundle in its value-type accessor (`ts_mcp_content()`, `dart_mcp_content()`, `kotlin_mcp_content()`, `swift_mcp_content()`), beside the content, prompt and listing types.
   - `ts_http_client()` and `ts_http_service()` write the key of each member a path placeholder binds on a declared message over `message::wire_key_marker` at run time, from the type's `WIRE_KEYS` (`with_wire_keys`), as the macro never sees that type, and `ts_http_service()` writes the form its text is read in over `message::wire_form_marker` (`wire_forms`)
   - `ts_http_client()`'s seam carries `body` as a `Uint8Array`, a JSON body as its UTF-8 text, as
     the Dart, Swift and Kotlin seams carry bytes; a `bytes` reply is answered as the
     `Uint8Array` its result declares, which the transport-agnostic and `ws_rpc` clients parse
     from the pair of the bytes and their content type the TypeScript dispatcher answers
     (`message::success_body`)
   - An operation only `http_rest` carries, a `body = "stream"` one and one with a `part(...)` file
     part, is `OperationDef::carried_by_http_alone`, the question the Rust refusal of `ws_rpc` and
     `amqp_rpc` reads. Every `ws_rpc` and transport-agnostic emitter reads
     `ServiceDef::enveloped()`, the service without such operations, so no client of those
     transports has a method, no reply table an entry and no dispatcher a handler for one, and
     `left_to_http_rest` writes the sentence each states that in. `create{Service}Dispatcher`,
     `attach{Service}WsDispatcher` and `create{Service}WsServer` take `Omit<{Service}Impl<Ctx>,
     ...>` (`service::enveloped_impl`), and `create{Service}HttpDispatcher` answers such an
     operation in a `switch` of its own ahead of that dispatcher (`dispatch_stmt`). The `http_rest`
     clients keep it. `run_http_alone.rs` compiles the `ws_rpc` client of each language of such a
     service under its toolchain, and
     `a_service_with_an_operation_only_http_rest_carries_type_checks_against_the_real_zod` the
     TypeScript surfaces under `tsc --strict`
   - `dart_definition()`: every Dart type a service publishes -- its messages, fault type, and one sealed `{Service}{Operation}Result` pair per reply operation
   - `swift_http_client()`/`swift_ws_client()`: the Swift `http_rest` and `ws_rpc` clients -- one method per operation answering `Result<Success, Failure>`, a one-way method throwing the shared `{Service}Refusal`
   - `kotlin_http_client()`/`kotlin_ws_client()`: the Kotlin `http_rest` and `ws_rpc` clients -- one method per operation answering the sealed `{Service}{Operation}Result`; the WebSocket one also carries the mini server, `attach{Service}WsDispatcher(frames, handlers, onFault)`, and its `share`
   - The module itself is ungated. `typescript` gates only the `ts_*` accessors (and `zod` narrows further, to the client and dispatcher seam); `dart`, `swift` and `kotlin` each gate their own accessors independently, under that language's own feature -- none of the four needs any of the others on
   - Every name the TypeScript service code writes between quotes -- a path's literal piece, a
     message name, a part name, a header name and the service's own name -- is written by
     `ts_quoted` in `src/utils.rs`, the one writer of a TypeScript string literal, which escapes a
     `"`, a `\`, a line terminator and every other control character. Each emitter binds a message
     name once as that literal (`wire`). A name written into a comment goes through
     `message::commented`, which spells a line terminator as its escape (`on_one_line` in
     `src/features/service_schema.rs`) and hands the rest to `ts_commented` in `src/utils.rs`,
     which spells `*/` as `*\/`. A name with none of those characters is written as it was.
     `a_service_whose_names_hold_a_quote_type_checks_on_every_surface` in
     `tests/service_schema_typescript_tests/type_check.rs` compiles every surface of such a service
     under `tsc --strict`, and `run_node_quoted.rs` calls one through the `http_rest` and `ws_rpc`
     clients and dispatchers under node, each request read by the Rust dispatcher too
   - The Dart, Swift and Kotlin `http_rest` and `ws_rpc` clients write a message name and a path
     into the `///` line over a method through `on_one_line` too: a line comment of the three ends
     at `\n` and `\r` alone, and a `*/` in it closes nothing. An `http_rest` client writes a
     path's literal piece between quotes through the writer of its language's other names
     (`quoted`, `swift_quoted`, `kotlin_quoted`). `run_quoted_service.rs` compiles and calls each
     client of a service whose message name holds a line break, and the Rust dispatcher of
     `run_node_quoted.rs`, whose service declares the same operation, routes the path they carry
   - A brand, a struct of one slot or an alias declared above its service is read from the text of a
     path, a query, a header and a text part as the scalar it wraps: `record_wire_scalar_of` in
     `src/utils.rs`, called by `record_wire_scalar_item` in every build, records the
     `WireScalarKind` (text, `bool`, float, integer, `i64`, `u64`) beside the wire-scalar record, and
     `wire_scalar_kind` is the one reader. `scalar_kind` answers from it for the Rust `decode_expr` and
     the TypeScript `decode_ts_expr`, `held_as_a_bigint` and `wide_integer_range` for the `bigint` read
     and its range, `is_integer_scalar` for the whole-number check of a TypeScript `header_out`, and
     `dart_header_out_decode`, `swift_header_out_decode` and `kotlin_header_out_decode` read a
     `header_out` of a number brand from the JSON number its text is, where they read a brand over text
     from the JSON string. A named type declared below its service is recorded by no one and stays
     text. `tests/service_number_brand_tests.rs` holds the Rust client and dispatcher in a path, a
     query, a header, a `header_out` and a text part, and `run_node_number_brands.rs` the TypeScript
     clients and dispatchers beside the Rust dispatchers, and the Dart, Swift and Kotlin clients
   - The `http_rest` TypeScript dispatcher answers a declared error that takes one status whatever
     it holds at that status, written as a number (`fixed_error_status`, `error_status_of` in
     `src/features/service_schema/http_service.rs`): 422 where the operation declares no
     `error_status` table, as the Rust dispatcher does, and the one status an untagged enum's table
     maps every variant to. Only a table a switch reads is a closure called with the error. A
     streamed operation's outcome in `ts_service()` names the record its result names
     (`stream_success_ts_type`). `a_declared_error_of_one_status_type_checks_at_the_http_dispatcher`
     in `tests/service_schema_typescript_tests/type_check.rs` compiles each shape under
     `tsc --strict`

### Key Data Structures

**FieldDef** (central type representation):
```rust
pub struct FieldDef {
    pub name: String,                    // Field name (respects Serde rename)
    pub docs: String,                    // Rust doc comments → JSDoc
    pub field_type: FieldDefType,        // The actual type category
    pub array_depth: u8,                 // Vec<T> → Array<T>, one level per Vec/slice/set written
    pub nullable_levels: Vec<u8>,        // Which array levels were written as Option
    pub array_lengths: Vec<(u8, usize)>, // Length of each level written as [T; N]
    pub model_schema_prop_meta: ...,     // Field-level overrides
    pub scope: Scope,                    // The path a SiblingType was written under
}
```

`scope` holds the segments ahead of a named type's own, `invoice_lookups` for
`invoice_lookups::DropOff`, and whether the path starts with `::`. Every reference to the type's
schema module goes through it (`sibling_schema_module`, `Scope::reaching`): the JSON Schema of a
member, a flattened member's merge, an MCP tool's `needs_wrapper()` and the OpenAPI
`components.schemas`, so a type of another module or crate written with its path needs no import
of its module. It holds plain text, not tokens: a `FieldDef` is kept in registries across
expansions, where a token handed out by an earlier one is no longer valid.

Levels count from the innermost value outward, so `Vec<Option<T>>` records level 0 — a `null`
among the array's items, rendered `Array<T | null>` — while `Option<Vec<T>>` records level 1, a
`null` in place of the whole array, rendered `Array<T> | undefined` in a field and
`Array<T> | null` in a slot. `is_optional()` asks the question of the outermost level, the only
one whose rendering depends on where the field sits.

`array_lengths` numbers levels the same way: `[[T; 2]; 3]` records `(0, 2)` and `(1, 3)`. The
validating surfaces spend it — `minItems`/`maxItems` in the JSON schema, `.length(N)` in Zod — and
so do the Dart, the Swift and the Kotlin reads, which refuse an array of another length
(`dart_decode_at`, `read::counted`, and in Kotlin a class of its length,
`src/features/kotlin/arrays.rs`), while TypeScript stays `Array<T>`. A length the expansion cannot
read (const generic, `const` item, computed expression) records nothing and describes as an
unbounded array.

**FieldDefType** (type categories):
- Primitives: `Boolean`, `String`, `U8-U64`, `I8-I64`, `F32`, `F64`, `Usize`, `Isize`
- Complex: `SiblingType` (custom types), `Map` (HashMap), `Tuple`, `Range` (a std range, its `RangeKind` and its bound), `Result` (a std `Result`, its `Ok` and its `Err`)
- Special: `ObjectId` (MongoDB, feature-gated), `StringLiteral`, `TypeParam`, `Unknown`

`Unknown` is a type no surface can name: one written as no path (a function pointer, a trait
object, a macro in type position), a path with parenthesized arguments, and, in Dart alone, an
opaque type parameter (`opaque_parameters`). Every surface describes it as any value. A
`serde_json::Value` is never one: it is refused before any field is read (section 4).

`TypeParam` is one of the enclosing item's own type parameters, which `erase_type_parameters`
rewrites a written name into. The three surfaces answer for it differently: TypeScript renders the
name it was written with, JSON Schema describes it as `{}`, and Zod composes the argument the
enclosing factory binds for it (`idType` for `IdType`). A surface with no factory to bind an
argument — an alias, a branded newtype — calls `with_opaque_type_parameters` first and writes
`z.unknown()`.

### Feature Flag System

The crate uses optional features for minimal dependencies. A feature adds the output of one language or one library. Validation is written in every build, whatever the features: the `{type}_schema` module with each rule's validator, `validate()`, the read of a type that derives `Deserialize` (`judged_read`), which refuses what `validate()` refuses, and every refusal of a rule at expansion.

- `zod`: Enables Zod schema generation (v4 syntax)
- `mongodb`: Enables MongoDB ObjectId type support; turns on `bson`. On a type that lists `"mongodb"` in `enable = ["decode_with", "mongodb"]` it also generates the typed field paths (`MONGO_FIELDS`, one function per field, `nest` below a nested type, and `<tag>__<value>()` for each arm of an enum under a tag), the filters and updates they build, and the operations over a `mongodb::Collection<bson::Document>` of the type's rows. A consuming crate that declares such a type lists the `mongodb` driver, built for the major version of `bson` it lists, and writes `tixschema::mongodb_foundation!();` at its root beside `tixschema::decode_with_foundation!();`
- `bson`: BSON support, turned on by `mongodb`. Generates `from_bson_with` and `from_bson_piped`, methods of `DecodeWith`, on every type that lists `"decode_with"`, whether it lists `"mongodb"` or not, and the BSON pieces of the `decode_with` library. A crate that declares a flagged type names `bson`, and lists it, in every build with this feature on; it needs no `mongodb` unless a type lists `"mongodb"`
- `typescript`: Enables TypeScript type generation
- `chrono`: Enables chrono date/time type support (`NaiveDate`, `NaiveTime`, `NaiveDateTime`, `DateTime<Tz>`). Never on with `jiff`: `src/lib.rs` stops a build with both at a `compile_error!`
- `jiff`: Enables jiff date/time type support (`civil::Date`, `civil::Time`, `civil::DateTime`, `Timestamp`, `ZonedDateTime`), read as the `FieldDefType` variants `CivilDate`, `CivilTime`, `CivilDateTime`, `Timestamp` and `ZonedDateTime`. A bare name is jiff's unless the crate declared a type of its own under it (`is_declared_ident`). `TextForm` gives jiff's date, time and date and time chrono's forms, with jiff's rewrites (`spaced`, `trimmed`), and a `ZonedDateTime` the form `Named`; `FieldDefType::is_instant` answers for chrono's `DateTime<Tz>` or jiff's `Timestamp`, whichever is on. Each client writes an instant's fraction through `SERDE_FRACTION`, which each date feature defines
- `indexmap`: Enables indexmap type support: `IndexMap` as a map, `IndexSet` as a list. It adds no dependency: the generated code names the types of the crate that declares them. With the feature off a type written `IndexMap<_, _>` or `IndexSet<_>` is refused at `exec_model_schema` with the feature named (`indexmap_feature_errors`), unless the crate declared a type of its own under the name above
- `dart`: Enables Dart type generation with a JSON codec whose read calls each `preprocess` and refuses what `validate()` refuses, a `validationIssues()` on every type and a draft and a valid type for each model, and the Dart HTTP client
- `swift`: Enables Swift type generation with a `Codable` codec, and `validate()` on every emitted type: the bounds and the checks, run as the Rust `validate()` runs them. `init(from:)` of each type calls it on the value it read and refuses what it refuses. The read of a type calls the functions a `preprocess` names, on the type and on a member, ahead of the value it builds
- `arky`: on a type that lists `"arky"` in its `enable` list it writes `TryFrom<&T> for arky::parser::ast::Value`, through `arky::value::to_value`, and `TryFrom<&arky::parser::ast::Value> for T`, through `arky::value::from_value`, both with `arky::value::ValueError`; a type with parameters bounds each impl on the type itself (`where T<..>: Serialize`, `where T<..>: DeserializeOwned`). `src/features/arky.rs` writes them, and `exec_model_schema` appends them after every shape. The entry is read in every build and adds nothing without the feature; `arky_guard_errors` refuses it on a type alias in every build. The recovering decode reads arky's `Value` through `from_value_with`, after `Into<serde_json::Value>`: the entry adds no source of its own. A consuming crate lists `arky`; tixschema's tests take it as a dev-dependency (`tests/arky_tests.rs`)
- `kotlin`: Enables Kotlin type generation with `kotlinx.serialization` annotations, a `validate()` on every type that runs the bounds and calls the checks, and a serializer of each type that throws what `validate()` answers of the value it read. A consuming Kotlin build declares two dependencies: the runtime library `org.jetbrains.kotlinx:kotlinx-serialization-json` and the Kotlin Gradle plugin `kotlin("plugin.serialization")`

**JSON Schema is no feature**: `json_schema()` and `json_schema_within()` are written for a type whose `enable` list holds `"jsonschema"` (`Enabled::jsonschema`), and every model type such a type holds lists the entry too, its document calling each held type's `json_schema_within`. The JSON Schema code compiles in every build. A crate that lists the entry on no type needs no `serde_json` for it.

**Feature sets**: `web` (the default: `zod`, `typescript`), `mobile` (`dart`, `swift`, `kotlin`) and `mongo` (`mongodb`, `indexmap`, `arky`); `chrono` and `jiff` belong to no set, and are never on together. Every push and pull request to `master` runs the gate, `just all`, with every feature on but `chrono` and with every feature on but `jiff`, then `just check-mix`, which compiles the library with each feature by itself and runs `tests/every_build_validation_tests.rs` in five builds. The scheduled Full Pipeline lints and tests every combination of the sets (`just lint-sets`, `just test-sets`) every third day; `just test` runs the powerset of the plain features locally. [testing.md](testing.md) lists each step

**Default configuration**: `zod`, `typescript`, `jiff` (the `mongodb`, `bson`, `chrono`, `indexmap`, `dart`, `swift` and `kotlin` features are opt-in, `chrono` with the defaults off)

## TypeScript Generation Pattern

Standard pattern for generating TypeScript files:

```rust
// Define entities enum
pub enum MyEntities {}

impl MyEntities {
    pub fn get_entities() -> (String, Vec<String>) {
        (
            "Generated Types".to_string(),
            vec![
                User::ts_definition(),
                Address::ts_definition(),
                // Add all types here
            ],
        )
    }
}

// Generation function
pub fn generate_ts_schemas(target_path: &str) -> Result<(), Box<dyn std::error::Error>> {
    let mut file_contents = String::from(
        "import { z, type ZodType, type $brand } from \"zod\";\n\
         import type { SomeType } from \"zod/v4/core\";\n\n",
    );
    let (header, type_definitions) = MyEntities::get_entities();

    file_contents.push_str(&format!("/*\n * {}\n */\n\n", header));
    file_contents.push_str(&type_definitions.join("\n\n"));
    file_contents.push('\n');

    fs::write(target_path, file_contents)?;
    Ok(())
}

// Test that runs generation
#[test]
fn test_generate_typescript() {
    generate_ts_schemas("../frontend/src/types/generated.ts").unwrap();
}
```

## Generated Output Understanding

The macro transforms Rust types to TypeScript following these rules:

1. **Type Name Transformation**: None. A type publishes under the Rust ident it is declared with, and `#[model_schema(name = "...")]` is the only thing that moves it.
2. **Field Names**: Respect serde rename attributes (`#[serde(rename = "...")]`, `#[serde(rename_all = "...")]`)
3. **Optional Fields**: `Option<T>` becomes `T | undefined` in TypeScript and `z.union([z.null().transform(() => undefined), type, z.undefined()]).prefault(undefined)` in Zod, accepting both an absent key and an explicit `null`
4. **Arrays**: `Vec<T>` becomes `Array<T>` in TypeScript
5. **Maps**: `HashMap<String, T>` becomes `Partial<Record<string, T>>` in TypeScript
6. **Nested Types**: Reference other types by the name they publish (their ident, or their `name` override)
7. **MongoDB ObjectId**: `ObjectId` becomes `ObjectId` in TypeScript with proper JSON schema validation
8. **ObjectId Serialization**: Uses MongoDB format `{ "$oid": "hex_string" }`
9. **ObjectId Validation**: Includes regex validation for 24-character hexadecimal strings

## File Organization

```
tixschema/
├── src/
│   ├── lib.rs                    # Entry point, macro exports
│   ├── foundation.rs             # decode_with_foundation!() and mongodb_foundation!(): the support libraries, once per crate
│   ├── model_schema.rs           # Main macro logic
│   ├── model_schema/
│   │   ├── checks.rs             # check: the calls validate() makes, the alias refusal
│   │   ├── judged_read.rs        # The Deserialize of a draft that publishes validate() or names a preprocess, and the unjudged read a holder calls
│   │   ├── judged_read/readers.rs # model_schema_read_unjudged_by{n}: a type's unjudged read with a reader per type parameter, which a holder hands in
│   │   ├── parameter_walk.rs     # model_schema_issues_with{n}: the check per type parameter a holder hands in, and the refusal of an alias that rearranges a model's parameters
│   │   ├── valid_type.rs         # The valid type: the draft's ident, the hidden wrapper module and its alias, validate(), the valid type's reads and write
│   │   ├── preprocess.rs         # preprocess: what an item names, the calls of a read, the refusals
│   │   └── ranges.rs             # The identity check of a std range or a std Result written by its bare name; a flattened one, and one as a map key where no surface runs, refused; a map flattened beside another member refused, and one keyed by a number below a flattened member or in an enum serde buffers; serde_json's Value and Map refused by their full path and checked by their bare name
│   ├── model_schema/flatten_order.rs # which flattened members read back, the refusals that name the fix, __TIXSCHEMA_FLATTENED and __TIXSCHEMA_KEYS
│   ├── model_schema/flatten_order/overlap.rs # an untagged variant every value of which an earlier variant reads
│   ├── model_schema/mcp_form.rs  # mcp_form_value() and mcp_form_flat(): whether a form is flat
│   ├── model_schema/needs_wrapper.rs # needs_wrapper(): whether a message sits under `value` in a tool's arguments
│   ├── service_schema/
│   │   ├── transport/mcp.rs      # The mcp dispatcher and client macros
│   │   ├── transport/mcp/        # dispatcher, client, writer, listen, resources, interview, content, prompts, skills, tasks
│   │   ├── mcp_tools.rs          # mcp_tools(), the resources and templates, MCP_NAMES, mcp_scopes(), the skills, the form and arm functions
│   │   ├── mcp_refusals.rs       # The refusals of a service that asks for mcp
│   │   ├── message_shape.rs      # The layers of a Vec, HashMap or Option message, read element by element
│   │   └── skills.rs             # The skills folder, read at expansion
│   ├── features/service_schema/  # The clients and servers of each language; for mcp: mcp_ts_service.rs, mcp_ts_client.rs, dart_mcp.rs, kotlin_mcp_service.rs, kotlin_mcp_client.rs, swift_mcp_client.rs, mcp_scopes.rs
│   ├── check_example.md          # The check example the rustdoc runs and the guide shows
│   ├── preprocess_example.md     # The preprocess example the rustdoc runs and the guide shows
│   ├── field_type.rs             # Type system (FieldDef, FieldDefType)
│   ├── utils.rs                  # Helpers (naming, docs, serde parsing)
│   ├── features/
│   │   ├── mod.rs                # Feature detection
│   │   ├── serde.rs              # Serde attribute parsing
│   │   ├── serde/
│   │   │   ├── defaults.rs       # The members read as their default, and the JSON of each default
│   │   │   └── read_bounds.rs    # The bounds serde's derive writes on a Deserialize impl
│   │   ├── zod.rs                # Zod schema generation
│   │   ├── jsonschema.rs         # JSON schema generation
│   │   ├── object_id.rs          # ObjectId support
│   │   ├── jiff.rs               # jiff's TypeScript types and Zod schemas
│   │   ├── text_forms.rs         # The one form of a char and a chrono or jiff text, which each client reads and sends
│   │   ├── recovering_decode.rs  # enable: the entry points, the walkers, the two support libraries, the probes
│   │   ├── recovering_decode/
│   │   │   ├── enums.rs          # The walkers of an enum
│   │   │   ├── aliases.rs        # A field typed with an alias, walked as the type it names
│   │   │   ├── checks.rs         # decode_with_check_messages, and its messages as issues
│   │   │   ├── query.rs          # mongodb: Filter, Update and the path kinds, in the MongoDB library
│   │   │   ├── fields.rs         # mongodb: MongoFields, MONGO_FIELDS, one function per field
│   │   │   └── operations.rs     # mongodb: the operations, and OperationError and Read in the library
│   │   ├── swift.rs              # Swift types and their Codable codec
│   │   ├── swift/
│   │   │   ├── aliases.rs        # The names serde reads a variant and a member under beside the one it writes
│   │   │   ├── forms.rs          # A char and a chrono or jiff text read and written in their one form
│   │   │   ├── preprocess.rs     # preprocess in the Swift read: the payload type, the calls, the keys taken
│   │   │   ├── read.rs           # The two reads of every Swift type: its own, and the one that judges
│   │   │   └── validate.rs       # validate() of every Swift type: bounds, checks, holders
│   │   └── model_schema_prop.rs  # Field attribute parsing
├── tests/
│   ├── basic_tests.rs
│   ├── pattern_preprocess_tests.rs       # pattern and preprocess: the Zod text, and every read of a preprocess
│   ├── pattern_preprocess_tests/         # The models, the reads, the chained hooks, the Zod text, the guide; the Dart run compiles the models
│   ├── check_tests.rs                    # check, as validate() runs it
│   ├── check_tests/                      # The models, the shared table, the members, the guide
│   ├── preprocess_and_check_tests.rs     # The guide's section that states the two keys for the five languages
│   ├── preprocess_and_check_tests/       # The parcel the section declares, and the section held to the test of each language
│   ├── serde_default_tests.rs            # A key under #[serde(default)]: the serde read, the text of every surface
│   ├── serde_default_tests/              # The models and the table every surface is held to
│   ├── wire_forms_tests.rs               # The form each client sends: serde and the JSON Schema held to WIRE_FORMS
│   ├── wire_forms_tests/                 # WIRE_FORMS and its models, which every client's run sends
│   ├── skipped_variant_tests.rs          # A variant serde neither writes nor reads: every surface, and the models the client runs read
│   ├── skipped_variant_tests/            # The models and the payloads every surface and client is held to
│   ├── wide_integer_tests.rs             # A u64 and an i64 as the JSON number serde writes: serde's write and read in every position, and every surface
│   ├── wide_integer_tests/               # The models
│   ├── service_wide_integer_tests.rs     # A bare u64 and i64 through the Rust dispatchers and clients, as JSON numbers
│   ├── service_wide_integer_tests/       # The service, its transports and its clients
│   ├── std_range_tests.rs                # The four std ranges: every surface, validate(), the read, the decode, the guide
│   ├── std_range_tests/                  # The models and payloads every surface and client is held to
│   ├── declared_range_tests.rs           # A type of the crate's own named Range keeps its name
│   ├── std_range_refusals.rs             # A range named after another type fails at its identity check, E0308
│   ├── any_json_refusals.rs              # A bare Value that is serde_json's fails at its check, E0080; the crate's own Value builds
│   ├── std_result_tests.rs               # The std Result: every surface, validate(), the read, the decode, MongoDB, the guide
│   ├── std_result_tests/                 # The models and payloads every surface and client is held to, and the reproduction
│   ├── declared_result_tests.rs          # A type of the crate's own named Result keeps its name
│   ├── std_result_refusals.rs            # A Result named after another type fails at its identity check, E0308
│   ├── bound_text_refusals.rs            # A length on a bool, owned or behind a reference, fails with E0277
│   ├── collection_tests.rs
│   ├── collection_tests/                 # The tests, and the maps keyed by text of their own with the payloads every surface is held to
│   ├── enum_tests.rs
│   ├── serde_tests.rs
│   ├── mongodb_tests.rs
│   ├── mongodb_real_tests.rs
│   ├── recovering_decode_tests.rs        # from_value_with, from_value_piped
│   ├── recovering_decode_bson2_tests.rs  # from_bson_with, from_bson_piped, against bson 2
│   ├── recovering_decode_bson_tests/     # The BSON suite both majors compile
│   ├── mongodb_query_bson2_tests.rs      # The typed paths, filters and updates, against bson 2
│   ├── mongodb_query_tests/              # The query suite both majors compile
│   ├── mongodb_operation_bson2_tests.rs  # The operations, against bson 2
│   ├── mongodb_operation_tests/          # The operation suite both majors compile: offline, live, readme
│   ├── support_library_tests.rs          # One library per crate, what "mongodb" adds per feature, the author's scope
│   ├── support_library_tests/            # The three parts: one library, stored types, the author's own names
│   ├── foundation_refusals.rs            # The trybuild harness: each case below fails with its .stderr
│   ├── foundation_refusals/              # The cases: a missing initializer, the enable refusals, a held type missing "mongodb", a map keyed by a number under "mongodb", a flattened map keyed by a number, one in an enum serde buffers, an enum of no variant, and an i128
│   ├── crates_apart_tests.rs             # Types of the two crates apart, held and read from here
│   ├── crates_apart/
│   │   ├── stored_customers/             # A crate apart: a stored Customer, both initializers
│   │   ├── invoice_lookups/              # A crate apart that lists no bson and no mongodb: "decode_with" types alone
│   │   ├── large_rows/                   # A crate apart: a service whose messages hold many rows, its amqp_rpc, mcp and ws_rpc transports
│   │   ├── sealed_parcel_desk/           # A crate apart: a non_exhaustive service, its http_rest dispatcher and amqp_rpc server
│   │   └── specimen_desk/                # A crate apart: a service whose answers a JSON text can be written differently for, its mcp transport
│   ├── sealed_parcel_desk_tests.rs       # What that service's transports seal, built from here
│   ├── transport_memory_tests.rs         # The most memory a transport takes for one large message, under a counting allocator
│   ├── mcp_declaration_tests.rs          # mcp_tools(), wrapped_{operation}(), MCP_NAMES, needs_wrapper() and the form functions
│   ├── mcp_declaration_tests/            # The vendored official schemas of revision 2026-07-28: the protocol and the tasks extension
│   ├── mcp_dispatch_tests.rs             # The Rust MCP dispatcher and client, every answer held to the vendored schemas
│   ├── mcp_dispatch_tests/               # One file per feature: tools, resources, prompts, elicitation, writer, subscriptions, tasks, skills, HTTP
│   ├── mcp_client_tests.rs               # A declaring crate and a calling crate, built apart
│   ├── mcp_fault_cases/                  # The one fault table every MCP server is held to
│   ├── mcp_skills/                       # The skills folders a service reads; mcp_skills_refused/ holds the ones it refuses
│   ├── edge_cases_tests.rs
│   ├── semantic_types_tests.rs
│   └── ...
├── bson3/                        # A package of its own: bson 3, and a MongoDB driver built for it
│   ├── Cargo.toml                # The root's features and lint tables, mirrored
│   ├── src/lib.rs                # Empty: the package holds tests only
│   └── tests/
│       ├── mirrored_manifest_tests.rs        # Fails when the two manifests drift
│       ├── mongodb_operation_bson3_tests.rs  # The operations, against bson 3
│       ├── mongodb_query_bson3_tests.rs      # The typed paths, filters and updates, against bson 3
│       └── recovering_decode_bson3_tests.rs  # from_bson_with, from_bson_piped, against bson 3
├── examples/                     # A strict consumer, linted by this package's own clippy table
│   ├── strict_consumer_models/   # A library: models in a public and a private module, both initializers
│   └── strict_consumer_app.rs    # A binary: models of its own, both initializers
├── justfile                      # Task runner (commands)
├── Cargo.toml                    # Dependencies, features
├── docs/guide/                   # The user guide, one file per topic
└── README.md                     # Installation, the quick start, the guide's index
```

## Debugging Tips

```rust
// Print generated TypeScript during tests
let ts = MyType::ts_definition();
println!("Generated:\n{}", ts);

// Print JSON schema, for a type that lists `enable = ["jsonschema"]`
println!("{}", serde_json::to_string_pretty(&MyType::json_schema())?);

// Check which features are enabled
#[cfg(test)]
use crate::features::Features;
println!("Enabled: {:?}", Features::enabled_features());
```

## Performance Considerations

- Macro expansion happens at compile time (zero runtime overhead)
- Generated methods return `String` (consider caching if called frequently)
- Feature flags reduce dependencies and compilation time when not needed
- MongoDB ObjectId validation regex is compiled once by Zod
