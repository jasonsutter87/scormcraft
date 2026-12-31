//! Keeps `openapi.json` honest: it must describe the router that exists.

use std::collections::BTreeSet;
use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use scormcraft_server::{app, AppState, Config};
use scormcraft_store::{Database, LocalBlobStore};
use serde_json::Value;
use tower::ServiceExt;

const METHODS: [&str; 5] = ["get", "post", "put", "patch", "delete"];

fn spec() -> Value {
    serde_json::from_str(include_str!("../openapi.json")).expect("openapi.json is JSON")
}

async fn router() -> (axum::Router, tempfile::TempDir) {
    let db = Database::in_memory().await.unwrap();
    let media = tempfile::tempdir().unwrap();
    (app(AppState::new(db, Arc::new(LocalBlobStore::new(media.path())), Config::default())), media)
}

fn refs(v: &Value, out: &mut Vec<String>) {
    match v {
        Value::Object(m) => {
            for (k, v) in m {
                match (k.as_str(), v) {
                    ("$ref", Value::String(s)) => out.push(s.clone()),
                    _ => refs(v, out),
                }
            }
        }
        Value::Array(a) => a.iter().for_each(|v| refs(v, out)),
        _ => {}
    }
}

#[test]
fn every_ref_resolves() {
    let spec = spec();
    let mut all = vec![];
    refs(&spec, &mut all);
    assert!(all.len() > 20);
    for r in all {
        let pointer = r.strip_prefix('#').unwrap_or_else(|| panic!("external ref {r}"));
        assert!(spec.pointer(pointer).is_some(), "dangling $ref {r}");
    }
}

#[test]
fn error_codes_match_the_server() {
    let spec = spec();
    let documented: BTreeSet<&str> =
        spec["components"]["schemas"]["ErrorCode"]["enum"].as_array().unwrap().iter().map(|c| c.as_str().unwrap()).collect();
    let emitted: BTreeSet<&str> = scormcraft_api::error_code::ALL.iter().copied().collect();
    assert_eq!(documented, emitted);
}

#[test]
fn documented_paths_are_exactly_the_routers() {
    // Paths in src/lib.rs, as written (tenant routes are relative to the
    // tenant nest).
    let src = include_str!("../src/lib.rs");
    let mut in_router: BTreeSet<String> = BTreeSet::new();
    for part in src.split(".route(\"").skip(1) {
        in_router.insert(part.split('"').next().unwrap().to_owned());
    }
    for skipped in ["/healthz", "/api/{*rest}", "/play/{token}", "/play/{token}/", "/play/{token}/live", "/play/{token}/progress", "/play/{token}/{*file}", "/lti/{platform}/login", "/lti/{platform}/launch", "/lti/{platform}/keys", "/lti/course/{course}"] {
        assert!(in_router.remove(skipped), "expected route {skipped}");
    }
    let documented: BTreeSet<String> = spec()["paths"]
        .as_object()
        .unwrap()
        .keys()
        .map(|p| p.strip_prefix("/tenants/{tenant}").filter(|r| !r.is_empty()).unwrap_or(p).to_owned())
        .collect();
    assert_eq!(documented, in_router);
}

#[tokio::test]
async fn documented_methods_are_exactly_the_routers() {
    let (app, _media) = router().await;
    let spec = spec();
    let uuid = "00000000-0000-4000-8000-000000000001";
    for (path, item) in spec["paths"].as_object().unwrap() {
        let uri = format!("/api/v1{path}")
            .replace("{revision}", "1")
            .replace("{file}", "x.png")
            .replace("{tenant}", uuid)
            .replace("{course}", uuid)
            .replace("{asset}", uuid)
            .replace("{theme}", "x")
            .replace("{link}", uuid)
            .replace("{slide}", uuid)
            .replace("{comment}", uuid)
            .replace("{user}", uuid)
            .replace("{platform}", uuid).replace("{class}", uuid)
            .replace("{token}", &"0".repeat(64));
        assert!(!uri.contains('{'), "unfilled parameter in {path}");
        for method in METHODS {
            let documented = item.get(method).is_some();
            let req = Request::builder().method(method.to_uppercase().as_str()).uri(&uri).body(Body::empty()).unwrap();
            let res = app.clone().oneshot(req).await.unwrap();
            if documented {
                // Unauthenticated, so a real route answers 401 (or 415/200
                // for the public ones), never "no such route/method".
                assert!(
                    res.status() != StatusCode::NOT_FOUND && res.status() != StatusCode::METHOD_NOT_ALLOWED,
                    "{method} {path} is documented but the router says {}",
                    res.status()
                );
            } else {
                assert_eq!(res.status(), StatusCode::METHOD_NOT_ALLOWED, "{method} {path} exists but is not documented");
            }
        }
    }
}

#[tokio::test]
async fn the_server_serves_this_document() {
    let (app, _media) = router().await;
    let res = app.oneshot(Request::get("/api/v1/openapi.json").body(Body::empty()).unwrap()).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let body: Value = serde_json::from_slice(&res.into_body().collect().await.unwrap().to_bytes()).unwrap();
    assert_eq!(body, spec());
}
