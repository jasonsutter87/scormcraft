//! Billing against a fake Stripe: a local server that answers the API calls
//! SCORMCraft makes and records them, so the real HTTP code runs.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use axum::body::Body;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, Request, StatusCode};
use axum::routing::{get, post};
use axum::{Json, Router};
use http_body_util::BodyExt;
use scormcraft_server::{app, AppState, BillingConfig, Config};
use scormcraft_store::{Database, LocalBlobStore};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tower::ServiceExt;

const WEBHOOK_SECRET: &str = "whsec_test";

/// What the fake Stripe was asked, and the subscriptions it knows.
#[derive(Clone, Default)]
struct Fake {
    calls: Arc<Mutex<Vec<(String, String)>>>,
    subscriptions: Arc<Mutex<HashMap<String, Value>>>,
}

impl Fake {
    fn calls_to(&self, path: &str) -> Vec<String> {
        self.calls.lock().unwrap().iter().filter(|(p, _)| p == path).map(|(_, b)| b.clone()).collect()
    }

    fn subscription(&self, id: &str, tenant: &str, status: &str, key: &str, quantity: u32) {
        let sub = json!({
            "id": id, "customer": "cus_1", "status": status, "metadata": { "tenant": tenant },
            "trial_end": null,
            "items": { "data": [{ "id": "si_1", "quantity": quantity, "current_period_end": 1_900_000_000,
                                   "price": { "id": "price_x", "lookup_key": key } }] }
        });
        self.subscriptions.lock().unwrap().insert(id.to_owned(), sub);
    }
}

async fn record(State(f): State<Fake>, headers: HeaderMap, Path(rest): Path<String>, body: String) -> Json<Value> {
    assert_eq!(headers["authorization"], "Bearer sk_test_fake");
    let path = format!("/v1/{rest}");
    f.calls.lock().unwrap().push((path.clone(), body));
    Json(match path.as_str() {
        "/v1/customers" => json!({ "id": "cus_1" }),
        "/v1/checkout/sessions" => json!({ "id": "cs_1", "url": "https://checkout.stripe.test/cs_1" }),
        "/v1/billing_portal/sessions" => json!({ "url": "https://billing.stripe.test/p_1" }),
        _ => json!({ "id": "si_1" }),
    })
}

async fn prices() -> Json<Value> {
    Json(json!({ "data": [
        { "id": "price_solo", "lookup_key": "scormcraft_solo_monthly" },
        { "id": "price_team", "lookup_key": "scormcraft_team_seat_monthly" }
    ]}))
}

async fn subscription(State(f): State<Fake>, Path(id): Path<String>) -> Json<Value> {
    Json(f.subscriptions.lock().unwrap()[&id].clone())
}

/// Stripe's list of a customer's subscriptions, newest first.
async fn subscriptions(State(f): State<Fake>, Query(q): Query<HashMap<String, String>>) -> Json<Value> {
    let subs = f.subscriptions.lock().unwrap();
    let data: Vec<Value> = subs.values().filter(|s| Some(s["customer"].as_str().unwrap()) == q.get("customer").map(String::as_str)).cloned().collect();
    Json(json!({ "data": data }))
}

async fn fake_stripe() -> (String, Fake) {
    let fake = Fake::default();
    let router = Router::new()
        .route("/v1/prices", get(prices))
        .route("/v1/subscriptions", get(subscriptions))
        .route("/v1/subscriptions/{id}", get(subscription))
        .route("/v1/{*rest}", post(record))
        .with_state(fake.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    (format!("http://{addr}"), fake)
}

struct Client {
    app: Router,
    _media: tempfile::TempDir,
}

struct Res {
    status: StatusCode,
    body: Value,
}

impl Client {
    async fn new(billing: Option<BillingConfig>) -> Self {
        let db = Database::in_memory().await.unwrap();
        let media = tempfile::tempdir().unwrap();
        let config = Config { billing, ..Config::default() };
        let state = AppState::new(db, Arc::new(LocalBlobStore::new(media.path())), config).with_builtin_packs(vec![]);
        Self { app: app(state), _media: media }
    }

    async fn send(&self, req: Request<Body>) -> Res {
        let res = self.app.clone().oneshot(req).await.unwrap();
        let status = res.status();
        let bytes = res.into_body().collect().await.unwrap().to_bytes();
        Res { status, body: serde_json::from_slice(&bytes).unwrap_or(Value::Null) }
    }

    async fn json(&self, method: &str, uri: &str, token: &str, body: Value) -> Res {
        let req = Request::builder()
            .method(method)
            .uri(uri)
            .header("content-type", "application/json")
            .header("authorization", format!("Bearer {token}"));
        self.send(req.body(Body::from(body.to_string())).unwrap()).await
    }

    async fn get(&self, uri: &str, token: &str) -> Res {
        self.send(Request::get(uri).header("authorization", format!("Bearer {token}")).body(Body::empty()).unwrap()).await
    }

    async fn signup(&self, email: &str) -> (String, String) {
        let body = json!({ "email": email, "password": "correct horse battery", "name": email, "organization": "Acme" });
        let r = self.send(Request::post("/api/v1/auth/signup").header("content-type", "application/json").body(Body::from(body.to_string())).unwrap()).await;
        assert_eq!(r.status, StatusCode::CREATED, "{:?}", r.body);
        (r.body["token"].as_str().unwrap().to_owned(), r.body["me"]["tenants"][0]["id"].as_str().unwrap().to_owned())
    }

    /// `who` joins `t` as `role`, invited by `by`.
    async fn join(&self, by: &str, t: &str, email: &str, role: &str, who: &str) {
        let sent = self.json("POST", &format!("/api/v1/tenants/{t}/members"), by, json!({ "email": email, "role": role })).await;
        assert_eq!(sent.status, StatusCode::CREATED, "{:?}", sent.body);
        let token = sent.body["link"].as_str().unwrap().split_once('#').unwrap().1.to_owned();
        let r = self.json("POST", "/api/v1/invitations/accept", who, json!({ "token": token })).await;
        assert_eq!(r.status, StatusCode::OK, "{:?}", r.body);
    }

    async fn webhook(&self, event: Value, secret: &str) -> Res {
        let body = event.to_string();
        let t = chrono::Utc::now().timestamp();
        let sig = hmac(secret.as_bytes(), format!("{t}.{body}").as_bytes());
        let req = Request::post("/api/v1/billing/webhook")
            .header("content-type", "application/json")
            .header("stripe-signature", format!("t={t},v1={sig}"))
            .body(Body::from(body))
            .unwrap();
        self.send(req).await
    }

    async fn user_id(&self, t: &str, token: &str, email: &str) -> String {
        let m = self.get(&format!("/api/v1/tenants/{t}/members"), token).await.body;
        m["members"].as_array().unwrap().iter().find(|m| m["email"] == email).unwrap()["userId"].as_str().unwrap().to_owned()
    }
}

fn hmac(key: &[u8], msg: &[u8]) -> String {
    let mut k = [0u8; 64];
    k[..key.len()].copy_from_slice(key);
    let mut inner = Sha256::new();
    inner.update(k.map(|b| b ^ 0x36));
    inner.update(msg);
    let mut outer = Sha256::new();
    outer.update(k.map(|b| b ^ 0x5c));
    outer.update(inner.finalize());
    outer.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

fn config(api_base: &str, trial_days: i64) -> BillingConfig {
    let mut c = BillingConfig::new("sk_test_fake".into(), Some(WEBHOOK_SECRET.into()));
    c.api_base = api_base.to_owned();
    c.trial_days = trial_days;
    c
}

fn course(n: u32) -> Value {
    let id = |k: u32| format!("{k:08x}-0000-4000-8000-000000000000");
    json!({
        "id": id(n), "metadata": { "title": { "en": "Safety" } },
        "scenes": [{ "id": id(n + 1), "name": "Intro", "slides": [{ "id": id(n + 2), "name": "Welcome", "type": "content" }] }]
    })
}

#[tokio::test]
async fn without_a_stripe_key_nothing_is_charged() {
    let c = Client::new(None).await;
    let (token, t) = c.signup("ada@example.com").await;
    let info = c.get(&format!("/api/v1/tenants/{t}/billing"), &token).await;
    assert_eq!(info.body["status"], "off");
    let checkout = c.json("POST", &format!("/api/v1/tenants/{t}/billing/checkout"), &token, json!({ "plan": "team" })).await;
    assert_eq!(checkout.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(c.json("POST", &format!("/api/v1/tenants/{t}/courses"), &token, course(1)).await.status, StatusCode::CREATED);
}

#[tokio::test]
async fn a_new_organisation_has_a_seven_day_trial() {
    let (base, _) = fake_stripe().await;
    let c = Client::new(Some(config(&base, 7))).await;
    let (token, t) = c.signup("ada@example.com").await;
    let info = c.get(&format!("/api/v1/tenants/{t}/billing"), &token).await.body;
    assert_eq!(info["status"], "trial");
    let ends = chrono::DateTime::parse_from_rfc3339(info["trialEndsAt"].as_str().unwrap()).unwrap();
    let days = (ends.with_timezone(&chrono::Utc) - chrono::Utc::now()).num_hours();
    assert!((167..=168).contains(&days), "{days} hours");
    assert_eq!((info["soloCents"].as_u64(), info["teamSeatCents"].as_u64()), (Some(5000), Some(7500)));
    assert_eq!(c.json("POST", &format!("/api/v1/tenants/{t}/courses"), &token, course(1)).await.status, StatusCode::CREATED);
}

#[tokio::test]
async fn a_lapsed_organisation_is_read_only_until_it_pays_for_team_whose_seats_follow_the_team() {
    let (base, fake) = fake_stripe().await;
    let c = Client::new(Some(config(&base, 0))).await;
    let (owner, t) = c.signup("ada@example.com").await;
    let (admin, _) = c.signup("al@example.com").await;
    let (bob, _) = c.signup("bob@example.com").await;
    let (rev, _) = c.signup("rae@example.com").await;
    c.join(&owner, &t, "al@example.com", "admin", &admin).await;
    c.join(&owner, &t, "bob@example.com", "author", &bob).await;
    c.join(&owner, &t, "rae@example.com", "reviewer", &rev).await;
    let courses = format!("/api/v1/tenants/{t}/courses");

    // The trial is over: reading works, writing doesn't.
    let info = c.get(&format!("/api/v1/tenants/{t}/billing"), &bob).await.body;
    assert_eq!(info["status"], "lapsed");
    assert_eq!(info["seats"], 3, "owner, admin and contributor; the reviewer is free");
    let refused = c.json("POST", &courses, &bob, course(1)).await;
    assert_eq!(refused.status, StatusCode::PAYMENT_REQUIRED);
    assert_eq!(refused.body["error"], "payment_required");
    assert_eq!(c.get(&courses, &bob).await.status, StatusCode::OK);

    // Only an owner chooses a plan.
    let checkout = format!("/api/v1/tenants/{t}/billing/checkout");
    assert_eq!(c.json("POST", &checkout, &admin, json!({ "plan": "team" })).await.status, StatusCode::FORBIDDEN);
    let go = c.json("POST", &checkout, &owner, json!({ "plan": "team" })).await;
    assert_eq!(go.status, StatusCode::OK, "{:?}", go.body);
    assert_eq!(go.body["url"], "https://checkout.stripe.test/cs_1");
    let customer = &fake.calls_to("/v1/customers")[0];
    assert!(customer.contains(&format!("metadata%5Btenant%5D={t}")), "{customer}");
    let session = &fake.calls_to("/v1/checkout/sessions")[0];
    for part in ["mode=subscription", "customer=cus_1", "line_items%5B0%5D%5Bprice%5D=price_team", "line_items%5B0%5D%5Bquantity%5D=3"] {
        assert!(session.contains(part), "{part} in {session}");
    }
    assert!(!session.contains("trial_end"), "the trial is over, so none carries over");

    // Stripe's events take effect only when signed by the webhook secret.
    fake.subscription("sub_1", &t, "active", "scormcraft_team_seat_monthly", 3);
    let event = json!({ "type": "customer.subscription.created", "data": { "object": { "id": "sub_1" } } });
    assert_eq!(c.webhook(event.clone(), "whsec_wrong").await.status, StatusCode::FORBIDDEN);
    assert_eq!(c.get(&format!("/api/v1/tenants/{t}/billing"), &owner).await.body["status"], "lapsed");
    assert_eq!(c.webhook(event, WEBHOOK_SECRET).await.status, StatusCode::NO_CONTENT);
    let info = c.get(&format!("/api/v1/tenants/{t}/billing"), &owner).await.body;
    assert_eq!((info["status"].as_str(), info["plan"].as_str(), info["paidSeats"].as_u64()), (Some("active"), Some("team"), Some(3)));
    assert_eq!(c.json("POST", &courses, &bob, course(1)).await.status, StatusCode::CREATED);
    // A second checkout is refused: the plan is changed in Stripe's portal.
    assert_eq!(c.json("POST", &checkout, &owner, json!({ "plan": "solo" })).await.status, StatusCode::CONFLICT);
    let portal = c.json("POST", &format!("/api/v1/tenants/{t}/billing/portal"), &owner, json!({})).await;
    assert_eq!(portal.body["url"], "https://billing.stripe.test/p_1");

    // Turning a contributor off takes a seat away; a reviewer never had one.
    let bob_id = c.user_id(&t, &owner, "bob@example.com").await;
    let off = c.json("POST", &format!("/api/v1/tenants/{t}/members/{bob_id}/access"), &owner, json!({ "on": false })).await;
    assert_eq!(off.status, StatusCode::NO_CONTENT);
    let seats = fake.calls_to("/v1/subscription_items/si_1");
    assert_eq!(seats.len(), 1);
    assert!(seats[0].contains("quantity=2"), "{}", seats[0]);
    let rev_id = c.user_id(&t, &owner, "rae@example.com").await;
    c.json("POST", &format!("/api/v1/tenants/{t}/members/{rev_id}/access"), &owner, json!({ "on": false })).await;
    assert_eq!(fake.calls_to("/v1/subscription_items/si_1").len(), 1);

    // Cancelled: read-only again.
    fake.subscription("sub_1", &t, "canceled", "scormcraft_team_seat_monthly", 2);
    let gone = json!({ "type": "customer.subscription.deleted", "data": { "object": { "id": "sub_1" } } });
    assert_eq!(c.webhook(gone, WEBHOOK_SECRET).await.status, StatusCode::NO_CONTENT);
    assert_eq!(c.json("POST", &courses, &owner, course(5)).await.status, StatusCode::PAYMENT_REQUIRED);
}

#[tokio::test]
async fn solo_is_for_one_person_and_a_trial_carries_into_checkout() {
    let (base, fake) = fake_stripe().await;
    let c = Client::new(Some(config(&base, 7))).await;
    let (owner, t) = c.signup("ada@example.com").await;
    let go = c.json("POST", &format!("/api/v1/tenants/{t}/billing/checkout"), &owner, json!({ "plan": "solo" })).await;
    assert_eq!(go.status, StatusCode::OK, "{:?}", go.body);
    let session = &fake.calls_to("/v1/checkout/sessions")[0];
    assert!(session.contains("line_items%5B0%5D%5Bprice%5D=price_solo"), "{session}");
    assert!(session.contains("subscription_data%5Btrial_end%5D="), "what's left of the trial carries over: {session}");

    fake.subscription("sub_2", &t, "trialing", "scormcraft_solo_monthly", 1);
    let event = json!({ "type": "checkout.session.completed", "data": { "object": { "subscription": "sub_2" } } });
    assert_eq!(c.webhook(event, WEBHOOK_SECRET).await.status, StatusCode::NO_CONTENT);
    assert_eq!(c.get(&format!("/api/v1/tenants/{t}/billing"), &owner).await.body["plan"], "solo");

    let members = format!("/api/v1/tenants/{t}/members");
    let contributor = c.json("POST", &members, &owner, json!({ "email": "bob@example.com", "role": "author" })).await;
    assert_eq!(contributor.status, StatusCode::PAYMENT_REQUIRED);
    assert!(contributor.body["message"].as_str().unwrap().contains("Solo plan is for one person"));
    let reviewer = c.json("POST", &members, &owner, json!({ "email": "rae@example.com", "role": "reviewer" })).await;
    assert_eq!(reviewer.status, StatusCode::CREATED, "reviewers are free");
}

#[tokio::test]
async fn an_owner_can_have_the_server_ask_stripe_when_the_webhook_never_came() {
    let (base, fake) = fake_stripe().await;
    let c = Client::new(Some(config(&base, 7))).await;
    let (owner, t) = c.signup("ada@example.com").await;
    let (rev, _) = c.signup("rae@example.com").await;
    c.join(&owner, &t, "rae@example.com", "reviewer", &rev).await;
    let billing = format!("/api/v1/tenants/{t}/billing");
    let go = c.json("POST", &format!("{billing}/checkout"), &owner, json!({ "plan": "team" })).await;
    assert_eq!(go.status, StatusCode::OK, "{:?}", go.body);

    // Paid on Stripe's page, but no webhook reached the server.
    fake.subscription("sub_1", &t, "trialing", "scormcraft_team_seat_monthly", 1);
    assert_eq!(c.get(&billing, &owner).await.body["status"], "trial", "a plain read doesn't call Stripe");
    assert_eq!(c.get(&format!("{billing}?sync=true"), &rev).await.status, StatusCode::FORBIDDEN, "only owners make the server ask");
    let info = c.get(&format!("{billing}?sync=true"), &owner).await.body;
    assert_eq!((info["status"].as_str(), info["plan"].as_str()), (Some("active"), Some("team")));
}
