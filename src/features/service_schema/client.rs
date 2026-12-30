//! The TypeScript client: a factory over an injected transport, with one camelCase method per
//! operation, shaped so a call site reads exactly as the hand-written one it replaces.
//!
//! # What a call site sees
//!
//! ```typescript
//! const billing = createBillingServiceClient(transport);
//! const result = await billing.getBalance({ customerId });
//! if (result.ok) {
//!   render(result.value.invoices);
//! } else if ("isServiceFault" in result.error) {
//!   reportUnexpected(result.error.fault);
//! } else {
//!   switch (result.error.errorCode) { … }
//! }
//! ```
//!
//! # Outbound validation comes before the transport, not after it
//!
//! Every method parses its message against the message's own generated schema first. A failure
//! answers with a fault **without reaching the transport**, naming the key that failed: the
//! operation never ran, so what came back is not one of the errors it declared, and a caller's
//! code is identical whether the fault came from here or from the far end.
//!
//! # A failed reply is checked before a caller reads it
//!
//! A failure comes back typed as the error the operation declared, so it is parsed against that
//! error's own schema first. A fault the far side already sealed passes through; a failure that
//! will not parse answers a fault instead, never a value typed as the declared error.
//!
//! # Where the schemas come from, and why this module exists only beside them
//!
//! The schema a message validates against is the one `#[model_schema()]` publishes for it, which
//! only a build with the Zod surface on writes at all. This module is gated with it: a client whose
//! check was dropped would forward whatever it was handed while reading exactly like the checked
//! one, so a build that publishes no schema publishes no client either.
//!
//! # A one-way method has nowhere to return a fault
//!
//! A one-way operation's method answers `Promise<void>`, so a refused message cannot come back as
//! a value. It is thrown instead — the transport is still never reached, and a defect that would
//! otherwise vanish stays visible.
//!
//! What is thrown is part of the published surface rather than something to be discovered from the
//! emitted body, so it is named: `<Service>Refusal`, an `Error` carrying the fault on a `fault`
//! property. The method's own `JSDoc` names it too, `Promise<void>` having no room to say it.

use super::fault;
use super::left_to_http_rest;
use super::message;
use super::result::result_name;
use crate::field_type::get_field_def;
use crate::rename_rule::RenameRule;
use crate::service_schema::parse::{
    BodyKind, HttpShape, OperationDef, OperationOutcome, ServiceDef, is_unit_type, option_inner,
};
use crate::service_schema::support::fault_fields_typescript_name;
use crate::utils::ts_quoted;
use core::fmt::Write as _;
use core::iter::once;
use syn::Type;

/// One side of a reply: its body, and the headers `names` binds, rejoined into the tuple the
/// operation declared.
struct Rejoined<'shape> {
    /// The returned envelope around the rejoined tuple: what goes before it, and after it.
    answered: (&'static str, &'static str),
    body: &'static str,
    /// How many elements of the tuple the body is: two for a `body = "bytes"` reply, its bytes
    /// and their content type, and one otherwise.
    body_width: usize,
    ident_prefix: &'static str,
    indent: &'static str,
    names: &'shape [String],
    types: Vec<&'shape Type>,
}

impl Rejoined<'_> {
    /// Reads each named header back off `replied`, returning the fault a missing or malformed one
    /// produces, then returns the envelope with the body rejoined to them. With no header named,
    /// the body alone is returned.
    fn stmt(&self, prefix: &str, wire: &str) -> String {
        let margin = self.indent;
        let mut stmt = String::new();
        let mut joined = if self.body_width == 1 {
            vec![self.body.to_owned()]
        } else {
            (0..self.body_width)
                .map(|index| format!("{}[{index}]", self.body))
                .collect()
        };
        for (index, (name, ty)) in self.names.iter().zip(&self.types).enumerate() {
            let ident = format!("{}{index}", self.ident_prefix);
            let quoted = ts_quoted(name);
            let schema = get_field_def("value", ty, "").zod_slot_type();
            let _ = write!(
                stmt,
                "{margin}const {ident} = {prefix}ReplyHeader({wire}, replied, {quoted}, \
                 {schema});\n\
                 {margin}if (!{ident}.ok) {{\n\
                 {margin}  return {{ ok: false, error: {{ isServiceFault: true, fault: \
                 {ident}.fault }} }};\n\
                 {margin}}}\n"
            );
            joined.push(format!("{ident}.value"));
        }
        let rejoined = if self.names.is_empty() {
            self.body.to_owned()
        } else {
            format!("[{}]", joined.join(", "))
        };
        let (before, after) = self.answered;
        let _ = writeln!(stmt, "{margin}return {before}{rejoined}{after};");
        stmt
    }
}

pub fn emit(declared: &ServiceDef) -> Vec<String> {
    let apart = left_to_http_rest(declared, "method", message::commented);
    let service = &declared.enveloped();
    let mut published = vec![
        transport_type(&service.ident.to_string()),
        client_type(service, apart.as_deref()),
    ];
    // The readers land ahead of the factory that calls them, a bundle being read top to bottom.
    published.extend(fault_helpers(service));
    let prefix = RenameRule::CamelCase.apply_to_variant(&service.ident.to_string());
    published.push(message::wire_fn(&format!("{prefix}Sent")));
    published.push(message::infinite_fn(&format!("{prefix}Infinite")));
    published.push(message::checked_fn(
        &format!("{prefix}Checked"),
        &format!("{prefix}Sent"),
        &format!("{prefix}Infinite"),
    ));
    published.push(message::read_fn(&format!("{prefix}Read")));
    published.push(factory(service));
    message::without_uncalled(
        published,
        &prefix,
        &["Read", "Sent", "Infinite", "Checked", "OutboundFault"],
    )
}

/// The client type: one method per operation, named the way a TypeScript caller expects to type it
/// and answering the operation's own result type.
fn client_type(service: &ServiceDef, apart: Option<&str>) -> String {
    let named = service.ident.to_string();
    let (note, every) = apart.map_or((String::new(), "Every operation"), |said| {
        (format!(" * {said}\n"), "Every other operation")
    });
    let methods = service
        .operations
        .iter()
        .map(|operation| {
            format!(
                "{}\n  {}({}): Promise<{}>;",
                method_doc(&named, operation),
                operation.ts_name,
                method_params(operation),
                answers(&named, operation)
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    format!(
        "/**\n \
         * A `{named}` caller, over any transport that can send an operation name beside a \
         payload.\n \
         *\n\
         {note} \
         * {every} the service declares has a method here, taking the message and then \
         one\n \
         * argument per `header_in` binding. A request-and-reply operation answers its own result \
         type;\n \
         * a one-way operation answers nothing beyond the send.\n \
         */\n\
         export type {named}Client = {{\n\
         {methods}\n\
         }};"
    )
}

/// The factory: it binds a transport and answers with the client, every method built the same way
/// — validate, then send.
fn factory(service: &ServiceDef) -> String {
    let named = service.ident.to_string();
    let methods = service
        .operations
        .iter()
        .map(|operation| method(service, operation))
        .collect::<Vec<_>>()
        .join("\n");
    let transport = message::parameter_read_in(&methods, "transport");
    format!(
        "/**\n \
         * Binds a `{named}` client to a transport.\n \
         *\n \
         * The operation name is handed to the transport beside the payload, never inside it, so \
         no\n \
         * message type has to reserve a key for routing.\n \
         */\n\
         export function create{named}Client({transport}: {named}Transport): {named}Client {{\n  \
         return {{\n\
         {methods}\n  \
         }};\n\
         }}"
    )
}

/// The reader of a reply a client's transport answered with: whether it succeeded, and the value or
/// the error beside it, each read off the object as it is, never trusted to hold a shape.
fn reply_fn(prefix: &str) -> String {
    format!(
        "/** A reply as the transport answered it: `ok`, and the value or the error beside it. */\n\
         function {prefix}Reply(answered: unknown): {{ ok: boolean; value: unknown; error: unknown }} {{\n  \
         if (typeof answered !== \"object\" || answered === null) return {{ ok: false, value: \
         undefined, error: answered }};\n  \
         return {{\n    \
         ok: Reflect.get(answered, \"ok\") === true,\n    \
         value: Reflect.get(answered, \"value\"),\n    \
         error: Reflect.get(answered, \"error\"),\n  \
         }};\n\
         }}"
    )
}

/// The reader of a fault the far side put in a reply's failure arm: read with the fault's own
/// schema and sealed, a fault that does not read is a reply nobody promised, and an error that
/// holds no fault is none.
fn wire_fault_fn(named: &str, prefix: &str) -> String {
    let fields = fault_fields_typescript_name(named);
    format!(
        "/** The fault the far side answered under `isServiceFault`, `undefined` where `error` holds none. */\n\
         function {prefix}WireFault(operation: string, error: unknown): {named}Fault | undefined {{\n  \
         if (typeof error !== \"object\" || error === null || Reflect.get(error, \"isServiceFault\") \
         !== true) return undefined;\n  \
         const read = {fields}$Schema.safeParse(Reflect.get(error, \"fault\"));\n  \
         if (!read.success) return {prefix}ReplyFault(operation, read.error.issues);\n\
         {minted}\n\
         }}",
        minted = fault::minted(named, "    ...read.data,")
    )
}

/// The two readers a validation failure goes through, emitted only where there is a schema to fail
/// against — and the thrower only where a one-way operation needs somewhere to put a fault.
///
/// Their names carry the service for the same reason every published type's does: a bundle is one
/// flat file, and ten services would otherwise declare one of each ten times over.
fn fault_helpers(service: &ServiceDef) -> Vec<String> {
    let named = service.ident.to_string();
    let prefix = RenameRule::CamelCase.apply_to_variant(&named);
    let mut helpers = vec![issues_fault_fn(
        &named,
        &format!("{prefix}OutboundFault"),
        &format!(
            " * The fault a `{named}` client answers with when the message it was about to send \
             failed its\n \
             * own schema. The operation never ran, so this is not one of the errors it declared, \
             and the\n \
             * transport was never reached."
        ),
    )];
    if service
        .operations
        .iter()
        .any(|operation| !matches!(operation.outcome, OperationOutcome::OneWay))
    {
        helpers.push(issues_fault_fn(
            &named,
            &format!("{prefix}ReplyFault"),
            &format!(
                " * The fault a `{named}` client answers with when a reply will not parse as \
                 the success or\n \
                 * the error its operation declared. The far side answered a shape nobody \
                 promised."
            ),
        ));
        helpers.push(reply_fn(&prefix));
        helpers.push(wire_fault_fn(&named, &prefix));
    }
    if service.operations.iter().any(|operation| {
        let shape = HttpShape::of(operation);
        !shape.header_out.is_empty() || !shape.error_header_out.is_empty()
    }) {
        helpers.extend(reply_header_helpers(&named, &prefix));
    }
    if service
        .operations
        .iter()
        .any(|operation| matches!(operation.outcome, OperationOutcome::OneWay))
    {
        helpers.push(format!(
            "/**\n \
             * What a one-way `{named}` method throws when it refuses the message it was \
             handed.\n \
             *\n \
             * `Promise<void>` has no failure arm and no value position, so the fault rides on \
             the\n \
             * thrown error rather than on something returned. Narrow a caught error with \
             `\"fault\" in\n \
             * caught` to read it.\n \
             */\n\
             export type {named}Refusal = Error & {{ fault: {named}Fault }};"
        ));
        helpers.push(format!(
            "/**\n \
             * How a one-way `{named}` method reports a message it refused. It answers \
             `Promise<void>`,\n \
             * so there is no failure arm to put a fault in and it is thrown instead — the \
             transport\n \
             * still never reached, the defect still visible.\n \
             */\n\
             function {prefix}Refused(fault: {named}Fault): {named}Refusal {{\n  \
             return Object.assign(\n    \
             new Error(`${{fault.kind}} in operation \\`${{fault.operation}}\\`: \
             ${{{said}}}`),\n    \
             {{ fault }},\n  \
             );\n\
             }}",
            said = fault::said("fault")
        ));
    }
    helpers
}

/// A fault constructor folding a failed parse into one `failed-validation` fault listing each
/// issue at the key it was at, and a key no member declares by the path of the object that holds
/// it and the key, as the Rust dispatcher names it. A first refusal in serde's words for text that
/// is not the document, which the schema marks `undeserializable`, is the
/// `undeserializable-payload` the Rust dispatcher answers for it, naming no field. `doc` is the
/// body of its `JSDoc`. Every TypeScript client and dispatcher folds a failed parse through it.
pub(super) fn issues_fault_fn(named: &str, function: &str, doc: &str) -> String {
    format!(
        "/**\n\
         {doc}\n \
         */\n\
         function {function}(\n  \
         operation: string,\n  \
         issues: ReadonlyArray<{{\n    \
         code?: string | undefined;\n    \
         keys?: ReadonlyArray<string> | undefined;\n    \
         params?: {{ undeserializable?: unknown; union?: unknown }} | undefined;\n    \
         path: ReadonlyArray<PropertyKey>;\n    \
         message: string;\n  \
         }}>,\n\
         ): {named}Fault {{\n  \
         const [first] = issues;\n  \
         const unread = first?.params?.undeserializable === true ? first.message : undefined;\n  \
         const listed = issues.map((issue) => {{\n    \
         const steps =\n      \
         issue.code === \"unrecognized_keys\" && issue.keys !== undefined\n        \
         ? typeof issue.params?.union === \"number\"\n          \
         ? issue.path.slice(0, issue.path.length - issue.params.union)\n          \
         : [...issue.path, ...issue.keys.slice(0, 1)]\n        \
         : issue.path;\n    \
         return {{ detail: issue.message, field: steps.length === 0 ? undefined : steps.join(\".\") }};\n  \
         }});\n\
         {minted}\n\
         }}",
        minted = fault::minted(
            named,
            "    detail: unread,\n    \
             field: undefined,\n    \
             ...(unread === undefined ? { issues: listed } : {}),\n    \
             kind: unread === undefined ? \"failed-validation\" : \"undeserializable-payload\",\n    \
             operation,"
        )
    )
}

/// What one operation's method answers: its own result type, or nothing for a one-way operation.
fn answers(service: &str, operation: &OperationDef) -> String {
    result_name(service, operation).unwrap_or_else(|| "void".to_owned())
}

/// One method on the factory's returned object: parse the message, then reach the transport. The
/// transport is named only on the far side of the check, which is what makes "the transport was
/// never touched" something a test can observe.
///
/// A unit success normalizes `value` to `undefined` here, whatever the transport handed back.
fn method(service: &ServiceDef, operation: &OperationDef) -> String {
    let named = service.ident.to_string();
    let prefix = RenameRule::CamelCase.apply_to_variant(&named);
    let wire = &ts_quoted(&operation.wire_name);
    let call = &operation.ts_name;
    let shape = HttpShape::of(operation);
    let arguments = once("req".to_owned())
        .chain(
            shape
                .header_in
                .iter()
                .map(|header| message::parameter_name(&header.parameter)),
        )
        .collect::<Vec<_>>()
        .join(", ");
    let checked = validation(service, operation);
    let (headers_build, headers) = header_in_build_stmt(&prefix, operation);
    let sending = match &operation.outcome {
        OperationOutcome::OneWay => {
            format!("      await transport.notify({wire}, validated.sent, {headers});")
        }
        OperationOutcome::Reply { error, success }
            if !shape.header_out.is_empty() || !shape.error_header_out.is_empty() =>
        {
            header_tuple_answer(&prefix, wire, &shape, error, success, &headers)
        }
        OperationOutcome::Reply { error, success } => format!(
            "      const {{ answered }} = await transport.request({wire}, validated.sent, \
             {headers});\n      \
             const reply = {prefix}Reply(answered);\n\
             {succeeded}{failed}",
            succeeded = success_stmt(&prefix, wire, &shape, success),
            failed = failure_stmt(&prefix, wire, &shape, error)
        ),
    };
    format!("    async {call}({arguments}) {{\n{checked}{headers_build}{sending}\n    }},")
}

/// The parameter list the client type's member declares: the message, then one argument per
/// `header_in` binding, named and typed as the REST client's own method takes it.
pub(super) fn method_params(operation: &OperationDef) -> String {
    let shape = HttpShape::of(operation);
    once(format!("req: {}", message::typename(operation)))
        .chain(shape.header_in.iter().map(|header| {
            let name = message::parameter_name(&header.parameter);
            let ty = get_field_def(&name, &header.ty, "").typescript_typename();
            format!("{name}: {ty}")
        }))
        .collect::<Vec<_>>()
        .join(", ")
}

/// The outgoing header list, one JSON-encoded entry per `header_in` binding, and the expression
/// the transport call passes: `headers`, or an empty list for an operation binding none. Each value
/// is parsed by its type's Zod schema first and refused as the message is, under the header's
/// name; an optional binding holding `undefined` goes out as `null`, as the Rust client writes a
/// `None`.
fn header_in_build_stmt(prefix: &str, operation: &OperationDef) -> (String, String) {
    let shape = HttpShape::of(operation);
    if shape.header_in.is_empty() {
        return (String::new(), "[]".to_owned());
    }
    let wire = ts_quoted(&operation.wire_name);
    let mut stmt = String::from("      const headers: Array<[string, string]> = [];\n");
    for header in &shape.header_in {
        let name = ts_quoted(&header.name);
        let parameter = message::parameter_name(&header.parameter);
        let schema = get_field_def(&parameter, &header.ty, "").zod_type();
        let refusal = outbound_refusal(
            prefix,
            operation,
            &wire,
            &format!(
                "held.error.issues.map((issue) => ({{ path: [{name}, ...issue.path], message: \
                 issue.message }}))"
            ),
        );
        let value = if option_inner(&header.ty).is_some() {
            "held.sent ?? null"
        } else {
            "held.sent"
        };
        let _ = write!(
            stmt,
            "      {{\n        \
             const held = {prefix}Checked({schema}, {parameter});\n        \
             if (!held.success) {{\n{}        \
             }}\n        \
             headers.push([{name}, JSON.stringify({value})]);\n      \
             }}\n",
            message::deeper(&refusal, 2)
        );
    }
    (stmt, "headers".to_owned())
}

/// A reply whose success or declared error is a header tuple: the body arrives as the envelope's
/// `value` or `error`, and each header element is read back off the reply's own headers and
/// rejoined into the tuple the operation declared.
fn header_tuple_answer(
    prefix: &str,
    wire: &str,
    shape: &HttpShape,
    error: &Type,
    success: &Type,
    headers: &str,
) -> String {
    let mut stmt = format!(
        "      const {{ answered, headers: replied }} = await transport.request({wire}, \
         validated.sent, {headers});\n      \
         const reply = {prefix}Reply(answered);\n"
    );
    stmt.push_str(&success_stmt(prefix, wire, shape, success));
    stmt.push_str(&failure_stmt(prefix, wire, shape, error));
    stmt
}

/// What a replying method answers once the reply is a success: a unit success as `undefined`, and
/// anything else parsed against the operation's declared success before the `header_out` elements
/// are rejoined onto it.
fn success_stmt(prefix: &str, wire: &str, shape: &HttpShape, success: &Type) -> String {
    let body = message::success_body(shape, success);
    let mut stmt = String::from("      if (reply.ok) {\n");
    let value = if is_unit_type(&body) {
        "undefined"
    } else {
        let schema = get_field_def("value", &body, "").zod_type();
        let _ = write!(
            stmt,
            "        const parsed = {schema}.safeParse(reply.value);\n        \
             if (!parsed.success) {{\n          \
             return {{\n            \
             ok: false,\n            \
             error: {{\n              \
             isServiceFault: true,\n              \
             fault: {prefix}ReplyFault({wire}, parsed.error.issues),\n            \
             }},\n          \
             }};\n        \
             }}\n"
        );
        "parsed.data"
    };
    let body_width = if matches!(shape.body_kind, BodyKind::Bytes) {
        2
    } else {
        1
    };
    let rejoined = Rejoined {
        answered: ("{ ok: true, value: ", " }"),
        body: value,
        body_width,
        ident_prefix: "headerOut",
        indent: "        ",
        names: &shape.header_out,
        types: message::header_types(shape.header_out.len(), success),
    };
    stmt.push_str(&rejoined.stmt(prefix, wire));
    stmt.push_str("      }\n");
    stmt
}

/// What a replying method ends on once the reply is a failure: a fault the far side sealed passes
/// through, and anything else is parsed against the operation's declared error before the
/// `error_header_out` elements are rejoined onto it.
fn failure_stmt(prefix: &str, wire: &str, shape: &HttpShape, error: &Type) -> String {
    let body = message::body_type(shape.error_header_out.len(), error);
    let schema = get_field_def("error", body, "").zod_type();
    let mut stmt = format!(
        "      const error = reply.error;\n      \
         const wireFault = {prefix}WireFault({wire}, error);\n      \
         if (wireFault !== undefined) return {{ ok: false, error: {{ isServiceFault: true, fault: \
         wireFault }} }};\n      \
         const declared = {schema}.safeParse(error);\n      \
         if (!declared.success) {{\n        \
         return {{\n          \
         ok: false,\n          \
         error: {{\n            \
         isServiceFault: true,\n            \
         fault: {prefix}ReplyFault({wire}, declared.error.issues),\n          \
         }},\n        \
         }};\n      \
         }}\n"
    );
    let rejoined = Rejoined {
        answered: ("{ ok: false, error: ", " }"),
        body: "declared.data",
        body_width: 1,
        ident_prefix: "errorHeaderOut",
        indent: "      ",
        names: &shape.error_header_out,
        types: message::header_types(shape.error_header_out.len(), error),
    };
    stmt.push_str(&rejoined.stmt(prefix, wire));
    stmt.truncate(stmt.trim_end().len());
    stmt
}

/// The method's own `JSDoc`: one line where the signature already says everything, a block where
/// it does not. A one-way method's `Promise<void>` cannot say what the method throws, so the
/// `JSDoc` is the only place it can be said.
fn method_doc(service: &str, operation: &OperationDef) -> String {
    message::method_jsdoc(
        &method_summary(service, operation),
        &throws_clause(service, operation),
        operation,
    )
}

/// A one-line summary for the method's own `JSDoc`, so a bundle reader learns what a method sends
/// without opening the trait.
fn method_summary(service: &str, operation: &OperationDef) -> String {
    let wire = message::commented(&operation.wire_name);
    match &operation.outcome {
        OperationOutcome::OneWay => {
            format!("Sends `{wire}` on `{service}`, which expects no reply.")
        }
        OperationOutcome::Reply {
            error: _error,
            success: _success,
        } => {
            format!("Calls `{wire}` on `{service}` and waits for the answer.")
        }
    }
}

/// The outbound check and the refusal it leads to. It runs on every method, this module being
/// emitted only where there is a schema for a message to be checked against.
fn validation(service: &ServiceDef, operation: &OperationDef) -> String {
    let named = service.ident.to_string();
    let prefix = RenameRule::CamelCase.apply_to_variant(&named);
    let wire = ts_quoted(&operation.wire_name);
    let schema = message::schema(operation);
    let refusal = outbound_refusal(&prefix, operation, &wire, "validated.error.issues");
    format!(
        "      const validated = {prefix}Checked({schema}, req);\n      \
         if (!validated.success) {{\n{refusal}\n      \
         }}\n"
    )
}

/// What a method answers for a value it refuses before the transport is reached, the issues
/// `issues` holds folded into one outbound fault: thrown by a one-way method, answered in the
/// failure arm by a replying one.
pub(super) fn outbound_refusal(
    prefix: &str,
    operation: &OperationDef,
    wire: &str,
    issues: &str,
) -> String {
    match &operation.outcome {
        OperationOutcome::OneWay => {
            format!("        throw {prefix}Refused({prefix}OutboundFault({wire}, {issues}));")
        }
        OperationOutcome::Reply {
            error: _error,
            success: _success,
        } => format!(
            "        return {{\n          \
             ok: false,\n          \
             error: {{\n            \
             isServiceFault: true,\n            \
             fault: {prefix}OutboundFault({wire}, {issues}),\n          \
             }},\n        \
             }};"
        ),
    }
}

/// What a method's `JSDoc` says it throws. Only a one-way method throws at all — a replying one
/// answers its refusal into the failure arm it already has.
fn throws_clause(service: &str, operation: &OperationDef) -> String {
    match &operation.outcome {
        OperationOutcome::OneWay => format!(
            "   * @throws {{{service}Refusal}} when the message fails its own schema. The \
             operation\n   \
             * answers `Promise<void>`, so there is no failure arm to put the fault in; the \
             transport\n   \
             * is still never reached."
        ),
        OperationOutcome::Reply {
            error: _error,
            success: _success,
        } => String::new(),
    }
}

/// The reader a header-tuple reply goes through for each declared header, and the fault it answers
/// with where one is missing or will not parse as its declared type — the same failure the Rust
/// client reports for a reply header it cannot decode.
fn reply_header_helpers(named: &str, prefix: &str) -> Vec<String> {
    vec![
        format!(
            "/**\n \
             * The fault a `{named}` reply produces when a header its operation declared is \
             missing, or\n \
             * will not become the header's declared type.\n \
             */\n\
             function {prefix}ReplyHeaderFault(operation: string, name: string, details: \
             ReadonlyArray<string>): {named}Fault {{\n\
             {minted}\n\
             }}",
            minted = fault::minted(
                named,
                "    detail: undefined,\n    \
                 field: undefined,\n    \
                 issues: details.map((detail) => ({ detail, field: name })),\n    \
                 kind: \"failed-validation\",\n    \
                 operation,"
            )
        ),
        format!(
            "/**\n \
             * Reads one declared reply header off the JSON text the transport handed back, \
             checked\n \
             * against the header's own schema. An absent header reads as `null`, which only an\n \
             * optional header accepts — the value its slot in the declared tuple holds.\n \
             */\n\
             function {prefix}ReplyHeader<Schema extends ZodType>(\n  \
             operation: string,\n  \
             headers: ReadonlyArray<readonly [string, string]>,\n  \
             name: string,\n  \
             schema: Schema,\n\
             ): {{ ok: true; value: z.output<Schema> }} | {{ ok: false; fault: {named}Fault }} {{\n  \
             const carried = headers.find(([candidate]) => candidate.toLowerCase() === \
             name.toLowerCase())?.[1];\n  \
             let details: ReadonlyArray<string>;\n  \
             try {{\n    \
             const parsed = schema.safeParse(carried === undefined ? null : \
             {prefix}Read(carried));\n    \
             if (parsed.success) return {{ ok: true, value: parsed.data }};\n    \
             details = carried === undefined\n      \
             ? [\"a declared reply header was missing\"]\n      \
             : parsed.error.issues.map((issue) => issue.message);\n  \
             }} catch (rejected) {{\n    \
             details = [String(rejected)];\n  \
             }}\n  \
             return {{ ok: false, fault: {prefix}ReplyHeaderFault(operation, name, details) }};\n\
             }}"
        ),
    ]
}

/// The transport seam: an operation name, a payload, the headers beside it, and an answer.
/// Emitted per service for the same reason the Rust side declares one `Transport` trait per
/// service module — TypeScript has no per-service scope to keep two of them apart.
fn transport_type(service: &str) -> String {
    format!(
        "/**\n \
         * What binds a `{service}` client to a bus.\n \
         *\n \
         * The operation name travels beside the payload rather than inside it, so no message type \
         has\n \
         * to reserve a key for routing. The payload is handed over as a value rather than as \
         bytes:\n \
         * the transport writes it to its own wire. What the transport adds, a correlation id or an \
         error\n \
         * flag, travels in the headers or the properties of the message, never inside the payload.\n \
         *\n \
         * Headers travel beside the payload both ways, each value JSON-encoded: a request's \
         `header_in`\n \
         * values out, and a reply's `header_out` or `error_header_out` values back. An AMQP \
         transport\n \
         * carries them as the message's own headers, as they are.\n \
         */\n\
         export type {service}Transport = {{\n  \
         /** Sends a message no reply is expected for. */\n  \
         notify(\n    \
         operation: string,\n    \
         payload: unknown,\n    \
         headers: ReadonlyArray<readonly [string, string]>,\n  \
         ): Promise<void>;\n  \
         /** Sends a message and answers with the reply the far side wrote, and its headers. */\n  \
         request(\n    \
         operation: string,\n    \
         payload: unknown,\n    \
         headers: ReadonlyArray<readonly [string, string]>,\n  \
         ): Promise<{{ answered: unknown; headers: ReadonlyArray<readonly [string, string]> }}>;\n\
         }};"
    )
}
