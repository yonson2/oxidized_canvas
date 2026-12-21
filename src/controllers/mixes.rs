use axum::{
    debug_handler,
    http::{StatusCode, header},
};
use loco_rs::prelude::*;
use serde::Deserialize;
use uuid::Uuid;

use crate::{
    models::{
        _entities::{mixarts, mixes},
        arts,
    },
    services::mix_service,
    views,
};

use super::utils::ExtractId;

pub fn routes() -> Routes {
    Routes::new()
        .prefix("/mix")
        .add("/", get(show_form))
        .add("/", post(create))
        .add("/{id}", get(show))
        .add("/img/{id}", get(serve_image))
}

#[derive(Debug, Deserialize)]
pub struct MixReqParams {
    art_ids: Vec<i32>,
    request_id: String,
}

async fn load_item(ctx: &AppContext, id: i32) -> Result<mixes::Model> {
    let item = mixes::Entity::find_by_id(id).one(&ctx.db).await?;
    item.ok_or_else(|| Error::NotFound)
}

#[debug_handler]
pub async fn show(
    Path(id): Path<i32>,
    ViewEngine(v): ViewEngine<TeraView>,
    State(ctx): State<AppContext>,
) -> Result<Response> {
    let item = load_item(&ctx, id).await?;
    let mut ids = mixarts::Model::find_art_ids(&ctx.db, id).await?;
    ids.sort_unstable();

    views::mixes::show(&v, &item, &ids)
}

#[debug_handler]
pub async fn show_form(
    ViewEngine(v): ViewEngine<TeraView>,
    State(ctx): State<AppContext>,
) -> Result<Response> {
    let title_ids = arts::Model::find_all_title_ids(&ctx.db).await?;
    views::mixes::show_form(&v, &title_ids)
}

#[debug_handler]
pub async fn create(
    State(ctx): State<AppContext>,
    Json(params): Json<MixReqParams>,
) -> Result<Response> {
    let request_id = Uuid::parse_str(&params.request_id)
        .map_err(|_| Error::BadRequest("Invalid mix request id".into()))?;
    let mix = mix_service::create_mix_with_progress(&ctx, params.art_ids, &request_id).await?;
    Ok((
        StatusCode::SEE_OTHER,
        [(header::LOCATION, format!("/mix/{}", mix.id))],
        "Redirecting to mix result...",
    )
        .into_response())
}

#[debug_handler]
pub async fn serve_image(
    Path(id): Path<String>,
    State(ctx): State<AppContext>,
) -> Result<Response> {
    //TODO: support png too.
    let (id, _format) = id.extract_id().ok_or_else(|| Error::NotFound)?;
    let bytes = mixes::Model::find_img_slice_by_id(&ctx.db, id).await?;

    Ok((
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "image/webp"),
            (header::CACHE_CONTROL, "max-age=31536000"),
        ],
        bytes,
    )
        .into_response())
}
