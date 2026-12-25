//! Course endpoints, scoped to a tenant.

use axum::body::Bytes;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::Response;
use axum::Json;
use scormcraft_api::{
    CourseResponse, CourseSummary, Page, RevisionInfo, SlideEntry, UpdateCourseRequest, ValidationReport,
};
use scormcraft_auth::Permission;
use scormcraft_core::schema::Course;
use scormcraft_core::{Id, Issue, Validate};
use scormcraft_store::{CourseRecord, CourseStore, UserStore};

use crate::auth::Authed;
use crate::error::{ApiError, ApiPath as Path, ApiQuery, ApiResult, CourseBody};
use crate::page::{paginate, revision_key, time_key, PageQuery};
use crate::{created, tenant_path, AppState};

pub(crate) fn response(r: CourseRecord) -> CourseResponse {
    CourseResponse { id: r.id, revision: r.revision, course: r.course, created_at: r.created_at, updated_at: r.updated_at }
}

pub async fn list(
    State(s): State<AppState>,
    authed: Authed,
    Path(tenant): Path<Id>,
    ApiQuery(q): ApiQuery<PageQuery>,
) -> ApiResult<Json<Page<CourseSummary>>> {
    authed.require(&s, &tenant, Permission::ViewCourses).await?;
    let list = s.db.list_courses(&tenant).await?;
    let items = list
        .into_iter()
        .map(|c| CourseSummary {
            id: c.id,
            title: c.title,
            revision: c.revision,
            slide_count: c.slide_count,
            updated_at: c.updated_at,
        })
        .collect();
    Ok(Json(paginate(items, &q, |c: &CourseSummary| time_key(&c.updated_at, &c.id))?))
}

pub async fn create(
    State(s): State<AppState>,
    authed: Authed,
    Path(tenant): Path<Id>,
    CourseBody(course, _turn): CourseBody<Course>,
) -> ApiResult<Response> {
    authed.require(&s, &tenant, Permission::CreateCourses).await?;
    let rec = s.db.create_course(&tenant, course, Some(&authed.user.id)).await.map_err(|e| match e {
        scormcraft_store::StoreError::AlreadyExists => ApiError::AlreadyExists("this organisation already has a course with that id"),
        other => other.into(),
    })?;
    created(tenant_path(&tenant, &format!("courses/{}", rec.id)), response(rec))
}

pub async fn get(
    State(s): State<AppState>,
    authed: Authed,
    Path((tenant, id)): Path<(Id, Id)>,
) -> ApiResult<Json<CourseResponse>> {
    authed.require(&s, &tenant, Permission::ViewCourses).await?;
    Ok(Json(response(s.db.get_course(&tenant, &id).await?)))
}

/// The course with only its first slide, for a course card to draw.
pub async fn cover(
    State(s): State<AppState>,
    authed: Authed,
    Path((tenant, id)): Path<(Id, Id)>,
) -> ApiResult<Json<scormcraft_core::schema::Course>> {
    authed.require(&s, &tenant, Permission::ViewCourses).await?;
    Ok(Json(s.db.get_course(&tenant, &id).await?.course.into_cover()))
}

pub async fn update(
    State(s): State<AppState>,
    authed: Authed,
    Path((tenant, id)): Path<(Id, Id)>,
    headers: axum::http::HeaderMap,
    CourseBody(req, _turn): CourseBody<UpdateCourseRequest>,
) -> ApiResult<Json<CourseResponse>> {
    authed.require(&s, &tenant, Permission::EditCourses).await?;
    let mut rec = s.db.update_course(&tenant, &id, req.revision, req.course, Some(&authed.user.id)).await?;
    // Those who have it open now have edits to another version, unless it was
    // made of their edits.
    let with = headers.get(scormcraft_api::LIVE_HEADER).and_then(|h| h.to_str().ok()).and_then(scormcraft_live::Position::from_header);
    let with = match with {
        None => None,
        Some(at) => {
            let course = rec.course;
            let (course, sum) = scormcraft_store::cpu(move || {
                let sum = scormcraft_live::digest(&course);
                (course, sum)
            })
            .await
            .map_err(|e| ApiError::Internal(e.to_string()))?;
            rec.course = course;
            Some((at, sum))
        }
    };
    s.live.saved(&tenant, &id, rec.revision, with);
    Ok(Json(response(rec)))
}

pub async fn delete(
    State(s): State<AppState>,
    authed: Authed,
    Path((tenant, id)): Path<(Id, Id)>,
) -> ApiResult<StatusCode> {
    authed.require(&s, &tenant, Permission::DeleteCourses).await?;
    s.db.delete_course(&tenant, &id).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn revisions(
    State(s): State<AppState>,
    authed: Authed,
    Path((tenant, id)): Path<(Id, Id)>,
    ApiQuery(q): ApiQuery<PageQuery>,
) -> ApiResult<Json<Page<RevisionInfo>>> {
    authed.require(&s, &tenant, Permission::ViewCourses).await?;
    let revs = s.db.list_revisions(&tenant, &id).await?;
    let names: std::collections::HashMap<Id, String> =
        s.db.members(&tenant).await?.into_iter().map(|m| (m.user.id, m.user.name)).collect();
    let items = revs
        .into_iter()
        .map(|r| RevisionInfo {
            saved_by_name: r.saved_by.as_ref().and_then(|u| names.get(u).cloned()),
            revision: r.revision,
            saved_by: r.saved_by,
            saved_at: r.saved_at,
        })
        .collect();
    Ok(Json(paginate(items, &q, |r: &RevisionInfo| revision_key(r.revision))?))
}

pub async fn revision(
    State(s): State<AppState>,
    authed: Authed,
    Path((tenant, id, rev)): Path<(Id, Id, u64)>,
) -> ApiResult<Json<Course>> {
    authed.require(&s, &tenant, Permission::ViewCourses).await?;
    Ok(Json(s.db.get_revision(&tenant, &id, rev).await?))
}

pub async fn slides(
    State(s): State<AppState>,
    authed: Authed,
    Path((tenant, id)): Path<(Id, Id)>,
) -> ApiResult<Json<Page<SlideEntry>>> {
    authed.require(&s, &tenant, Permission::ViewCourses).await?;
    let idx = s.db.slide_index(&tenant, &id).await?;
    // In course order and not paginated: a course has a bounded number of
    // slides. It is a `Page` so every collection has one shape.
    let items = idx
        .into_iter()
        .map(|e| SlideEntry { slide_id: e.slide_id, scene_id: e.scene_id, position: e.position, name: e.name, kind: e.kind })
        .collect();
    Ok(Json(Page { items, next_cursor: None }))
}

/// Check a course without saving it. Malformed JSON is reported as an issue
/// rather than an error, so editors can show it inline. Rate-limited per
/// user: it needs no tenant, so nothing else bounds it.
pub async fn validate(State(s): State<AppState>, authed: Authed, body: Bytes) -> ApiResult<Json<ValidationReport>> {
    s.limits.validate.take(authed.user.id.as_str())?;
    // Parsing and checking are CPU work on up to the body limit.
    let issues = scormcraft_store::cpu(move || match serde_json::from_slice::<Course>(&body) {
        Err(e) => vec![Issue { path: String::new(), message: e.to_string() }],
        Ok(course) => course.check().err().map(|e| e.0).unwrap_or_default(),
    })
    .await
    .map_err(|e| ApiError::Internal(e.to_string()))?;
    Ok(Json(ValidationReport { valid: issues.is_empty(), issues }))
}
