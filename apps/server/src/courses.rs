//! Course endpoints, scoped to a tenant.

use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Json;
use podium_api::{CourseResponse, CourseSummary, RevisionInfo, SlideEntry, UpdateCourseRequest, ValidationReport};
use podium_auth::Permission;
use podium_core::schema::Course;
use podium_core::{Id, Issue, Validate};
use podium_store::{CourseRecord, CourseStore};

use crate::auth::Authed;
use crate::error::{ApiError, ApiResult, JsonBody};
use crate::AppState;

fn response(r: CourseRecord) -> CourseResponse {
    CourseResponse { id: r.id, revision: r.revision, course: r.course, created_at: r.created_at, updated_at: r.updated_at }
}

pub async fn list(
    State(s): State<AppState>,
    Path(tenant): Path<Id>,
    authed: Authed,
) -> ApiResult<Json<Vec<CourseSummary>>> {
    authed.require(&s, &tenant, Permission::ViewCourses).await?;
    let list = s.db.list_courses(&tenant).await?;
    Ok(Json(
        list.into_iter()
            .map(|c| CourseSummary {
                id: c.id,
                title: c.title,
                revision: c.revision,
                slide_count: c.slide_count,
                updated_at: c.updated_at,
            })
            .collect(),
    ))
}

pub async fn create(
    State(s): State<AppState>,
    Path(tenant): Path<Id>,
    authed: Authed,
    JsonBody(course): JsonBody<Course>,
) -> ApiResult<(StatusCode, Json<CourseResponse>)> {
    authed.require(&s, &tenant, Permission::CreateCourses).await?;
    let rec = s.db.create_course(&tenant, course, Some(&authed.user.id)).await.map_err(|e| match e {
        podium_store::StoreError::AlreadyExists => ApiError::AlreadyExists("a course with that id already exists"),
        other => other.into(),
    })?;
    Ok((StatusCode::CREATED, Json(response(rec))))
}

pub async fn get(
    State(s): State<AppState>,
    Path((tenant, id)): Path<(Id, Id)>,
    authed: Authed,
) -> ApiResult<Json<CourseResponse>> {
    authed.require(&s, &tenant, Permission::ViewCourses).await?;
    Ok(Json(response(s.db.get_course(&tenant, &id).await?)))
}

pub async fn update(
    State(s): State<AppState>,
    Path((tenant, id)): Path<(Id, Id)>,
    authed: Authed,
    JsonBody(req): JsonBody<UpdateCourseRequest>,
) -> ApiResult<Json<CourseResponse>> {
    authed.require(&s, &tenant, Permission::EditCourses).await?;
    let rec = s.db.update_course(&tenant, &id, req.revision, req.course, Some(&authed.user.id)).await?;
    Ok(Json(response(rec)))
}

pub async fn delete(
    State(s): State<AppState>,
    Path((tenant, id)): Path<(Id, Id)>,
    authed: Authed,
) -> ApiResult<StatusCode> {
    authed.require(&s, &tenant, Permission::DeleteCourses).await?;
    s.db.delete_course(&tenant, &id).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn revisions(
    State(s): State<AppState>,
    Path((tenant, id)): Path<(Id, Id)>,
    authed: Authed,
) -> ApiResult<Json<Vec<RevisionInfo>>> {
    authed.require(&s, &tenant, Permission::ViewCourses).await?;
    let revs = s.db.list_revisions(&tenant, &id).await?;
    Ok(Json(
        revs.into_iter()
            .map(|r| RevisionInfo { revision: r.revision, saved_by: r.saved_by, saved_at: r.saved_at })
            .collect(),
    ))
}

pub async fn revision(
    State(s): State<AppState>,
    Path((tenant, id, rev)): Path<(Id, Id, u64)>,
    authed: Authed,
) -> ApiResult<Json<Course>> {
    authed.require(&s, &tenant, Permission::ViewCourses).await?;
    Ok(Json(s.db.get_revision(&tenant, &id, rev).await?))
}

pub async fn slides(
    State(s): State<AppState>,
    Path((tenant, id)): Path<(Id, Id)>,
    authed: Authed,
) -> ApiResult<Json<Vec<SlideEntry>>> {
    authed.require(&s, &tenant, Permission::ViewCourses).await?;
    let idx = s.db.slide_index(&tenant, &id).await?;
    Ok(Json(
        idx.into_iter()
            .map(|e| SlideEntry {
                slide_id: e.slide_id,
                scene_id: e.scene_id,
                position: e.position,
                name: e.name,
                kind: e.kind,
            })
            .collect(),
    ))
}

/// Check a course without saving it. Malformed JSON is reported as an issue
/// rather than an error, so editors can show it inline.
pub async fn validate(_authed: Authed, body: Bytes) -> Json<ValidationReport> {
    let issues = match serde_json::from_slice::<Course>(&body) {
        Err(e) => vec![Issue { path: String::new(), message: e.to_string() }],
        Ok(course) => course.check().err().map(|e| e.0).unwrap_or_default(),
    };
    Json(ValidationReport { valid: issues.is_empty(), issues })
}

/// Import a Lectern course JSON file as a new course.
pub async fn import_lectern(
    State(s): State<AppState>,
    Path(tenant): Path<Id>,
    authed: Authed,
    body: Bytes,
) -> ApiResult<(StatusCode, Json<podium_api::ImportResponse>)> {
    use podium_lectern_import::ImportError;
    authed.require(&s, &tenant, Permission::CreateCourses).await?;
    let json = std::str::from_utf8(&body).map_err(|_| ApiError::Malformed("body is not UTF-8".into()))?;
    let out = podium_lectern_import::import(json).map_err(|e| match e {
        ImportError::Invalid { error: podium_core::schema::CourseError::Invalid(errs), .. } => ApiError::Invalid(errs.0),
        other => ApiError::Malformed(other.to_string()),
    })?;
    let rec = s.db.create_course(&tenant, out.course, Some(&authed.user.id)).await.map_err(|e| match e {
        podium_store::StoreError::AlreadyExists => ApiError::AlreadyExists("a course with that id already exists"),
        other => other.into(),
    })?;
    let body = podium_api::ImportResponse { course: response(rec), notes: out.notes, pending_assets: out.assets.len() };
    Ok((StatusCode::CREATED, Json(body)))
}
