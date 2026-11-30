//! Paying for SCORMCraft, through Stripe.
//!
//! Every organisation starts with a free trial ([`BillingConfig::trial_days`]
//! from its creation). An owner then chooses a plan on Stripe's own checkout
//! page: Solo, for one person, or Team, paid per seat (each owner, admin and
//! contributor with access; reviewers and viewers are free). Stripe tells the
//! server about the subscription through a signed webhook, and the Team plan's
//! seat count follows the Team page. Card details never reach SCORMCraft.
//!
//! An organisation whose trial ended without a plan, or whose plan stopped, is
//! read-only: anything that needs a writing [`Permission`] answers `402`. It
//! can still be viewed, exported and commented on, and its owners can choose a
//! plan or manage the team. A server without a Stripe key charges nothing.
//!
//! Prices are found by their lookup keys ([`SOLO_PRICE`], [`TEAM_PRICE`]), so
//! they can change in Stripe without a new build.

use axum::body::Bytes;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::Json;
use chrono::TimeZone;
use scormcraft_api::{BillingInfo, BillingRedirect, BillingStatus, CheckoutRequest, Plan};
use scormcraft_auth::{Permission, Role};
use scormcraft_core::{now, Id, Timestamp};
use scormcraft_store::{Billing, BillingStore, Subscription, TenantStore, UserStore};
use serde::Deserialize;
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::auth::Authed;
use crate::error::{ApiError, ApiPath as Path, ApiQuery, ApiResult, JsonBody};
use crate::AppState;

/// The lookup key of the Solo plan's monthly price.
pub const SOLO_PRICE: &str = "scormcraft_solo_monthly";
/// The lookup key of the Team plan's monthly price, per seat.
pub const TEAM_PRICE: &str = "scormcraft_team_seat_monthly";

/// How far a webhook's signed time may be from ours, in seconds.
const SIGNATURE_TOLERANCE: i64 = 300;

/// Charging through Stripe. Without it ([`crate::Config::billing`] `None`)
/// the server charges nothing.
#[derive(Debug, Clone)]
pub struct BillingConfig {
    /// The secret API key (`sk_test_…` or `sk_live_…`).
    pub secret_key: String,
    /// The webhook endpoint's signing secret (`whsec_…`). Without it the
    /// webhook answers `503` and plans never take effect.
    pub webhook_secret: Option<String>,
    /// Stripe's API, without a trailing slash. Tests point it elsewhere.
    pub api_base: String,
    /// How long a new organisation's free trial lasts.
    pub trial_days: i64,
    /// The prices shown in the studio, in cents a month (USD). Stripe's
    /// prices are what's charged; keep these the same.
    pub solo_cents: u32,
    pub team_seat_cents: u32,
}

impl BillingConfig {
    pub fn new(secret_key: String, webhook_secret: Option<String>) -> Self {
        Self {
            secret_key,
            webhook_secret,
            api_base: "https://api.stripe.com".into(),
            trial_days: 7,
            solo_cents: 5000,
            team_seat_cents: 7500,
        }
    }
}

/// Whether `p` changes what the organisation holds, so needs a live trial or
/// plan. Viewing, exporting, commenting and managing the team and the plan
/// stay open.
pub fn needs_plan(p: Permission) -> bool {
    use Permission::*;
    matches!(p, CreateCourses | EditCourses | DeleteCourses | UploadAssets | Publish | ManageBranding)
}

/// Whether a role takes a Team seat.
pub fn takes_seat(r: Role) -> bool {
    r <= Role::Author
}

/// Where an organisation stands.
pub(crate) struct Standing {
    pub status: BillingStatus,
    pub plan: Option<Plan>,
    pub trial_ends: Option<Timestamp>,
    pub billing: Billing,
}

fn plan_of(price_key: &str) -> Option<Plan> {
    match price_key {
        SOLO_PRICE => Some(Plan::Solo),
        TEAM_PRICE => Some(Plan::Team),
        _ => None,
    }
}

pub(crate) async fn standing(s: &AppState, tenant: &Id) -> ApiResult<Standing> {
    let Some(config) = &s.config.billing else {
        return Ok(Standing { status: BillingStatus::Off, plan: None, trial_ends: None, billing: Billing::default() });
    };
    let billing = s.db.billing(tenant).await?;
    let trial_ends = s.db.get_tenant(tenant).await?.created_at + chrono::Duration::days(config.trial_days);
    let paid = billing.subscription.as_ref().and_then(|sub| {
        let status = match sub.status.as_str() {
            "active" | "trialing" => BillingStatus::Active,
            // Stripe retries a failed payment for a while; stay open meanwhile.
            "past_due" => BillingStatus::PastDue,
            _ => return None,
        };
        Some((status, plan_of(&sub.price_key)))
    });
    let (status, plan) = match paid {
        Some(p) => p,
        None if now() < trial_ends => (BillingStatus::Trial, None),
        None => (BillingStatus::Lapsed, None),
    };
    Ok(Standing { status, plan, trial_ends: Some(trial_ends), billing })
}

/// Refuse `p` in an organisation whose trial or plan has lapsed.
pub(crate) async fn check(s: &AppState, tenant: &Id, p: Permission) -> ApiResult<()> {
    if s.config.billing.is_none() || !needs_plan(p) {
        return Ok(());
    }
    if standing(s, tenant).await?.status == BillingStatus::Lapsed {
        return Err(ApiError::PaymentRequired(
            "this organisation's trial or plan has ended, so it is read-only; an owner can choose a plan under Billing",
        ));
    }
    Ok(())
}

/// Seats the Team plan charges for now: owners, admins and contributors with
/// access, and at least one.
async fn seats(s: &AppState, tenant: &Id) -> ApiResult<u32> {
    let n = s.db.members(tenant).await?.iter().filter(|m| !m.suspended && takes_seat(m.role)).count();
    Ok(u32::try_from(n).unwrap_or(u32::MAX).max(1))
}

/// Refuse a second seat on the Solo plan.
pub(crate) async fn check_seat(s: &AppState, tenant: &Id) -> ApiResult<()> {
    if s.config.billing.is_none() {
        return Ok(());
    }
    let st = standing(s, tenant).await?;
    let paying = matches!(st.status, BillingStatus::Active | BillingStatus::PastDue);
    if paying && st.plan == Some(Plan::Solo) && seats(s, tenant).await? >= 1 {
        return Err(ApiError::PaymentRequired(
            "the Solo plan is for one person; an owner can switch to Team under Billing to add contributors and admins",
        ));
    }
    Ok(())
}

/// Bring a Team subscription's seat count in line with the team. Called after
/// every change to who has a seat; a failure is logged, not returned, since
/// the change itself has happened (the next change, or Stripe's own records,
/// put it right).
pub(crate) async fn sync_seats(s: &AppState, tenant: &Id) {
    if let Err(e) = try_sync_seats(s, tenant).await {
        tracing::warn!(%tenant, error = ?e, "couldn't update the Team plan's seats");
    }
}

async fn try_sync_seats(s: &AppState, tenant: &Id) -> ApiResult<()> {
    let Some(config) = &s.config.billing else { return Ok(()) };
    let Some(mut sub) = s.db.billing(tenant).await?.subscription else { return Ok(()) };
    if plan_of(&sub.price_key) != Some(Plan::Team) || !matches!(sub.status.as_str(), "active" | "trialing" | "past_due") {
        return Ok(());
    }
    let want = seats(s, tenant).await?;
    if want == sub.seats {
        return Ok(());
    }
    stripe_post(config, &format!("/v1/subscription_items/{}", sub.item_id), &[
        ("quantity", want.to_string()),
        ("proration_behavior", "create_prorations".into()),
    ])
    .await?;
    sub.seats = want;
    s.db.set_subscription(tenant, &sub).await?;
    Ok(())
}

/// Record the customer's latest subscription as Stripe has it. A failure is
/// logged, not returned: the webhook still puts it right when it arrives.
async fn catch_up(s: &AppState, tenant: &Id) {
    if let Err(e) = try_catch_up(s, tenant).await {
        tracing::warn!(%tenant, error = ?e, "couldn't ask Stripe for the subscription");
    }
}

async fn try_catch_up(s: &AppState, tenant: &Id) -> ApiResult<()> {
    let Some(config) = &s.config.billing else { return Ok(()) };
    let Some(customer) = s.db.billing(tenant).await?.customer_id else { return Ok(()) };
    // Newest first, whatever its status, so a cancelled plan is seen too.
    let list = stripe_get(config, &format!("/v1/subscriptions?customer={customer}&status=all&limit=1")).await?;
    if let Some(sub) = list["data"].get(0) {
        s.db.set_subscription(tenant, &subscription(sub)?).await?;
    }
    Ok(())
}

// --- Handlers ---------------------------------------------------------------

#[derive(Deserialize)]
pub struct InfoQuery {
    #[serde(default)]
    sync: bool,
}

/// The organisation's plan and where it stands. Every member may see it, so
/// the studio can say why the organisation is read-only. With `?sync=true`
/// (owners only) the server first asks Stripe for the latest subscription,
/// for when its webhook is late or never came.
pub async fn info(
    State(s): State<AppState>,
    authed: Authed,
    Path(tenant): Path<Id>,
    ApiQuery(q): ApiQuery<InfoQuery>,
) -> ApiResult<Json<BillingInfo>> {
    authed.require(&s, &tenant, Permission::ViewCourses).await?;
    if q.sync {
        authed.require(&s, &tenant, Permission::ManageBilling).await?;
        catch_up(&s, &tenant).await;
    }
    let st = standing(&s, &tenant).await?;
    let (solo_cents, team_seat_cents) = s.config.billing.as_ref().map_or((0, 0), |c| (c.solo_cents, c.team_seat_cents));
    let sub = st.billing.subscription.as_ref().filter(|_| st.plan.is_some());
    Ok(Json(BillingInfo {
        status: st.status,
        plan: st.plan,
        trial_ends_at: st.trial_ends,
        period_end: sub.and_then(|s| s.period_end),
        seats: seats(&s, &tenant).await?,
        paid_seats: sub.map(|s| s.seats),
        solo_cents,
        team_seat_cents,
    }))
}

/// Start paying: a Stripe checkout page for the plan. What's left of the free
/// trial carries over, so nothing is charged before it ends.
pub async fn checkout(
    State(s): State<AppState>,
    authed: Authed,
    Path(tenant): Path<Id>,
    JsonBody(req): JsonBody<CheckoutRequest>,
) -> ApiResult<Json<BillingRedirect>> {
    authed.require(&s, &tenant, Permission::ManageBilling).await?;
    let config = configured(&s)?;
    let st = standing(&s, &tenant).await?;
    if matches!(st.status, BillingStatus::Active | BillingStatus::PastDue) {
        return Err(ApiError::AlreadyExists("this organisation already has a plan; change it with Manage billing"));
    }
    let key = match req.plan {
        Plan::Solo => SOLO_PRICE,
        Plan::Team => TEAM_PRICE,
    };
    let price = price_id(config, key).await?;
    let customer = match st.billing.customer_id {
        Some(c) => c,
        None => {
            let org = s.db.get_tenant(&tenant).await?;
            let made = stripe_post(config, "/v1/customers", &[
                ("name", org.name),
                ("email", authed.user.email.clone()),
                ("metadata[tenant]", tenant.to_string()),
            ])
            .await?;
            let id = str_at(&made, "/id")?;
            s.db.set_customer(&tenant, &id).await?;
            id
        }
    };
    let quantity = match req.plan {
        Plan::Solo => 1,
        Plan::Team => seats(&s, &tenant).await?,
    };
    let base = &s.config.public_url;
    let mut form = vec![
        ("mode", "subscription".to_owned()),
        ("customer", customer),
        ("client_reference_id", tenant.to_string()),
        ("line_items[0][price]", price),
        ("line_items[0][quantity]", quantity.to_string()),
        ("success_url", format!("{base}/billing?paid=1")),
        ("cancel_url", format!("{base}/billing")),
        ("subscription_data[metadata][tenant]", tenant.to_string()),
        ("allow_promotion_codes", "true".into()),
    ];
    // Stripe wants a trial to end at least two days out.
    if let Some(ends) = st.trial_ends.filter(|t| *t - now() > chrono::Duration::hours(49)) {
        form.push(("subscription_data[trial_end]", ends.timestamp().to_string()));
    }
    let session = stripe_post(config, "/v1/checkout/sessions", &form).await?;
    Ok(Json(BillingRedirect { url: str_at(&session, "/url")? }))
}

/// Stripe's billing page for the organisation: change plan or card, see
/// invoices, cancel.
pub async fn portal(State(s): State<AppState>, authed: Authed, Path(tenant): Path<Id>) -> ApiResult<Json<BillingRedirect>> {
    authed.require(&s, &tenant, Permission::ManageBilling).await?;
    let config = configured(&s)?;
    let customer = s.db.billing(&tenant).await?.customer_id.ok_or_else(|| ApiError::invalid("plan", "choose a plan first"))?;
    let session = stripe_post(config, "/v1/billing_portal/sessions", &[
        ("customer", customer),
        ("return_url", format!("{}/billing", s.config.public_url)),
    ])
    .await?;
    Ok(Json(BillingRedirect { url: str_at(&session, "/url")? }))
}

/// Stripe's events. Only signed ones are read, and a subscription event is
/// taken as a cue: the subscription itself is fetched from Stripe, so events
/// arriving late or out of order can't leave an old state behind.
pub async fn webhook(State(s): State<AppState>, headers: HeaderMap, body: Bytes) -> ApiResult<StatusCode> {
    let config = configured(&s)?;
    let secret = config.webhook_secret.as_deref().ok_or_else(|| ApiError::Unavailable("billing webhooks aren't set up on this server".into()))?;
    let signature = headers.get("stripe-signature").and_then(|v| v.to_str().ok()).unwrap_or("");
    if !signed(secret, signature, &body, now().timestamp()) {
        return Err(ApiError::Forbidden("bad or missing Stripe signature"));
    }
    let event: Value = serde_json::from_slice(&body).map_err(|e| ApiError::Malformed(e.to_string()))?;
    let kind = event["type"].as_str().unwrap_or("");
    let object = &event["data"]["object"];
    let sub_id = match kind {
        "customer.subscription.created" | "customer.subscription.updated" | "customer.subscription.deleted" | "customer.subscription.paused" | "customer.subscription.resumed" => {
            object["id"].as_str()
        }
        "checkout.session.completed" | "invoice.paid" | "invoice.payment_failed" => object["subscription"].as_str(),
        _ => None,
    };
    let Some(sub_id) = sub_id else { return Ok(StatusCode::NO_CONTENT) };
    let sub = stripe_get(config, &format!("/v1/subscriptions/{sub_id}")).await?;
    let customer = sub["customer"].as_str().unwrap_or("");
    let named = sub["metadata"]["tenant"].as_str().and_then(|t| Id::try_from(t.to_owned()).ok());
    let Some(tenant) = (match named {
        Some(t) => Some(t),
        None => s.db.tenant_for_customer(customer).await?,
    }) else {
        tracing::warn!(subscription = sub_id, "a Stripe subscription for no organisation");
        return Ok(StatusCode::NO_CONTENT);
    };
    if s.db.billing(&tenant).await?.customer_id.as_deref() != Some(customer) {
        s.db.set_customer(&tenant, customer).await?;
    }
    s.db.set_subscription(&tenant, &subscription(&sub)?).await?;
    Ok(StatusCode::NO_CONTENT)
}

// --- Stripe -----------------------------------------------------------------

fn configured(s: &AppState) -> ApiResult<&BillingConfig> {
    s.config.billing.as_ref().ok_or_else(|| ApiError::Unavailable("billing isn't set up on this server".into()))
}

/// A subscription object as stored.
fn subscription(sub: &Value) -> ApiResult<Subscription> {
    let item = &sub["items"]["data"][0];
    let time = |v: &Value| v.as_i64().and_then(|t| chrono::Utc.timestamp_opt(t, 0).single());
    Ok(Subscription {
        id: str_at(sub, "/id")?,
        item_id: str_at(item, "/id")?,
        price_key: item["price"]["lookup_key"].as_str().unwrap_or("").to_owned(),
        status: str_at(sub, "/status")?,
        seats: item["quantity"].as_u64().and_then(|q| u32::try_from(q).ok()).unwrap_or(1),
        // Newer API versions keep the period on the item.
        period_end: time(&item["current_period_end"]).or_else(|| time(&sub["current_period_end"])),
        trial_end: time(&sub["trial_end"]),
    })
}

fn str_at(v: &Value, pointer: &str) -> ApiResult<String> {
    v.pointer(pointer)
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| ApiError::Internal(format!("Stripe's answer has no {pointer}")))
}

async fn price_id(config: &BillingConfig, key: &str) -> ApiResult<String> {
    let prices = stripe_get(config, &format!("/v1/prices?active=true&lookup_keys[]={key}")).await?;
    prices["data"]
        .as_array()
        .and_then(|d| d.iter().find(|p| p["lookup_key"] == key))
        .and_then(|p| p["id"].as_str())
        .map(str::to_owned)
        .ok_or_else(|| ApiError::Unavailable(format!("no active Stripe price has the lookup key {key}")))
}

fn http() -> &'static reqwest::Client {
    static CLIENT: std::sync::OnceLock<reqwest::Client> = std::sync::OnceLock::new();
    CLIENT.get_or_init(|| reqwest::Client::builder().timeout(std::time::Duration::from_secs(20)).build().expect("an HTTP client"))
}

async fn stripe_get(config: &BillingConfig, path: &str) -> ApiResult<Value> {
    stripe(config, http().get(format!("{}{path}", config.api_base))).await
}

async fn stripe_post(config: &BillingConfig, path: &str, form: &[(&str, String)]) -> ApiResult<Value> {
    stripe(config, http().post(format!("{}{path}", config.api_base)).form(form)).await
}

async fn stripe(config: &BillingConfig, req: reqwest::RequestBuilder) -> ApiResult<Value> {
    let unreachable = |e: &dyn std::fmt::Display| {
        tracing::warn!(error = %e, "Stripe request failed");
        ApiError::Unavailable("the payment provider couldn't be reached; try again shortly".into())
    };
    let res = req.bearer_auth(&config.secret_key).send().await.map_err(|e| unreachable(&e))?;
    let status = res.status();
    let body: Value = res.json().await.map_err(|e| unreachable(&e))?;
    if !status.is_success() {
        let msg = body["error"]["message"].as_str().unwrap_or("no message").to_owned();
        if matches!(status, reqwest::StatusCode::UNAUTHORIZED | reqwest::StatusCode::FORBIDDEN) {
            tracing::warn!(error = %format!("{status}: {msg}"), "Stripe refused the secret key");
            return Err(ApiError::Unavailable("payments aren't set up correctly on this server (Stripe refused its key); tell whoever runs it".into()));
        }
        return Err(unreachable(&format!("{status}: {msg}")));
    }
    Ok(body)
}

/// Whether `header` (Stripe's `t=…,v1=…`) signs `body` with `secret`, at a
/// time within [`SIGNATURE_TOLERANCE`] of `now`.
fn signed(secret: &str, header: &str, body: &[u8], now: i64) -> bool {
    let mut t = None;
    let mut sigs = vec![];
    for part in header.split(',') {
        match part.trim().split_once('=') {
            Some(("t", v)) => t = v.parse::<i64>().ok(),
            Some(("v1", v)) => sigs.push(v),
            _ => {}
        }
    }
    let Some(t) = t.filter(|t| (now - t).abs() <= SIGNATURE_TOLERANCE) else { return false };
    let mut msg = format!("{t}.").into_bytes();
    msg.extend_from_slice(body);
    let want = hex(&hmac_sha256(secret.as_bytes(), &msg));
    sigs.iter().any(|s| s.len() == want.len() && s.bytes().zip(want.bytes()).fold(0u8, |acc, (a, b)| acc | (a ^ b)) == 0)
}

fn hmac_sha256(key: &[u8], msg: &[u8]) -> [u8; 32] {
    let mut k = [0u8; 64];
    if key.len() > 64 {
        k[..32].copy_from_slice(&Sha256::digest(key));
    } else {
        k[..key.len()].copy_from_slice(key);
    }
    let mut inner = Sha256::new();
    inner.update(k.map(|b| b ^ 0x36));
    inner.update(msg);
    let mut outer = Sha256::new();
    outer.update(k.map(|b| b ^ 0x5c));
    outer.update(inner.finalize());
    outer.finalize().into()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hmac_matches_rfc_4231() {
        assert_eq!(
            hex(&hmac_sha256(b"Jefe", b"what do ya want for nothing?")),
            "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
        );
    }

    #[test]
    fn a_webhook_signature_is_checked_with_its_time() {
        let body = br#"{"type":"x"}"#;
        let sig = hex(&hmac_sha256(b"whsec_s", b"1000.{\"type\":\"x\"}"));
        assert!(signed("whsec_s", &format!("t=1000,v1={sig}"), body, 1100));
        assert!(signed("whsec_s", &format!("t=1000,v1=00,v1={sig}"), body, 1100), "any v1 may match");
        assert!(!signed("whsec_s", &format!("t=1000,v1={sig}"), body, 2000), "too old");
        assert!(!signed("whsec_other", &format!("t=1000,v1={sig}"), body, 1100));
        assert!(!signed("whsec_s", &format!("t=1000,v1={sig}"), br#"{"type":"y"}"#, 1100));
        assert!(!signed("whsec_s", "", body, 1100));
    }
}
