//! What a coding assistant reads.
use crate::installation::{Installation, wait};
use reqwest::{
    Method, StatusCode,
    blocking::{RequestBuilder, Response},
    header::{ACCEPT, AUTHORIZATION, HOST, ORIGIN},
};
use serde_json::{Value, json};
use std::{
    fs, thread,
    time::{SystemTime, UNIX_EPOCH},
};

const TOOLS: [&str; 5] = [
    "get_issue",
    "get_trace",
    "list_issues",
    "slow_queries",
    "slow_routes",
];

fn question(veille: &Installation, method: &str, params: &Value) -> RequestBuilder {
    let body = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
    veille
        .anonymous(Method::POST, "/mcp")
        .header(ACCEPT, "application/json, text/event-stream")
        .json(&body)
}

/// Set up with what `veille mcp` prints.
struct Assistant<'a> {
    veille: &'a Installation,
    authorization: String,
}

impl<'a> Assistant<'a> {
    fn of(veille: &'a Installation) -> Self {
        let settings: Value = serde_json::from_str(&veille.print(&["mcp"])).unwrap();
        let ours = &settings["mcpServers"]["veille"];
        let port = veille.setting("VEILLE_LISTEN").rsplit_once(':').unwrap().1;
        assert_eq!(ours["type"], "http");
        assert_eq!(ours["url"], format!("http://127.0.0.1:{port}/mcp"));
        let authorization = ours["headers"]["Authorization"].as_str().unwrap().into();
        Self {
            veille,
            authorization,
        }
    }

    fn question(&self, method: &str, params: &Value) -> RequestBuilder {
        question(self.veille, method, params).header(AUTHORIZATION, &self.authorization)
    }

    fn ask(&self, method: &str, params: &Value) -> Value {
        let response = self.question(method, params).send().unwrap();
        assert_eq!(response.status(), StatusCode::OK, "{method}");
        response.json::<Value>().unwrap()["result"].take()
    }

    /// The text of a tool, and whether it failed.
    fn call(&self, tool: &str, arguments: &Value) -> (String, bool) {
        let result = self.ask("tools/call", &json!({"name": tool, "arguments": arguments}));
        let text = result["content"][0]["text"].as_str().unwrap();
        (text.into(), result["isError"] == true)
    }

    fn read(&self, tool: &str, arguments: &Value) -> Value {
        let (text, failed) = self.call(tool, arguments);
        assert!(!failed, "{tool}: {text}");
        serde_json::from_str(&text).unwrap()
    }

    fn rows(&self, tool: &str, arguments: &Value) -> Vec<Value> {
        self.read(tool, arguments)["rows"]
            .as_array()
            .unwrap()
            .clone()
    }

    fn assert_refused(&self, tool: &str, arguments: &Value, reason: &str) {
        let (text, failed) = self.call(tool, arguments);
        assert!(failed && text.contains(reason), "{tool}: {text}");
    }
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
        let answer = list(header);
        assert_eq!(answer.status(), refused, "{header:?}");
        assert_eq!(answer.headers()["www-authenticate"], "Bearer");
    }
    let token = Assistant::of(&veille).authorization;
    let answer = list(Some(&token));
    assert_eq!(answer.status(), StatusCode::OK);
    assert_eq!(answer.headers()["cache-control"], "no-store");
    assert_eq!(answer.headers()["x-content-type-options"], "nosniff");
    // Asked again, the first assistant keeps its access.
    assert_eq!(Assistant::of(&veille).authorization, token);
    // Neither secret opens the door of the other.
    let page = veille.anonymous(Method::GET, "/api/issues");
    let page = page.header(AUTHORIZATION, &token).send().unwrap();
    assert_eq!(page.status(), refused);
    let password = veille.request(Method::POST, "/mcp").send().unwrap();
    assert_eq!(password.status(), refused);

    let revoke = || veille.print(&["mcp", "--revoke"]);
    assert_eq!(revoke(), "The assistants no longer have access.\n");
    assert_eq!(list(Some(&token)).status(), refused);
    let nothing = revoke();
    assert!(
        nothing.starts_with("No assistant had access here."),
        "{nothing}"
    );
    assert!(nothing.contains("VEILLE_ASSISTANT_KEY"), "{nothing}");
    assert_ne!(Assistant::of(&veille).authorization, token);
}

#[test]
fn a_chosen_token_replaces_ours_and_is_revoked_where_it_was_chosen() {
    let mut veille = Installation::new();
    let status = |veille: &Installation, token: &str| {
        let request = question(veille, "tools/list", &json!({}));
        request
            .header(AUTHORIZATION, token)
            .send()
            .unwrap()
            .status()
    };
    let running = veille.start();
    let ours = Assistant::of(&veille).authorization;
    running.stop();

    let key = "0123456789abcdef".repeat(4);
    veille = veille.with("VEILLE_ASSISTANT_KEY", &key);
    let _running = veille.start();
    let chosen = Assistant::of(&veille).authorization;
    assert_eq!(chosen, format!("Bearer {key}"));
    assert_eq!(status(&veille, &chosen), StatusCode::OK);
    assert_eq!(status(&veille, &ours), StatusCode::UNAUTHORIZED);

    let output = veille.run(&["mcp", "--revoke"]);
    let error = String::from_utf8(output.stderr).unwrap();
    assert!(!output.status.success());
    assert!(error.contains("VEILLE_ASSISTANT_KEY"), "{error}");
    // Ours does not come back once the setting is removed.
    assert!(!veille.path("data/assistant.key").exists());
}

#[test]
fn an_access_that_cannot_be_closed_is_not_said_closed() {
    let veille = Installation::new();
    let _running = veille.start();
    fs::create_dir(veille.path("data/assistant.key")).unwrap();
    let output = veille.run(&["mcp", "--revoke"]);
    assert!(!output.status.success(), "{output:?}");
}

#[test]
fn a_question_comes_by_any_domain_name_but_not_from_a_page() {
    let veille = Installation::new();
    let _running = veille.start();
    let assistant = Assistant::of(&veille);
    let status = |size: usize, origin: Option<&str>| {
        let padding = json!({"_meta": {"padding": "x".repeat(size)}});
        let request = assistant.question("tools/list", &padding);
        let request = request.header(HOST, "veille.example.test");
        let request = origin
            .into_iter()
            .fold(request, |request, value| request.header(ORIGIN, value));
        request.send().unwrap().status()
    };
    assert_eq!(status(0, None), StatusCode::OK);
    assert_eq!(status(64 << 10, None), StatusCode::PAYLOAD_TOO_LARGE);
    // The second one is what a page sees once its domain name leads to Veille.
    for origin in ["https://elsewhere.test", "http://veille.example.test"] {
        assert_eq!(status(0, Some(origin)), StatusCode::FORBIDDEN, "{origin}");
    }
}

#[test]
fn the_tools_say_what_they_do_and_accept() {
    let veille = Installation::new();
    let _running = veille.start();
    let assistant = Assistant::of(&veille);
    let version = json!({"protocolVersion": "2025-06-18", "capabilities": {},
        "clientInfo": {"name": "test", "version": "1"}});
    let welcome = assistant.ask("initialize", &version);
    assert_eq!(welcome["serverInfo"]["name"], "veille");
    let tools = assistant.ask("tools/list", &json!({}));
    let tools = tools["tools"].as_array().unwrap();
    assert!(tools.iter().map(|tool| &tool["name"]).eq(TOOLS));
    for tool in tools {
        assert_eq!(tool["annotations"]["readOnlyHint"], true, "{tool}");
        let application = &tool["inputSchema"]["properties"]["application"];
        let application = application["description"].as_str().unwrap();
        assert!(application.contains("several"), "{tool}");
    }
    let choices = |tool: usize, name: &str| &tools[tool]["inputSchema"]["properties"][name]["enum"];
    assert_eq!(*choices(2, "state"), json!(["todo", "resolved", "ignored"]));
    assert_eq!(*choices(4, "period"), json!(["1h", "24h", "7d", "30d"]));

    for (tool, arguments, reason) in [
        ("get_issue", json!({"id": 99}), "No issue"),
        ("get_trace", json!({"id": "99"}), "does not exist"),
        ("get_trace", json!({"id": "x"}), "trace_id"),
        // Ignored, it would give the wrong issues.
        ("list_issues", json!({"status": "resolved"}), "`state`"),
    ] {
        assistant.assert_refused(tool, &arguments, reason);
    }
}

#[test]
fn an_assistant_goes_from_an_issue_to_its_trace() {
    let veille = Installation::new();
    let _running = veille.start();
    let assistant = Assistant::of(&veille);
    veille.agent().fail_job("ImportOrders");
    wait("the issue is not found", 20, || {
        !assistant.rows("list_issues", &json!({})).is_empty()
    });
    let issues = assistant.read("list_issues", &json!({}));
    assert_eq!(issues["more"], false);
    let issue = &issues["rows"][0];
    assert_eq!(issue["label"], "ImportOrders");
    assert_eq!(issue["state"], "todo");
    let resolved = assistant.rows("list_issues", &json!({"state": "resolved"}));
    assert!(resolved.is_empty(), "{resolved:?}");
    let page = assistant.read("get_issue", &json!({"id": issue["id"]}));
    assert_eq!(page["issue"]["label"], "ImportOrders");
    let trace = json!({"id": page["occurrences"]["rows"][0]["trace_id"]});
    let trace = assistant.rows("get_trace", &trace);
    assert_eq!(trace[0]["label"], "ImportOrders");
    assert_eq!(trace[0]["details"]["rows"][0]["times"], 3);
}

#[test]
fn an_error_keeps_its_text_and_the_log_before_it() {
    let veille = Installation::new();
    let _running = veille.start();
    let assistant = Assistant::of(&veille);
    let thrown = json!({"exception_class": "LogicException", "message": "No stock",
        "stack": "app/Stock.php:12"});
    let mut values = thrown.clone();
    values["trace_id"] = json!(7);
    values["entry_id"] = json!(8);
    // Kept, with an exception.
    values["flags"] = json!(1 | 4);
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    let now = u64::try_from(now.as_micros()).unwrap();
    values["start_us"] = json!(now);
    let line = json!({"trace_id": 7, "entry_id": 8, "start_us": now + 1,
        "label": "Stock is low, one left"});
    veille.agent().send_logged("GET /broken", &values, &line);
    // The rest of the log would hide it, and only the dashboard shows the data of its lines.
    let after = json!({"trace_id": 7, "entry_id": 8, "label": "Page rendered"});
    veille.agent().log(&after);
    let mut whole = line.clone();
    whole["label"] = json!("Stock is low, one left order=290255");
    veille.agent().log(&whole);
    wait("the route is not stored", 15, || {
        veille.hits("GET /broken") == 1
    });
    let trace = assistant.rows("get_trace", &json!({"id": "7"}));
    for (name, text) in thrown.as_object().unwrap() {
        assert_eq!(trace[0][name], *text);
    }
    let line =
        json!({"start_us": now + 1, "level": "warning", "message": "Stock is low, one left"});
    let log = json!({"rows": [line], "more": false});
    assert_eq!(trace[0]["log"], log);
    wait("the issue is not found", 20, || {
        !assistant.rows("list_issues", &json!({})).is_empty()
    });
    let issues = assistant.rows("list_issues", &json!({}));
    let id = &issues[0]["id"];
    wait("the whole log is not stored", 15, || {
        let page = veille.json(&format!("/api/issues/{id}"));
        page["log"][0]["whole"]["message"] == whole["label"]
    });
    let page = assistant.read("get_issue", &json!({"id": id}));
    assert_eq!(page["log"], log);
}

#[test]
fn an_assistant_says_which_application_it_reads() {
    let veille = Installation::new();
    let _running = veille.start();
    let assistant = Assistant::of(&veille);
    veille.agent().send_from("Shop", "GET /shop");
    veille.agent().send_from("Blog", "GET /blog");
    let mut routes = Vec::new();
    wait("the route is not stored", 15, || {
        let blog = json!({"application": "Blog"});
        let (text, failed) = assistant.call("slow_routes", &blog);
        if !failed {
            routes = serde_json::from_str::<Value>(&text).unwrap()["rows"]
                .as_array()
                .unwrap()
                .clone();
        }
        !routes.is_empty()
    });
    assert!(routes.iter().map(|route| &route["label"]).eq(["GET /blog"]));
    for (tool, arguments) in [
        ("list_issues", json!({})),
        ("get_issue", json!({"id": 1})),
        ("get_trace", json!({"id": "1"})),
        ("slow_routes", json!({"application": "Forum"})),
        ("slow_queries", json!({})),
    ] {
        assistant.assert_refused(tool, &arguments, "\"Shop\", \"Blog\"");
    }
}

#[test]
fn a_list_has_the_slowest_rows_first_and_says_that_others_are_left_out() {
    let veille = Installation::new();
    let _running = veille.start();
    let assistant = Assistant::of(&veille);
    for n in 1..=31 {
        let lasting = json!({"duration_us": n * 100_000});
        veille.agent().send_with(&format!("GET /{n}"), &lasting);
    }
    wait("the routes are not stored", 15, || {
        (1..=31).all(|n| veille.hits(&format!("GET /{n}")) == 1)
    });
    let routes = assistant.read("slow_routes", &json!({}));
    assert_eq!(routes["more"], true);
    let routes = routes["rows"].as_array().unwrap();
    let expected = (2..=31).rev().map(|n| format!("GET /{n}"));
    assert!(
        routes
            .iter()
            .map(|route| &route["label"])
            .eq(expected.collect::<Vec<_>>().iter())
    );
    let trace = json!({"id": routes[0]["trace_id"]});
    assert_eq!(assistant.rows("get_trace", &trace)[0]["label"], "GET /31");
}

#[test]
fn an_assistant_looks_back_as_far_as_it_asks() {
    let veille = Installation::new();
    let running = veille.start();
    let assistant = Assistant::of(&veille);
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    let old = json!({"start_us": (now.as_secs() - 7200) * 1_000_000, "trace_id": 7});
    veille.agent().send_with("GET /old", &old);
    wait("the entry is not stored", 15, || {
        veille.json("/api/traces/7") != json!([])
    });
    // The hours that are over are computed at the start.
    running.stop();
    let _running = veille.start();
    for tool in ["slow_routes", "slow_queries"] {
        let count = |asked: Value| assistant.rows(tool, &asked).len();
        assert_eq!(count(json!({"period": "1h"})), 0, "{tool}");
        assert_eq!(count(json!({})), 1, "{tool}");
    }
}

/// An assistant reads several things together, and a refusal would tell it nothing.
#[test]
fn calls_sent_together_wait_for_their_turn() {
    let veille = Installation::new();
    let _running = veille.start();
    let assistant = Assistant::of(&veille);
    thread::scope(|scope| {
        for _ in 0..20 {
            scope.spawn(|| assistant.read("slow_queries", &json!({})));
        }
    });
}
