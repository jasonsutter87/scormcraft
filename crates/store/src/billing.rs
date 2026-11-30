//! What each organisation pays for: its payment provider customer and
//! subscription, as the provider last reported them. SCORMCraft never stores
//! card details; the provider (Stripe) holds those.

use async_trait::async_trait;
use scormcraft_core::{now, Id, Timestamp};

use crate::rows::{db_time, parse_id, parse_time};
use crate::{Database, Result};

/// An organisation's billing, as the payment provider last reported it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Billing {
    /// The provider's customer (`cus_…`), once the organisation has one.
    pub customer_id: Option<String>,
    pub subscription: Option<Subscription>,
}

/// A subscription as the provider reported it in its last event.
#[derive(Debug, Clone, PartialEq)]
pub struct Subscription {
    /// `sub_…`
    pub id: String,
    /// Its one line item (`si_…`), whose quantity is the number of seats.
    pub item_id: String,
    /// The price's lookup key, which names the plan.
    pub price_key: String,
    /// The provider's status: `trialing`, `active`, `past_due`, `canceled`,
    /// `unpaid`, `incomplete`, `incomplete_expired` or `paused`.
    pub status: String,
    pub seats: u32,
    pub period_end: Option<Timestamp>,
    pub trial_end: Option<Timestamp>,
}

#[async_trait]
pub trait BillingStore: Send + Sync {
    /// The tenant's billing; the default (nothing) for one that never paid.
    async fn billing(&self, tenant: &Id) -> Result<Billing>;
    async fn set_customer(&self, tenant: &Id, customer_id: &str) -> Result<()>;
    /// Record the subscription from the provider's latest event about it.
    async fn set_subscription(&self, tenant: &Id, sub: &Subscription) -> Result<()>;
    /// Whose customer this is, if any tenant's.
    async fn tenant_for_customer(&self, customer_id: &str) -> Result<Option<Id>>;
}

#[async_trait]
impl BillingStore for Database {
    async fn billing(&self, tenant: &Id) -> Result<Billing> {
        let conn = self.conn().await;
        let mut rows = conn
            .query(
                "SELECT customer_id, subscription_id, item_id, price_key, status, seats, period_end, trial_end
                 FROM billing WHERE tenant_id = ?1",
                [tenant.as_str()],
            )
            .await?;
        let Some(r) = rows.next().await? else { return Ok(Billing::default()) };
        let time = |v: Option<String>| v.map(parse_time).transpose();
        let subscription = match r.get::<Option<String>>(1)? {
            Some(id) => Some(Subscription {
                id,
                item_id: r.get::<Option<String>>(2)?.unwrap_or_default(),
                price_key: r.get::<Option<String>>(3)?.unwrap_or_default(),
                status: r.get::<Option<String>>(4)?.unwrap_or_default(),
                seats: r.get::<Option<i64>>(5)?.unwrap_or(0).try_into().unwrap_or(0),
                period_end: time(r.get(6)?)?,
                trial_end: time(r.get(7)?)?,
            }),
            None => None,
        };
        Ok(Billing { customer_id: r.get(0)?, subscription })
    }

    async fn set_customer(&self, tenant: &Id, customer_id: &str) -> Result<()> {
        let conn = self.conn().await;
        conn.execute(
            "INSERT INTO billing (tenant_id, customer_id, updated_at) VALUES (?1, ?2, ?3)
             ON CONFLICT (tenant_id) DO UPDATE SET customer_id = excluded.customer_id, updated_at = excluded.updated_at",
            libsql::params![tenant.as_str(), customer_id, db_time(now())],
        )
        .await?;
        Ok(())
    }

    async fn set_subscription(&self, tenant: &Id, sub: &Subscription) -> Result<()> {
        let conn = self.conn().await;
        conn.execute(
            "INSERT INTO billing (tenant_id, subscription_id, item_id, price_key, status, seats, period_end, trial_end, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
             ON CONFLICT (tenant_id) DO UPDATE SET subscription_id = excluded.subscription_id, item_id = excluded.item_id,
                 price_key = excluded.price_key, status = excluded.status, seats = excluded.seats,
                 period_end = excluded.period_end, trial_end = excluded.trial_end, updated_at = excluded.updated_at",
            libsql::params![
                tenant.as_str(),
                sub.id.as_str(),
                sub.item_id.as_str(),
                sub.price_key.as_str(),
                sub.status.as_str(),
                i64::from(sub.seats),
                sub.period_end.map(db_time),
                sub.trial_end.map(db_time),
                db_time(now())
            ],
        )
        .await?;
        Ok(())
    }

    async fn tenant_for_customer(&self, customer_id: &str) -> Result<Option<Id>> {
        let conn = self.conn().await;
        let mut rows = conn.query("SELECT tenant_id FROM billing WHERE customer_id = ?1", [customer_id]).await?;
        rows.next().await?.map(|r| parse_id(r.get(0)?)).transpose()
    }
}
