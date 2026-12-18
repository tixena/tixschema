//! The tests of `serve`, `serve_http` and `answer_http` of a module whose service declares
//! `mcp(skill_source)`, run on each such dispatcher, so that every function it emits is used.

/// The HTTP request of `message`, built for `$module`.
macro_rules! posted_to {
    ($module:ident, $message:expr) => {{
        let from = post($message);
        $module::McpHttpRequest::new(
            from.method().to_owned(),
            from.path().to_owned(),
            from.headers().to_vec(),
            from.body().to_vec(),
        )
    }};
}

/// One module's `serve` and `serve_http` on an endpoint, and `answer_http` with the scopes the
/// caller holds, each with the two tools first.
macro_rules! serves_the_two_tools_through {
    ($name:ident, $module:ident, $schema:ident $(, $groups:ident)?) => {
        mod $name {
            use super::*;

            static ENDPOINT: $module::McpEndpoint = $module::McpEndpoint::new(
                &[crate::$schema::MCP_NAMES],
                &[$module::catalog]
                $(, &[crate::$schema::$groups])?
            );

            fn route<'request>(
                ctx: &'request Account,
                part: usize,
                method: &'request str,
                params: &'request Value,
            ) -> core::pin::Pin<Box<dyn core::future::Future<Output = Option<Result<Value, Value>>> + Send + 'request>> {
                Box::pin(async move {
                    match part {
                        0 => $module::route(method, params, &Workshop, ctx).await,
                        _ => None,
                    }
                })
            }

            fn listed_names(text: &str) -> Vec<String> {
                tool_names(&serde_json::from_str(text).unwrap())
            }

            #[test]
            fn serve_lists_the_two_tools() {
                let account = Account::of("ana", &shelf());
                let lines = Lines::default();
                let text = block_on($module::serve(
                    &request(&id(1), "tools/list", json!({})).to_string(),
                    "Workshop",
                    None,
                    &ENDPOINT,
                    |call| {
                        call.progress(0.0_f64, None, None);
                        account.clone()
                    },
                    $module::McpHost::new(&$module::McpInFlight::default(), &lines),
                    &route,
                ))
                .unwrap();
                assert!(listed_names(&text).contains(&"mcp_read_skill".to_owned()));
            }

            #[test]
            fn serve_http_admits_or_denies_and_answer_http_keeps_the_scope_filter() {
                let account = Account::of("ana", &shelf());
                let oauth = $module::McpOAuth::new(
                    &["https://auth.example.com"],
                    "https://workshop.example.com/mcp",
                    "https://workshop.example.com/.well-known/oauth-protected-resource",
                    &["handbook:read"],
                );
                let settings = $module::McpHttpSettings::new(&[], Some(oauth));
                let server = $module::McpServer::new(&ENDPOINT, None, "Workshop");
                let listing = request(&id(1), "tools/list", json!({}));
                let serve = |denied: Option<&$module::McpDenied>| {
                    through(|stream: &Recorded| {
                        block_on($module::serve_http(
                            &posted_to!($module, &listing),
                            &settings,
                            stream,
                            &server,
                            async |asked: &$module::McpHttpRequest, call: $module::McpCall| {
                                assert_ne!(asked.headers().len(), 0);
                                assert_eq!(asked.mcp_name(), None);
                                call.progress(1.0_f64, None, None);
                                denied.map_or_else(
                                    || Ok($module::McpAdmitted::named(account.clone(), "Workshop-ana".to_owned())),
                                    |refused| Err(refused.clone()),
                                )
                            },
                            &route,
                        ))
                    })
                };
                let admitted = serve(None);
                assert_eq!(admitted.status(), 200);
                let rebuilt = $module::McpHttpResponse::new(
                    admitted.status(),
                    admitted.headers().to_vec(),
                    admitted.body().to_vec(),
                );
                assert_eq!(rebuilt, admitted);
                for denied in [
                    $module::McpDenied::NoValidCredentials { scope: None },
                    $module::McpDenied::InsufficientScope { scope: "handbook:read".to_owned() },
                    $module::McpDenied::Forbidden,
                ] {
                    assert!(matches!(serve(Some(&denied)).status(), 401 | 403), "{denied:?}");
                }
                let scoped = |held: Vec<String>| {
                    let answered = through(|stream: &Recorded| {
                        block_on($module::answer_http(
                            &posted_to!($module, &listing),
                            &settings,
                            stream,
                            &Workshop,
                            async |_asked: &$module::McpHttpRequest, _call: $module::McpCall| {
                                Ok($module::McpAdmitted::new(account.clone()).with_scopes(held.clone()))
                            },
                        ))
                    });
                    listed_names(core::str::from_utf8(answered.body()).unwrap())
                };
                assert!(scoped(Vec::new()).contains(&"mcp_list_skills".to_owned()));
            }
        }
    };
}
