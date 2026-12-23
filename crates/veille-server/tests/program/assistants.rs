//! What a coding assistant reads.
use crate::installation::{Installation, wait};
use reqwest::{
    Method, StatusCode,
    blocking::{RequestBuilder, Response},
    header::{ACCEPT, AUTHORIZATION, ORIGIN},
};
use serde_json::{Value, json};

/// The header that `veille mcp` gives to an assistant.
fn token(veille: &Installation) -> String {
    let settings: Value = serde_json::from_str(&veille.print(&["mcp"])).unwrap();
    let ours = &settings["mcpServers"]["veille"];
    let port = veille.setting("VEILLE_LISTEN").rsplit_once(':').unwrap().1;
    assert_eq!(ours["url"], format!("http://localhost:{port}/mcp"));
    ours["headers"]["Authorization"].as_str().unwrap().into()
}

fn question(veille: &Installation, method: &str, params: &Value) -> RequestBuilder {
    let body = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
    veille
        .anonymous(Method::POST, "/mcp")
        .header(ACCEPT, "application/json, text/event-stream")
        .json(&body)
}

fn ask(veille: &Installation, token: &str, method: &str, params: &Value) -> Value {
    let response = question(veille, method, params).header(AUTHORIZATION, token);
    let response = response.send().unwrap();
    assert_eq!(response.status(), StatusCode::OK, "{method}");
    response.json::<Value>().unwrap()["result"].take()
}

/// The text of a tool, and whether it failed.
fn call(veille: &Installation, token: &str, tool: &str, arguments: &Value) -> (String, bool) {
    let params = json!({"name": tool, "arguments": arguments});
    let result = ask(veille, token, "tools/call", &params);
    let text = result["content"][0]["text"].as_str().unwrap();
    (text.into(), result["isError"] == true)
}

fn read(veille: &Installation, token: &str, tool: &str, arguments: &Value) -> Value {
    let (text, failed) = call(veille, token, tool, arguments);
    assert!(!failed, "{tool}: {text}");
    serde_json::from_str(&text).unwrap()
}

#[test]
fn an_assistant_enters_with_its_own_token_only() {
    let veille = Installation::new();
    let _running = veille.start();
    let list = |header: Option<&str>| -> Response {
        let request = question(&veille, "tools/list", &json!({}));
        let request = header.into_iter().fold(request, |request, value| {
            request.header(AUTHORIZATION, value)
        });
        request.send().unwrap()
    };
    let refused = StatusCode::UNAUTHORIZED;
    // Closed until someone asks for it.
    let relay = format!("Bearer {}", veille.read("data/relay.key"));
    for header in [None, Some("Bearer "), Some(relay.as_str())] {
        assert_eq!(list(header).status(), refused, "{header:?}");
    }
    let token = token(&veille);
    let answer = list(Some(&token));
    assert_eq!(answer.status(), StatusCode::OK);
    assert_eq!(answer.headers()["cache-control"], "no-store");
    assert_eq!(answer.headers()["x-content-type-options"], "nosniff");
    // Asked again, the first assistant keeps its access.
    assert_eq!(self::token(&veille), token);
    // Neither secret opens the door of the other.
    let page = veille.anonymous(Method::GET, "/api/issues");
    let page = page.header(AUTHORIZATION, &token).send().unwrap();
    assert_eq!(page.status(), refused);
    let password = veille.request(Method::POST, "/mcp").send().unwrap();
    assert_eq!(password.status(), refused);
    let elsewhere = question(&veille, "tools/list", &json!({}))
        .header(AUTHORIZATION, &token)
        .header(ORIGIN, "https://elsewhere.test");
    assert_eq!(elsewhere.send().unwrap().status(), StatusCode::FORBIDDEN);

    veille.print(&["mcp", "--revoke"]);
    assert_eq!(list(Some(&token)).status(), refused);
    veille.print(&["mcp", "--revoke"]);
    assert_ne!(self::token(&veille), token);
}

#[test]
fn an_assistant_goes_from_an_issue_to_its_trace() {
    let veille = Installation::new();
    let _running = veille.start();
    let token = token(&veille);
    let version = json!({"protocolVersion": "2025-06-18", "capabilities": {},
        "clientInfo": {"name": "test", "version": "1"}});
    let welcome = ask(&veille, &token, "initialize", &version);
    assert_eq!(welcome["serverInfo"]["name"], "veille");
    let tools = ask(&veille, &token, "tools/list", &json!({}));
    for tool in tools["tools"].as_array().unwrap() {
        assert_eq!(tool["annotations"]["readOnlyHint"], true, "{tool}");
    }

    veille.agent().fail_job("ImportOrders");
    veille.agent().send("GET /orders");
    let nothing = json!({});
    let read = |tool: &str, arguments: &Value| read(&veille, &token, tool, arguments);
    wait("the issue is not found", 20, || {
        read("list_issues", &nothing)["total"] == 1
    });
    let issue = &read("list_issues", &nothing)["first"][0];
    assert_eq!(issue["label"], "ImportOrders");
    let resolved = read("list_issues", &json!({"state": "resolved"}));
    assert_eq!(resolved, json!({"total": 0, "first": []}));
    let page = read("get_issue", &json!({"id": issue["id"]}));
    assert_eq!(page["issue"]["label"], "ImportOrders");
    let trace = json!({"id": page["occurrences"][0]["trace_id"]});
    let trace = read("get_trace", &trace);
    assert_eq!(trace["first"][0]["label"], "ImportOrders");
    assert_eq!(trace["first"][0]["details"][0]["times"], 3);

    let last_hour = json!({"period": "1h"});
    let routes = read("slow_routes", &last_hour);
    assert_eq!(routes["first"][0]["label"], "GET /orders");
    let queries = read("slow_queries", &last_hour);
    assert_eq!(queries["first"][0]["hits"], 6);

    for (tool, arguments, reason) in [
        ("get_issue", json!({"id": 99}), "No issue"),
        ("get_trace", json!({"id": "99"}), "does not exist"),
        ("get_trace", json!({"id": "x"}), "trace_id"),
    ] {
        let (text, failed) = call(&veille, &token, tool, &arguments);
        assert!(failed && text.contains(reason), "{text}");
    }
}

#[test]
fn an_assistant_says_which_application_it_reads() {
    let veille = Installation::new();
    let _running = veille.start();
    let token = token(&veille);
    veille.agent().send_from("Shop", "GET /shop");
    veille.agent().send_from("Blog", "GET /blog");
    let routes = |arguments: Value| call(&veille, &token, "slow_routes", &arguments);
    let mut last = String::new();
    wait("the route is not stored", 15, || {
        last = routes(json!({"application": "Blog"})).0;
        last.contains("GET /blog")
    });
    assert!(!last.contains("GET /shop"));
    for arguments in [json!({}), json!({"application": "Forum"})] {
        let (text, failed) = routes(arguments);
        assert!(failed && text.contains("\"Shop\", \"Blog\""), "{text}");
    }
}
