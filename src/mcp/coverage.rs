//! Everything kite's app can do through `/api` can also be done over MCP.
//! [`API`] names the tool for each route, and the test below fails when a
//! route has no line here, or a line names a tool kite doesn't have.

/// Each API route (method and path) and the MCP tool that does the same,
/// or why none is needed.
pub const API: &[(&str, &str, Cover)] = &[
    (
        "GET",
        "/api/me",
        Cover::NotNeeded("who is signed in; MCP calls come signed in"),
    ),
    ("GET", "/api/settings", Cover::Tool("list_settings")),
    ("PATCH", "/api/settings", Cover::Tool("change_settings")),
    ("GET", "/api/interests", Cover::Tool("list_interests")),
    ("POST", "/api/interests", Cover::Tool("add_interest")),
    ("PUT", "/api/interests/order", Cover::Tool("rank_interests")),
    (
        "PATCH",
        "/api/interests/{id}",
        Cover::Tool("change_interest"),
    ),
    (
        "DELETE",
        "/api/interests/{id}",
        Cover::Tool("remove_interest"),
    ),
    ("GET", "/api/sources", Cover::Tool("list_sources")),
    ("POST", "/api/sources", Cover::Tool("add_source")),
    ("PATCH", "/api/sources/{id}", Cover::Tool("change_source")),
    ("DELETE", "/api/sources/{id}", Cover::Tool("remove_source")),
    ("POST", "/api/sources/{id}/run", Cover::Tool("read_source")),
    ("POST", "/api/shared", Cover::Tool("share_link")),
    ("GET", "/api/ideas", Cover::Tool("list_ideas")),
    (
        "POST",
        "/api/ideas/{id}/dismiss",
        Cover::Tool("dismiss_idea"),
    ),
    (
        "DELETE",
        "/api/ideas/{id}/dismiss",
        Cover::Tool("restore_idea"),
    ),
    ("POST", "/api/ideas/run", Cover::Tool("run_ideas")),
    ("GET", "/api/analysis", Cover::Tool("analysis_status")),
    (
        "POST",
        "/api/items/{id}/analyze-again",
        Cover::Tool("analyze_again"),
    ),
    ("POST", "/api/analysis/run", Cover::Tool("run_analysis")),
    ("GET", "/api/feed", Cover::Tool("read_feed")),
    ("GET", "/api/feed/counts", Cover::Tool("feed_counts")),
    ("GET", "/api/items/{id}", Cover::Tool("get_item")),
    ("PATCH", "/api/items/{id}", Cover::Tool("mark_item")),
];

/// How a route is covered over MCP.
#[derive(Debug)]
pub enum Cover {
    /// This tool does the same.
    Tool(&'static str),
    /// No tool is needed, and why.
    NotNeeded(&'static str),
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mcp::tools::TOOLS;

    /// The files that add routes, as `lib.rs` merges them.
    const FILES: &[(&str, &str)] = &[
        ("lib", include_str!("../lib.rs")),
        ("settings", include_str!("../settings.rs")),
        ("interests", include_str!("../interests.rs")),
        ("sources", include_str!("../sources.rs")),
        ("shared", include_str!("../shared.rs")),
        ("mcp", include_str!("mod.rs")),
        ("ideas", include_str!("../ideas.rs")),
        ("analysis", include_str!("../analysis.rs")),
        ("analyzer", include_str!("../analyzer.rs")),
        ("ideas_job", include_str!("../ideas_job.rs")),
        ("feed_api", include_str!("../feed_api.rs")),
    ];

    /// The routes a file adds outside its tests: method and path.
    fn routes_in(text: &str) -> Vec<(String, String)> {
        // Leave out the file's test module, where test servers add routes.
        let code = text
            .split("\n#[cfg(test)]\nmod tests")
            .next()
            .and_then(|t| t.split("\n#[cfg(test)]\npub(crate) mod tests").next())
            .unwrap_or_default();
        let mut found = Vec::new();
        for part in code.split(".route(").skip(1) {
            let Some(start) = part.find('"') else {
                continue;
            };
            let rest = &part[start + 1..];
            let Some(end) = rest.find('"') else { continue };
            let path = &rest[..end];
            // The handlers run to the route call's closing parenthesis.
            let mut depth = 1;
            let mut until = rest.len();
            for (i, ch) in rest[end + 1..].char_indices() {
                match ch {
                    '(' => depth += 1,
                    ')' => {
                        depth -= 1;
                        if depth == 0 {
                            until = end + 1 + i;
                            break;
                        }
                    }
                    _ => {}
                }
            }
            let handlers = &rest[end + 1..until];
            for method in ["get", "post", "put", "patch", "delete"] {
                let called = handlers
                    .match_indices(&format!("{method}("))
                    .any(|(at, _)| {
                        at == 0
                            || !handlers[..at]
                                .chars()
                                .next_back()
                                .is_some_and(|c| c.is_alphanumeric() || c == '_')
                    });
                if called {
                    found.push((method.to_uppercase(), path.to_owned()));
                }
            }
        }
        found
    }

    #[test]
    fn every_api_route_has_a_tool() {
        let merged: Vec<&str> = FILES[0]
            .1
            .split(".merge(")
            .skip(1)
            .filter_map(|m| m.split("::routes()").next())
            .filter(|m| !m.contains(|c: char| !c.is_alphanumeric() && c != '_'))
            .collect();
        for m in &merged {
            assert!(
                FILES.iter().any(|(name, _)| name == m),
                "lib.rs merges {m}::routes(); add {m}.rs to FILES"
            );
        }

        let mut routes: Vec<(String, String)> = FILES
            .iter()
            .flat_map(|(_, text)| routes_in(text))
            .filter(|(_, path)| path.starts_with("/api/"))
            .collect();
        routes.sort();
        routes.dedup();
        assert!(routes.len() >= 20, "found only {routes:?}");
        for (method, path) in &routes {
            assert!(
                API.iter().any(|(m, p, _)| m == method && p == path),
                "{method} {path} has no MCP tool: add one, and a line to coverage::API"
            );
        }
        for (method, path, cover) in API {
            assert!(
                routes.iter().any(|(m, p)| m == method && p == path),
                "coverage::API names {method} {path}, which kite doesn't have"
            );
            if let Cover::Tool(name) = cover {
                assert!(
                    TOOLS.iter().any(|t| t.name == *name),
                    "{method} {path} names a tool kite doesn't have: {name}"
                );
            }
        }
    }

    #[test]
    fn writes_need_a_writing_tool() {
        for (method, path, cover) in API {
            if let Cover::Tool(name) = cover {
                let tool = TOOLS.iter().find(|t| t.name == *name).unwrap();
                assert_eq!(
                    tool.writes,
                    *method != "GET",
                    "{name} ({method} {path}) should be read-only exactly when the route only reads"
                );
            }
        }
    }
}
