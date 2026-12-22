use loco_rs::prelude::*;
use sea_orm::{ActiveModelTrait, EntityTrait, Set};
use uuid::Uuid;

use crate::{
    common::settings::Settings,
    models::arts::{self, ArtParams},
    services::{
        prompts::{self, Brief},
        realtime::{self, ProgressUpdate},
        service_provider::{ModelChoice, ServiceProvider},
    },
};

/// How many of the most recently generated arts the text model steers away from.
const RECENT_CONTEXT: u64 = 6;
/// How many older arts, drawn at random, are added to that list.
const RANDOM_CONTEXT: u64 = 4;

/// The text and image of a freshly generated art.
struct Generated {
    prompt: String,
    title: String,
    image: String,
    model: String,
}

/// generates a new art (prompt, title, image) and saves it
///
/// # Errors
///
/// If the app settings cannot be loaded, a model service cannot be built,
/// or any generation or DB step fails.
pub async fn create_art(ctx: &AppContext) -> Result<arts::Model> {
    let art = generate(ctx, ModelChoice::default(), None).await?;
    arts::Model::create(
        &ctx.db,
        &ArtParams {
            image: art.image,
            prompt: art.prompt,
            title: art.title,
            model: Some(art.model),
        },
    )
    .await
    .map_err(Into::into)
}

/// replaces an art's prompt, title and image with fresh generations
///
/// # Errors
///
/// If the app settings cannot be loaded, a model service cannot be built,
/// or any generation or DB step fails.
pub async fn replace_art(ctx: &AppContext, art_id: i32) -> Result<arts::Model> {
    replace_art_inner(ctx, art_id, None, ModelChoice::default()).await
}

/// re-renders an art end to end, emitting socket progress events
///
/// # Errors
///
/// If the app settings cannot be loaded, a model service cannot be built,
/// or any generation or DB step fails.
pub async fn replace_art_with_progress(
    ctx: &AppContext,
    art_id: i32,
    art_uuid: Uuid,
    choice: ModelChoice,
) -> Result<arts::Model> {
    let result = replace_art_inner(ctx, art_id, Some(&art_uuid), choice).await;
    if result.is_err() {
        emit_failure(
            &art_uuid,
            "The regeneration failed before the updated art could be saved.",
        )
        .await;
    }
    result
}

/// re-renders only the image of an existing art, emitting socket progress
///
/// # Errors
///
/// If the app settings cannot be loaded, no image model service can be built,
/// or the generation or DB update step fails.
pub async fn rerender_art_image_with_progress(
    ctx: &AppContext,
    art_id: i32,
    art_uuid: Uuid,
    image_model: Option<String>,
) -> Result<arts::Model> {
    let result = rerender_art_image_inner(ctx, art_id, &art_uuid, image_model).await;
    if result.is_err() {
        emit_failure(
            &art_uuid,
            "The image-only regeneration failed before the updated art could be saved.",
        )
        .await;
    }
    result
}

async fn replace_art_inner(
    ctx: &AppContext,
    art_id: i32,
    progress: Option<&Uuid>,
    choice: ModelChoice,
) -> Result<arts::Model> {
    let art_to_replace = find_art(ctx, art_id).await?;
    let art = generate(ctx, choice, progress).await?;

    emit(
        progress,
        "saving",
        "Saving the regenerated art and refreshing the page...",
    )
    .await;
    let mut active: arts::ActiveModel = art_to_replace.into();
    active.prompt = Set(art.prompt);
    active.title = Set(art.title);
    active.image = Set(art.image);
    active.model = Set(Some(art.model));
    active.updated_at = Set(chrono::Utc::now().into());
    let updated = active.update(&ctx.db).await?;

    emit_done(
        progress,
        "Regeneration finished. Reloading this art with the new result...",
    )
    .await;
    Ok(updated)
}

async fn rerender_art_image_inner(
    ctx: &AppContext,
    art_id: i32,
    progress: &Uuid,
    image_model: Option<String>,
) -> Result<arts::Model> {
    let settings = Settings::from_ctx(ctx)?;
    let img_gen = ServiceProvider::img_service_for(&settings, image_model.as_deref())
        .map_err(|e| Error::Message(format!("Unable to configure image generator: {e}")))?;

    emit(
        Some(progress),
        "preparing",
        "Loading the saved prompt and picking a model for a new render...",
    )
    .await;
    let art_to_replace = find_art(ctx, art_id).await?;

    emit(
        Some(progress),
        "rendering",
        "Using the saved prompt to generate a fresh image...",
    )
    .await;
    let image = img_gen
        .generate(prompts::strip_wrapping(&art_to_replace.prompt))
        .await
        .map_err(|e| Error::Message(format!("Failed to generate image: {e}")))?;

    emit(
        Some(progress),
        "saving",
        "Saving the new image and updated model...",
    )
    .await;
    let mut active: arts::ActiveModel = art_to_replace.into();
    active.image = Set(image);
    active.model = Set(Some(img_gen.model_name()));
    active.updated_at = Set(chrono::Utc::now().into());
    let updated = active.update(&ctx.db).await?;

    emit_done(
        Some(progress),
        "The new image is ready. Reloading this art now...",
    )
    .await;
    Ok(updated)
}

/// `generate` writes a prompt and a title with a text model, then renders the
/// image. The cheap text steps run first, so a bad reply fails before the
/// image is paid for.
async fn generate(
    ctx: &AppContext,
    choice: ModelChoice,
    progress: Option<&Uuid>,
) -> Result<Generated> {
    let settings = Settings::from_ctx(ctx)?;
    let img_gen = ServiceProvider::img_service_for(&settings, choice.image_model.as_deref())
        .map_err(|e| Error::Message(format!("Unable to configure image generator: {e}")))?;
    let text_gen = ServiceProvider::txt_service_for(&settings, choice.text_model.as_deref())
        .map_err(|e| Error::Message(format!("Unable to configure text generator: {e}")))?;

    emit(
        progress,
        "preparing",
        "Preparing a fresh prompt from the latest gallery context...",
    )
    .await;
    let context = gallery_context(ctx).await?;
    let recent_prompts: Vec<&str> = context.iter().map(|art| art.prompt.as_str()).collect();
    let recent_titles: Vec<&str> = context.iter().map(|art| art.title.as_str()).collect();

    let prompt = prompts::ask(
        text_gen.as_ref(),
        &prompts::image_prompt(&recent_prompts, &Brief::random()),
        prompts::parse_prompt,
    )
    .await
    .map_err(|e| Error::Message(format!("Failed to generate image prompt: {e}")))?;

    emit(progress, "titling", "Prompt ready. Writing a title...").await;
    let title = prompts::ask(
        text_gen.as_ref(),
        &prompts::title_prompt(&prompt, &recent_titles),
        prompts::parse_title,
    )
    .await
    .map_err(|e| Error::Message(format!("Failed to generate title: {e}")))?;

    emit(
        progress,
        "rendering",
        "Title ready. Generating the image now...",
    )
    .await;
    let image = img_gen
        .generate(&prompt)
        .await
        .map_err(|e| Error::Message(format!("Failed to generate image: {e}")))?;

    Ok(Generated {
        prompt,
        title,
        image,
        model: img_gen.model_name(),
    })
}

/// `gallery_context` lists the arts a new piece must differ from: the most
/// recently generated ones, plus a few older ones drawn at random.
async fn gallery_context(ctx: &AppContext) -> Result<Vec<arts::Model>> {
    let mut context = arts::Model::find_n_recently_updated(&ctx.db, RECENT_CONTEXT).await?;
    let recent_ids: Vec<i32> = context.iter().map(|art| art.id).collect();
    context.extend(arts::Model::find_n_random(&ctx.db, RANDOM_CONTEXT, &recent_ids).await?);
    Ok(context)
}

async fn find_art(ctx: &AppContext, art_id: i32) -> Result<arts::Model> {
    arts::Entity::find_by_id(art_id)
        .one(&ctx.db)
        .await?
        .ok_or(Error::NotFound)
}

async fn emit(progress: Option<&Uuid>, stage: &'static str, message: &str) {
    if let Some(uuid) = progress {
        realtime::emit_art_replace_progress(uuid, &ProgressUpdate::new(stage, message)).await;
    }
}

async fn emit_done(progress: Option<&Uuid>, message: &str) {
    if let Some(uuid) = progress {
        realtime::emit_art_replace_progress(uuid, &ProgressUpdate::done("complete", message)).await;
    }
}

async fn emit_failure(uuid: &Uuid, message: &str) {
    realtime::emit_art_replace_progress(uuid, &ProgressUpdate::failed("failed", message)).await;
}
