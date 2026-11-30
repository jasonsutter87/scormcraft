//! The Billing page: the organisation's plan and where it stands, and, for
//! its owners, choosing a plan on Stripe's checkout page or managing it on
//! Stripe's billing page. Also the notice the course list shows while the
//! trial runs or after it ends.

use dioxus::prelude::*;
use scormcraft_api::{BillingInfo, BillingStatus, Plan};
use scormcraft_core::access::Permission;
use scormcraft_core::Timestamp;

use crate::{api, page, Route, Session};

/// Whole days until `t`, rounded up.
fn days_until(t: Timestamp) -> i64 {
    let hours = (t - scormcraft_core::now()).num_hours();
    (hours + 23).div_euclid(24).max(0)
}

fn date(t: Timestamp) -> String {
    t.format("%-d %B %Y").to_string()
}

fn dollars(cents: u32) -> String {
    if cents.is_multiple_of(100) { format!("${}", cents / 100) } else { format!("${}.{:02}", cents / 100, cents % 100) }
}

fn plan_name(p: Option<Plan>) -> &'static str {
    match p {
        Some(Plan::Solo) => "Solo",
        Some(Plan::Team) => "Team",
        None => "",
    }
}

/// One line on where the organisation stands.
fn summary(b: &BillingInfo, org: &str) -> String {
    match b.status {
        BillingStatus::Off => "This copy of SCORMCraft doesn't charge.".into(),
        BillingStatus::Trial => {
            let ends = b.trial_ends_at.map(|t| (days_until(t), date(t)));
            match ends {
                Some((1, d)) => format!("Free trial: 1 day left (ends {d})."),
                Some((n, d)) => format!("Free trial: {n} days left (ends {d})."),
                None => "Free trial.".into(),
            }
        }
        BillingStatus::Active => {
            let seats = match (b.plan, b.paid_seats) {
                (Some(Plan::Team), Some(1)) => " · 1 seat".to_owned(),
                (Some(Plan::Team), Some(n)) => format!(" · {n} seats"),
                _ => String::new(),
            };
            let renews = b.period_end.map(|t| format!(" · renews {}", date(t))).unwrap_or_default();
            format!("{} plan{seats}{renews}.", plan_name(b.plan))
        }
        BillingStatus::PastDue => "The last payment didn't go through. Stripe will try again; update the card with Manage billing.".into(),
        BillingStatus::Lapsed => format!("The free trial or plan has ended, so {org} is read-only. Choose a plan to keep editing."),
    }
}

#[component]
pub fn BillingPage(paid: String) -> Element {
    let session = use_context::<Session>();
    let nav = navigator();
    let tenant = session.tenant.read().clone();
    let tid = tenant.as_ref().map(|t| t.id.clone());
    // Back from checkout, or Refresh: have the server ask Stripe, in case
    // its webhook hasn't arrived.
    let owner_now = tenant.as_ref().is_some_and(|t| t.role.allows(Permission::ManageBilling));
    let mut sync = use_signal(|| owner_now && !paid.is_empty());
    let mut info = use_resource(move || {
        let tid = tid.clone();
        let synced = sync();
        async move {
            match tid {
                Some(t) if synced => api::billing_synced(&t).await.map_err(|e| e.describe()),
                Some(t) => api::billing(&t).await.map_err(|e| e.describe()),
                None => Err("You aren't a member of any organisation yet.".to_owned()),
            }
        }
    });
    let mut error = use_signal(|| None::<String>);
    let mut busy = use_signal(|| false);

    let Some(tenant) = tenant else {
        return rsx! { div { class: "studio-empty", "You aren't a member of any organisation yet." } };
    };
    let owner = tenant.role.allows(Permission::ManageBilling);
    let tid = tenant.id.clone();
    let choose = move |plan: Plan| {
        let tid = tid.clone();
        async move {
            busy.set(true);
            error.set(None);
            match api::checkout(&tid, plan).await {
                Ok(r) => page::go_to(&r.url),
                Err(e) => error.set(Some(e.describe())),
            }
            busy.set(false);
        }
    };
    let tid = tenant.id.clone();
    let manage = move |_| {
        let tid = tid.clone();
        async move {
            busy.set(true);
            error.set(None);
            match api::billing_portal(&tid).await {
                Ok(r) => page::go_to(&r.url),
                Err(e) => error.set(Some(e.describe())),
            }
            busy.set(false);
        }
    };

    rsx! {
        main { class: "studio-library billing",
            div { class: "studio-library-head",
                button { r#type: "button", class: "studio-button ghost", onclick: move |_| { nav.push(Route::Library {}); }, "← Courses" }
                h1 { "Billing" }
            }
            if !paid.is_empty() {
                p { class: "studio-notice", role: "status",
                    "Thank you. Your plan starts as soon as Stripe confirms it, usually within a few seconds. "
                    button { r#type: "button", class: "studio-button ghost small", onclick: move |_| { if owner_now { sync.set(true); } info.restart(); }, "Refresh" }
                }
            }
            if let Some(e) = error() {
                p { class: "studio-error", role: "alert", "{e}" }
            }
            match &*info.read() {
                None => rsx! { p { class: "studio-muted", "Loading…" } },
                Some(Err(e)) => rsx! { p { class: "studio-error", "{e}" } },
                Some(Ok(b)) => rsx! {
                    p { class: if b.status == BillingStatus::Lapsed { "billing-status lapsed" } else { "billing-status" }, "{summary(b, &tenant.name)}" }
                    if matches!(b.status, BillingStatus::Trial | BillingStatus::Lapsed) {
                        if owner {
                            div { class: "billing-plans",
                                section { class: "billing-plan", "aria-label": "Solo",
                                    h2 { "Solo" }
                                    p { class: "billing-price", strong { "{dollars(b.solo_cents)}" } " a month" }
                                    p { class: "studio-muted", "For one person. Reviewers and viewers are free." }
                                    button { r#type: "button", class: "studio-button", disabled: busy(), onclick: { let choose = choose.clone(); move |_| choose(Plan::Solo) }, "Choose Solo" }
                                }
                                section { class: "billing-plan", "aria-label": "Team",
                                    h2 { "Team" }
                                    p { class: "billing-price", strong { "{dollars(b.team_seat_cents)}" } " per seat a month" }
                                    p { class: "studio-muted",
                                        if b.seats == 1 { "1 seat now" } else { "{b.seats} seats now" }
                                        ": owners, admins and contributors. Reviewers and viewers are free, and seats follow your team."
                                    }
                                    button { r#type: "button", class: "studio-button", disabled: busy(), onclick: { let choose = choose.clone(); move |_| choose(Plan::Team) }, "Choose Team" }
                                }
                            }
                            if b.status == BillingStatus::Trial {
                                p { class: "studio-muted", "Choosing a plan now charges nothing until the trial ends." }
                            }
                        } else {
                            p { class: "studio-muted", "Only an owner can choose a plan." }
                        }
                    }
                    if matches!(b.status, BillingStatus::Active | BillingStatus::PastDue) {
                        if owner {
                            button { r#type: "button", class: "studio-button", disabled: busy(), onclick: manage, "Manage billing" }
                            p { class: "studio-muted", "Change plan or card, see invoices or cancel, on Stripe's page." }
                        } else {
                            p { class: "studio-muted", "Only an owner can change the plan." }
                        }
                    }
                },
            }
        }
    }
}

/// The course list's notice while the trial runs, after it ends, or after a
/// payment failed. Nothing when billing is off or paid up.
#[component]
pub fn BillingNotice() -> Element {
    let session = use_context::<Session>();
    let nav = navigator();
    let tenant = session.tenant.read().clone();
    let tid = tenant.as_ref().map(|t| t.id.clone());
    let info = use_resource(move || {
        let tid = tid.clone();
        async move {
            match tid {
                Some(t) => api::billing(&t).await.ok(),
                None => None,
            }
        }
    });
    let Some(tenant) = tenant else { return rsx! {} };
    let Some(Some(b)) = info.read().clone() else { return rsx! {} };
    let owner = tenant.role.allows(Permission::ManageBilling);
    let (class, role) = match b.status {
        BillingStatus::Off | BillingStatus::Active => return rsx! {},
        BillingStatus::Trial => ("studio-notice billing-notice", "status"),
        BillingStatus::PastDue | BillingStatus::Lapsed => ("studio-error billing-notice", "alert"),
    };
    rsx! {
        div { class, role,
            span { "{summary(&b, &tenant.name)}" }
            if owner {
                button { r#type: "button", class: "studio-button small", onclick: move |_| { nav.push(Route::Billing { paid: String::new() }); },
                    if b.status == BillingStatus::PastDue { "Manage billing" } else { "Choose a plan" }
                }
            } else if b.status == BillingStatus::Lapsed {
                span { " Ask an owner to choose a plan." }
            }
        }
    }
}
