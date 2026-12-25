//! LTI 1.3: whether a launch really comes from the LMS it names, and what it
//! says about the learner.
//!
//! Pure: no network, no clock and no storage. The caller fetches the LMS's
//! public keys, says what time it is, and keeps the one-time values (`state`
//! and `nonce`) it gave out, which it must also use up.
//!
//! An LMS signs a launch as a JWT. `signed_claims` checks the signature and
//! `message` everything the claims have to say. A caller needs both, so
//! [`verify`] does them in order.

use aws_lc_rs::signature::{RsaPublicKeyComponents, RSA_PKCS1_2048_8192_SHA256};
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine as _;
use serde::Deserialize;
use serde_json::{json, Value};

mod key;

pub use key::{KeyError, SigningKey, ASSERTION_SECONDS};

/// The longest launch looked at. A real one is a few KB.
pub const MAX_TOKEN: usize = 64 * 1024;
/// How long, in seconds, someone may take to pick a course.
const PICK_SECONDS: i64 = 60 * 60;
/// How far apart, in seconds, the LMS's clock and ours may be.
pub const SKEW: i64 = 60;
/// The oldest a launch may be, in seconds, whatever its own expiry says.
pub const MAX_AGE: i64 = 60 * 60;
/// The longest an id may be, in bytes, as the standard has it.
const MAX_ID: usize = 255;
/// Most characters kept of a name or a title.
const MAX_LABEL: usize = 200;
/// Most of an LMS's keys looked through.
const MAX_KEYS: usize = 50;

const CLAIM: &str = "https://purl.imsglobal.org/spec/lti/claim/";
const GRADES: &str = "https://purl.imsglobal.org/spec/lti-ags/claim/endpoint";
const NAMES: &str = "https://purl.imsglobal.org/spec/lti-nrps/claim/namesroleservice";
const PICKING: &str = "https://purl.imsglobal.org/spec/lti-dl/claim/";
/// Leave to send scores to the gradebook, and to read the class list.
pub const SCORE_SCOPE: &str = "https://purl.imsglobal.org/spec/lti-ags/scope/score";
pub const NAMES_SCOPE: &str = "https://purl.imsglobal.org/spec/lti-nrps/scope/contextmembership.readonly";
/// Longest address of a service taken.
const MAX_ADDRESS: usize = 2000;
const ROLE: &str = "http://purl.imsglobal.org/vocab/lis/v2/membership#";

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum LaunchError {
    #[error("the launch isn't in a form that can be read")]
    Malformed,
    #[error("the launch isn't signed with RS256")]
    Algorithm,
    /// Worth one fresh look at the LMS's keys: it may have changed them.
    #[error("the launch is signed with a key the LMS doesn't list")]
    UnknownKey,
    #[error("the launch's signature is wrong")]
    Signature,
    #[error("the launch comes from another LMS")]
    Issuer,
    #[error("the launch is meant for another tool")]
    Audience,
    #[error("the launch is too old, or from the future")]
    Time,
    #[error("the launch doesn't answer this sign-in")]
    Nonce,
    #[error("the launch is from a deployment that isn't registered")]
    Deployment,
    #[error("the launch isn't LTI 1.3")]
    Version,
    #[error("the launch is of a kind that isn't supported")]
    MessageType,
    #[error("the launch names no link")]
    ResourceLink,
    #[error("only a teacher can add a course")]
    NotTeacher,
    #[error("the LMS doesn't take links to courses here")]
    NoLinks,
}

/// The LMS as it was registered, and the value given out at sign-in.
#[derive(Debug, Clone, Copy)]
pub struct Expected<'a> {
    pub issuer: &'a str,
    pub client_id: &'a str,
    pub deployments: &'a [String],
    pub nonce: &'a str,
}

/// What the learner is in the course they came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LaunchRole {
    Instructor,
    Learner,
}

/// A launch that passed every check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Launch {
    /// The LMS's id for the person; none when it launches them anonymously.
    pub user: Option<String>,
    pub name: Option<String>,
    pub role: LaunchRole,
    pub deployment: String,
    /// The link in the LMS that was opened.
    pub resource_link: String,
    /// The course in the LMS, and what it is called there.
    pub context: Option<String>,
    pub context_title: Option<String>,
    /// The address the LMS means to open. It is signed; the one in the
    /// sign-in request isn't.
    pub target: String,
    /// This link's column in the gradebook, when scores may be sent to it.
    pub gradebook: Option<String>,
    /// Where the class list is, when it may be read.
    pub class_list: Option<String>,
}

/// What an LMS sends someone here for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Message {
    /// To take a course.
    Launch(Box<Launch>),
    /// To pick one, for a link the LMS then makes (Deep Linking).
    Pick(Pick),
}

/// A teacher who is to pick a course.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pick {
    pub deployment: String,
    /// Where the choice is posted.
    pub return_url: String,
    /// Goes back with the choice as it came.
    pub data: Option<String>,
    /// Whether a column in the gradebook may be asked for.
    pub gradebook: bool,
}

/// A course that was picked.
#[derive(Debug, Clone, Copy)]
pub struct Picked<'a> {
    pub title: &'a str,
    /// What the link opens.
    pub url: &'a str,
    pub scored: bool,
}

impl Pick {
    /// The answer to the LMS: a link to `course`, or none to call it off.
    /// `nonce` must never be used twice.
    pub fn answer(&self, key: &SigningKey, issuer: &str, client_id: &str, course: Option<Picked>, nonce: &str, now: i64) -> Result<String, KeyError> {
        let items: Vec<Value> = course
            .iter()
            .map(|c| {
                let mut item = json!({ "type": "ltiResourceLink", "title": c.title, "url": c.url });
                if c.scored && self.gradebook {
                    item["lineItem"] = json!({ "scoreMaximum": 100, "label": c.title });
                }
                item
            })
            .collect();
        let mut claims = json!({ "iss": client_id, "aud": issuer, "iat": now, "exp": now + PICK_SECONDS, "nonce": nonce });
        claims[format!("{CLAIM}message_type")] = json!("LtiDeepLinkingResponse");
        claims[format!("{CLAIM}version")] = json!("1.3.0");
        claims[format!("{CLAIM}deployment_id")] = json!(self.deployment);
        claims[format!("{PICKING}content_items")] = json!(items);
        if let Some(d) = &self.data {
            claims[format!("{PICKING}data")] = json!(d);
        }
        key.sign(&claims)
    }
}

/// Whether someone with these roles teaches the class. Only the role in this
/// course counts: an administrator of the LMS, or a teacher elsewhere, is a
/// learner here unless it says otherwise.
pub fn teaches<'a>(mut roles: impl Iterator<Item = &'a str>) -> bool {
    roles.any(|r| r == "Instructor" || r.strip_prefix(ROLE) == Some("Instructor"))
}

#[derive(Deserialize)]
struct Header {
    alg: String,
    #[serde(default)]
    kid: Option<String>,
    /// Extensions the reader must know. We know none.
    #[serde(default)]
    crit: Option<Value>,
}

/// Check a launch: its signature against the LMS's `keys` (a JWK set), then
/// its claims at `now`, in seconds since 1970.
pub fn verify(token: &str, keys: &Value, expected: &Expected, now: i64) -> Result<Message, LaunchError> {
    message(&signed_claims(token, keys)?, expected, now)
}

/// The claims of a token signed by one of `keys`. Only RS256, which LTI
/// requires: taking the token's word for how to check it is the classic hole.
fn signed_claims(token: &str, keys: &Value) -> Result<Value, LaunchError> {
    if token.len() > MAX_TOKEN {
        return Err(LaunchError::Malformed);
    }
    let (signed, signature) = token.rsplit_once('.').ok_or(LaunchError::Malformed)?;
    let (header, claims) = signed.split_once('.').filter(|(_, c)| !c.contains('.')).ok_or(LaunchError::Malformed)?;
    let decode = |part: &str| URL_SAFE_NO_PAD.decode(part).map_err(|_| LaunchError::Malformed);
    let head: Header = serde_json::from_slice(&decode(header)?).map_err(|_| LaunchError::Malformed)?;
    if head.alg != "RS256" {
        return Err(LaunchError::Algorithm);
    }
    if head.crit.is_some() {
        return Err(LaunchError::Malformed);
    }
    let kid = head.kid.ok_or(LaunchError::UnknownKey)?;
    let signature = decode(signature)?;
    let key = find_key(keys, &kid).ok_or(LaunchError::UnknownKey)?;
    key.verify(&RSA_PKCS1_2048_8192_SHA256, signed.as_bytes(), &signature).map_err(|_| LaunchError::Signature)?;
    serde_json::from_slice(&decode(claims)?).map_err(|_| LaunchError::Malformed)
}

fn find_key(keys: &Value, kid: &str) -> Option<RsaPublicKeyComponents<Vec<u8>>> {
    let text = |k: &Value, name: &str| k.get(name).and_then(Value::as_str).map(str::to_owned);
    let key = keys.get("keys")?.as_array()?.iter().take(MAX_KEYS).find(|k| {
        text(k, "kid").as_deref() == Some(kid)
            && text(k, "kty").as_deref() == Some("RSA")
            && text(k, "use").is_none_or(|u| u == "sig")
            && text(k, "alg").is_none_or(|a| a == "RS256")
    })?;
    let number = |name: &str| {
        let bytes = URL_SAFE_NO_PAD.decode(text(key, name)?).ok()?;
        // Some write a zero in front, which isn't taken.
        let first = bytes.iter().position(|b| *b != 0)?;
        Some(bytes[first..].to_vec())
    };
    Some(RsaPublicKeyComponents { n: number("n")?, e: number("e")? })
}

/// What the claims of a launch say, once they hold.
fn message(claims: &Value, expected: &Expected, now: i64) -> Result<Message, LaunchError> {
    let text = |v: &Value, name: &str| v.get(name).and_then(Value::as_str).map(str::to_owned);
    let lti = |name: &str| claims.get(format!("{CLAIM}{name}"));
    let lti_text = |name: &str| lti(name).and_then(Value::as_str).map(str::to_owned);
    let id = |s: Option<String>| s.filter(|s| !s.is_empty() && s.len() <= MAX_ID);

    if text(claims, "iss").as_deref() != Some(expected.issuer) {
        return Err(LaunchError::Issuer);
    }
    let azp = text(claims, "azp");
    let meant = match claims.get("aud") {
        Some(Value::String(one)) => one == expected.client_id,
        // Meant for several, it has to say which of them asked for it.
        Some(Value::Array(all)) => all.iter().any(|a| a.as_str() == Some(expected.client_id)) && (all.len() == 1 || azp.is_some()),
        _ => false,
    };
    if !meant || azp.is_some_and(|a| a != expected.client_id) {
        return Err(LaunchError::Audience);
    }
    let time = |name: &str| claims.get(name).and_then(|v| v.as_i64().or_else(|| v.as_f64().map(|f| f as i64))).ok_or(LaunchError::Time);
    let (made, ends) = (time("iat")?, time("exp")?);
    if ends <= now.saturating_sub(SKEW) || made > now.saturating_add(SKEW) || made < now.saturating_sub(MAX_AGE + SKEW) {
        return Err(LaunchError::Time);
    }
    if expected.nonce.is_empty() || text(claims, "nonce").as_deref() != Some(expected.nonce) {
        return Err(LaunchError::Nonce);
    }
    if lti_text("version").as_deref() != Some("1.3.0") {
        return Err(LaunchError::Version);
    }
    let picking = match lti_text("message_type").as_deref() {
        Some("LtiResourceLinkRequest") => false,
        Some("LtiDeepLinkingRequest") => true,
        _ => return Err(LaunchError::MessageType),
    };
    let deployment = id(lti_text("deployment_id")).filter(|d| expected.deployments.contains(d)).ok_or(LaunchError::Deployment)?;
    let roles = lti("roles").and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
    let teaches = teaches(roles.iter().filter_map(Value::as_str));
    let address = |v: Option<&Value>, name: &str| v.and_then(|v| text(v, name)).filter(|a| !a.is_empty() && a.len() <= MAX_ADDRESS);
    if picking {
        // An administrator may add a course too; only a plain learner may not.
        if !teaches && roles.iter().filter_map(Value::as_str).any(|r| r == "Learner" || r.strip_prefix(ROLE) == Some("Learner")) {
            return Err(LaunchError::NotTeacher);
        }
        let settings = claims.get(format!("{PICKING}deep_linking_settings")).ok_or(LaunchError::Malformed)?;
        let takes = settings.get("accept_types").and_then(Value::as_array);
        if !takes.is_some_and(|t| t.iter().any(|t| t.as_str() == Some("ltiResourceLink"))) {
            return Err(LaunchError::NoLinks);
        }
        return Ok(Message::Pick(Pick {
            deployment,
            return_url: address(Some(settings), "deep_link_return_url").ok_or(LaunchError::Malformed)?,
            data: text(settings, "data"),
            gradebook: settings.get("accept_lineitem").and_then(Value::as_bool) != Some(false),
        }));
    }
    let resource_link = id(lti("resource_link").and_then(|r| text(r, "id"))).ok_or(LaunchError::ResourceLink)?;
    let target = lti_text("target_link_uri").ok_or(LaunchError::Malformed)?;
    let user = match claims.get("sub") {
        None | Some(Value::Null) => None,
        Some(v) => Some(id(v.as_str().map(str::to_owned)).ok_or(LaunchError::Malformed)?),
    };
    let grades = claims.get(GRADES).filter(|g| {
        let scopes = g.get("scope").and_then(Value::as_array);
        scopes.is_some_and(|all| all.iter().any(|s| s.as_str() == Some(SCORE_SCOPE)))
    });
    let label = |s: Option<String>| {
        s.map(|s| s.chars().filter(|c| !c.is_control()).take(MAX_LABEL).collect::<String>().trim().to_owned()).filter(|s| !s.is_empty())
    };
    let context = lti("context");
    Ok(Message::Launch(Box::new(Launch {
        user,
        name: label(text(claims, "name")),
        role: if teaches { LaunchRole::Instructor } else { LaunchRole::Learner },
        deployment,
        resource_link,
        context: id(context.and_then(|c| text(c, "id"))),
        context_title: label(context.and_then(|c| text(c, "title").or_else(|| text(c, "label")))),
        target,
        gradebook: address(grades, "lineitem"),
        class_list: address(claims.get(NAMES), "context_memberships_url"),
    })))
}

#[cfg(test)]
mod tests;
