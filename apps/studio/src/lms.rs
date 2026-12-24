//! The LMS connections page: the LMSs that may open this organisation's
//! courses by LTI 1.3. An LMS wants this server's addresses before it gives
//! out its own details, so one is added by name and filled in afterwards.

use dioxus::prelude::*;
use scormcraft_api::{LtiClassInfo, LtiClassLearners, LtiGradeInfo, LtiLearnerInfo, LtiPlatformInfo, LtiPlatformRequest};
use scormcraft_core::Id;

use crate::copy_button::CopyButton;
use crate::i18n::tr;
use crate::trf;
use crate::{api, Route, Session};

#[component]
pub fn LmsPage() -> Element {
    let session = use_context::<Session>();
    let nav = navigator();
    let mut list = use_signal(|| None::<Result<Vec<LtiPlatformInfo>, String>>);
    let mut name = use_signal(String::new);
    let mut error = use_signal(|| None::<String>);
    let mut busy = use_signal(|| false);
    let load = use_callback(move |()| {
        let tenant = session.tenant.peek().as_ref().map(|t| t.id.clone());
        spawn(async move {
            if let Some(t) = tenant {
                list.set(Some(api::lms_list(&t).await.map_err(|e| e.describe())));
            }
        });
    });
    use_hook(|| load(()));
    let add = move |e: FormEvent| async move {
        e.prevent_default();
        let Some(tenant) = session.tenant.peek().as_ref().map(|t| t.id.clone()) else { return };
        let called = name.peek().trim().to_owned();
        if called.is_empty() || busy() {
            return;
        }
        busy.set(true);
        match api::add_lms(&tenant, &LtiPlatformRequest { name: called, ..Default::default() }).await {
            Ok(_) => {
                name.set(String::new());
                error.set(None);
                load(());
            }
            Err(e) => error.set(Some(e.describe())),
        }
        busy.set(false);
    };
    let Some(tenant) = session.tenant.read().clone() else {
        return rsx! { div { class: "studio-empty", {tr("You aren't a member of any organisation yet.")} } };
    };
    rsx! {
        main { class: "studio-library team",
            div { class: "studio-library-head",
                button { r#type: "button", class: "studio-button ghost", onclick: move |_| { nav.push(Route::Library {}); }, {tr("← Courses")} }
                h1 { {tr("LMS connections")} }
            }
            p { class: "studio-muted", {tr("Connect an LMS with LTI 1.3, and learners open your published courses from it, signed in, with their place kept here.")} }
            form { class: "team-invite", onsubmit: add,
                label { class: "studio-field",
                    span { {tr("Name of the LMS")} }
                    input { r#type: "text", required: true, maxlength: "100", placeholder: tr("Our Moodle"), value: "{name}", oninput: move |e| name.set(e.value()) }
                }
                button { r#type: "submit", class: "studio-button", disabled: busy(), {tr("Add an LMS")} }
            }
            if let Some(e) = error() {
                p { class: "studio-error", role: "alert", "{e}" }
            }
            match list() {
                None => rsx! { p { class: "studio-muted", {tr("Loading…")} } },
                Some(Err(e)) => rsx! { p { class: "studio-error", role: "alert", "{e}" } },
                Some(Ok(all)) => rsx! {
                    for lms in all {
                        Connection { key: "{lms.id}", tenant: tenant.id.clone(), lms, changed: move |()| load(()) }
                    }
                },
            }
        }
    }
}

#[component]
fn Connection(tenant: Id, lms: LtiPlatformInfo, changed: EventHandler<()>) -> Element {
    let mut form = use_signal(|| lms.settings.clone());
    let mut deployments = use_signal(|| lms.settings.deployments.join("\n"));
    let mut message = use_signal(|| None::<(bool, String)>);
    let mut busy = use_signal(|| false);
    let mut confirm = use_signal(|| false);
    let id = lms.id.clone();
    let save = {
        let (tenant, id) = (tenant.clone(), id.clone());
        move |e: FormEvent| {
            let (tenant, id) = (tenant.clone(), id.clone());
            async move {
                e.prevent_default();
                if busy() {
                    return;
                }
                busy.set(true);
                let mut req = form.peek().clone();
                req.deployments = deployments.peek().lines().map(|l| l.trim().to_owned()).filter(|l| !l.is_empty()).collect();
                match api::save_lms(&tenant, &id, &req).await {
                    Ok(_) => {
                        message.set(Some((true, tr("Saved.").to_owned())));
                        changed.call(());
                    }
                    Err(e) => message.set(Some((false, e.describe()))),
                }
                busy.set(false);
            }
        }
    };
    let classes = (tenant.clone(), id.clone());
    let remove = move |_| {
        let (tenant, id) = (tenant.clone(), id.clone());
        async move {
            match api::remove_lms(&tenant, &id).await {
                Ok(()) => changed.call(()),
                Err(e) => message.set(Some((false, e.describe()))),
            }
            confirm.set(false);
        }
    };
    let waiting = !lms.ready || lms.settings.deployments.is_empty();
    let title = lms.settings.name.clone();
    let addresses = [
        (tr("Login initiation URL"), lms.tool_login_url.clone()),
        (tr("Redirect URL"), lms.tool_launch_url.clone()),
        (tr("Public keyset URL"), lms.tool_keys_url.clone()),
    ];
    rsx! {
        section { class: "lms-card", "aria-label": "{title}",
            div { class: "lms-head",
                h2 { "{title}" }
                span { class: "studio-muted", if waiting { {tr("Not finished")} } else { {tr("Ready")} } }
            }
            h3 { {tr("1. Give your LMS these addresses")} }
            for (label, value) in addresses {
                label { class: "studio-field", key: "{value}",
                    span { "{label}" }
                    div { class: "publish-copy",
                        input { r#type: "text", readonly: true, value: "{value}" }
                        CopyButton { text: value.clone(), class: "studio-button small" }
                    }
                }
            }
            h3 { {tr("2. Fill in what your LMS gives you")} }
            form { class: "lms-form", onsubmit: save,
                label { class: "studio-field",
                    span { {tr("Name of the LMS")} }
                    input { r#type: "text", required: true, maxlength: "100", value: "{form.read().name}", oninput: move |e| form.write().name = e.value() }
                }
                label { class: "studio-field",
                    span { {tr("Issuer (platform ID)")} }
                    input { r#type: "text", placeholder: "https://", value: "{form.read().issuer}", oninput: move |e| form.write().issuer = e.value() }
                }
                label { class: "studio-field",
                    span { {tr("Client ID")} }
                    input { r#type: "text", value: "{form.read().client_id}", oninput: move |e| form.write().client_id = e.value() }
                }
                label { class: "studio-field",
                    span { {tr("Authentication request URL")} }
                    input { r#type: "text", placeholder: "https://", value: "{form.read().login_url}", oninput: move |e| form.write().login_url = e.value() }
                }
                label { class: "studio-field",
                    span { {tr("The LMS's public keyset URL")} }
                    input { r#type: "text", placeholder: "https://", value: "{form.read().keys_url}", oninput: move |e| form.write().keys_url = e.value() }
                }
                label { class: "studio-field",
                    span { {tr("Deployment IDs, one on each line")} }
                    textarea { rows: "2", value: "{deployments}", oninput: move |e| deployments.set(e.value()) }
                }
                label { class: "studio-field",
                    span { {tr("Access token URL, to send grades and read class lists")} }
                    input { r#type: "text", placeholder: "https://", value: "{form.read().token_url}", oninput: move |e| form.write().token_url = e.value() }
                }
                label { class: "studio-field",
                    span { {tr("Token audience, only if your LMS gives you one")} }
                    input { r#type: "text", value: "{form.read().token_audience}", oninput: move |e| form.write().token_audience = e.value() }
                }
                if let Some((ok, m)) = message() {
                    p { class: if ok { "studio-notice" } else { "studio-error" }, role: "status", "{m}" }
                }
                div { class: "publish-actions",
                    button { r#type: "submit", class: "studio-button", disabled: busy(), {tr("Save")} }
                    if confirm() {
                        button { r#type: "button", class: "studio-button danger", onclick: remove, {trf!("Disconnect {name} and delete its learners' progress", name = title)} }
                        button { r#type: "button", class: "studio-button ghost", onclick: move |_| confirm.set(false), {tr("Keep")} }
                    } else {
                        button { r#type: "button", class: "studio-button ghost", onclick: move |_| confirm.set(true), {tr("Disconnect…")} }
                    }
                }
            }
            h3 { {tr("3. Link to a course")} }
            p { class: "studio-muted", {tr("Publish the course under File › Export, and use its link for your LMS as the tool's address.")} }
            if lms.ready {
                h3 { {tr("Classes")} }
                Classes { tenant: classes.0, lms: classes.1, grades: !lms.settings.token_url.is_empty() }
            }
        }
    }
}

/// The classes an LMS has sent learners from. `grades` is whether the LMS
/// lets this server in to send them.
#[component]
fn Classes(tenant: Id, lms: Id, grades: bool) -> Element {
    let ids = (tenant.clone(), lms.clone());
    let list = use_resource(move || {
        let (tenant, lms) = ids.clone();
        async move { api::lms_classes(&tenant, &lms).await.map_err(|e| e.describe()) }
    });
    let list = list.read().clone();
    match list {
        None => rsx! { p { class: "studio-muted", {tr("Loading…")} } },
        Some(Err(e)) => rsx! { p { class: "studio-error", role: "alert", "{e}" } },
        Some(Ok(all)) if all.is_empty() => rsx! { p { class: "studio-muted", {tr("No one has opened a course from this LMS yet.")} } },
        Some(Ok(all)) => rsx! {
            ul { class: "lms-classes",
                for class in all {
                    Class { key: "{class.id}", tenant: tenant.clone(), lms: lms.clone(), class, grades }
                }
            }
        },
    }
}

#[component]
fn Class(tenant: Id, lms: Id, class: LtiClassInfo, grades: bool) -> Element {
    let mut open = use_signal(|| false);
    let mut who = use_signal(|| None::<Result<LtiClassLearners, String>>);
    let id = class.id.clone();
    let toggle = move |_| {
        open.toggle();
        if !open() {
            return;
        }
        // Read again each time: it is as the LMS has it now.
        who.set(None);
        let (tenant, lms, id) = (tenant.clone(), lms.clone(), id.clone());
        spawn(async move { who.set(Some(api::lms_class(&tenant, &lms, &id).await.map_err(|e| e.describe()))) });
    };
    let name = class.title.clone().map_or_else(|| class.course_title.clone(), |t| format!("{t} · {}", class.course_title));
    let count = trf!("{started} started, {finished} finished", finished = class.finished, started = class.started);
    rsx! {
        li {
            div { class: "lms-head",
                span { "{name}" }
                button { r#type: "button", class: "studio-button small ghost", "aria-expanded": "{open}", "aria-label": "{count}, {name}", onclick: toggle, "{count}"
                }
            }
            if open() {
                if !class.gradebook {
                    p { class: "studio-muted", {tr("This link has no place in the LMS's gradebook, so no grades are sent.")} }
                } else if !grades {
                    p { class: "studio-muted", {tr("Fill in the access token URL to send grades. Those already earned are sent then.")} }
                }
                match who() {
                    None => rsx! { p { class: "studio-muted", role: "status", {tr("Loading…")} } },
                    Some(Err(e)) => rsx! { p { class: "studio-error", role: "alert", "{e}" } },
                    Some(Ok(c)) => rsx! {
                        if let Some(why) = c.list_error {
                            p { class: "studio-muted", {trf!("Only learners who opened the course are shown: {why}.", why = why)} }
                        }
                        Learners { all: c.learners, gradebook: class.gradebook }
                    },
                }
            }
        }
    }
}

#[component]
fn Learners(all: Vec<LtiLearnerInfo>, gradebook: bool) -> Element {
    if all.is_empty() {
        return rsx! { p { class: "studio-muted", {tr("There are no learners in this class.")} } };
    }
    rsx! {
        div { class: "lms-learners",
            table {
                thead {
                    tr {
                        th { scope: "col", {tr("Learner")} }
                        th { scope: "col", {tr("Progress")} }
                        th { scope: "col", {tr("Score")} }
                        if gradebook {
                            th { scope: "col", {tr("Gradebook")} }
                        }
                    }
                }
                tbody {
                    for l in all {
                        tr { key: "{l.id}",
                            th { scope: "row",
                                {l.name.clone().unwrap_or_else(|| trf!("No name (ID {id})", id = l.id))}
                                if l.enrolled == Some(false) {
                                    span { class: "studio-muted", " " {tr("(not in the class now)")} }
                                }
                            }
                            td { {progress(&l)} }
                            td { {l.score.map(|s| format!("{}%", s.round())).unwrap_or_default()} }
                            if gradebook {
                                td { {l.grade.as_ref().map(grade).unwrap_or_default()} }
                            }
                        }
                    }
                }
            }
        }
    }
}

fn progress(l: &LtiLearnerInfo) -> &'static str {
    match (l.finished, l.started) {
        (true, _) => tr("Finished"),
        (_, true) => tr("Started"),
        _ => tr("Not started"),
    }
}

fn grade(g: &LtiGradeInfo) -> String {
    match g {
        LtiGradeInfo::Sent => tr("Sent").to_owned(),
        LtiGradeInfo::Waiting { error: None } => tr("Waiting to be sent").to_owned(),
        LtiGradeInfo::Waiting { error: Some(why) } => trf!("Will be tried again: {why}", why = why),
        LtiGradeInfo::Failed { error } => trf!("Not sent: {why}. Save the connection to try again.", why = error),
    }
}
