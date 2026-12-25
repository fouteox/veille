//! Several applications in the same installation.
use crate::{
    cli::webhook,
    installation::{Installation, wait},
};
use reqwest::Method;
use serde_json::{Value, json};

fn routes(veille: &Installation, application: u32) -> Vec<Value> {
    let routes = veille.json(&format!("/api/routes?period=1h&app={application}"));
    let routes = routes.as_array().unwrap().iter();
    routes.map(|route| route["label"].clone()).collect()
}

#[test]
fn each_application_has_its_own_screens() {
    let address = "https://gitlab.com/acme/blog";
    let list = format!("Blog={address}/-/apps/api");
    let veille = Installation::new().with("VEILLE_REPOSITORY", &list);
    let _server = veille.start();
    let relay = veille.relay();
    let _relay = relay.start();
    let unnamed = json!([{"id": 1, "name": "", "todo": 0, "received": false, "repository": null}]);
    assert_eq!(veille.json("/api/applications"), unnamed);

    // A package from before the names, then the same application with its name.
    assert!(veille.agent().send("GET /old"));
    wait("the route is not stored", 15, || {
        veille.hits("GET /old") == 1
    });
    veille.agent().send_from("Shop", "GET /shop");
    wait("the name is not known", 15, || {
        veille.json("/api/applications")[0]["name"] == "Shop"
    });
    relay.agent().send_from("Blog", "GET /blog");
    relay.agent().send_from("Shop", "GET /shop");
    wait("the events of the relay are not stored", 15, || {
        veille.hits("GET /shop") == 2 && veille.json("/api/applications")[1]["name"] == "Blog"
    });
    let applications = veille.json("/api/applications");
    assert_eq!(applications[0]["repository"], Value::Null);
    let blog = json!({"service": "gitlab", "address": address, "folder": "apps/api"});
    assert_eq!(applications[1]["repository"], blog);
    assert_eq!(routes(&veille, 1), ["GET /shop", "GET /old"]);
    assert_eq!(routes(&veille, 2), ["GET /blog"]);
    assert_eq!(veille.losses("invalid"), 0);
    // A loss is counted before anyone knows which application it comes from.
    veille.agent().lose(4).unwrap();
    wait("the loss is not on every screen", 15, || {
        veille.json("/api/losses?period=1h&app=2")[0]["events"] == 4
    });
}

#[test]
fn an_issue_is_told_and_resolved_in_its_application_only() {
    let (address, alert) = webhook();
    let veille = Installation::new().with("VEILLE_ALERT_WEBHOOK", &address);
    let _server = veille.start();
    let todo = || {
        let applications = veille.json("/api/applications");
        let applications = applications.as_array().unwrap().iter();
        applications.map(|a| a["todo"].clone()).collect::<Vec<_>>()
    };
    for application in ["Shop", "Blog"] {
        veille.agent().send_from(application, "GET /");
    }
    wait("an application is missing", 15, || todo() == [0, 0]);
    for application in ["Shop", "Blog"] {
        veille.agent().fail_job_from(application, "ImportOrders");
    }
    wait("the issues are not found", 15, || todo() == [1, 1]);
    wait("no alert is sent", 30, || alert.is_finished());
    let alert = alert.join().unwrap();
    assert!(
        alert.contains("[Shop] an issue") || alert.contains("[Blog] an issue"),
        "{alert}"
    );
    let path = "/api/issues/1?app=2";
    let resolved = veille.request(Method::PATCH, path);
    let resolved = resolved.json(&json!({"state": "resolved"})).send();
    assert!(resolved.unwrap().status().is_success());
    assert_eq!(todo(), [1, 0]);
}

/// macOS lets a program open 256 files, and many Linux systems 1,024.
#[test]
fn many_applications_do_not_run_out_of_files() {
    let veille = Installation::new();
    let _server = veille.start_with_files(64);
    for index in 1..=10 {
        veille.agent().send_from(&format!("App {index}"), "GET /");
    }
    wait("an application is missing", 15, || {
        let applications = veille.json("/api/applications");
        applications.as_array().unwrap().len() == 10
            && (1..=10).all(|application| routes(&veille, application) == ["GET /"])
    });
}
