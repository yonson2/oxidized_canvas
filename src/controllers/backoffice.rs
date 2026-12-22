use axum::{
    Form, debug_handler,
    extract::Query,
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Redirect},
};
use axum_extra::extract::cookie::CookieJar;
use loco_rs::prelude::*;
use serde::Deserialize;
use tracing::error;
use uuid::Uuid;

use crate::{
    common::settings::Settings,
    models::arts::{self, ArtUpdateParams},
    models::{mixarts, mixes},
    services::{
        art_service, backoffice_auth, mix_service,
        regen_jobs::{self, RegenJob},
        service_provider::{ModelChoice, ServiceProvider},
        thumbnail,
    },
    views::{
        self,
        backoffice::{DetailPage, RegenPools},
    },
};

const RECENT_ARTS: u64 = 10;
const RECENT_MIXES: u64 = 5;

pub fn routes() -> Routes {
    Routes::new()
        .prefix("/backoffice")
        .add("", get(dashboard))
        .add("/login", get(login_form))
        .add("/login", post(login))
        .add("/logout", post(logout))
        .add("/arts", get(index))
        .add("/arts/bulk-delete", post(bulk_delete))
        .add("/arts/{id}", get(show))
        .add("/arts/{id}", post(update))
        .add("/arts/{id}/delete", post(delete))
        .add("/arts/{id}/replace", post(replace))
        .add("/arts/{id}/rerender", post(rerender))
        .add("/arts/{id}/status", get(status))
        .add("/arts/{id}/thumb", get(thumb))
        .add("/mixes", get(mix_index))
        .add("/mixes/{id}", get(mix_show))
        .add("/mixes/{id}/delete", post(mix_delete))
        .add("/mixes/{id}/replace", post(mix_replace))
        .add("/mixes/{id}/rerender", post(mix_rerender))
        .add("/mixes/{id}/status", get(mix_status))
        .add("/mixes/{id}/thumb", get(mix_thumb))
}

#[derive(Debug, Deserialize, Default)]
pub struct LoginParams {
    password: String,
}

/// `ListContext` is the place in a list that a detail page was opened from.
///
/// It is the search and the page. Detail links and form actions carry it in
/// their query string, so Back, Previous, Next and Delete keep that place.
#[derive(Debug, Deserialize, Default)]
pub struct ListContext {
    q: Option<String>,
    page: Option<String>,
}

impl ListContext {
    fn search(&self) -> Option<&str> {
        self.q.as_deref().map(str::trim).filter(|q| !q.is_empty())
    }

    /// the page number, or 1 when it is missing or not a number
    fn page(&self) -> u64 {
        self.page
            .as_deref()
            .and_then(|page| page.trim().parse().ok())
            .unwrap_or(1)
    }

    /// the query string that carries this context, after the `extra` pairs
    fn query_string(&self, extra: &[(&str, &str)]) -> String {
        let page = self.page();
        let mut pairs: Vec<(&str, String)> = extra
            .iter()
            .map(|(key, value)| (*key, (*value).to_string()))
            .collect();
        if let Some(q) = self.search() {
            pairs.push(("q", q.to_string()));
        }
        if page > 1 {
            pairs.push(("page", page.to_string()));
        }
        if pairs.is_empty() {
            return String::new();
        }

        format!(
            "?{}",
            serde_urlencoded::to_string(&pairs).unwrap_or_default()
        )
    }
}

#[derive(Debug, Deserialize, Default)]
pub struct ListQuery {
    #[serde(flatten)]
    list: ListContext,
    deleted: Option<String>,
}

#[derive(Debug, Deserialize, Default)]
pub struct DetailQuery {
    #[serde(flatten)]
    list: ListContext,
    queued: Option<String>,
    saved: Option<String>,
    deleted: Option<String>,
}

#[derive(Debug, Deserialize, Default)]
pub struct ArtUpdateForm {
    title: String,
    prompt: String,
    model: String,
}

#[derive(Debug, Deserialize, Default)]
pub struct RegenForm {
    text_model: Option<String>,
    image_model: Option<String>,
}

/// `Kind` is what a shared backoffice flow works on.
#[derive(Debug, Clone, Copy)]
enum Kind {
    Art,
    Mix,
}

impl Kind {
    const fn noun(self) -> &'static str {
        match self {
            Self::Art => "art",
            Self::Mix => "mix",
        }
    }

    const fn plural(self) -> &'static str {
        match self {
            Self::Art => "arts",
            Self::Mix => "mixes",
        }
    }
}

/// `RegenRequest` is what a regeneration handler extracts from its request.
struct RegenRequest {
    jar: CookieJar,
    headers: HeaderMap,
    list: ListContext,
    form: RegenForm,
}

/// `DetailState` is how a detail page is rendered when it is not a plain
/// read: with another status, a message, or the operator's unsaved edit.
#[derive(Default)]
struct DetailState<'a> {
    status: StatusCode,
    notice: Option<String>,
    error: Option<String>,
    draft: Option<&'a ArtUpdateForm>,
}

#[debug_handler]
pub async fn login_form(
    ViewEngine(v): ViewEngine<TeraView>,
    State(ctx): State<AppContext>,
    jar: CookieJar,
) -> Result<Response> {
    if backoffice_auth::is_authenticated(&ctx, &jar)? {
        return Ok(Redirect::to("/backoffice").into_response());
    }

    views::backoffice::login(&v, None)
}

#[debug_handler]
pub async fn login(
    ViewEngine(v): ViewEngine<TeraView>,
    State(ctx): State<AppContext>,
    jar: CookieJar,
    Form(params): Form<LoginParams>,
) -> Result<Response> {
    if !backoffice_auth::password_matches(&ctx, &params.password)? {
        return views::backoffice::login(&v, Some("That password is not correct. Try again."));
    }

    let jar = backoffice_auth::log_in(&ctx, jar)?;
    Ok((jar, Redirect::to("/backoffice")).into_response())
}

#[debug_handler]
pub async fn logout(jar: CookieJar) -> Result<Response> {
    Ok((
        backoffice_auth::log_out(jar),
        Redirect::to("/backoffice/login"),
    )
        .into_response())
}

#[debug_handler]
pub async fn dashboard(
    ViewEngine(v): ViewEngine<TeraView>,
    State(ctx): State<AppContext>,
    jar: CookieJar,
) -> Result<Response> {
    if let Some(response) = require_auth(&ctx, &jar)? {
        return Ok(response);
    }

    let stats = arts::Model::backoffice_stats(&ctx.db).await?;
    let recent_arts = arts::Model::find_backoffice_latest(&ctx.db, RECENT_ARTS).await?;
    let recent_mixes = mixes::Model::find_backoffice_latest(&ctx.db, RECENT_MIXES).await?;
    views::backoffice::dashboard(&v, &stats, &recent_arts, &recent_mixes)
}

#[debug_handler]
pub async fn index(
    ViewEngine(v): ViewEngine<TeraView>,
    State(ctx): State<AppContext>,
    jar: CookieJar,
    Query(query): Query<ListQuery>,
) -> Result<Response> {
    if let Some(response) = require_auth(&ctx, &jar)? {
        return Ok(response);
    }

    let page =
        arts::Model::find_backoffice_page(&ctx.db, query.list.page(), query.list.search()).await?;
    let list = ListContext {
        q: page.query.clone(),
        page: Some(page.page.to_string()),
    };
    let notice = deleted_notice(Kind::Art, query.deleted.as_deref());
    views::backoffice::art_index(&v, &page, &list.query_string(&[]), notice.as_deref())
}

#[debug_handler]
pub async fn show(
    Path(id): Path<i32>,
    ViewEngine(v): ViewEngine<TeraView>,
    State(ctx): State<AppContext>,
    jar: CookieJar,
    Query(query): Query<DetailQuery>,
) -> Result<Response> {
    if let Some(response) = require_auth(&ctx, &jar)? {
        return Ok(response);
    }

    let state = DetailState {
        notice: detail_notice(Kind::Art, &query),
        ..Default::default()
    };
    render_art_detail(&ctx, &v, id, &query.list, state).await
}

#[debug_handler]
pub async fn update(
    Path(id): Path<i32>,
    ViewEngine(v): ViewEngine<TeraView>,
    State(ctx): State<AppContext>,
    jar: CookieJar,
    Query(list): Query<ListContext>,
    Form(form): Form<ArtUpdateForm>,
) -> Result<Response> {
    if let Some(response) = require_auth(&ctx, &jar)? {
        return Ok(response);
    }

    let title = form.title.trim().to_string();
    let prompt = form.prompt.trim().to_string();
    let model = normalize_model(&form.model);

    if title.is_empty() || prompt.is_empty() {
        let state = DetailState {
            status: StatusCode::UNPROCESSABLE_ENTITY,
            error: Some("The changes were not saved. Title and prompt cannot be empty.".into()),
            draft: Some(&form),
            ..Default::default()
        };
        return render_art_detail(&ctx, &v, id, &list, state).await;
    }
    if arts::Model::find_backoffice_art(&ctx.db, id)
        .await?
        .is_none()
    {
        return views::backoffice::not_found(&v, Kind::Art.plural());
    }

    arts::Model::update_details(
        &ctx.db,
        id,
        &ArtUpdateParams {
            title,
            prompt,
            model,
        },
    )
    .await?;

    let query = list.query_string(&[("saved", "1")]);
    Ok(Redirect::to(&format!("/backoffice/arts/{id}{query}")).into_response())
}

#[debug_handler]
pub async fn replace(
    Path(id): Path<i32>,
    ViewEngine(v): ViewEngine<TeraView>,
    State(ctx): State<AppContext>,
    jar: CookieJar,
    headers: HeaderMap,
    Query(list): Query<ListContext>,
    Form(form): Form<RegenForm>,
) -> Result<Response> {
    let request = RegenRequest {
        jar,
        headers,
        list,
        form,
    };
    regenerate(&ctx, &v, Kind::Art, id, &request, false).await
}

#[debug_handler]
pub async fn rerender(
    Path(id): Path<i32>,
    ViewEngine(v): ViewEngine<TeraView>,
    State(ctx): State<AppContext>,
    jar: CookieJar,
    headers: HeaderMap,
    Query(list): Query<ListContext>,
    Form(form): Form<RegenForm>,
) -> Result<Response> {
    let request = RegenRequest {
        jar,
        headers,
        list,
        form,
    };
    regenerate(&ctx, &v, Kind::Art, id, &request, true).await
}

/// deletes an art, then opens the next one in the list so that a clean-up
/// can continue without a trip back to the list
#[debug_handler]
pub async fn delete(
    Path(id): Path<i32>,
    ViewEngine(v): ViewEngine<TeraView>,
    State(ctx): State<AppContext>,
    jar: CookieJar,
    Query(list): Query<ListContext>,
) -> Result<Response> {
    if let Some(response) = require_auth(&ctx, &jar)? {
        return Ok(response);
    }
    if arts::Model::find_backoffice_art(&ctx.db, id)
        .await?
        .is_none()
    {
        return views::backoffice::not_found(&v, Kind::Art.plural());
    }

    let neighbour = match arts::Model::find_next_id(&ctx.db, id, list.search()).await? {
        Some(next_id) => Some(next_id),
        None => arts::Model::find_previous_id(&ctx.db, id, list.search()).await?,
    };
    arts::Model::delete_by_id(&ctx.db, id).await?;

    let Some(neighbour) = neighbour else {
        let query = list.query_string(&[("deleted", "1")]);
        return Ok(Redirect::to(&format!("/backoffice/arts{query}")).into_response());
    };
    let query = list.query_string(&[("deleted", &id.to_string())]);
    Ok(Redirect::to(&format!("/backoffice/arts/{neighbour}{query}")).into_response())
}

/// deletes every art whose id arrives in an `ids` form field
#[debug_handler]
pub async fn bulk_delete(
    State(ctx): State<AppContext>,
    jar: CookieJar,
    Query(list): Query<ListContext>,
    Form(fields): Form<Vec<(String, String)>>,
) -> Result<Response> {
    if let Some(response) = require_auth(&ctx, &jar)? {
        return Ok(response);
    }

    let ids: Vec<i32> = fields
        .iter()
        .filter(|(name, _)| name == "ids")
        .filter_map(|(_, id)| id.parse().ok())
        .collect();
    let deleted = if ids.is_empty() {
        0
    } else {
        arts::Model::delete_many(&ctx.db, &ids).await?
    };

    let query = list.query_string(&[("deleted", &deleted.to_string())]);
    Ok(Redirect::to(&format!("/backoffice/arts{query}")).into_response())
}

#[debug_handler]
pub async fn status(
    Path(id): Path<i32>,
    State(ctx): State<AppContext>,
    jar: CookieJar,
) -> Result<Response> {
    if !backoffice_auth::is_authenticated(&ctx, &jar)? {
        return json_message(StatusCode::UNAUTHORIZED, SESSION_ENDED);
    }
    let item = arts::Model::find_backoffice_art(&ctx.db, id)
        .await?
        .ok_or_else(|| Error::NotFound)?;

    format::json(serde_json::json!({
        "running": regen_jobs::is_running(&item.uuid),
        "version": arts::image_version(&item.updated_at),
    }))
}

#[debug_handler]
pub async fn thumb(
    Path(id): Path<u32>,
    State(ctx): State<AppContext>,
    jar: CookieJar,
) -> Result<Response> {
    if let Some(response) = require_auth(&ctx, &jar)? {
        return Ok(response);
    }

    thumbnail_response(arts::Model::find_img_slice_by_id(&ctx.db, id).await?).await
}

#[debug_handler]
pub async fn mix_index(
    ViewEngine(v): ViewEngine<TeraView>,
    State(ctx): State<AppContext>,
    jar: CookieJar,
    Query(query): Query<ListQuery>,
) -> Result<Response> {
    if let Some(response) = require_auth(&ctx, &jar)? {
        return Ok(response);
    }

    let page = mixes::Model::find_backoffice_page(&ctx.db, query.list.page()).await?;
    let list = ListContext {
        q: None,
        page: Some(page.page.to_string()),
    };
    let notice = deleted_notice(Kind::Mix, query.deleted.as_deref());
    views::backoffice::mix_index(&v, &page, &list.query_string(&[]), notice.as_deref())
}

#[debug_handler]
pub async fn mix_show(
    Path(id): Path<i32>,
    ViewEngine(v): ViewEngine<TeraView>,
    State(ctx): State<AppContext>,
    jar: CookieJar,
    Query(query): Query<DetailQuery>,
) -> Result<Response> {
    if let Some(response) = require_auth(&ctx, &jar)? {
        return Ok(response);
    }

    let state = DetailState {
        notice: detail_notice(Kind::Mix, &query),
        ..Default::default()
    };
    render_mix_detail(&ctx, &v, id, &query.list, state).await
}

#[debug_handler]
pub async fn mix_delete(
    Path(id): Path<i32>,
    ViewEngine(v): ViewEngine<TeraView>,
    State(ctx): State<AppContext>,
    jar: CookieJar,
    Query(list): Query<ListContext>,
) -> Result<Response> {
    if let Some(response) = require_auth(&ctx, &jar)? {
        return Ok(response);
    }
    if mixes::Model::find_backoffice_mix(&ctx.db, id)
        .await?
        .is_none()
    {
        return views::backoffice::not_found(&v, Kind::Mix.plural());
    }

    mixes::Model::delete_by_id(&ctx.db, id).await?;

    let query = list.query_string(&[("deleted", "1")]);
    Ok(Redirect::to(&format!("/backoffice/mixes{query}")).into_response())
}

#[debug_handler]
pub async fn mix_replace(
    Path(id): Path<i32>,
    ViewEngine(v): ViewEngine<TeraView>,
    State(ctx): State<AppContext>,
    jar: CookieJar,
    headers: HeaderMap,
    Query(list): Query<ListContext>,
    Form(form): Form<RegenForm>,
) -> Result<Response> {
    let request = RegenRequest {
        jar,
        headers,
        list,
        form,
    };
    regenerate(&ctx, &v, Kind::Mix, id, &request, false).await
}

#[debug_handler]
pub async fn mix_rerender(
    Path(id): Path<i32>,
    ViewEngine(v): ViewEngine<TeraView>,
    State(ctx): State<AppContext>,
    jar: CookieJar,
    headers: HeaderMap,
    Query(list): Query<ListContext>,
    Form(form): Form<RegenForm>,
) -> Result<Response> {
    let request = RegenRequest {
        jar,
        headers,
        list,
        form,
    };
    regenerate(&ctx, &v, Kind::Mix, id, &request, true).await
}

#[debug_handler]
pub async fn mix_status(
    Path(id): Path<i32>,
    State(ctx): State<AppContext>,
    jar: CookieJar,
) -> Result<Response> {
    if !backoffice_auth::is_authenticated(&ctx, &jar)? {
        return json_message(StatusCode::UNAUTHORIZED, SESSION_ENDED);
    }
    let item = mixes::Model::find_backoffice_mix(&ctx.db, id)
        .await?
        .ok_or_else(|| Error::NotFound)?;

    format::json(serde_json::json!({
        "running": regen_jobs::is_running(&item.uuid),
        "version": arts::image_version(&item.updated_at),
    }))
}

#[debug_handler]
pub async fn mix_thumb(
    Path(id): Path<u32>,
    State(ctx): State<AppContext>,
    jar: CookieJar,
) -> Result<Response> {
    if let Some(response) = require_auth(&ctx, &jar)? {
        return Ok(response);
    }

    thumbnail_response(mixes::Model::find_img_slice_by_id(&ctx.db, id).await?).await
}

const SESSION_ENDED: &str = "Your session ended. Log in again, then retry.";

/// `regenerate` starts a full regeneration or an image-only one in the
/// background. A request made by the page script (`X-Requested-With`) gets a
/// JSON answer with a status it can trust; a plain form post gets a redirect
/// or the detail page with the error.
async fn regenerate(
    ctx: &AppContext,
    v: &TeraView,
    kind: Kind,
    id: i32,
    request: &RegenRequest,
    image_only: bool,
) -> Result<Response> {
    let scripted = request.headers.contains_key("x-requested-with");
    if !backoffice_auth::is_authenticated(ctx, &request.jar)? {
        return if scripted {
            json_message(StatusCode::UNAUTHORIZED, SESSION_ENDED)
        } else {
            Ok(backoffice_auth::redirect_to_login())
        };
    }

    let started = start_regeneration(ctx, kind, id, &request.form).await?;
    let (job, uuid, choice) = match started {
        Ok(started) => started,
        Err((status, message)) if scripted => return json_message(status, &message),
        Err((status, message)) => {
            let state = DetailState {
                status,
                error: Some(message),
                ..Default::default()
            };
            return match kind {
                Kind::Art => render_art_detail(ctx, v, id, &request.list, state).await,
                Kind::Mix => render_mix_detail(ctx, v, id, &request.list, state).await,
            };
        }
    };

    let ctx = ctx.clone();
    tokio::spawn(async move {
        let _job = job;
        let result = match (kind, image_only) {
            (Kind::Art, false) => art_service::replace_art_with_progress(&ctx, id, uuid, choice)
                .await
                .map(|_| ()),
            (Kind::Art, true) => {
                art_service::rerender_art_image_with_progress(&ctx, id, uuid, choice.image_model)
                    .await
                    .map(|_| ())
            }
            (Kind::Mix, false) => mix_service::replace_mix_with_progress(&ctx, id, uuid, choice)
                .await
                .map(|_| ()),
            (Kind::Mix, true) => {
                mix_service::rerender_mix_image_with_progress(&ctx, id, uuid, choice.image_model)
                    .await
                    .map(|_| ())
            }
        };
        if let Err(err) = result {
            error!(kind = kind.noun(), id, image_only, error = %err, "background regeneration failed");
        }
    });

    if scripted {
        return json_message(StatusCode::ACCEPTED, "Regeneration started.");
    }
    let query = request.list.query_string(&[("queued", "1")]);
    Ok(Redirect::to(&format!("/backoffice/{}/{id}{query}", kind.plural())).into_response())
}

/// `start_regeneration` checks a regeneration request and marks the item as
/// regenerating. When the request cannot start, it gives the status and the
/// message for the operator.
async fn start_regeneration(
    ctx: &AppContext,
    kind: Kind,
    id: i32,
    form: &RegenForm,
) -> Result<std::result::Result<(RegenJob, Uuid, ModelChoice), (StatusCode, String)>> {
    let uuid = match kind {
        Kind::Art => arts::Model::find_backoffice_art(&ctx.db, id)
            .await?
            .map(|art| art.uuid),
        Kind::Mix => mixes::Model::find_backoffice_mix(&ctx.db, id)
            .await?
            .map(|mix| mix.uuid),
    };
    let Some(uuid) = uuid else {
        return Ok(Err((
            StatusCode::NOT_FOUND,
            format!("This {} does not exist any more.", kind.noun()),
        )));
    };
    let choice = match resolve_model_choice(ctx, form, matches!(kind, Kind::Mix)) {
        Ok(choice) => choice,
        Err(message) => return Ok(Err((StatusCode::UNPROCESSABLE_ENTITY, message))),
    };
    let Some(job) = regen_jobs::start(uuid) else {
        return Ok(Err((
            StatusCode::CONFLICT,
            format!(
                "A regeneration is already running for this {}.",
                kind.noun()
            ),
        )));
    };

    Ok(Ok((job, uuid, choice)))
}

fn json_message(status: StatusCode, message: &str) -> Result<Response> {
    format::render()
        .status(status)
        .json(serde_json::json!({ "message": message }))
}

/// `thumbnail_response` serves a stored image as a small JPEG. Thumbnail URLs
/// carry the image version, so the browser may keep them. Bytes that do not
/// decode are served as they are.
async fn thumbnail_response(bytes: Vec<u8>) -> Result<Response> {
    let (content_type, bytes) = tokio::task::spawn_blocking(move || {
        thumbnail::jpeg(&bytes).map_or(("image/webp", bytes), |jpeg| ("image/jpeg", jpeg))
    })
    .await
    .map_err(Error::wrap)?;

    Ok((
        [
            (header::CONTENT_TYPE, content_type),
            (
                header::CACHE_CONTROL,
                "private, max-age=31536000, immutable",
            ),
        ],
        bytes,
    )
        .into_response())
}

/// the message for a list page reached after a delete
fn deleted_notice(kind: Kind, deleted: Option<&str>) -> Option<String> {
    let deleted: u64 = deleted?.parse().ok()?;
    Some(match deleted {
        0 => format!("No {} were selected. Nothing was deleted.", kind.plural()),
        1 => format!("1 {} deleted.", kind.noun()),
        _ => format!("{deleted} {} deleted.", kind.plural()),
    })
}

/// the message for a detail page reached after a save, a delete of the
/// neighbour, or a form post that queued a regeneration
fn detail_notice(kind: Kind, query: &DetailQuery) -> Option<String> {
    if query.saved.is_some() {
        return Some("Changes saved.".into());
    }
    if let Some(deleted) = query
        .deleted
        .as_deref()
        .and_then(|id| id.parse::<i32>().ok())
    {
        return Some(format!(
            "{} #{deleted} deleted. This is the next one in the list.",
            match kind {
                Kind::Art => "Art",
                Kind::Mix => "Mix",
            }
        ));
    }
    query.queued.as_ref().map(|_| {
        "No regeneration is running now. If the image did not change, the job failed: start it again."
            .into()
    })
}

fn normalize_model(model: &str) -> Option<String> {
    let model = model.trim();
    (!model.is_empty()).then(|| model.to_string())
}

/// `resolve_model_choice` turns the optional form selects into a `ModelChoice`.
/// A chosen Model must belong to the flow's Model Pool; an empty value means
/// draw at random.
fn resolve_model_choice(
    ctx: &AppContext,
    form: &RegenForm,
    mix: bool,
) -> std::result::Result<ModelChoice, String> {
    let settings = Settings::from_ctx(ctx).map_err(|e| e.to_string())?;
    let (text_pool, image_pool) = pools_for(&settings, mix);

    Ok(ModelChoice {
        text_model: validate_choice(form.text_model.as_deref(), "text", &text_pool)?,
        image_model: validate_choice(form.image_model.as_deref(), "image", &image_pool)?,
    })
}

fn validate_choice(
    value: Option<&str>,
    kind: &str,
    pool: &[String],
) -> std::result::Result<Option<String>, String> {
    let Some(value) = value else {
        return Ok(None);
    };
    let value = value.trim();
    if value.is_empty() {
        return Ok(None);
    }
    if !pool.iter().any(|model| model == value) {
        return Err(format!(
            "'{value}' is not in the configured {kind} model pool."
        ));
    }
    Ok(Some(value.to_string()))
}

fn pools_for(settings: &Settings, mix: bool) -> (Vec<String>, Vec<String>) {
    if mix {
        (
            ServiceProvider::mix_text_pool(settings),
            ServiceProvider::mix_image_pool(settings),
        )
    } else {
        (
            ServiceProvider::text_pool(settings),
            ServiceProvider::image_pool(settings),
        )
    }
}

fn require_auth(ctx: &AppContext, jar: &CookieJar) -> Result<Option<Response>> {
    if backoffice_auth::is_authenticated(ctx, jar)? {
        return Ok(None);
    }

    Ok(Some(backoffice_auth::redirect_to_login()))
}

async fn render_art_detail(
    ctx: &AppContext,
    v: &TeraView,
    id: i32,
    list: &ListContext,
    state: DetailState<'_>,
) -> Result<Response> {
    let Some(mut item) = arts::Model::find_backoffice_art(&ctx.db, id).await? else {
        return views::backoffice::not_found(v, Kind::Art.plural());
    };
    let previous_id = arts::Model::find_previous_id(&ctx.db, id, list.search()).await?;
    let next_id = arts::Model::find_next_id(&ctx.db, id, list.search()).await?;
    let (text_models, image_models) = pools_for(&Settings::from_ctx(ctx)?, false);
    let regenerating = regen_jobs::is_running(&item.uuid);

    if let Some(draft) = state.draft {
        item.title = draft.title.trim().to_string();
        item.prompt = draft.prompt.trim().to_string();
        item.model = normalize_model(&draft.model);
    }

    views::backoffice::art_detail(
        v,
        &item,
        previous_id,
        next_id,
        &DetailPage {
            status: state.status,
            notice: state.notice.as_deref().filter(|_| !regenerating),
            error: state.error.as_deref(),
            regenerating,
            list_query: &list.query_string(&[]),
            pools: RegenPools {
                text_models: &text_models,
                image_models: &image_models,
            },
        },
    )
}

async fn render_mix_detail(
    ctx: &AppContext,
    v: &TeraView,
    id: i32,
    list: &ListContext,
    state: DetailState<'_>,
) -> Result<Response> {
    let Some(item) = mixes::Model::find_backoffice_mix(&ctx.db, id).await? else {
        return views::backoffice::not_found(v, Kind::Mix.plural());
    };
    let art_ids = mixarts::Model::find_art_ids(&ctx.db, id).await?;
    let (text_models, image_models) = pools_for(&Settings::from_ctx(ctx)?, true);
    let regenerating = regen_jobs::is_running(&item.uuid);

    views::backoffice::mix_detail(
        v,
        &item,
        &art_ids,
        &DetailPage {
            status: state.status,
            notice: state.notice.as_deref().filter(|_| !regenerating),
            error: state.error.as_deref(),
            regenerating,
            list_query: &list.query_string(&[]),
            pools: RegenPools {
                text_models: &text_models,
                image_models: &image_models,
            },
        },
    )
}
