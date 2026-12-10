# The Kotlin Client

`validate()`, the read and `preprocess` in the Kotlin client.

#### The Kotlin client's `validate()`

Every Kotlin model type `src/features/kotlin.rs` writes is a pair, `{Name}Draft` and `{Name}`
(`src/features/kotlin/valid.rs`), and carries its rules as `fun validationIssues(): List<String>`,
written by `src/features/kotlin/validate.rs`: a data class, a unit struct's `object`, a tuple
struct, an `enum class` of an enum no variant of which holds a value and a sealed interface with each variant. It answers what Rust's `validation_issues()`
answers for the same value. A brand is one type with `fun validate():
List<String>` and a `validationIssues()` that answers the same (`Rules::written_as`), and a model a service writes for itself (`__tixschema_undrafted`, read through
`valid::drafted`) keeps its one class. `docs/guide/kotlin.md`'s "`validate()` in the Kotlin client"
section is the consumer's view; this is what a change has to keep.

- **Every type declares its refusal.** `{Name}Refusal`, named after the valid
  class (`refusals::refusal_name`), is a `SerializationException` whose cause marks it as a
  judgement (`refusal_class`); `entered` and `alias_kotlin_tokens` make it the refusal of the item
  being emitted (`KOTLIN_REFUSAL`), and `kotlin_module_tokens` declares it at the head of the
  type's text, a type with no rule included, so a service names the class of any type it reads by
  the type's name, wherever the type is declared. An alias of one declared type is a `typealias` of
  that type's refusal (`alias_refusal`). A judged serializer rebuilds a refusal a value it holds
  throws as its own (`kotlinSchemaHeld`), so the read of a message throws the message's refusal
  alone. `run_kotlin_refusal_classes.rs` compiles
  a struct, an enum, a generic type, a brand and an alias in one file and holds each refusal's
  `issues` to the Rust `validate()` of the same value.
- **A model is a draft and a valid class.** `{Name}Draft` is the declared class, with its own
  `validate(): {Name}`, which throws `{Name}Refusal` holding the issues, the refusal the read
  throws, and builds the valid class through
  `{Name}.checked(draft)`. `{Name}` is `@ConsistentCopyVisibility data class {Name} private
  constructor(val draft: {Name}Draft)` (`valid::valid_class`), with a forwarding property for each
  member the draft's constructor declares (`valid::forwarded_properties`, over the type the
  property is declared with), a `fun validationIssues(): List<String>` that every holder asks
  (`valid::forwarded_issues`, taking the serializers the draft takes), and `companion object { internal fun checked }`, which the generated code
  reaches and which is the one way in a holder's unchecked read builds a value. The Kotlin floor is
  2.0.20, for `@ConsistentCopyVisibility`, and is stated in `README.md` and `docs/guide/features.md`.
- **Holders keep the unchecked read.** `{Name}Unjudged` is `private` to the file
  (`read::valid_unjudged`, as `read::made_private` does a brand's), reads `{Name}DraftUnjudged` and
  wraps with no check, and writes the draft. `{Name}DraftUnjudged` is the serializer the draft is
  annotated with (`read::kept_draft` names the plugin's, which keeps its serial name `demo.{Name}Draft`,
  and `read::written_draft` the one the emitter writes). The only refusal that states a serial name
  is a `MissingFieldException`, or the `SerializationException` a read that names a `preprocess`
  rebases it into, so `{Name}Unjudged` catches a `SerializationException`, and where its message names
  the draft's serial name, throws `MissingFieldException(missingFields, serialName.removeSuffix("Draft"))`
  (whose message is the library's own for `demo.{Name}`) for the first and the message with the name
  replaced for the second: every refusal names the type as it did, in every package, and a refusal
  of a type below it passes untouched. `{Name}Serializer` is
  `read::judged_valid`: `read.validationIssues(...)`, so every message and every path is the one it was. An enum's variants keep their `{Enum}{Variant}` names and implement
  the draft (`enum_base`); the valid enum is `{Enum}<T>` and its draft `{Enum}Draft<out T>`.
- **A holder asks every held value the same thing.** `Rules::held_statements` writes
  `held.validationIssues(...)` whatever the held type is and wherever it is declared: a valid class
  forwards it, a brand and a model a service writes answer it beside their `validate()`,
  and a type the emitter has not written answers the `Any?.validationIssues()` fallback. A check a
  member names is called on a member typed with a named type as `member.kotlinSchemaChecked()`
  (`Rules::check_statements`), as Rust's coerces `&Valid` to `&Draft`. The valid class declares
  `fun kotlinSchemaChecked(): {Name}Draft = draft`; any other type answers the `private fun <T>
  T.kotlinSchemaChecked(): T = this` the holder carries, which a member is found ahead of. No
  registry is read, so the call is the same whatever the declaration order and crate. A member
  named `draft` is `draft_` (`kotlin_property_name`), with its wire key unchanged.

- **The emitter reads what the web surfaces read.** `kotlin_schema_dispatch` takes `KotlinArgs`,
  which `kotlin_suffix_tokens` builds: the `name` override, the type's `check` names,
  `default_types`, and a brand's `minLength`, `maxLength` and `pattern`. `KotlinArgs::member_meta`
  is `member_prop_meta`, so an enum's own string check is each reached member's. `patterns_of`
  reads `enum_pattern` under the gate that field is compiled under.
- **`Rules` is the one writer, and its order is Rust's.** `Rules::member` writes what the value a member
  holds reports (`held_statements`), then its bounds (`bound_statements`), then its checks
  (`check_statements`). What its type declares comes before the member's own bound, as
  `named_member_validate_body` does in Rust. `Rules::own` writes
  the type's checks last, `Rules::brand` a brand's own bounds and no walk, and `Rules::written` the
  method. A type with no statement writes `= emptyList()`.
- **The sentence is `kotlin_violation`'s**, in `src/bound_message.rs`, written from
  `Bound::stated()`. `kotlin_reports_each_bound_in_the_sentence_rust_reports_it_in` holds it to
  `rust_violation`, per bound.
- **The units.** A string's length is `codePointCount`, in Unicode code points, and a list's is
  `size`. `Number` compares a range in the Kotlin type the field is held as, and quotes a float
  back through `kotlinSchemaShown`, as Rust's `Display` writes one. `jvm_pattern` writes `$` as
  `\z`, `\v` as `\x0B` and a named group as a plain one, which is what the `regex` crate reads in
  the three; the message states the pattern as declared.
- **Every function a type calls is private to the type's own body** (`Helper`): `kotlinSchemaUnder`,
  `kotlinSchemaShown`, the `String.kotlinSchemaText()` a declared type is asked through, and the
  `Any?.validationIssues()` a held type with no `validationIssues()` answers with. The emitted types are joined
  into one file, where two file-scope declarations of one signature do not compile, and tixschema
  ships no runtime library.
- **A declared type is asked for its text, and the language picks.** A brand over a string or a
  path carries `kotlinSchemaText()` (`Rules::text_member`), and a brand over a brand or over an
  alias that answers one answers through it. A holder writes `held.kotlinSchemaText()`
  (`text_read`): a member is found ahead of the holder's own extension of `String`, so a brand
  declared above or below the holder and an alias of a string all build, and no expansion is
  refused. `NOTED` is read for four things alone: whether the declared type a brand holds was
  written above and answers its text, whether a held type is known to carry `validationIssues()`,
  which spares its holder the fallback, and the two the read asks: whether the type has an
  unjudged serializer a holder can name.
- **A slot and a variant's member are named by the steps serde writes** (`Tagging`,
  `variant_body`, `slot_rules`): the variant's wire name where no tag is written, the content key
  under a tag and a content key, and nothing under a tag alone and under no tag; a slot's position
  in the array serde writes, `0` for the one slot `#[serde(skip)]` leaves of several, and nothing
  for the one slot of a struct or a variant that declares one.
- **A map's key is `key_step`'s**: the key itself for a string, a number and a `Boolean`, the text
  its serializer writes for a declared type, and a type parameter's only where
  `serialized_parameters` finds `Serialize` declared for it, as Rust writes it: through
  `kotlinSchemaKey`, a private function of the type that reads the primitive the key's serializer
  writes, so a plain enum under `rename_all` and a brand are named by the text serde writes. The
  type holds no serializer for its parameter, only its serializers do. A type read by its judged
  serializer (`Rules::judged`) has `validate()` overloaded with one nullable serializer per
  parameter a map is keyed by, and the judged serializer hands it the ones it holds, so a key
  filled with a class that declares a parameter of its own, such as `Tag<String>`, is named by the
  text it writes. The plain `validate()` of a value built by hand passes none and finds the
  serializer of the key's class (`serializerOrNull(key::class.java)`); a class that declares a
  parameter of its own has none to find from the key alone, and its key is written as Kotlin
  prints it. A variant of an enum is overloaded the same way: the enum's judged serializer keeps the
  serializer of each parameter a map in any variant is keyed by (`variants_keyed`), each variant
  that keys a map declares the overload itself, and the judged serializer hands the serializers to
  those variants through a `when (read)`; the sealed interface declares no overload, as it is `out`
  and `KSerializer` is invariant. A type held inside another is handed the serializers it asks for by its holder's `validate()`
  (`Rules::serializers_for`, from the positions `note_hands` noted for the held type): the
  holder's own serializer where the argument is one of the holder's parameters, the reified
  `serializer<Tag<String>>()` where the argument is concrete, and `null`, which keeps the class
  lookup, where the holder holds none (a value built by hand). An argument built from the holder's
  parameters (`Tag<KeyType>`, `Tag<Tag<KeyType>>`) is handed the serializer of the argument's type
  composed from the holder's own: `Tag.serializer(keyTypeSerializer)`, nested for a deeper
  argument, guarded by a null check on each serializer it reads, so the value built by hand keeps
  the class lookup. A holder with a concrete argument has no value built by hand to keep the lookup: its
  `validate()` always hands the reified serializer, so it names the key as Rust does.
- **One wrapper is written per tuple shape per item.** `tuple_wrapper` queues a wrapper
  class the first time the item asks for a shape, and answers its name to every later ask of that
  shape (`KOTLIN_TUPLES`, cleared with the queue in `kotlin_module_tokens`). A shape is the
  class's body without its name: the type of each position and the serializer each is written
  and read with, so a walked and an unwalked read are two shapes where a position holds a model
  the walked one reads unjudged. The walk reads a position as `slot{N}` off the value, and names
  no wrapper. A wrapper whose positions reach type parameters of its holder declares them, in
  the order a walk first reaches them (`FieldDef::reach_type_parameters`, which Swift's tuple
  structs read too), and its serializer is a class over one serializer per parameter, bound to
  `Any`: `tuple_wrapper_typename` writes the reference with the parameters and
  `tuple_wrapper_serializer` hands the holder's serializers of them. A wrapper that reaches none
  is an `object`, written as it was. `Yoked` in `run_kotlin_lone_slots.rs` reads a tuple of a
  parameter filled at a text and at a model under kotlinc.
- **A brand with a parameter** runs its bounds behind `if (value is {Default})`, the Kotlin type
  of the parameter's declared default (`declared_default`). A default that is a brand written
  with arguments, which the JVM keeps none of, runs them behind
  `if (value is {Class}<*>) { val kotlinSchemaHeld = value.value; if (kotlinSchemaHeld is {Held}) ...`
  (`filling_statements`), where `{Held}` is the type the default gives the parameter the class
  holds bare (`Noted::bare`, which `note_brand` records). A `{Class}` built by hand with another
  argument that holds a `{Held}` is judged as well, the one difference from Rust, pinned by
  `run_kotlin_generic_bounds.rs`, which also runs both declarations in Dart and in Swift. Swift
  tells the filling by `value as? {Class}<{Held}>`, which keeps the arguments, and measures the
  value the class holds.
- **A brand whose declared default is a list** counts its items in `kotlinSchemaAtFilling(filling)`,
  which counts only when `filling` is the Kotlin type of the default (`Rules::filled`); its
  `validate()` counts none. A holder whose member is the brand written
  with one list argument calls it with the type it writes (`filling_told`), through the
  `Any?.kotlinSchemaAtFilling` fallback when the brand is declared below the holder, and the
  brand's serializer calls it with the default where the serializer handed for the parameter has
  the default's descriptor (`read::judged_counting`). `Carried(emptyList<String>()).validate()`
  called directly answers no message; holders, reads and Rust count it.
- **The tests.** `tests/kotlin_tests/validate.rs` pins the text in every build with `kotlin`, and
  holds each row to what Rust's `validate()` answers.
  `tests/service_schema_emitted_client_tests/run_kotlin_validate.rs` compiles the emitted types
  with `-Werror`, runs them, and holds each row to what Rust's `validate()` answers, or, for a
  slot and a variant's member, to the name written in the row. `src/features/kotlin/tests.rs`
  holds the guide's block to what the emitter writes for the documents' parcel.

#### The Kotlin client's read

The serializer of a Kotlin type throws for a payload whose value breaks a bound or a check.
`src/features/kotlin/read.rs` writes it. `docs/guide/kotlin.md`'s "The read in the Kotlin client" section is
the consumer's view; this is what a change has to keep.

- **A number is read as serde reads it.** The serializer `texts::number_serializer` declares for
  an `f32` reads one beyond its range, which kotlinx refuses, as an infinity of its sign, and the
  ones for an `f32` and an `f64` refuse a number beyond an `f64` with ``number out of range``. The
  one for an integer, and for a `DateTime<Tz>` under `as_number`, reads the element's text, which
  kotlinx keeps as written, and refuses one with a fraction or an exponent, or `-0`, ahead of the
  library's read (`texts::integral`), as serde refuses the float it reads it as: ``invalid type:
  floating point `100.0`, expected i64`` for `1e2`, where kotlinx reads `1e2` and `-0` as a
  `Long`. Its private `floating` (`texts::FLOATING`) spells the float as `serde_json` does: the
  shortest digits, plainly from `0.00001` to below `1e16` with `.0` where they hold no fraction,
  and `1e+16` and `1e-6` beyond. An
  integer map key, alone or under a brand, is read through `integer_key_serializer`
  (`texts::key_serializer`, and `texts::key_object`, which a declaration names on the key of a map
  it holds), and a float one through the serializer `number_serializer` declares for it, each as serde reads the text between the key's quotes (`kotlinSchemaKeyNumber`,
  `key_number_read`): the number, then the type's refusal of it, then the text after it. A text
  that opens with neither a digit nor `-` is refused with ``invalid value: expected key to be a
  number in quotes``, one that breaks the number past its first character, `01` or `-`, with
  ``invalid number``, a float beyond an `f64` with ``number out of range`` and one that goes on
  after the number, `1x`, with ``expected `"` ``. A float for an integer key, `1e3` or `-0`, is
  refused at the map, and an integer beyond the type under the number, its message opening with
  the number between quotes. An externally tagged enum and a `Result` written as neither a string
  nor an object of one key are refused with ``expected value``. These messages are
  `NOT_A_DOCUMENT`: the `ws_rpc` client and attachment answer a refusal of one of them with
  `undeserializable-payload` naming no field (`{service}WsRefused`), as the Rust dispatcher answers
  what serde classifies as text that is not the document, and read each frame through
  `{service}WsFrame`, which refuses one that holds a number beyond a `Double`, which kotlinx keeps
  as its text, so the frame is dropped, as the Rust transports drop it. `{service}WsHeld` is the
  judge of such a number, and the `mcp` server answers a message it refuses with `-32600`. The
  server names the field of a refusal from the JSON schema of the message, and where the schema
  admits the value, `1.0` or `-0` for an integer, from the path the read of the arguments' text
  refuses at (`{service}WsRefusedAt`). The attachment and the `mcp` server write what a handler
  answers through `{service}WsWritten` (`written_fn`), a `Json` that writes a `Float` or a
  `Double` that is not finite, each such value then written as `null`, as serde writes it; the
  client writes a message through the plain `Json`, which refuses one before it is sent.

- **A type has two serializers.** `{Type}Unjudged` reads and writes the type
  and judges nothing. `{Type}Serializer` (`judged`) is the type's own, named by
  `@Serializable(with = ...)`: it reads through the first and throws `{Name}Refusal` over
  `validationIssues()` (`read::refused`), `validate()` on a brand. It is also a `() -> KSerializer<{Type}>`, and called it answers the first, which a
  holder that cannot name it reads by (`read_or_judged`, below). A type with parameters writes
  both as classes over one serializer per parameter. A model's draft has a third,
  `{Type}DraftUnjudged`, the one the draft is annotated with.
- **A brand is sealed.** Its value class has a private constructor, so `LabelText("")` does not
  compile outside it, and its companion's `of` (`brand_factory`) builds the value and throws what
  `{Type}Serializer` throws for one that breaks a rule. `{Type}Unjudged` of a brand is `private`
  at the top level (`read::made_private`), which Kotlin reads as private to the file, and every
  holder is in the file the emitted types are joined into; the plugin's generated serializer
  builds through the constructor from inside the class. A brand that keys a map builds its key
  in `KeyRead`, nested in the brand, and `{Brand}KeySerializer` delegates to it. A tuple struct
  that also emits a value class keeps its public constructor.
- **The plugin's serializer is kept where the plugin takes the annotation.** A class, a unit
  struct's `object` and a brand's value class carry `@KeepGeneratedSerializer` (`kept`,
  `kept_inline`), and their `{Type}Unjudged` delegates to `generatedSerializer()` (`generated`).
  A class under its own tag wraps it in a `KSerializer` of its own instead
  (`read::transforming`, over `read::transformed`), whose `transformSerialize` (`read::tag_first`) moves the tag the plugin
  writes after the members ahead of them, as serde writes it; `kept_unjudged` joins it to the
  correction of a type that names a function. The serializer the emitter writes for a struct with
  a flattened member, a tuple struct and an enum is the unjudged one, under `written_head`.
- **A struct under its own tag reads its name under the tag alone**, as TypeScript and Zod read
  it (`kind: z.literal("Flag")`), where serde reads past the tag whatever it holds, and where it
  is absent. `own_tag_held` in `src/features/kotlin.rs` writes the one check, inline: ``missing
  field `{key}` `` for an object without the key, and `expected tag "{name}", found {value}` for
  another value under it, each a `SerializationException`. `kept_unjudged` writes it into
  `transformDeserialize`, after the correction of the payload where it has one, over the object
  the plugin then reads, and `flatten_merging_serializer` right after `obj`, the corrected object
  every member is read from. A holder that flattens such a struct hands it the tag, so the
  holder refuses the same payloads. The write is serde's either way: the struct's name, ahead of
  its members. `tests/kotlin_tests/flattened_models.rs` holds `FLAG_TAGS`, `PENNANT_TAGS` and
  `DRESSING_TAGS`, `tests/kotlin_tests/tests.rs` pins serde's read of each and the Zod literal,
  and `run_kotlin_flattened.rs` reads them under kotlinc, the first row as serde writes it back
  and every other refused.
- **A name serde writes is written between the quotes of a Kotlin string by `kotlin_quoted`**,
  over `kotlin_template_text`, which escapes a `$`, a `"` and a `\`: a member's wire name and
  aliases, a struct's own tag key and name, a variant's name, the tag and content keys, a plain
  enum's value, the key sets `kotlin_set_of` writes and a flattened enum's names. The service
  clients write each header name, part name and message name through it, as Dart writes them
  through `quoted` and Swift through `swift_quoted`. A name with none of those characters is
  written as before. `tests/kotlin_tests/quoted.rs` pins the text over
  `tests/dart_tests/quoted_models.rs`, `run_kotlin_quoted.rs` reads and writes back each payload
  against serde, and `run_quoted_service.rs` calls each mobile client of a service whose names hold
  them.
- **A tuple struct that declares one slot is the value of that slot**, as serde writes it whatever
  the slot's attributes say: `tuple_struct_kotlin_tokens` writes its `{Type}Unjudged` over the
  slot's value, the data class keeping `slot0`, and one of no slot or several over the array of
  the slots serde writes (`tuple_array`). `lone_slot_rows.rs`, in
  `tests/service_schema_emitted_client_tests/`, holds the table of such a struct in each position,
  which `run_kotlin_lone_slots.rs`, `run_dart_lone_slots.rs`, `run_swift_lone_slots.rs` and, for
  Zod, `run_node_lone_slots.rs` read and write back against serde.
- **Every refusal a serializer the emitter writes makes as it reads is a `SerializationException`**,
  checked inline in the read, with no declaration shared at file scope. Six writers in
  `src/features/kotlin.rs` word it: `read_as` and `payload_read_as` read a payload as an object, an
  array or a tag's string (`JsonKind`) and refuse any other kind with `expected {kind}, found
  {payload}`, `present` refuses a key the object does not hold with serde's ``missing field
  `{key}` ``, `tuple_array` refuses the array of a tuple of another length, a longer one among
  them, as serde and Zod refuse it, with `invalid length {n}, expected {m}`, `own_tag_held`
  refuses a struct's own tag of another value, or none (above), and `unknown_key_refused` refuses a
  key no member reads (below).
  `flatten_merging_serializer`, `own_field_plan`, `flatten_map_field_plan`,
  `tuple_wrapper_typename` and `tuple_struct_kotlin_tokens` call them, and so do
  `dispatched_tagged_enum_kotlin_source` and `dispatched_tagged_variant` for the tag and the
  content. An externally tagged object of no entry or of several is `expected an object of one
  key, found {payload}`, a tag no variant has `unknown tag {tag}` under every tagging, and a
  payload no variant of an untagged enum reads `No variant of {Enum} matched`. The `.jsonObject` of
  a write is the write's. `run_kotlin_refusals.rs` reads each refusal under the toolchain, beside
  serde's refusal of the same payload. The refusal of a text of another form is worded in
  `src/features/kotlin/texts.rs`, and that of a fixed array of another length in
  `src/features/kotlin/arrays.rs` (below).
- **The serializer `flatten_merging_serializer` writes refuses a key no member reads**, as the
  plugin's refuses it under the default `Json` and as TypeScript, Zod and serde refuse it: after the members are read, `unknown_key_refused` throws `Encountered an unknown
  key '{key}'` for the first key of the object no member read, under a `Json` whose
  `configuration.ignoreUnknownKeys` is `false`, so a caller's `Json { ignoreUnknownKeys = true }`
  reads past it, as it reads past it in a class the plugin reads. A flattened struct whose keys
  `read_keys` knows is read under the caller's `Json`, from the object kept to those keys
  (`flatten_struct_field_plan`), and a flattened externally tagged enum from its one entry
  (`flatten_enum_field_plan`), so a model either holds, at any depth, refuses a key no member of it
  reads, as it does held under a key. A flattened member that reads every key its holder leaves
  and refuses one it does not declare (`refuses_the_keys_left`, the macro's classifier: a strict
  struct that flattens one, a strict enum under a tag alone, a strict untagged enum) is handed the
  object without the holder's own keys and those taken ahead of it, as serde hands it, and read
  under the caller's `Json`, so it refuses a key no member reads. Every other flattened member is
  read with `lenient`, which `FlattenedMember::lenient` declares only where one is, and every
  model below it reads past such a key: the guide states the limit. A `nonstrict` type refuses nothing: the class the plugin
  reads is annotated `@JsonIgnoreUnknownKeys` (`read::ignoring_unknown_keys`, and
  `opted_in_ignoring_unknown_keys` for a variant's class) and `unknown_key_refused` writes a no-op
  for it, as it is read by `is_nonstrict`. `flatten_plan`
  answers what the members read in `FlattenPlan::read`, the terms subtracted from the object: the
  wire name of each own member (an alias is already read as it), the entry a flattened externally
  tagged enum took, and every key `KOTLIN_READ_KEYS` notes for a flattened struct the emitter
  wrote (`read_keys`): the name and each alias of every member, one serde never reads among them,
  and its own tag, so a holder reads the tag serde writes for it. `flatten_merging_serializer`
  adds the struct's own tag. `FlattenPlan::read` is `None`, and no key is refused, beside a
  flattened map, a member `preprocess::takes_no_key` answers for and a type `KOTLIN_READ_KEYS`
  does not note: a struct with a flattened member of its own or that names a function on itself,
  an enum `flattened_variant_names` answers no names for, and a generic type the emitter has not
  written. A type declared below the holder or in another crate is subtracted through a placeholder
  (`unmet_keys`, `member_keys::of`), which `kotlin_definition()` replaces with the keys the type
  publishes in `__TIXSCHEMA_KEYS`. Zod refuses a key none of those reads, and the guide states the
  limit. A payload serde writes
  holds no such key. The serializer of an enum under a tag key refuses a key beside its tag and its
  content key, under a tag and a content key, and beside the tag of a unit variant under a tag
  alone (`unit_variant_read`), through `unknown_key_refused`, where Zod's strict object of each arm
  refuses it; a variant of members under a tag alone is read by its class, which refuses it.
  `src/features/kotlin/tests.rs` pins the text, and `run_kotlin_unknown_keys.rs`
  reads each payload under kotlinc with both `Json`s, beside serde's read and what Zod answers
  under node; the rows of `run_kotlin_flattened.rs` that hold a key serde reads past are pinned to
  the Kotlin read, the Zod read.
- **A `char` and a chrono or jiff date, time and date and time are read in their one form, and
  written in the form serde writes**, by `src/features/kotlin/texts.rs`. Kotlin holds each as a `String`,
  and `TextForm` (`src/features/text_forms.rs`, section 14) names its form. `texts::serializer`
  declares, once per item and form, `object KotlinText{N}{Crate} : KSerializer<String>` into the queue
  the tuple wrappers are written from (`KOTLIN_TEXTS`, cleared with them), which throws
  `SerializationException` for any other text: `expected a character, found "ab"` for a text of
  other than one code point, as serde refuses it, and `expected a date, found "x"` for a text
  Zod's `z.iso.date()`, `z.iso.time()` or `z.iso.datetime({ local: true })` refuses, written with
  the regexes of Zod 4.6.5. Where serde and Zod part on a date, the read follows Zod: serde reads
  more forms than Zod, years outside 0000 to 9999 and leap seconds among them, and refuses a date
  and time under `Z` or with no seconds, which Zod reads. The write drops that `Z`
  (`TextForm::unzoned`), writes the `T` jiff writes where jiff reads a space
  (`TextForm::spaced`), writes the seconds (`TextForm::unsecond`), drops the trailing zeros of a
  jiff fraction (`TextForm::trimmed`), and throws in the words of
  the read for a text that is then not of `TextForm::sent`. A `DateTime<Tz>` held as its text is
  `TextForm::Zoned`, or `TextForm::Offset` where its zone is not `Utc` (`FieldDef::keeps_offset`,
  read from the zone the type names): read as any text, as Zod reads any text a JavaScript
  `Date` reads, and written through `java.time.OffsetDateTime.parse` as chrono writes it, in UTC
  for `Zoned` and in the offset it was handed for `Offset`, with whole seconds, a fraction of
  three, six or nine digits only where there is one, and `Z` for no offset; `expected a date and
  time with its zone, found "x"` for a text that does not parse. A jiff `Timestamp` is
  `TextForm::Zoned` too, written in UTC with the fraction in its fewest digits, as jiff writes it,
  and a jiff `ZonedDateTime` is `TextForm::Named`, read and written as the one text jiff writes,
  its zone named.
  - Where the plugin reads, the declaration names the serializer. `read::plugin_read` writes
    `@Serializable(with = KotlinText{N}{Crate}::class)` at each place `texts::declared` finds a form, the
    value itself, inside a list, a nullable, a map's key and value, a type argument, a range's
    bound and a `Result`'s arm, through the `Annotated` of `annotated_base`, and
    `read::with_text_forms` writes it on a brand's value and on the type an alias names. The
    property keeps its type.
  - Where the emitter writes the read, `kotlin_serializer_expr` composes the serializer wherever
    `texts::reaches` finds a form, as it composes one for a type parameter: the reified
    `serializer<T>()` reads no annotation. The key of a flattened map of a form is read through it
    (`flatten_plan`). An alias written above with no type parameter is read as the type it names
    (`texts::note_alias`, `texts::named_by`). A type argument is handed to the serializer of a
    model the emitter wrote above (`validate::reads_unjudged`); an alias with type parameters and
    a type declared below keep `serializer<T>()`, which reads any text, and the guide states the
    limit.
  - The service clients and the WebSocket dispatcher read a message, a reply and a header the same
    way: `kotlin_read_serializer` composes its serializer, `read_serializer` in
    `src/features/service_schema/kotlin_http_client.rs` hands it the message's type, and each
    emitter writes what `kotlin_declarations` drains of the queue at the end of its source. A
    header the HTTP client reads is read from its text as a JSON string through it
    (`kotlin_header_out_decode`). `run_kotlin_service_forms.rs` reads a reply of a date and a
    header of a `char` under kotlinc.
  - `tests/kotlin_tests/text_forms_models.rs` holds `TEXT_FORMS`, what serde, Zod and the Kotlin,
    Dart and Swift reads answer of each payload of a `char` and of each chrono type in each place;
    `tests/wire_forms_tests/models.rs` holds `WIRE_FORMS`, which has the jiff rows.
    `tests/kotlin_tests/text_forms.rs` pins the text, `run_kotlin_text_forms.rs` reads each payload
    under kotlinc, `tests/generic_types_tests/declarations.rs` holds Zod to the table under `node`,
    and `src/features/kotlin/tests/texts.rs` pins each shape and each limit.
- **A number and a `bool` are read from an unquoted JSON value alone**, as serde, Zod and the other
  clients read them: `kotlinx.serialization` 1.11.0 reads `"7"` for a `Long`, `Int`, `Short`,
  `Byte`, `Double`, `Float`, `UByte`, `UShort` and `UInt`, and `"true"` for a `Boolean`.
  `texts::Primitive` names each (`Primitive::of`, with `Millis` for a `DateTime<Tz>` under
  `as_number`), and `texts::number_serializer` declares `object KotlinNumber{N}{Crate} :
  KSerializer<T>` once per item and primitive into the queue the tuple wrappers are written from
  (`KOTLIN_NUMBERS`, cleared with it; the counter is not, so two types of one file share no name).
  `{Crate}` is the compiled crate's name in `PascalCase` (`utils::crate_tag`, read from
  `CARGO_CRATE_NAME`), which every numbered helper of the Kotlin and Dart emitters carries after
  its number, so the definitions of two crates compile in one package.
  It reads the element through `decodeJsonElement()` and throws `SerializationException("invalid
  type: string \"7\", expected i64")` for a string primitive, in the words serde uses with the
  Rust type of the member (`a boolean` for a `bool`, `a unix timestamp in milliseconds` under
  `as_number` and chrono, `an integer number of milliseconds from the Unix epoch` under jiff), and
  hands anything else to the library's serializer. The places are the text
  forms': `texts::found` walks them (`Annotated::numbers` names the serializer where the plugin
  reads, `kotlin_serializer_expr` composes it where the emitter writes the read), and a map's key
  is the one place it is skipped (`texts::found`'s `key` flag, `key_serializer_expr`), since JSON
  writes a number key between quotes. A `usize` is a `ULong`, read through `Primitive::Usize` as
  a `u32` is read as a `UInt`, its bound and its `literal` compared with a `uL` literal
  (`Number::UnsignedLong` in `validate.rs`); plain digits outside the width of any integer are
  refused in serde's words by `texts::integral`, ahead of the library's read: `invalid value:
  integer `-1`, expected usize` within the range of a `u64` and an `i64` together, `invalid type:
  floating point `1.8446744073709552e+19`, expected usize` beyond it, where serde reads the digits
  as a float. A `u64` is refused before it is read.
  `tests/service_schema_emitted_client_tests/run_kotlin_refusals.rs` reads a quoted value in every
  place beside serde's refusal, and `run_kotlin_wide_integers.rs` pins the quoted `i64` refused, and
  `run_kotlin_narrow_integers.rs` holds every width below 64 bits to serde's sentence for a value
  just outside it.
- **A fixed array is read from an array of its length alone**, at each level, by
  `src/features/kotlin/arrays.rs`. `arrays::serializer` declares, once per item and length, `class
  KotlinArray{N}<Item>(item: KSerializer<Item>) : KSerializer<List<Item>>` into the queue the tuple
  wrappers are written from (`KOTLIN_ARRAYS`), which reads through `ListSerializer(item)` and throws
  `SerializationException("invalid length n, expected N")`, the words of `tuple_array`. Where the
  plugin reads, `annotated_base` writes `@Serializable(with = KotlinArray{N}::class)` on each level
  of one length, and the plugin hands the class the serializer of the items, a type parameter's
  among them. Where the emitter writes the read, `listed_serializer` composes `KotlinArray{N}(...)`
  for each such level, wherever `arrays::reaches` finds one, through the walk `texts::found` makes,
  so a type argument of a type declared below and of an alias with parameters reads any length,
  as a text does there. `FieldDef::fixed_length_at` is compiled under `kotlin`. `validate()` is
  unchanged. `tests/kotlin_tests/fixed_arrays_models.rs` holds `FIXED`, a fixed array in each
  place and serde's read of each payload, `tests/kotlin_tests/read.rs` pins the text, and
  `run_kotlin_refusals.rs` reads each payload under kotlinc through both serializers, and the
  `Clenching`, `Clasping` and `Grasping` of the Dart run.
- **A member serde never writes is read and has no `put`**, in a struct and in an enum's variant.
  `KotlinField::never_written` is `has_serde_skip_serializing`: `skip_serializing`, never
  `skip_serializing_if`. The plugin writes every property, so `struct_kotlin_tokens` hands a
  struct with such a member to `flatten_merging_serializer`, as it hands one with a flattened
  member, `written_by_hand` answers for a variant with one as for a variant with a flattened
  member (below), and `own_field_plan` answers no `serialize` statement for the member. A struct
  or a variant with neither keeps the plugin's serializer and its text. A flattened member has no
  `put` either: `flattened_merge` answers no statement for it, and `flatten_plan` pushes none for
  a flattened map. `collect_kotlin_fields` pushes the nullable level of a member whose key serde
  leaves out on no flattened one, which has no key: one that is no `Option` is read as any
  flattened member is, as serde reads it whatever its `default` says. A member under
  `skip_serializing_if` is written wherever it holds a value: no client calls the Rust function,
  and the guide states the limit.
  `tests/service_schema_emitted_client_tests/unwritten_models.rs` holds the models, a struct, a
  flattened struct and a flattened map, and an enum under each tagging that writes a variant's
  named members, and serde's writes, and `run_kotlin_unwritten.rs`, `run_dart_unwritten.rs` and
  `run_swift_unwritten.rs` read and write each back under the toolchain, against serde.
- **Every flattened member is read at its place, in the order declared**, as serde reads it
  (`flatten_plan`): from `JsonObject(obj - setOf(...) - {member}Keys ...)`, the object without the
  keys the holder's own members take and those each member flattened ahead of it took, and from
  `obj` where nothing was taken. A struct, and an enum under a tag key, the emitter wrote that
  hands its object to no function (`reads_the_whole`: `KOTLIN_TAKEN_KEYS` or
  `KOTLIN_TAG_KEYS` records it, and `preprocess::takes_no_key` does not answer for it) is read
  from `obj`, the whole object, as TypeScript and Zod read it, so a key a member of its holder's
  own, a struct flattened ahead of it or the tag of the variant that flattens it reads too is
  read by both, where serde refuses the payload. A variant under a tag alone that is written by
  hand hands its class `obj`, the tag in it (`dispatched_tagged_variant`), and its serializer
  counts the tag among the keys its holder's own members take (`BesideTag`), so the unknown-key
  check passes it. `tests/swift_tests/shared_key_models.rs` holds `SHARED_KEYS`, and
  `run_kotlin_flattened.rs` reads each as Zod reads it. An optional one looks for its keys in the
  object it is read from (`flatten_struct_field_plan`): `null` where none is there, and read where
  one is, so a key that does not read refuses the payload, as TypeScript and Zod refuse it, where
  serde reads `None`.
  An optional struct `KOTLIN_TAKEN_KEYS` records with no key, one with a flattened member of its
  own, has none to be looked for by (`recorded_keys`): where the member names no function it is
  read inside `runCatching { ... }.getOrNull()`, held wherever its read succeeds and `null`
  wherever it throws, as serde's untagged read of an `Option` reads `None`, and it still takes no
  key. A member that names a function is read as the Zod schema of its holder reads it: its
  functions are called first, into `{member}Corrected`, the type is read from what they answer
  inside `runCatching`, and `getOrElse` answers `null` where the object handed holds none of its
  keys (`.keys.any({member}Keys::contains)`), or no key at all where `{member}Keys` is empty, and
  throws the read's error where it holds one. Zod's union tries the type over the function's
  answer first, and its branch without the type takes an object of no key beyond its holder's
  own, so serde's refusal of `{"note":"n"}` and its `None` for a function that answers `null` are
  not followed. Under a `nonstrict` holder the read is `if ({member}Corrected is JsonNull) null
  else lenient.decodeFromJsonElement(...)`, `null` exactly where the function answers `JsonNull`,
  as serde and the holder's Zod schema read it, the answer read whole under `input.json`, as is
  that of a member that names a function with no `Option` (`answer_read`), so its type refuses a
  key it does not declare, as serde refuses it, and the read of a member whose keys are there is
  `runCatching { ... }.getOrNull()` (`read_or_judged` for a serializer that judges), so a read
  that throws is `null`. `tests/kotlin_tests/corrected_options_models.rs` holds `Reeved`, `Wormed`
  and `Moused`, and the second holders of their members, `Parcelled`, `Served` and `Marled`, each
  `nonstrict`, with what serde,
  TypeScript and Zod read of each payload, which `tests/generic_types_tests/declarations.rs`
  measures, and `run_kotlin_flattened.rs` holds the Kotlin read to Zod's. An optional enum under a tag key the emitter wrote, whose member names no
  function, is looked for by the tag, then the content key, which `enum_kotlin_tokens` records in
  `KOTLIN_TAG_KEYS` (`tag_keys`, `recorded_tag_keys`): `if ({rest}.keys.any { it in setOf("kind",
  "body") }) ... else null`, so a tag or a content that does not read refuses the payload with
  what the enum's read throws, as TypeScript and Zod refuse it, where serde reads `None`, and a
  variant's member with no tag reads `null`, as serde reads it. `{member}Keys` stays the
  `elementNames` of its descriptor, which names none, so the members flattened after it are
  handed what they were. An untagged enum and one that names a function on itself record no key.
  A type neither registry records keys for, a struct or an enum the emitter has not written, an
  untagged enum, an enum that names a function on itself, an alias and a type parameter, is looked
  for by the `descriptor.elementNames` of its serializer where they name an element, and read
  inside `runCatching` where they name none, the check made at run time: `if
  ({member}Keys.isEmpty()) runCatching { ... }.getOrNull() else if (...)`. So a serializer written
  by hand is tried, where TypeScript and Zod refuse a key of the type that does not read, and the
  plugin's is looked for by its keys. A type parameter is looked for, where those elements are
  none, by the keys `filled_standing` writes as `{member}Standing`: a map by Kotlin name of the
  keys `KOTLIN_TAKEN_KEYS` and `KOTLIN_TAG_KEYS` hold for each type the emitter wrote above, read
  at the `descriptor.serialName` of the parameter's serializer, which one written by hand declares
  as the type's name. `Impress` and `Waxwork` in `object_id_models.rs` hold it. Where the type
  is read by a serializer that judges, one
  declared below its holder among them, the tried read is `read_or_judged`: where the judged read
  throws, the payload is read again by what the serializer answers called, `(serializer as?
  Function0<*>)?.invoke() as? DeserializationStrategy<*>`, its unjudged one, or by itself where it
  answers none, and the judged read's refusal is thrown where that read succeeds: a value that
  reads and breaks a rule is refused with the rule's message, as serde, TypeScript and Zod refuse
  it, and one that does not read is `null`. A type of the consumer's own is tried as before.
  `GROMMETING` in `tests/kotlin_tests/unrecorded_options_models.rs` holds `Grommeting` over
  `Gromet`, declared below it with a rule and a flattened member of its own, with serde's answer of
  each payload, and `run_kotlin_flattened.rs` holds the Kotlin read and Zod's to it.
  `tests/kotlin_tests/unrecorded_options_models.rs` holds `Fiddling` over `Crowned` declared below
  it and a holder of an enum under each tagging but serde's own, with serde's write-back of each
  payload and whether TypeScript and Zod take it, which `tests/generic_types_tests/declarations.rs`
  measures under `tsc --strict` and `node`, and `Clapping` over `Clapped`, which names a function
  on itself, with serde's write-back; `tests/kotlin_tests/tests.rs` pins the Kotlin text and
  `run_kotlin_flattened.rs` runs it against serde, beside `Ratline`, which keeps the key test.
  `run_kotlin_flattened.rs` also reads `Lowering`, `Squaring`, `Heeling` and `Pitching` of
  `tests/swift_tests/flattened_options_models.rs` against serde, each row TypeScript and Zod
  refuse held to what the Kotlin read throws. A struct takes the keys `flattened_struct_keys`
  answers, unless `preprocess::takes_no_key` answers for it: a member that names a function, and a
  type `HANDED` does not note as handing its object to none, so a type the emitter has not written
  takes none.
  `struct_kotlin_tokens` records in `KOTLIN_TAKEN_KEYS`, for every struct it writes, the keys
  `keys_taken_when_flattened` in `src/features/serde.rs` answers: the name and each alias of every
  member serde reads, one serde never writes among them, and neither the struct's own tag nor a
  member under `skip_deserializing`; none for a struct with a flattened member of its own, which
  serde reads as a map. The descriptor of a serializer the emitter writes declares no element,
  and the plugin's names the tag and a member serde never reads, and no alias. A struct that
  names a function on itself takes none, and is recorded with the keys its read reads, which an
  optional holder looks for. An enum under a tag and a content key takes both, as serde reads it
  as a struct of the two: `enum_kotlin_tokens` records them in `KOTLIN_TAKEN_TAG_KEYS` from
  `tag_and_content_when_flattened` (`taken_tag_keys`), none for an enum that names a function on
  itself, and a member flattened after it, and the unknown-key check, count them taken. A map is
  the one member of its object (section 4).
- **A flattened map's key is written and read through the key's own serializer**
  (`flatten_map_field_plan`), where the key's Kotlin type (`kotlin_typename`) is no `String`: it
  is written as `output.json.encodeToJsonElement(<key>, k).jsonPrimitive.content` and read over
  `entries.associate` through `input.json.decodeFromString(<key>, JsonPrimitive(k).toString())`, the
  serializer `kotlin_serializer_expr` answers, so a key that serializer refuses refuses the entry
  and reads an optional map as `null`. A plain enum's key is the name serde writes, its `rename`
  and the enum's `rename_all` among them. A `String` key, a `char` and a date among them, is
  written and read as it was. A map keyed by a number or a `bool` is refused flattened (section
  4). `tests/kotlin_tests/flattened_models.rs` holds `Cathead`, `Hawsepipe` and `Snubbing` and
  serde's reads of `CHOCKED` and `SNUBBED`, and `run_kotlin_flattened.rs` holds the Kotlin read
  of each to serde's.
- **A value of the wrong kind is a `SerializationException` that names the member**
  (`read::decoded`, `read::DECODED`): `kotlinx.serialization` 1.11.0 throws
  `IndexOutOfBoundsException` for a text read from a list or an object. Each serializer the
  emitter writes that reads an element itself holds two private functions,
  `kotlinSchemaKinded` and `kotlinSchemaDecoded`, written ahead of its `deserialize` only where
  a read names them. They ask the serializer's descriptor for its kind, looking through an
  inline one to its element, and throw where a primitive kind meets an array or an object, a list
  an element that is no array, or a map one that is no object, naming the member's key or the
  slot's position: `'label': STRING cannot be read from an array`. A class kind is not asked:
  the serializers the emitter writes for a tuple or a plain enum declare a class and read an
  array or a text. Reads of an object the emitter builds itself, and those of a lenient
  `Json`, are handed on as they were. A member that names a `preprocess` is read by a
  serializer of its own (`read::corrected_member`) that asks `kotlinSchemaKinded` of what the
  function answered. `run_kotlin_wrong_kinds.rs` holds the payloads and what each read throws.
- **A refusal states its path from the root of the payload** (`read::PATHED`, `read::read_at`).
  kotlinx states a path only in a `JsonDecodingException` it builds, so each serializer the
  emitter writes that takes a value off the decoder and reads it again, or throws itself, wraps
  that read in `kotlinSchemaAt(decoder)`, which rebases a refusal onto the path a second
  `decodeJsonElement()` on the decoder throws with: the path the value was read at. A part is
  read from its text (`kotlinSchemaDecoded`, `kotlinSchemaInner`, the flattened members'
  `decodeFromString`), so kotlinx states the part's own path, and `kotlinSchemaUnder(step)` puts
  the part's step ahead of it (`read::keyed_step`, `read::slot_step`, `variant_step`). A read
  that hands the decoder on, `listed.deserialize(decoder)` or a judged serializer's read through
  its unjudged one, is not wrapped: kotlinx states that path already. A number serializer reads
  through the tree decoder, which names the primitive it reads `primitive`, and drops that
  step. The serializer of a `Result` (`result_read`) takes the object off the decoder and reads
  each arm from its text under the arm's step. A brand that keys a map (`texts::keys_a_map`, noted
  in `KOTLIN_MAPPED` and read back by `texts::mapped_by`) declares `class
  {Brand}MapSerializer<KotlinSchemaValue>(keySerializer, valueSerializer)` (`map_object`), which
  takes the object off the decoder and reads each key from its text at the map's path, as serde
  names a key that does not read, and each value from its text under the key's step: kotlinx records a map entry's step as the decoded key and prints it with
  `toString()`, which is `Pitch(value=3)` for a value class. `annotated_base` names it on a map the
  plugin reads, the key keeping the serializer it names, and `map_serializer` composes it where
  the emitter writes the read. `{Type}KeySerializer`, which a brand over a number or a `bool`
  declares, refuses a key its brand's `validate()` refuses with the brand's refusal, each message
  under the path `kotlinSchemaPlace` (`read::PLACE`) reads off the decoder, as `kotlinSchemaAt`
  does, and the key's text, so the field names the key below its map. Any other brand, one over a
  text or a date, has none: `map_object`, told so by `value_class_tokens`, reads its key through
  `{Brand}Unjudged` and throws the brand's refusal over what the key's `validate()` answers, in the
  same form, `'tones.mute': mute is silent`, so each key is judged once. A brand over such a brand,
  one whose value `texts::mapped_by` answers, reads its value through the inner brand's own
  serializer, which throws the inner brand's refusal: `map_object` (`KeyRead::OverABrand`) catches
  it around the key's read and throws it again with each issue under the key's place, so the inner
  brand's check answers `'outer.mute': mute is silent` as the outer brand's own answers
  `'outer.soft': soft is quiet`. A refusal's cause, `IllegalArgumentException("validate()")`, tells
  `kotlinSchemaRebased` to hand it on as it is. `run_kotlin_brand_key_paths.rs` holds a value refused
  under a key over a text, a number and a date, a key each brand's check refuses, and a key of a
  brand over the brand over a text refused by either brand's check, to the field serde names. A
  flattened member is read
  through `kotlinSchemaFlattened` (`read::FLATTENED`), which states the root as the refusal's path
  and drops the place it states, keeping the key it names as unknown or missing, so the holder's
  `kotlinSchemaAt` rebases it onto the holder, as serde places it. The `ws_rpc` attachment and client read the field of the
  problem the fault lists off the path (`kotlin_ws_client::refused_at_fn`), and list each issue of
  a refusal of a type the service reads apart (`WsRefusal` names the class of each type an
  operation's signature names, `kotlin_read_refusals` finding them through `kotlin_refusals_of`, and `WsRefusedIssues` cuts each issue at its field, both
  written by `kotlin_ws_client::refused_fn`); `run_carillon.rs` holds each shape to the field
  the Rust dispatcher names.
- **An optional flattened map is `null` where serde reads `None`** (`flatten_map_field_plan`):
  written through `value.{member}?.forEach`, so `null` writes no entry, and read inside
  `runCatching { ... }.getOrNull()`, so an entry that throws as the map's value reads the map as
  `null`, as serde's untagged read of an `Option` reads `None`. The decode of an entry throws
  `SerializationException`, so the read catches whatever is thrown, as the untagged enum's
  `recoverCatching` chain does. A map that is not optional is read as it was.
  `tests/kotlin_tests/flattened_models.rs` holds `ProbeLocker` and serde's reads of `LOCKER`, and
  `run_kotlin_flattened.rs` holds the Kotlin read of each to serde's.
- **A flattened externally tagged enum takes one entry** (`flatten_enum_field_plan`): the first of
  that object, in its order, under a name in the `setOf(...)` written from
  `variant_names_when_flattened` in `src/features/serde.rs`, which Dart reads too. The holder hands
  the enum the object of that one entry, throws `SerializationException` where there is none and
  reads `null` for an optional enum, and every member after it is read from the object without
  `{member}Entry.key`. Entries under two variants' names, or under a variant's name and its alias,
  throw `SerializationException("more than one variant of enum {Enum} found in flattened data: " +
  ...)`, naming each variant once, in the order the enum declares them, as TypeScript and Zod refuse
  the payload, where serde reads the first: `KOTLIN_VARIANT_NAMES` holds the names one list per
  variant. `enum_kotlin_tokens` records the names in `KOTLIN_VARIANT_NAMES`, and
  `flattened_variant_names` reads them: an enum under a tag key, an untagged one, one that names a
  function on itself or on its member, and one the emitter has not written are read as a struct is,
  and take no key, a limit the guide states for one the emitter has not written. The names hold
  each `alias`, and the enum's own read takes a variant under each of them, so an entry under one is
  taken and read as that variant (`UNDER_AN_ALIAS`).
- **A flattened enum's unit variant is written as its name over `null`** (`flattened_merge`), as
  serde writes it, where the enum writes a bare name. `enum_kotlin_tokens` records in
  `KOTLIN_BARE_NAMED` each externally tagged enum with a unit variant, whatever function it
  names, and `writes_a_bare_name` reads it: the holder merges what such an enum writes through
  `when (val written = ...)`, a `JsonPrimitive` as `put(written.content, JsonNull)` and an object
  entry by entry, optional and under a function too. Every other flattened member merges its
  object as it did, so an enum the emitter has not written throws on a unit variant: the guide
  states the limit. `alias_kotlin_tokens` records an alias of such an enum as well, and
  `value_class_tokens` and `tuple_struct_kotlin_tokens` a brand and a struct of one slot over one
  (`note_bare_named`), so each is written the same way, flattened and beside a tag.
  `run_kotlin_flattened.rs` writes each variant of `Tacking` against serde.
- **An externally tagged enum reads a unit variant's entry over `null` alone**, as serde reads
  the enum alone (`unit_variant_read`): the arm reads `if (data is JsonNull)` and throws
  `SerializationException("{Enum}: " + tag + " takes no value")` otherwise, the wording of the
  Dart read; a bare name reads `data` as `JsonNull`. `flatten_enum_field_plan` hands the enum its
  entry outside `runCatching`, so an optional enum whose unit variant's entry holds any other value
  refuses the payload, as TypeScript, Zod, Dart and Swift refuse it, where serde reads `None`.
  `run_kotlin_flattened.rs` reads `Thimble` and `Easing` of
  `tests/swift_tests/flattened_options_models.rs` against serde.
- **An enum under a tag and a content key reads a unit variant from an object with no content
  key**, as Zod's strict object of the tag alone reads it (`unit_variant_read`): the arm reads
  `if (data == null)` and throws the same `SerializationException` otherwise, a content of `null`
  among them, which serde reads. serde writes the variant as its tag alone.
  `run_kotlin_refusals.rs` reads `Becalming` under the toolchain, with serde's answer and the Zod
  schema's text pinned beside each payload.
- **An enum under a tag alone is written by hand as well.** The plugin refuses
  `@KeepGeneratedSerializer` on a sealed interface, so `dispatched_tagged_enum_kotlin_source`
  writes all three taggings, `Tagging::Unwrapped` being the tag alone there: the tag is taken off
  the object and the rest is read as the variant's own subclass. A lone slot is read from the rest
  as the value it holds, through the serializer the other taggings read it with
  (`read::declared_serializer`), and its members are written after the tag, as serde writes them
  (`merged_beside`, which writes an externally tagged enum's unit variant as an entry of its name
  over `null`). The subclass keeps its `value` property and carries its tag in `@SerialName`, and
  a tag no variant has throws `SerializationException`. `run_kotlin_tagged_slots.rs` reads and
  writes back a slot of each shape serde writes beside the tag, against serde and Zod, with
  `run_dart_tagged_slots.rs` and `run_swift_tagged_slots.rs` beside it.
- **A variant with a flattened member is written by hand too**, under every tagging, as serde
  reads and writes the member at the variant's own level, and so is a variant with a member serde
  never writes. `written_by_hand` asks it of the variant's payload, `variant_subclass` names
  `{Subclass}Unjudged` in the class's `@Serializable(with = ...)` and declares the members as the
  emitter's serializer reads them,
  and `variant_serializer` writes that serializer through `flatten_merging_serializer`, with no
  tag and no function of the type's. The enum hands it the variant's object as it is
  (`members_renamed` and `variant_keyed` answer nothing for it): the serializer reads each alias
  and calls each member's function itself. The enum judges the variant, so the subclass has no
  judged serializer. A variant with neither keeps the plugin's serializer and its text.
  `tests/kotlin_tests/flattened_models.rs` holds the models and serde's reads, and
  `run_kotlin_flattened.rs` reads and writes each under kotlinc, against serde.
- **A model is read unjudged exactly where `validate()` asks it, and nowhere else.** A model read
  unjudged where no `validate()` reaches it is a broken value handed back. `validate::asks_the_held`
  is the condition `Rules::member` walks under, asked of a scratch `Rules`, and
  `holds_an_unjudged` follows the walk of `held_statements`. `plugin_read` writes the annotation
  where the plugin reads, on the property and on the type inside a list, a nullable and a map,
  and `member_serializer` composes the serializer where the emitter writes the read. What a brand
  holds, a type argument and a member with a bound of its own on a brand are read by the type's
  own serializer.
- **A holder asks each type it holds for its unjudged serializer, and never names one.**
  `unjudged_of` answers for every type but an alias written above (`validate::is_alias`): a
  private serializer, `KotlinHeld{N}`, declared once per item by `held_unjudged`, which an
  annotation can name as the class it needs. It reads through the held type's companion,
  `Type.kotlinSchemaUnjudged(serializer<Type>())`, and a type written with a type argument passes
  the serializer of each argument besides. `unjudged_member` writes that member into the companion
  of each valid class (`valid_class`), of each brand (`brand_factory`) and of each type with no draft
  whose own serializer judges (`undrafted_companion`: a plain enum that names a check, a struct
  whose `validate()` reports anything), where it answers the type's `{Type}Unjudged`. A type that
  has none, an undrafted type that judges nothing among them, answers its own serializer through
  `HELD_FALLBACK`, a private extension in the serializer's body: a member is
  found ahead of an extension. A held name may be a `typealias` of a list or of a map, with or
  without a parameter, or a type of the consumer's, which has no companion to name: the read is a
  placeholder that `kotlin_definition()` fills (`held_filled`) from the hidden
  `__TIXSCHEMA_MODELLED` constant of the type's path, which only a `#[model_schema]` type
  publishes, read at the type arguments the member writes (`note_written`), with the companion's
  read or with the type's own serializer. A member under a `cfg` is asked under the same
  `cfg`, one statement for each distinct set (`note_cfgs`), so the flag of a type the `cfg` leaves
  out stays `false` and a type named by a member under no `cfg` is asked unconditionally. A type
  argument that is a type parameter of the holder is asked at `u8` (`as_stand_in`), so an alias of a
  list or a map filled by the holder's parameter is read by its own serializer; a parameter that
  carries a bound is not written as `u8`, which may not meet the bound of the held type, and
  keeps the companion's read (`note_bounded`). A held type filled with a model beside a type
  parameter of the holder is read by a class that fixes the unjudged serializer of each model
  (`fixed_positions`), and takes only the serializers of the parameters from the plugin. A generic type at
  a filling that names no type parameter of the holder is read by an `object` of that filling
  (`held_filled_unjudged`): the type's unjudged read handed the unjudged serializer of each
  argument, beside the type's own serializer built from the judged one of each. Its walk is
  `validationIssuesWith`, which every generic type the emitter writes declares, one check per type
  parameter (`Rules::walking`), handed the check of each argument (`argument_check`); a type
  without it answers nothing through `FallbackWith`. The order the types
  are declared in, and the crate each is in, decide nothing, and `run_kotlin_held_models.rs` holds
  the messages of a holder in each layout to Rust's and compiles a holder of an alias of a list,
  of a map and of a list with a parameter in two.
- **A tuple a `validate()` walks reads its positions unjudged, by its walked wrapper wherever the
  emitter reads it.** `tuple_wrapper_typename` takes `walked`: `annotated_base` and
  `unjudged_serializer` ask for the wrapper of a walked tuple, at any depth of the member, and
  `kotlin_base` for every other. One wrapper is written per tuple shape per item, and a walked and
  an unwalked read are two shapes where a position holds a model, so a member is declared with the
  wrapper its read names. `plugin_read` declares what the plugin reads. Where the emitter writes
  the read through `member_serializer`, `read::declared_typename` declares the member: a member of
  a struct with a flattened member, a slot of a tuple struct and a member a serializer of its own
  reads (`read_whole`). The wrapper of a walked tuple declares each position with
  `read::position_typename`, the type `position_serializer` reads. A serializer that reads a tuple
  its holder has declared names the wrapper of that declaration (`read::declared_serializer`): the
  lone value of a tagged variant, a variant of several slots among them, is read by the type
  `variant_subclass` declared it with.
- **An untagged enum takes the first variant that decodes.** The chain of
  `untagged_enum_kotlin_source` tries each variant's serializer in turn: no bound, check or held
  model chooses one, and the enum's own serializer refuses the value after the choice, as serde's
  read does.
- **A name serde reads beside the one it writes is read too.** `aliases::written_on` reads the
  `#[serde(alias)]` names of a variant and of a field, and `KotlinField::aliases` holds a member's,
  none for a flattened member or one serde never reads. `dispatched_tagged_variant` writes each
  variant's arm under its written name and each alias, under every tagging. `aliases::keys_named`
  reads a member's alias as its wire name in the object the member is read from, and refuses two
  names of one member as serde refuses a duplicate field: in the `{Type}Unjudged` `kept_unjudged`
  writes for a class the plugin reads, the `KSerializer` `read::transforming` writes over the plugin's, after the
  type's own functions and ahead of `preprocess::keyed`; in the object `flatten_merging_serializer`
  reads every member from; and in the object a tagged or an untagged enum hands a variant's class
  (`members_renamed`). The draft of a plain enum that names a `check` is read by
  `aliases::plain_enum_serializer`, a `{Type}DraftUnjudged` written by hand that reads each variant under
  its name and each alias, and takes `{Type}Draft.generatedSerializer().descriptor` as its descriptor,
  so the draft carries `read::kept_plain` and the kind stays `ENUM`; no emitted Kotlin names
  `InternalSerializationApi` or `buildSerialDescriptor`. One that names a function keeps
  `read::kept_plain`, and `aliases::text_named` reads the alias after the functions. The write keeps
  the written name. A struct records in `KOTLIN_TAKEN_KEYS` the keys `keys_taken_when_flattened`
  answers, its aliases among them, which its descriptor's `elementNames` do not hold. `@JsonNames`
  is not used: it is experimental, and the build compiles under `-Werror` with no opt-in to it.
- **A serializer the emitter writes binds a parameter to `Any`** (`COMPOSED`), which
  `KSerializer<T>.nullable` requires, and one that delegates to the plugin's binds none. So
  `unjudged_serializer` composes a model written with a nullable argument through its own
  serializer.
- **The tests.** `src/features/kotlin/tests.rs` pins the text of each shape, a type written above
  and one written below in one test: the registries are thread-local, and a unit test has its
  own. `tests/kotlin_tests/read.rs` pins what the macro's own path writes, in every build with
  `kotlin`. `run_kotlin_validate.rs` reads each row with `{Type}Unjudged` and, in a run of its
  own, with the type's serializer, held to what `validate()` answered.
  `run_kotlin_read.rs` holds the guide's rows to what the Rust read answers of the same payload,
  and both clients to their fault. `tests/kotlin_tests/flattened_models.rs` holds the models of a
  member flattened after a struct and beside a member of its holder's own, a struct under its own
  tag and one with a member serde never reads among them, and of an externally tagged enum
  flattened beside other keys, `tests/kotlin_tests/tests.rs` pins their reads, and
  `run_kotlin_flattened.rs` reads each under the toolchain, against serde, and writes back the
  structs, a variant's entry under an alias among them (`UNDER_AN_ALIAS`). It also reads
  `Scarfing`, and `Crowning`, `Fidding` and `Flaking` of
  `tests/swift_tests/flattened_options_models.rs`: an optional struct that takes no key against
  serde, and one that takes a key against the rule TypeScript and Zod hold. It writes back `Flag`,
  `Gonfalon` and `Semaphore`, a struct under its own tag alone, with a parameter and with an
  alias, and `Dressing`, which flattens `Ensign` ahead of a member, each with the tag first.
  `tests/kotlin_tests/aliased_models.rs` holds the models of a variant and a member under an
  alias, under each tagging, in a plain enum, a struct the plugin reads, one read by hand and one
  flattened, and pins what serde reads of each payload, which the Dart client is held to as well.
  `tests/kotlin_tests/aliased.rs` pins their Kotlin text, and `run_kotlin_aliased.rs` reads and
  writes back each payload under the toolchain, against serde.

#### The Kotlin client's `preprocess`

The Kotlin read calls each function a `preprocess` names, under the name the attribute writes:
`fun trimmed(payload: JsonElement): JsonElement`, on a field and on a type alike.
`src/features/kotlin/preprocess.rs` writes each call, inside the unjudged read, so both
serializers of a type make it. `docs/guide/kotlin.md`'s "`preprocess` in the Kotlin client" section is the
consumer's view; this is what a change has to keep. The key is a last resort, and the documents
say so.

- **The emitter is handed the type's functions.** `KotlinArgs::preprocess` is the type's own,
  from `kotlin_suffix_tokens`, and a member's are in the meta `KotlinArgs::member_meta` answers
  (`preprocess::of`). `preprocess::corrected` is the one writer of a call: each function over the
  answer of the one before, in the order written.
- **The order of one read is Rust's**: the type's functions on the whole payload, each member's
  on the member's own, the value, then `validate()` in the type's own serializer. Nothing is
  called on a write.
- **A type's functions are in `{Type}Unjudged`.** Where the plugin writes the serializer,
  `kept_unjudged` hands `read::transforming` the correction: a `KSerializer` over
  `generatedSerializer()` that reads it from the text of the corrected payload, in place of the
  delegation `read::generated` writes. A serializer the
  emitter writes calls the functions on `input.decodeJsonElement()`: the flatten-merging one, a
  tuple struct's, a tagged enum's, and an untagged enum's ahead of the choice of a variant. A
  type that names no function is written token for token as before.
- **A brand with a parameter is read through `read::transforming_inline`.** kotlinc hands a
  value class with a parameter unboxed to the `serialize` a `JsonTransformingSerializer` inherits,
  and the type's own serializer then throws `ClassCastException` on a write. So that one keeps
  the delegation and overrides `deserialize`.
- **A plain enum that names no `check` is the `enum class {Type}` alone**, written as a type a service writes for itself is; **one that names a `check` is a pair** (`plain_enum_kotlin_source`). The draft is the
  `enum class {Type}Draft`, annotated by `read::kept_plain`, with `validationIssues()` and
  `validate()` from `valid::body`; `{Type}DraftUnjudged` is `aliases::plain_enum_serializer`;
  `valid::pair` writes the valid class and its private `{Type}Unjudged`, and `read::judged_valid` the
  `{Type}Serializer`. The valid class's descriptor is the draft's, so its kind stays `ENUM` and a map
  keyed by it keeps its wire keys. `note_model` records it as drafted, so a holder asks it
  `validationIssues()` and hands a check a member names its `draft`. An enum a service writes for
  itself has no draft and keeps its one `enum class` (`note_plain_enum`).
- **A member the plugin reads is read through a serializer of its own.** `Plugin::declared`
  queues `object {Owner}{Member}Preprocess : KSerializer<T>`
  (`read::corrected_member`) and answers the annotation that names it. It reads through
  `read::read_whole`: `member_serializer`, the serializer the member has without the key, so a
  model is still judged once. A tuple is asked for its name once there. `kotlin_module_tokens`
  writes the queue after the type's source (`preprocess::serializers`).
- **A member that reaches a type parameter is corrected at its key** (`Plugin::keyed`,
  `preprocess::keyed`). The plugin takes a serializer on a property only where its constructor
  takes no parameter, or one per argument of the property's own type, so none can be handed the
  parameter's serializer. `{Type}Unjudged` corrects such a member of a class, and the enum's
  serializer the object it hands a variant's class (`variant_keyed`).
- **A member the emitter reads is corrected in place**: `own_field_plan`, a slot of a tuple
  struct, a slot of a variant read by the enum's serializer, under a tag alone from the object
  without the tag, a slot of an untagged variant as the variant is tried, and a position of a
  tuple's wrapper (`tuple_wrapper_typename`).
- **No function is called for a key the payload does not hold.** The plugin asks a property's
  serializer only for a key that is there, and `own_field_plan` corrects inside `?.let`. A `null`
  is handed to the function: the serializer of a nullable member is a `KSerializer<T?>`.
- **A flattened member a function reads is handed what serde hands it**, as every flattened
  member is ("The Kotlin client's read", above), and takes none of its keys
  (`preprocess::takes_no_key`). `HANDED` notes, per type the emitter wrote, whether it hands its
  object to a function, its own or one of a member it flattens: a type known to hand it to none
  takes its own keys.
- **A flattened map is read from every key of the object** (`flatten_map_field_plan`): it is
  the one member of its object (section 4), and the enum's serializer takes the tag off the
  object before it hands it a variant's class. A function the map names is handed the whole
  object. An optional map is read from what the function answers as the Rust read of a
  corrected payload reads it: `null` where it answers `JsonNull`, and refused where an entry
  does not read as the map's value (`CorrectedLocker`, `EmptiedLocker`).
- **The path of a refusal below a function starts at the value the function answered**: a
  member and a type that name one are each read from a JSON value of their own. A list or an
  object where a text or a number is read is a `SerializationException` that names the member.
  `run_kotlin_preprocess.rs` pins both, and that each client answers its fault for the second.
- **The tests.** `src/features/kotlin/tests/preprocess.rs` pins the text of each shape, and the
  guide's block to what the emitter writes for the documents' parcel.
  `tests/kotlin_tests/preprocess.rs` pins what the macro's own path writes, in every build with
  `kotlin`. `tests/service_schema_emitted_client_tests/run_kotlin_preprocess.rs` compiles the
  emitted types with `-Werror`, runs them, and holds each row to what the Rust read prints of
  the same payload: the guide's sample, every position a type is held in, every shape, and
  every place a member is read. Rows whose words are Kotlin's own are pinned beside them.

#### The `mcp` server and client

`src/features/service_schema/kotlin_mcp_service.rs` writes `kotlin_mcp_service()`, and `kotlin_mcp_client.rs` writes `kotlin_mcp_client()`, on a service that asks for `mcp`, behind the `kotlin` feature.

- **Two halves of the text.** The accessor writes over markers, when it runs in the consuming program, what only the compiled service knows: `@MCP_TOOLS@`, `@MCP_RESOURCES@` and `@MCP_TEMPLATES@` (one Kotlin string literal per entry, escaped by a function the accessor writes itself, since no support crate is named), `@MCP_NAMES@`, `@MCP_INSTRUCTIONS@`, `@MCP_VERSION@` (the version of the crate that declares the service) and `@MCP_WRAPPED_n@` (`wrapped_{operation}()`).
- **The read judges, and tells the two faults apart.** A handler's message is read by `{p}McpReceive`, which takes the judged serializer and the unjudged one `message_unjudged_serializer` writes beside it (a list, a map or an optional of models composes each model's `{Type}Unjudged`). A message the unjudged serializer cannot read answers as the Rust dispatcher answers a refusal of the arguments it reads out of a `Value`: ``invalid value: expected key to be a number in quotes`` is `undeserializable-payload` naming no field, ``expected value`` (a `Result` of other than one key) names the path the unjudged serializer states when it reads the arguments from their text (`{p}WsRefusedAt`) ahead of the walk's, and so does a refusal inside a flattened member, whose walk path (`frame.oak`) is below the holder the serializer refused at (`frame`) as serde names it, the walk's entries below the holder dropped (`run_carillon_mcp.rs` holds each to the Rust dispatcher, beside a refusal under each shape of tag and under an untagged enum), and any other answers `failed-validation` too: `{p}McpMismatches` walks the tool's JSON schema from the catalog (`{p}McpToolSchema`) beside the arguments, past the `header_in` keys and the form's answers, and collects every value that does not match in the order met: the path of the first (`drafts.1.title`) is the field of the fault and the opening of its detail in single quotes, and with `every = true`, which a tool, a prompt (`{p}McpPromptSchema`) and a resource template (`{p}McpReadSchema`, over the `mcp_read_inputs()` the text embeds) pass, two or more join the detail in the walk's words and are listed in `issues`, as on the Rust dispatcher; a completion names the first alone. A key an object's schema does not declare under `"additionalProperties": false` is such a value, so a stray key is the field; a refusal that names no path (the arguments are not an object) keeps `undeserializable-payload`. The walk follows `$ref`, the first alternative of an `anyOf` that has no mismatch (else the first one's), `enum`, an object's `properties`, `required` and `additionalProperties`, an array's `items`, and the type of a leaf. It does not follow `oneOf` or `const`, which the schema of an enum under a tag, adjacently tagged, externally tagged or untagged holds, so a value inside such an enum reaches no mismatch of the walk and the fault names the path the read refused at, as serde does (`run_carillon_mcp.rs` holds the field of each shape to the Rust dispatcher's). A wrapped message missing its `value` key answers `failed-validation` with the field `value`. One the judged serializer refuses with the refusal of a type the service reads (`{p}WsRefusal`) answers `failed-validation` listing each of its issues at the field it opens with (`{p}McpIssue`).
- **The server follows `mcp/dispatcher.rs` function for function**, with `canonical` as `{p}McpServeText`, so every object is written with its keys in order.
- **A route answers a `JsonObject`** holding one member, `result` or `error` (`{p}McpResultOf`, `{p}McpErrorOf`), so the routes of several services share one type with no declaration per service; `{p}McpRouted` answers `-32603` for an answer with neither member or with both. The route sends `tools/call` to `{p}McpTool`, and the resource, listing and completion requests to `{p}McpRead`, `{p}McpList` and `{p}McpComplete`, which answer a `-32602` through `{p}McpUnread` where a tool answers a tool error.
- **Handlers are built per call**, because `{Service}Handlers` takes no `Ctx`: `route` receives the `{Service}McpCall` of the request and builds the handlers from it, and over HTTP `admit` answers `{Service}McpAdmitted.Caller(handlers)`.
- **The endpoint is checked when it is built.** A `const val` holds no list, so `{Service}McpEndpoint(a, b)` throws `IllegalStateException("two services share the MCP name tool:get-version")` where two parts share a name.
- **The writer and subscriptions.** `{Service}McpCall.progress` writes `notifications/progress` itself and is awaited, and a write that throws marks the call cancelled. `{p}McpListen` serves `subscriptions/listen`, racing the source of changes against the call's `stopped` `CompletableDeferred` with `select`; over HTTP the server begins the stream before it asks the handlers.
- **Groups of tools.** A service that declares groups has `shaped` write the grouped form of the server templates: `{Service}McpGroupState`, `{Service}McpCaller`, the required `groups` of `Caller` and of `{Service}McpHost`, and the group functions (`{p}McpGroupAnswer` and the ones it calls). The catalog carries the `groups`, `toolGroups` and `toolScopes` of the service as JSON texts, read at each request, and `{p}McpBegin` asks the state manager once for each request that passes the checks (`seen`) and lets `{p}McpGroupAnswer` answer `tools/list`, the three tools and the skill ahead of the route. The three tool descriptions and the skill are the `pub` constants of `service_schema/transport/mcp/groups.rs`. `{Service}McpMemoryGroups` waits for a change on a `CompletableDeferred` that a `set` of the same caller completes, so its run holds no timer; its clock is a parameter the run moves. Every service takes `scopes` on `Caller`, and `tools/list` leaves out the tools they do not open.
- **Tuples and content.** A `(Vec<u8>, String)` success is the tuple class `kotlin_http_client()` declares, named by its shape (`KotlinTupleOf{hash}`, through `TupleNaming`) and read through `slot0` and `slot1`. A content tool answers `{p}McpBlocks` or `{p}McpMedia`, and the client reads a pair back with `{p}McpCallPair`. `McpContent`, `McpRole`, `McpPromptMessage`, `McpTask`, `McpTaskState` and the page types `{Service}McpResource` and `{Service}McpResourcePage` come from `kotlin_mcp_content()`, once per bundle.
- **The client** numbers its requests under `synchronized`, sends `tools/call` and `prompts/get` through `{Service}McpTransport.send`, and answers the sealed result `kotlin_http_client()` declares; a one-way method throws `{Service}McpRefusal`.
- **Names.** A local the route or the client writes is in the `TAKEN_BY_A_METHOD` list of `kotlin_http_client.rs`, and a class member is reached as `this.transport`, so an argument named after either keeps its name.
- **The tests.** `tests/service_schema_emitted_client_tests/run_kotlin_mcp.rs` compiles the emitted server and client and holds each answer to the Rust dispatcher's, on the services of `mcp_mobile_service.rs` with the requests of `mcp_mobile_rows.rs` and `mcp_mobile_server_rows.rs`. `run_kotlin_mcp_resources.rs`, `run_kotlin_mcp_scopes.rs`, `run_kotlin_mcp_guide.rs`, `run_kotlin_mcp_asking.rs`, `run_kotlin_mcp_listen.rs`, `run_kotlin_mcp_skills.rs`, `run_kotlin_mcp_tasks.rs` and `run_kotlin_mcp_wire.rs` do the same for resources, scopes, prompts, elicitation, subscriptions, skills, tasks and the value types on the other transports.

#### Cancellation in the Kotlin clients

A coroutine cancelled while it waits at a suspending call throws `CancellationException` there, and every Kotlin client lets it through.

- **Each catch-all around a suspending call rethrows cancellation first.** The `ws_rpc` client method (`client_method` in `kotlin_ws_client.rs`) and the `ws_rpc` attachment's call of a handler (`dispatch_arm`) write `catch (cancelled: kotlinx.coroutines.CancellationException) { throw cancelled }` ahead of their `catch (uncarried: Throwable)` and `catch (unexpected: Throwable)`. The `http_rest` client (`send_stmt_one_way` and `send_stmt_reply` in `kotlin_http_client.rs`) names the class `kotlin.coroutines.cancellation.CancellationException`, the standard library's name for it, because that file names nothing of `kotlinx.coroutines`. The `mcp` client and server rethrow `is CancellationException` inside their catch. A cancelled call returns no fault, throws no refusal and reaches no `onFault`.
- **The `ws_rpc` transport takes its entry out however the call ends.** `request` (`transport_request_stmt`) sends and awaits inside one `try` whose `finally` removes the id from `pending` under the lock: a reply or the close already removed it, and a `send` that throws or a cancelled wait removes it there.
- **The tests.** `kotlin_ws_client_tests.rs`, `kotlin_http_client_tests.rs` and `kotlin_mcp_tests.rs` pin each rethrow and the `finally`. `run_carillon.rs` cancels a `ws_rpc` call while it waits and holds that the job ends cancelled with no fault returned, and that a reply naming its id then reaches `frames.inbound`.
