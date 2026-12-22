use loco_rs::prelude::*;
use sea_orm::{ActiveModelTrait, EntityTrait, Set, TransactionTrait};
use uuid::Uuid;

use crate::{
    common::settings::Settings,
    models::{
        _entities::mixes,
        arts,
        mixarts::{self, MixArtParams},
        mixes::MixParams,
    },
    services::{
        prompts,
        realtime::{self, ProgressUpdate},
        service_provider::{ModelChoice, ServiceProvider},
    },
};

/// The text and image of a freshly generated mix.
struct Generated {
    prompt: String,
    title: String,
    image: String,
    model: String,
}

/// creates a mix from the chosen arts, emitting socket progress events
/// keyed by `request_id`. The mix and its source links are saved together.
///
/// # Errors
///
/// If an art id does not exist, the app settings cannot be loaded, a model
/// service cannot be built, or any generation or DB step fails.
pub async fn create_mix_with_progress(
    ctx: &AppContext,
    art_ids: Vec<i32>,
    request_id: &Uuid,
) -> Result<mixes::Model> {
    let result = create_mix_inner(ctx, art_ids, request_id).await;
    if result.is_err() {
        realtime::emit_mix_progress(
            request_id,
            &ProgressUpdate::failed(
                "failed",
                "The mix could not be completed. Please try again.",
            ),
        )
        .await;
    }
    result
}

/// re-renders a mix end to end, emitting socket progress events
///
/// # Errors
///
/// If the app settings cannot be loaded, a model service cannot be built,
/// or any generation or DB step fails.
pub async fn replace_mix_with_progress(
    ctx: &AppContext,
    mix_id: i32,
    mix_uuid: Uuid,
    choice: ModelChoice,
) -> Result<mixes::Model> {
    let result = replace_mix_inner(ctx, mix_id, &mix_uuid, choice).await;
    if result.is_err() {
        emit_replace(
            &mix_uuid,
            ProgressUpdate::failed(
                "failed",
                "The regeneration failed before the updated mix could be saved.",
            ),
        )
        .await;
    }
    result
}

/// re-renders only the image of an existing mix, emitting socket progress
///
/// # Errors
///
/// If the app settings cannot be loaded, no image model service can be built,
/// or the generation or DB update step fails.
pub async fn rerender_mix_image_with_progress(
    ctx: &AppContext,
    mix_id: i32,
    mix_uuid: Uuid,
    image_model: Option<String>,
) -> Result<mixes::Model> {
    let result = rerender_mix_image_inner(ctx, mix_id, &mix_uuid, image_model).await;
    if result.is_err() {
        emit_replace(
            &mix_uuid,
            ProgressUpdate::failed(
                "failed",
                "The image-only regeneration failed before the updated mix could be saved.",
            ),
        )
        .await;
    }
    result
}

async fn create_mix_inner(
    ctx: &AppContext,
    mut art_ids: Vec<i32>,
    request_id: &Uuid,
) -> Result<mixes::Model> {
    art_ids.sort_unstable();
    art_ids.dedup();
    emit_create(
        request_id,
        ProgressUpdate::new("preparing", "Collecting the selected source images..."),
    )
    .await;
    let sources = arts::Model::find_in(&ctx.db, art_ids.clone()).await?;
    if sources.is_empty() || sources.len() != art_ids.len() {
        return Err(Error::BadRequest("Unknown or missing art ids".to_string()));
    }

    let mix = generate(ctx, ModelChoice::default(), &sources, |stage, message| {
        emit_create(request_id, ProgressUpdate::new(stage, message))
    })
    .await?;

    emit_create(
        request_id,
        ProgressUpdate::new(
            "saving",
            "Image finished. Saving the mix and linking the source art...",
        ),
    )
    .await;
    let txn = ctx.db.begin().await?;
    let saved = mixes::Model::create(
        &txn,
        &MixParams {
            image: mix.image,
            prompt: mix.prompt,
            title: mix.title,
            model: mix.model,
        },
    )
    .await?;
    mixarts::Model::create(
        &txn,
        &MixArtParams {
            mix_id: saved.id,
            art_ids,
        },
    )
    .await?;
    txn.commit().await?;

    emit_create(
        request_id,
        ProgressUpdate::done("complete", "Your mix is ready. Opening it now...")
            .with_redirect_to(format!("/mix/{}", saved.id)),
    )
    .await;
    Ok(saved)
}

async fn replace_mix_inner(
    ctx: &AppContext,
    mix_id: i32,
    progress: &Uuid,
    choice: ModelChoice,
) -> Result<mixes::Model> {
    emit_replace(
        progress,
        ProgressUpdate::new("preparing", "Collecting the source artworks..."),
    )
    .await;
    let mix_to_replace = find_mix(ctx, mix_id).await?;
    let art_ids = mixarts::Model::find_art_ids(&ctx.db, mix_id).await?;
    let sources = arts::Model::find_in(&ctx.db, art_ids).await?;
    if sources.is_empty() {
        return Err(Error::string("Mix has no linked source artworks"));
    }

    let mix = generate(ctx, choice, &sources, |stage, message| {
        emit_replace(progress, ProgressUpdate::new(stage, message))
    })
    .await?;

    emit_replace(
        progress,
        ProgressUpdate::new("saving", "Image finished. Saving the regenerated mix..."),
    )
    .await;
    let mut active: mixes::ActiveModel = mix_to_replace.into();
    active.prompt = Set(mix.prompt);
    active.title = Set(mix.title);
    active.image = Set(mix.image);
    active.model = Set(mix.model);
    let updated = active.update(&ctx.db).await?;

    emit_replace(
        progress,
        ProgressUpdate::done(
            "complete",
            "Regeneration finished. Reloading this mix with the new result...",
        ),
    )
    .await;
    Ok(updated)
}

async fn rerender_mix_image_inner(
    ctx: &AppContext,
    mix_id: i32,
    progress: &Uuid,
    image_model: Option<String>,
) -> Result<mixes::Model> {
    let settings = Settings::from_ctx(ctx)?;
    let img_gen = ServiceProvider::mix_img_service_for(&settings, image_model.as_deref())
        .map_err(|e| Error::Message(format!("Unable to configure image generator: {e}")))?;

    emit_replace(
        progress,
        ProgressUpdate::new(
            "preparing",
            "Loading the saved prompt and preparing a new render...",
        ),
    )
    .await;
    let mix_to_replace = find_mix(ctx, mix_id).await?;

    emit_replace(
        progress,
        ProgressUpdate::new(
            "rendering",
            "Using the saved prompt to generate a fresh image...",
        ),
    )
    .await;
    let image = img_gen
        .generate(prompts::strip_wrapping(&mix_to_replace.prompt))
        .await
        .map_err(|e| Error::Message(format!("Failed to generate image: {e}")))?;

    emit_replace(
        progress,
        ProgressUpdate::new("saving", "Saving the new image and updated model..."),
    )
    .await;
    let mut active: mixes::ActiveModel = mix_to_replace.into();
    active.image = Set(image);
    active.model = Set(img_gen.model_name());
    let updated = active.update(&ctx.db).await?;

    emit_replace(
        progress,
        ProgressUpdate::done(
            "complete",
            "The new image is ready. Reloading this mix now...",
        ),
    )
    .await;
    Ok(updated)
}

/// `generate` writes a blended prompt and a title from the source arts, then
/// renders the image. `progress` reports each stage to the caller's channel.
async fn generate<F, Fut>(
    ctx: &AppContext,
    choice: ModelChoice,
    sources: &[arts::Model],
    progress: F,
) -> Result<Generated>
where
    F: Fn(&'static str, &'static str) -> Fut,
    Fut: Future<Output = ()>,
{
    let settings = Settings::from_ctx(ctx)?;
    let img_gen = ServiceProvider::mix_img_service_for(&settings, choice.image_model.as_deref())
        .map_err(|e| Error::Message(format!("Unable to configure image generator: {e}")))?;
    let text_gen = ServiceProvider::mix_txt_service_for(&settings, choice.text_model.as_deref())
        .map_err(|e| Error::Message(format!("Unable to configure text generator: {e}")))?;

    progress(
        "prompting",
        "Writing a shared prompt from the chosen artworks...",
    )
    .await;
    let source_prompts: Vec<&str> = sources.iter().map(|art| art.prompt.as_str()).collect();
    let prompt = prompts::ask(
        text_gen.as_ref(),
        &prompts::mix_prompt(&source_prompts),
        prompts::parse_prompt,
    )
    .await
    .map_err(|e| Error::Message(format!("Failed to generate mix prompt: {e}")))?;

    progress("titling", "Prompt ready. Creating a title for the mix...").await;
    let source_titles: Vec<&str> = sources.iter().map(|art| art.title.as_str()).collect();
    let title = prompts::ask(
        text_gen.as_ref(),
        &prompts::title_prompt(&prompt, &source_titles),
        prompts::parse_title,
    )
    .await
    .map_err(|e| Error::Message(format!("Failed to generate mix title: {e}")))?;
    tracing::info!(%title, %prompt, "generating mix");

    progress(
        "rendering",
        "Title locked in. Rendering the mixed image now...",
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

async fn find_mix(ctx: &AppContext, mix_id: i32) -> Result<mixes::Model> {
    mixes::Entity::find_by_id(mix_id)
        .one(&ctx.db)
        .await?
        .ok_or(Error::NotFound)
}

async fn emit_create(request_id: &Uuid, update: ProgressUpdate) {
    realtime::emit_mix_progress(request_id, &update).await;
}

async fn emit_replace(uuid: &Uuid, update: ProgressUpdate) {
    realtime::emit_mix_replace_progress(uuid, &update).await;
}
