//! What a browser sees.
use crate::installation::{Installation, wait};
use reqwest::{
    Method, StatusCode,
    blocking::{RequestBuilder, Response},
    header::{
        ACCEPT_ENCODING, AUTHORIZATION, CACHE_CONTROL, CONTENT_ENCODING, CONTENT_TYPE, HeaderName,
        ORIGIN, WWW_AUTHENTICATE,
    },
};
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader},
    net::TcpStream,
    time::Duration,
};

fn header(response: &Response, name: impl AsRef<str>) -> &str {
    let value = response.headers().get(name.as_ref());
    value.map_or("", |value| value.to_str().unwrap())
}

fn status(request: RequestBuilder) -> StatusCode {
    request.send().unwrap().status()
}

/// The next event of the live totals: its name, and its data.
fn next_event(stream: &mut impl BufRead) -> (String, Value) {
    let (mut name, mut data) = (String::new(), Value::Null);
    loop {
        let mut line = String::new();
        assert_ne!(
            stream.read_line(&mut line).unwrap(),
            0,
            "the stream has stopped"
        );
        match line.trim_end().split_once(": ") {
            Some(("event", text)) => name = text.into(),
            Some(("data", text)) => data = serde_json::from_str(text).unwrap(),
            Some(_) => panic!("{line}"),
            None => return (name, data),
        }
    }
}

#[test]
fn every_address_asks_for_the_password() {
    let veille = Installation::new();
    let _running = veille.start();
    let key = veille.read("data/relay.key");
    for path in [
        "/",
        "/api/routes",
        "/api/live",
        "/api/charts/routes",
        "/favicon.svg",
        "/nowhere",
    ] {
        for method in [Method::GET, Method::HEAD, Method::OPTIONS] {
            let anonymous = || veille.anonymous(method.clone(), path);
            assert_eq!(
                status(anonymous().bearer_auth(&key)),
                StatusCode::UNAUTHORIZED
            );
            let refused = anonymous().send().unwrap();
            assert_eq!(
                refused.status(),
                StatusCode::UNAUTHORIZED,
                "{method} {path}"
            );
            assert_eq!(header(&refused, WWW_AUTHENTICATE), "Basic realm=\"Veille\"");
        }
        // An intermediary could read a repeated header in another way.
        let twice = veille
            .request(Method::GET, path)
            .header(AUTHORIZATION, "Basic eA==");
        assert_eq!(status(twice), StatusCode::UNAUTHORIZED);
        let wrong = veille
            .anonymous(Method::GET, path)
            .basic_auth("veille", Some("wrong"));
        assert_eq!(status(wrong), StatusCode::UNAUTHORIZED);
    }
}

#[test]
fn every_answer_forbids_other_sites_to_use_it() {
    let veille = Installation::new();
    let _running = veille.start();
    for request in [
        veille.request(Method::GET, "/"),
        veille.request(Method::GET, "/api/routes"),
        veille.request(Method::GET, "/api/live"),
        veille.request(Method::GET, "/api/routes?period=2d"),
        veille.anonymous(Method::GET, "/"),
    ] {
        let response = request.send().unwrap();
        assert_eq!(
            header(&response, "cross-origin-resource-policy"),
            "same-origin"
        );
        assert_eq!(header(&response, "x-content-type-options"), "nosniff");
        assert_eq!(header(&response, "referrer-policy"), "no-referrer");
        assert_eq!(header(&response, "access-control-allow-origin"), "");
        let policy = header(&response, "content-security-policy");
        assert!(policy.contains("frame-ancestors 'none'"), "{policy}");
        assert_eq!(header(&response, "server"), "");
    }
}

#[test]
fn a_page_of_another_site_gets_no_answer() {
    let veille = Installation::new();
    let _running = veille.start();
    let site = HeaderName::from_static("sec-fetch-site");
    let from = |from: &str, path| status(veille.request(Method::GET, path).header(&site, from));
    for path in ["/api/log?q=word", "/api/issues", "/api/live"] {
        for other in ["same-site", "cross-site"] {
            assert_eq!(from(other, path), StatusCode::FORBIDDEN, "{other} {path}");
        }
        for own in ["same-origin", "none"] {
            assert_eq!(from(own, path), StatusCode::OK, "{own} {path}");
        }
    }
    // The link of an alert opens the page.
    assert_eq!(from("cross-site", "/issues/1"), StatusCode::OK);
}

#[test]
fn an_error_is_a_problem_in_json() {
    let veille = Installation::new();
    let _running = veille.start();
    for (path, expected) in [
        ("/api/routes?period=2d", 400),
        ("/api/issues?state=lost", 400),
        ("/api/charts/runs-job", 400),
        ("/api/charts/routes?key=x", 400),
        ("/api/runs/request/1", 400),
        ("/api/traces/x", 400),
        ("/api/nowhere", 400),
        ("/api/no/where", 404),
        ("/api/issues/1", 404),
        ("/api/issues/x", 400),
        ("/api/routes?app=x", 400),
        ("/api/routes?app=2", 404),
        ("/api/issues/1?app=2", 404),
        ("/api/log?period=2d", 400),
        ("/api/log?before=x", 400),
        ("/api/log?app=2", 404),
    ] {
        let response = veille.get(path);
        assert_eq!(response.status(), expected, "{path}");
        let types = response.headers().get_all(CONTENT_TYPE).iter();
        assert!(types.eq(["application/problem+json"]), "{path}");
        let problem: Value = response.json().unwrap();
        assert_eq!(problem["status"], expected, "{problem}");
        assert!(problem["title"].is_string(), "{problem}");
    }
    let refused = veille.anonymous(Method::GET, "/api/routes").send().unwrap();
    assert_eq!(header(&refused, CONTENT_TYPE), "application/problem+json");
    let method = status(veille.request(Method::POST, "/api/routes"));
    assert_eq!(method, StatusCode::METHOD_NOT_ALLOWED);
}

#[test]
fn every_list_starts_empty() {
    let veille = Installation::new();
    let _running = veille.start();
    let lists = [
        "exceptions",
        "n-plus-one",
        "routes",
        "slow-requests",
        "queries",
        "outgoing-requests",
        "losses",
    ];
    let lists = lists.map(|list| format!("/api/{list}"));
    let states = ["todo", "resolved", "ignored"].map(|state| format!("/api/issues?state={state}"));
    let others = ["/api/traces/1".into(), "/api/runs/job/1".into()];
    let none = json!([]);
    let no_issue = json!({"issues": [], "more": false});
    let rows = lists.iter().chain(&others).map(|path| (path, &none));
    for (path, empty) in rows.chain(states.iter().map(|path| (path, &no_issue))) {
        let response = veille.get(path);
        assert_eq!(
            header(&response, CONTENT_TYPE),
            "application/json",
            "{path}"
        );
        assert_eq!(header(&response, CACHE_CONTROL), "no-store");
        assert_eq!(&response.json::<Value>().unwrap(), empty, "{path}");
    }
    assert!(veille.json("/api/charts/routes")["points"].is_array());
    assert!(veille.json("/api/traffic")["todo"].is_array());
}

#[test]
fn an_issue_only_changes_from_the_dashboard_itself() {
    let veille = Installation::new();
    let _running = veille.start();
    let choose = |state: &str| {
        let request = veille.request(Method::PATCH, "/api/issues/1");
        request.json(&json!({"state": state}))
    };
    let known = StatusCode::NOT_FOUND;
    for state in ["todo", "resolved", "next_deployment", "ignored"] {
        assert_eq!(status(choose(state)), known, "{state}");
    }
    assert_eq!(status(choose("lost")), StatusCode::UNPROCESSABLE_ENTITY);
    let origin = format!("http://{}", veille.setting("VEILLE_LISTEN"));
    assert_eq!(status(choose("resolved").header(ORIGIN, &origin)), known);
    let site = HeaderName::from_static("sec-fetch-site");
    assert_eq!(
        status(choose("resolved").header(&site, "same-origin")),
        known
    );
    let refused = StatusCode::FORBIDDEN;
    for other in ["same-site", "cross-site"] {
        assert_eq!(status(choose("resolved").header(&site, other)), refused);
    }
    // A browser only sends the first header over an encrypted or local connection.
    for other in ["http://127.0.0.1", "http://example.test", "null"] {
        assert_eq!(
            status(choose("resolved").header(ORIGIN, other)),
            refused,
            "{other}"
        );
    }
    let erase = || veille.request(Method::DELETE, "/api/issues/1");
    assert_eq!(status(erase().header(ORIGIN, &origin)), known);
    assert_eq!(status(erase().header(&site, "cross-site")), refused);
    assert_eq!(status(erase().header(ORIGIN, "null")), refused);
    let user = |fingerprint| veille.request(Method::DELETE, &format!("/api/users/{fingerprint}"));
    assert_eq!(status(user("00ff00ff00ff00ff")), known);
    assert_eq!(status(user("1").header(&site, "cross-site")), refused);
    // Zero would be everyone who is not signed in.
    for wrong in ["0", "0000000000000000", "nobody", "-1", "10000000000000000"] {
        assert_eq!(status(user(wrong)), StatusCode::BAD_REQUEST, "{wrong}");
    }
    let body = veille
        .request(Method::PATCH, "/api/issues/1")
        .body("{\"state\":\"resolved\"}");
    assert_eq!(status(body), StatusCode::UNSUPPORTED_MEDIA_TYPE);
}

#[test]
fn a_connection_has_a_limited_head_and_a_limited_number_of_neighbors() {
    let veille = Installation::new();
    let _running = veille.start();
    let get = || veille.request(Method::GET, "/api/routes");
    let too_large = StatusCode::REQUEST_HEADER_FIELDS_TOO_LARGE;
    let many = (0..40).fold(get(), |request, n| request.header(format!("x-{n}"), "x"));
    assert_eq!(status(many), too_large);
    assert_eq!(
        status(get().header("x-long", "x".repeat(16 << 10))),
        too_large
    );
    assert_eq!(
        status(get().header("x-long", "x".repeat(8 << 10))),
        StatusCode::OK
    );

    let connect = |_| TcpStream::connect(veille.setting("VEILLE_LISTEN")).unwrap();
    let neighbors = (0..256).map(connect).collect::<Vec<_>>();
    let waiting = get().timeout(Duration::from_secs(1)).send();
    assert!(waiting.unwrap_err().is_timeout());
    drop(neighbors);
    assert_eq!(status(get()), StatusCode::OK);
}

#[test]
fn live_totals_are_shared_with_eight_screens() {
    let veille = Installation::new();
    let _running = veille.start();
    let live = || veille.request(Method::GET, "/api/live");
    // The answer to HEAD does not keep its seat.
    for _ in 0..9 {
        let head = veille.request(Method::HEAD, "/api/live").send().unwrap();
        assert_eq!(header(&head, CONTENT_TYPE), "text/event-stream");
        assert_eq!(head.status(), StatusCode::OK);
    }
    let mut screens = (0..8).map(|_| {
        let response = live().send().unwrap();
        assert_eq!(header(&response, CACHE_CONTROL), "no-store");
        BufReader::new(response)
    });
    let mut screens = screens.by_ref().collect::<Vec<_>>();
    let empty = json!({"accepted": 0, "stored": 0, "failed": 0, "lost": 0});
    for screen in &mut screens {
        assert_eq!(next_event(screen), (String::new(), empty.clone()));
    }
    assert_eq!(status(live()), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(next_event(&mut screens[0]), ("pulse".into(), Value::Null));
    assert!(veille.agent().send("GET /live"));
    let stored = |screen: &mut _| loop {
        let (_, totals) = next_event(&mut *screen);
        if totals["stored"] == 4 {
            return totals;
        }
    };
    assert_eq!(stored(&mut screens[1])["accepted"], 4);
    drop(screens);
    wait("a closed screen keeps its seat", 10, || {
        status(live()).is_success()
    });
}

#[test]
fn a_long_answer_is_compressed_for_who_accepts_it() {
    let veille = Installation::new();
    let _running = veille.start();
    let read = |path: &str| {
        let request = veille.request(Method::GET, path);
        request
            .header(ACCEPT_ENCODING, "gzip, br, zstd")
            .send()
            .unwrap()
    };
    assert_eq!(header(&read("/api/routes"), CONTENT_ENCODING), "");
    for n in 0..20 {
        assert!(veille.agent().send(&format!("GET /{n}")));
    }
    wait("the entries are not stored", 15, || {
        veille.hits("GET /19") == 1
    });
    assert_eq!(header(&read("/api/routes"), CONTENT_ENCODING), "zstd");
    assert_eq!(header(&veille.get("/api/routes"), CONTENT_ENCODING), "");
    let trace = &veille.json("/api/routes")[0]["trace_id"];
    let trace = veille.json(&format!("/api/traces/{}", trace.as_str().unwrap()));
    assert_eq!(trace.as_array().unwrap().len(), 4);
}

/// Needs the compiled dashboard: `npm run build` in the folder `dashboard`.
#[cfg(dashboard)]
mod files {
    use super::*;
    use reqwest::header::{ETAG, IF_NONE_MATCH};

    #[test]
    fn a_file_named_by_its_content_is_kept_and_the_rest_is_checked() {
        let veille = Installation::new();
        let _running = veille.start();
        let page = veille.get("/");
        // The first screen is one answer away, before any script.
        assert_eq!(page.url().path(), "/issues");
        assert_eq!(header(&page, CACHE_CONTROL), "no-cache");
        assert!(header(&page, CONTENT_TYPE).starts_with("text/html"));
        let etag = header(&page, ETAG).to_owned();
        let again = veille
            .request(Method::GET, "/issues")
            .header(IF_NONE_MATCH, etag);
        assert_eq!(status(again), StatusCode::NOT_MODIFIED);
        let page = page.text().unwrap();
        // The header of the server leaves the scripts to the page.
        assert!(page.contains("http-equiv=\"content-security-policy\""));
        // The page draws the screens, and an old one must not take it for its script.
        assert_eq!(veille.get("/issues/3").text().unwrap(), page);
        let missing = veille.get("/_app/immutable/missing.js");
        assert_eq!(missing.status(), StatusCode::NOT_FOUND);

        let script = page
            .split('"')
            .find(|text| text.starts_with("/_app/immutable/bundle"));
        let script = script.unwrap();
        let plain = veille.get(script);
        assert!(header(&plain, CONTENT_TYPE).contains("javascript"));
        let kept = header(&plain, CACHE_CONTROL);
        assert!(
            kept.contains("immutable") && kept.contains("max-age=31536000"),
            "{kept}"
        );
        let size = plain.bytes().unwrap().len();
        for (accepted, encoding) in [("gzip", "gzip"), ("gzip, br, zstd", "zstd")] {
            let packed = veille
                .request(Method::GET, script)
                .header(ACCEPT_ENCODING, accepted);
            let packed = packed.send().unwrap();
            assert_eq!(header(&packed, CONTENT_ENCODING), encoding);
            let small = packed.bytes().unwrap().len();
            // A tiny file does not shrink.
            assert!(small < size.max(200), "{encoding}: {small} of {size}");
        }
        assert_eq!(
            header(&veille.get("/favicon.svg"), CACHE_CONTROL),
            "no-cache"
        );
    }
}
