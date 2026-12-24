use serde_json::json;

use super::*;

// A launch signed once with a key that was then thrown away.
const HEADER: &str = "eyJhbGciOiAiUlMyNTYiLCAia2lkIjogImsxIiwgInR5cCI6ICJKV1QifQ";
const CLAIMS: &str = "eyJpc3MiOiAiaHR0cHM6Ly9sbXMuZXhhbXBsZSIsICJhdWQiOiAidG9vbC0xIiwgImlhdCI6IDEwMDAwMDAsICJleHAiOiAxMDAwMzAwLCAibm9uY2UiOiAibi0xIiwgInN1YiI6ICJ1LTEiLCAiaHR0cHM6Ly9wdXJsLmltc2dsb2JhbC5vcmcvc3BlYy9sdGkvY2xhaW0vdmVyc2lvbiI6ICIxLjMuMCIsICJodHRwczovL3B1cmwuaW1zZ2xvYmFsLm9yZy9zcGVjL2x0aS9jbGFpbS9tZXNzYWdlX3R5cGUiOiAiTHRpUmVzb3VyY2VMaW5rUmVxdWVzdCIsICJodHRwczovL3B1cmwuaW1zZ2xvYmFsLm9yZy9zcGVjL2x0aS9jbGFpbS9kZXBsb3ltZW50X2lkIjogImQtMSIsICJodHRwczovL3B1cmwuaW1zZ2xvYmFsLm9yZy9zcGVjL2x0aS9jbGFpbS9yZXNvdXJjZV9saW5rIjogeyJpZCI6ICJyLTEifSwgImh0dHBzOi8vcHVybC5pbXNnbG9iYWwub3JnL3NwZWMvbHRpL2NsYWltL3RhcmdldF9saW5rX3VyaSI6ICJodHRwczovL3Rvb2wuZXhhbXBsZS94In0";
const SIGNATURE: &str = "l1EJ-h1AuRw5alQYEfdx155B5zSY_2GU-uSCSkdSbrSA2vYWEzvFSgKIIHYUMiEZpDEHGWvcYpzWDiED2tHNN3C5IWvKWs3a4Tixit1MxmbnEQtZSVxVQCp0dmaKyn-AUpyMSWDcs8IhSoQ5os-WGzySyqicrZqoaiE7Eg_6v1gh9YNZK_ZouFMkAZVx5h7xSyiXvwWUatXUF5bOXYdQt5mekDiqg2SCYsaGwEByxJrLY6LIADSiB0RF-ObkggiCMYJUgndr82MV6BXsIQHkiR7empOGCsxCPeO768IqmFENC7cGfHZ938wh07PdKwpDmv-WbA7pDfK776Eqd6ceyg";
const MODULUS: &str = "9YzhnojCX11wFsPxLtBEi-GCCc-Y1kIQqAb5uQtHTgOUnQbUhz3frqOmLCycBB1Qk3kYp1Xa2fZB3ZCMg3CrMxyJmyLBH-fxlACBEuCvAmcPQ68BSrdK-6aX1iurK68uDCrUWPKJSBD7r1n7Vm6zZQlSAdWULiPr0VZ-rguoUjzvAspsgN8HBV28JSi-CCItOKBoCsl7WBcHeMVVIkOi4waX_eVrdHAyWTuv5V9VUPGV3Awh3Jcr8lYTqJMOfvOeXCq0E08GBh9B7pqZjw2wI8ykXrcZfnzqwdsHRtlRQkfppUeAentnaoeAtFKk_cWQgw17c24jMLJZgEvvOpSLzQ";
const NOW: i64 = 1_000_010;

fn keys() -> Value {
    json!({ "keys": [{ "kty": "RSA", "kid": "other", "n": "AQAB", "e": "AQAB" }, { "kty": "RSA", "kid": "k1", "use": "sig", "alg": "RS256", "n": MODULUS, "e": "AQAB" }] })
}

fn token() -> String {
    format!("{HEADER}.{CLAIMS}.{SIGNATURE}")
}

fn with<T>(f: impl FnOnce(&Expected) -> T) -> T {
    let deployments = ["d-1".to_owned()];
    f(&Expected { issuer: "https://lms.example", client_id: "tool-1", deployments: &deployments, nonce: "n-1" })
}

fn launch(claims: &Value, expected: &Expected, now: i64) -> Result<Launch, LaunchError> {
    match message(claims, expected, now)? {
        Message::Launch(l) => Ok(*l),
        other => panic!("{other:?}"),
    }
}

fn claims() -> Value {
    signed_claims(&token(), &keys()).unwrap()
}

/// The verdict on the good claims with one of them changed; null takes it out.
fn changed(name: &str, value: Value) -> Result<Launch, LaunchError> {
    let mut c = claims();
    let map = c.as_object_mut().unwrap();
    let name = if ["iss", "aud", "azp", "iat", "exp", "nonce", "sub", "name"].contains(&name) { name.to_owned() } else { format!("{CLAIM}{name}") };
    if value.is_null() { map.remove(&name); } else { map.insert(name, value); }
    with(|e| launch(&c, e, NOW))
}

#[test]
fn a_signed_launch_is_taken() {
    let Message::Launch(l) = with(|e| verify(&token(), &keys(), e, NOW)).unwrap() else { panic!() };
    assert_eq!((l.user.as_deref(), l.resource_link.as_str(), l.role), (Some("u-1"), "r-1", LaunchRole::Learner));
    // A zero in front of the modulus is the same number.
    let mut n = vec![0];
    n.extend(URL_SAFE_NO_PAD.decode(MODULUS).unwrap());
    let mut k = keys();
    k["keys"][1]["n"] = json!(URL_SAFE_NO_PAD.encode(n));
    assert!(signed_claims(&token(), &k).is_ok());
}

#[test]
fn a_forged_launch_is_refused() {
    let encode = |v: Value| URL_SAFE_NO_PAD.encode(v.to_string());
    let mut c = claims();
    c["sub"] = json!("someone-else");
    let refused = |t: String| signed_claims(&t, &keys()).unwrap_err();
    assert_eq!(refused(format!("{HEADER}.{}.{SIGNATURE}", encode(c))), LaunchError::Signature);
    assert_eq!(refused(format!("{HEADER}.{CLAIMS}.")), LaunchError::Signature);
    for alg in ["none", "None", "HS256", "rs256", "PS256"] {
        assert_eq!(refused(format!("{}.{CLAIMS}.{SIGNATURE}", encode(json!({ "alg": alg, "kid": "k1" })))), LaunchError::Algorithm);
    }
    assert_eq!(refused(format!("{}.{CLAIMS}.{SIGNATURE}", encode(json!({ "alg": "RS256", "kid": "new" })))), LaunchError::UnknownKey);
    assert_eq!(refused(format!("{}.{CLAIMS}.{SIGNATURE}", encode(json!({ "alg": "RS256" })))), LaunchError::UnknownKey);
    // A key carried in the launch itself is no key of the LMS's.
    assert_eq!(refused(format!("{}.{CLAIMS}.{SIGNATURE}", encode(json!({ "alg": "RS256", "kid": "x", "jwk": keys()["keys"][1] })))), LaunchError::UnknownKey);
    assert_eq!(refused(format!("{}.{CLAIMS}.{SIGNATURE}", encode(json!({ "alg": "RS256", "kid": "k1", "crit": ["x"] })))), LaunchError::Malformed);
    for bad in ["", ".", "..", "a.b", "a.b.c.d", &"a".repeat(MAX_TOKEN + 1)] {
        assert_eq!(refused(bad.to_owned()), LaunchError::Malformed);
    }
}

#[test]
fn a_key_for_something_else_is_not_used() {
    for (name, value) in [("use", "enc"), ("alg", "RS512"), ("kty", "EC")] {
        let mut k = keys();
        k["keys"][1][name] = json!(value);
        assert_eq!(signed_claims(&token(), &k).unwrap_err(), LaunchError::UnknownKey);
    }
    assert_eq!(signed_claims(&token(), &json!({})).unwrap_err(), LaunchError::UnknownKey);
}

#[test]
fn a_launch_for_someone_else_is_refused() {
    use LaunchError::*;
    let null = Value::Null;
    for (name, value, why) in [
        ("iss", json!("https://evil.example"), Issuer),
        ("iss", null.clone(), Issuer),
        ("aud", json!("tool-2"), Audience),
        ("aud", json!(["tool-1", "tool-2"]), Audience),
        ("aud", null.clone(), Audience),
        ("azp", json!("tool-2"), Audience),
        ("nonce", json!("n-2"), Nonce),
        ("nonce", null.clone(), Nonce),
        ("deployment_id", json!("d-2"), Deployment),
        ("deployment_id", null.clone(), Deployment),
        ("version", json!("1.1"), Version),
        ("message_type", json!("LtiSubmissionReviewRequest"), MessageType),
        ("resource_link", null.clone(), ResourceLink),
        ("target_link_uri", null, Malformed),
        ("sub", json!(7), Malformed),
        ("sub", json!("x".repeat(256)), Malformed),
    ] {
        assert_eq!(changed(name, value.clone()), Err(why), "{name}: {value}");
    }
    assert!(changed("aud", json!(["tool-1"])).is_ok());
    // An empty nonce never matches, even if both are.
    let mut c = claims();
    c["nonce"] = json!("");
    assert_eq!(with(|e| launch(&c, &Expected { nonce: "", ..*e }, NOW)), Err(Nonce));
}

#[test]
fn a_launch_is_good_for_a_short_time() {
    let at = |now| with(|e| launch(&claims(), e, now)).is_ok();
    // Made at 1,000,000 and good for five minutes, give or take the clocks.
    assert!(at(1_000_000 - SKEW) && !at(1_000_000 - SKEW - 1));
    assert!(at(1_000_300 + SKEW - 1) && !at(1_000_300 + SKEW));
    // One that says it is good for ever isn't.
    let mut c = claims();
    c["exp"] = json!(i64::MAX);
    assert_eq!(with(|e| launch(&c, e, 1_000_000 + MAX_AGE + SKEW + 1)), Err(LaunchError::Time));
    assert_eq!(changed("exp", Value::Null), Err(LaunchError::Time));
    assert_eq!(changed("iat", json!("soon")), Err(LaunchError::Time));
}

#[test]
fn who_the_person_is() {
    let role = |r: Value| changed("roles", r).unwrap().role;
    assert_eq!(role(json!([format!("{ROLE}Learner"), format!("{ROLE}Instructor")])), LaunchRole::Instructor);
    // A teacher in the school at large, or a student who assists, isn't one here.
    assert_eq!(role(json!(["http://purl.imsglobal.org/vocab/lis/v2/institution/person#Instructor"])), LaunchRole::Learner);
    assert_eq!(role(json!(["http://purl.imsglobal.org/vocab/lis/v2/membership/Instructor#TeachingAssistant"])), LaunchRole::Learner);
    assert_eq!(role(json!("Instructor")), LaunchRole::Learner);
    assert_eq!(changed("sub", Value::Null).unwrap().user, None);
    assert_eq!(changed("name", json!(" Ada\u{0}\n ")).unwrap().name.as_deref(), Some("Ada"));
    assert_eq!(changed("name", json!("é".repeat(500))).unwrap().name.unwrap().chars().count(), MAX_LABEL);
    let l = changed("context", json!({ "id": "c-1", "label": "BIO1" })).unwrap();
    assert_eq!((l.context.as_deref(), l.context_title.as_deref()), (Some("c-1"), Some("BIO1")));
}

#[test]
fn what_the_lms_offers_for_the_link() {
    let with_claim = |name: &str, value: Value| {
        let mut c = claims();
        c.as_object_mut().unwrap().insert(name.to_owned(), value);
        with(|e| launch(&c, e, NOW)).unwrap()
    };
    let l = with(|e| launch(&claims(), e, NOW)).unwrap();
    assert_eq!((l.gradebook, l.class_list), (None, None));
    let column = |scopes: Value| with_claim(GRADES, json!({ "scope": scopes, "lineitem": "https://lms.example/li/1?t=2" })).gradebook;
    assert_eq!(column(json!(["x", SCORE_SCOPE])).as_deref(), Some("https://lms.example/li/1?t=2"));
    // Not without leave to use it, nor when the link has no column.
    assert_eq!(column(json!(["https://purl.imsglobal.org/spec/lti-ags/scope/lineitem"])), None);
    assert_eq!(column(Value::Null), None);
    assert_eq!(with_claim(GRADES, json!({ "scope": [SCORE_SCOPE], "lineitems": "https://lms.example/li" })).gradebook, None);
    let list = |at: Value| with_claim(NAMES, json!({ "context_memberships_url": at })).class_list;
    assert_eq!(list(json!("https://lms.example/m")).as_deref(), Some("https://lms.example/m"));
    assert_eq!((list(json!(7)), list(json!("")), list(json!("x".repeat(MAX_ADDRESS + 1)))), (None, None, None));
}

/// A teacher sent to pick a course, with the settings changed.
fn picking(roles: Value, change: impl FnOnce(&mut Value)) -> Result<Pick, LaunchError> {
    let mut c = claims();
    c[format!("{CLAIM}message_type")] = json!("LtiDeepLinkingRequest");
    c[format!("{CLAIM}roles")] = roles;
    c.as_object_mut().unwrap().remove(&format!("{CLAIM}resource_link"));
    c.as_object_mut().unwrap().remove(&format!("{CLAIM}target_link_uri"));
    let settings = &mut c[format!("{PICKING}deep_linking_settings")];
    *settings = json!({ "deep_link_return_url": "https://lms.example/back", "accept_types": ["link", "ltiResourceLink"], "data": "d&1" });
    change(settings);
    match with(|e| message(&c, e, NOW))? {
        Message::Pick(p) => Ok(p),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_teacher_picks_a_course() {
    let teacher = || json!([format!("{ROLE}Instructor")]);
    let p = picking(teacher(), |_| {}).unwrap();
    assert_eq!((p.deployment.as_str(), p.return_url.as_str(), p.data.as_deref(), p.gradebook), ("d-1", "https://lms.example/back", Some("d&1"), true));
    assert!(!picking(teacher(), |s| s["accept_lineitem"] = json!(false)).unwrap().gradebook);
    assert!(picking(json!(["http://purl.imsglobal.org/vocab/lis/v2/institution/person#Administrator"]), |_| {}).is_ok());
    assert_eq!(picking(json!([format!("{ROLE}Learner")]), |_| {}), Err(LaunchError::NotTeacher));
    assert_eq!(picking(teacher(), |s| s["accept_types"] = json!(["file"])), Err(LaunchError::NoLinks));
    assert_eq!(picking(teacher(), |s| s["deep_link_return_url"] = json!(null)), Err(LaunchError::Malformed));
    assert_eq!(picking(teacher(), |s| *s = Value::Null), Err(LaunchError::NoLinks));
}

#[test]
fn the_choice_goes_back_signed() {
    let key = SigningKey::generate().unwrap();
    let read = |p: &Pick, c: Option<Picked>| {
        let token = p.answer(&key, "https://lms.example", "tool-1", c, "n", NOW).unwrap();
        signed_claims(&token, &json!({ "keys": [key.public_jwk()] })).unwrap()
    };
    let pick = picking(json!([]), |_| {}).unwrap();
    let course = Picked { title: "Fire safety", url: "https://tool.example/c", scored: true };
    let c = read(&pick, Some(course));
    assert_eq!((&c["iss"], &c["aud"], &c["nonce"]), (&json!("tool-1"), &json!("https://lms.example"), &json!("n")));
    assert_eq!((&c[format!("{CLAIM}message_type")], &c[format!("{CLAIM}deployment_id")]), (&json!("LtiDeepLinkingResponse"), &json!("d-1")));
    assert_eq!(c[format!("{PICKING}data")], "d&1");
    let items = |c: &Value| c[format!("{PICKING}content_items")].clone();
    let link = json!({ "type": "ltiResourceLink", "title": "Fire safety", "url": "https://tool.example/c" });
    let mut graded = link.clone();
    graded["lineItem"] = json!({ "scoreMaximum": 100, "label": "Fire safety" });
    assert_eq!(items(&c), json!([graded]));
    // No column for a course that scores nothing, or that the LMS won't make.
    assert_eq!(items(&read(&pick, Some(Picked { scored: false, ..course }))), json!([link]));
    let c = read(&Pick { gradebook: false, data: None, ..pick.clone() }, Some(course));
    assert_eq!((items(&c), c.get(format!("{PICKING}data"))), (json!([link]), None));
    assert_eq!(items(&read(&pick, None)), json!([]), "called off");
}
