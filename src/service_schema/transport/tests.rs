//! What `#[service_schema(...)]`'s own arguments are read into, and every refusal they earn.
//!
//! The refusals are read off `parse_arguments` rather than off rendered `compile_error!` tokens,
//! so an assertion compares the text the compiler shows against the text the design specifies,
//! character for character.

use super::{OpenApiArguments, ServiceArguments, Transport, parse_arguments};
use proc_macro2::{Span, TokenStream};
use quote::format_ident;
use syn::LitStr;

/// The transports `args` asks for, named as the service wrote them.
fn asked_for(args: &str) -> Vec<&'static str> {
    parse_arguments(written(args))
        .unwrap()
        .transports
        .iter()
        .map(|known| known.name())
        .collect()
}

fn refusal(args: &str) -> syn::Error {
    parse_arguments(written(args)).unwrap_err()
}

/// Attribute arguments carrying file locations, so a refusal's span can be read back to the text it
/// points at.
fn written(args: &str) -> TokenStream {
    syn::parse_str(args).unwrap()
}

#[test]
fn an_attribute_carrying_no_arguments_reads_the_default() {
    assert_eq!(
        parse_arguments(TokenStream::new()).unwrap(),
        ServiceArguments::default()
    );
}

/// The written empty list is the same answer said out loud, and is not a refusal.
#[test]
fn an_empty_written_list_asks_for_no_transport() {
    assert_eq!(asked_for("transports = []"), Vec::<&str>::new());
}

#[test]
fn a_named_transport_is_read_into_the_list() {
    assert_eq!(asked_for(r#"transports = ["amqp_rpc"]"#), ["amqp_rpc"]);
}

#[test]
fn a_named_ws_rpc_transport_is_read_into_the_list() {
    assert_eq!(asked_for(r#"transports = ["ws_rpc"]"#), ["ws_rpc"]);
}

/// The list is the service's, in its order: nothing sorts it and nothing dedupes it.
#[test]
fn the_written_order_of_the_list_is_the_order_it_is_read_into() {
    let known: Vec<&str> = Transport::KNOWN.iter().map(|each| each.name()).collect();
    let reversed: Vec<&str> = known.iter().rev().copied().collect();
    for order in [&known, &reversed] {
        let list = order
            .iter()
            .map(|name| format!("\"{name}\""))
            .collect::<Vec<_>>()
            .join(", ");
        assert_eq!(asked_for(&format!("transports = [{list}]")), *order);
    }
}

/// The refusal names the value the service wrote and lists what it could have written instead.
#[test]
fn an_unknown_transport_names_itself_and_what_is_known() {
    assert_eq!(
        refusal(r#"transports = ["grpc"]"#).to_string(),
        "service_schema: `grpc` is not a transport this version knows\n       \
         known transports: `amqp_rpc`, `http_rest`, `mcp`, `ws_rpc`"
    );
}

#[test]
fn an_unknown_transport_refusal_is_spanned_on_the_name() {
    let refused = refusal(r#"transports = ["amqp_rpc", "grpc"]"#);
    assert_eq!(refused.span().source_text().as_deref(), Some("\"grpc\""));
}

#[test]
fn a_list_of_anything_but_strings_says_what_shape_was_expected() {
    for args in ["transports = [amqp_rpc]", "transports = [1]"] {
        assert_eq!(
            refusal(args).to_string(),
            "service_schema: `transports` takes a bracketed list of transport names\n       \
             write `transports = [\"amqp_rpc\"]`, or `transports = []` for none",
            "for {args}"
        );
    }
}

/// One transport written without the brackets is a list of one written wrong, not a shorthand.
#[test]
fn a_list_written_without_brackets_says_what_shape_was_expected() {
    let refused = refusal(r#"transports = "amqp_rpc""#);
    assert_eq!(
        refused.to_string(),
        "service_schema: `transports` takes a bracketed list of transport names\n       \
         write `transports = [\"amqp_rpc\"]`, or `transports = []` for none"
    );
    assert_eq!(
        refused.span().source_text().as_deref(),
        Some("\"amqp_rpc\"")
    );
}

#[test]
fn an_unknown_argument_names_every_argument() {
    assert_eq!(
        refusal(r#"transport = ["amqp_rpc"]"#).to_string(),
        "service_schema: unknown `service_schema` argument\n       \
         the arguments are `transports`, written `transports = [\"amqp_rpc\"]`,\n       \
         `non_exhaustive`, written bare, `openapi`, written bare or \
         `openapi(title = \"...\", path = \"...\")`, and `mcp`, written \
         `mcp(skills = \"skills\")`, `mcp(groups(lookups = \"...\"))` or `mcp(skill_source)`"
    );
}

/// The flag alone, with no transport, is read into `ServiceArguments` with an empty transport list.
#[test]
fn the_flag_alone_asks_for_no_transport_and_reads_non_exhaustive() {
    assert_eq!(
        parse_arguments(written("non_exhaustive")).unwrap(),
        ServiceArguments {
            groups: Vec::new(),
            groups_key: None,
            non_exhaustive: true,
            openapi: None,
            skill_source: None,
            skills: None,
            transports: Vec::new(),
        }
    );
}

#[test]
fn the_flag_composes_with_a_transport_list() {
    assert_eq!(
        parse_arguments(written(r#"non_exhaustive, transports = ["amqp_rpc"]"#)).unwrap(),
        ServiceArguments {
            groups: Vec::new(),
            groups_key: None,
            non_exhaustive: true,
            openapi: None,
            skill_source: None,
            skills: None,
            transports: vec![Transport::AmqpRpc],
        }
    );
}

/// Argument order is free: the flag before the list reads the same as the list before the flag.
#[test]
fn argument_order_does_not_change_what_is_read() {
    let forward = parse_arguments(written(r#"non_exhaustive, transports = ["amqp_rpc"]"#)).unwrap();
    let reversed =
        parse_arguments(written(r#"transports = ["amqp_rpc"], non_exhaustive"#)).unwrap();
    assert_eq!(forward, reversed);
}

#[test]
fn non_exhaustive_written_with_a_value_says_it_takes_none() {
    assert_eq!(
        refusal("non_exhaustive = true").to_string(),
        "service_schema: `non_exhaustive` is a bare flag and takes no value\n       \
         write `non_exhaustive`, and leave it out for the exhaustive generated types"
    );
}

#[test]
fn non_exhaustive_written_with_a_value_is_spanned_on_the_flag() {
    let refused = refusal("non_exhaustive = true");
    assert_eq!(
        refused.span().source_text().as_deref(),
        Some("non_exhaustive")
    );
}

#[test]
fn openapi_written_with_a_value_says_it_takes_none() {
    for args in [
        r#"transports = ["http_rest"], openapi = true"#,
        r#"transports = ["http_rest"], openapi = "/openapi.json""#,
    ] {
        assert_eq!(
            refusal(args).to_string(),
            "service_schema: `openapi` takes no value\n       \
             write `openapi`, or `openapi(title = \"...\", path = \"...\")`",
            "for {args}"
        );
    }
}

#[test]
fn openapi_written_with_a_value_is_spanned_on_the_argument() {
    for args in [
        r#"transports = ["http_rest"], openapi = true"#,
        r#"transports = ["http_rest"], openapi = "/openapi.json""#,
    ] {
        assert_eq!(
            refusal(args).span().source_text().as_deref(),
            Some("openapi"),
            "for {args}"
        );
    }
}

/// What `openapi` reads into, with `path` and `title` as written.
fn openapi_asked(path: Option<&str>, title: Option<&str>) -> OpenApiArguments {
    OpenApiArguments {
        keyword: format_ident!("openapi"),
        path: path.map(|written| LitStr::new(written, Span::call_site())),
        title: title.map(str::to_owned),
    }
}

fn openapi_read(args: &str) -> Option<OpenApiArguments> {
    parse_arguments(written(args)).unwrap().openapi
}

#[test]
fn bare_openapi_asks_for_the_document_with_neither_key() {
    assert_eq!(
        parse_arguments(written(r#"transports = ["http_rest"], openapi"#)).unwrap(),
        ServiceArguments {
            groups: Vec::new(),
            groups_key: None,
            non_exhaustive: false,
            openapi: Some(openapi_asked(None, None)),
            skill_source: None,
            skills: None,
            transports: vec![Transport::HttpRest],
        }
    );
}

#[test]
fn openapi_reads_a_title() {
    assert_eq!(
        openapi_read(r#"openapi(title = "Documents API")"#),
        Some(openapi_asked(None, Some("Documents API")))
    );
}

#[test]
fn openapi_reads_a_path() {
    assert_eq!(
        openapi_read(r#"openapi(path = "/v1/openapi.json")"#),
        Some(openapi_asked(Some("/v1/openapi.json"), None))
    );
}

#[test]
fn openapi_reads_both_keys_in_either_order() {
    let both = Some(openapi_asked(
        Some("/v1/openapi.json"),
        Some("Documents API"),
    ));
    assert_eq!(
        openapi_read(r#"openapi(title = "Documents API", path = "/v1/openapi.json")"#),
        both
    );
    assert_eq!(
        openapi_read(r#"openapi(path = "/v1/openapi.json", title = "Documents API")"#),
        both
    );
}

#[test]
fn openapi_written_before_transports_reads_the_same() {
    assert_eq!(
        parse_arguments(written(r#"openapi, transports = ["http_rest"]"#)).unwrap(),
        parse_arguments(written(r#"transports = ["http_rest"], openapi"#)).unwrap()
    );
}

#[test]
fn the_document_is_served_at_the_path_written_or_at_openapi_json() {
    let served_at = |args: &str| openapi_read(args).unwrap().served_at();
    assert_eq!(served_at("openapi"), "/openapi.json");
    assert_eq!(served_at(r#"openapi(path = "/v1/spec")"#), "/v1/spec");
}

#[test]
fn an_openapi_path_without_a_leading_slash_is_refused_on_the_literal() {
    let refused = refusal(r#"transports = ["http_rest"], openapi(path = "openapi.json")"#);
    assert_eq!(
        refused.to_string(),
        "service_schema: `openapi(path = \"...\")` is a route, so it starts with `/`"
    );
    assert_eq!(
        refused.span().source_text().as_deref(),
        Some("\"openapi.json\"")
    );
}

#[test]
fn an_unknown_openapi_key_is_refused_on_the_key() {
    let refused = refusal(r#"transports = ["http_rest"], openapi(version = "1")"#);
    assert_eq!(
        refused.to_string(),
        "service_schema: unknown `openapi` argument\n       \
         the arguments are `title` and `path`, each written `name = \"...\"`"
    );
    assert_eq!(refused.span().source_text().as_deref(), Some("version"));
}

#[test]
fn an_openapi_key_written_twice_is_refused_on_the_second() {
    for (args, key) in [
        (r#"openapi(title = "A", title = "B")"#, "title"),
        (r#"openapi(path = "/a", path = "/b")"#, "path"),
    ] {
        let refused = refusal(args);
        assert_eq!(
            refused.to_string(),
            format!(
                "service_schema: `{key}` is written twice in `openapi(...)`\n       \
                 write it once"
            ),
            "for {args}"
        );
        assert_eq!(
            refused.span().source_text().as_deref(),
            Some(key),
            "for {args}"
        );
    }
}

/// The groups `mcp(groups(...))` reads into, each as the name written and the text after `=`.
fn groups_read(args: &str) -> Vec<(String, Option<String>)> {
    parse_arguments(written(args))
        .unwrap()
        .groups
        .iter()
        .map(|group| {
            (
                group.name.to_string(),
                group.description.as_ref().map(LitStr::value),
            )
        })
        .collect()
}

#[test]
fn one_group_with_a_description_is_read() {
    assert_eq!(
        groups_read(r#"mcp(groups(lookups = "Finds a document by its identifier."))"#),
        vec![(
            "lookups".to_owned(),
            Some("Finds a document by its identifier.".to_owned())
        )]
    );
}

#[test]
fn two_groups_are_read_in_the_order_written() {
    assert_eq!(
        groups_read(r#"mcp(groups(exports, lookups = "Finds a document."))"#),
        vec![
            ("exports".to_owned(), None),
            ("lookups".to_owned(), Some("Finds a document.".to_owned()))
        ]
    );
}

#[test]
fn a_group_with_no_description_reads_none() {
    assert_eq!(
        groups_read("mcp(groups(lookups))"),
        vec![("lookups".to_owned(), None)]
    );
}

#[test]
fn skills_and_groups_read_the_same_in_either_order() {
    let forward = parse_arguments(written(
        r#"mcp(skills = "skills", groups(lookups = "Finds a document."))"#,
    ))
    .unwrap();
    let reversed = parse_arguments(written(
        r#"mcp(groups(lookups = "Finds a document."), skills = "skills")"#,
    ))
    .unwrap();
    assert_eq!(forward, reversed);
    assert_eq!(
        forward.skills.as_ref().map(LitStr::value),
        Some("skills".to_owned())
    );
}

#[test]
fn a_group_list_that_breaks_its_own_rules_is_refused_on_the_offending_entry() {
    for (args, reason, spanned) in [
        ("mcp(groups)", "it holds no group", "groups"),
        ("mcp(groups())", "it holds no group", "groups"),
        (
            "mcp(groups(lookups, lookups))",
            "`lookups` is written twice",
            "lookups",
        ),
        (
            r#"mcp(groups(lookups = ""))"#,
            "`lookups` has an empty description; write the text, or leave `= \"\"` out",
            "\"\"",
        ),
        (
            "mcp(groups(lookups), groups(exports))",
            "`groups` is written twice",
            "groups",
        ),
    ] {
        let refused = refusal(args);
        assert_eq!(
            refused.to_string(),
            format!(
                "service_schema: `mcp(groups(...))` names each group once, as `lookups` or \
                 `lookups = \"<what the group holds>\"`\n       {reason}"
            ),
            "for {args}"
        );
        assert_eq!(
            refused.span().source_text().as_deref(),
            Some(spanned),
            "for {args}"
        );
    }
}
