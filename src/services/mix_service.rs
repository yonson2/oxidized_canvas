use loco_rs::prelude::*;
use sea_orm::{ActiveModelTrait, EntityTrait, Set};
use uuid::Uuid;

use crate::{
    common::settings::Settings,
    models::{
        _entities::mixes,
        arts::{self, ModelVec},
        mixarts,
    },
    services::{
        realtime,
        service_provider::{ModelChoice, ServiceProvider},
    },
    tasks::art_prompts::{MIX_IMAGE_PROMPT, TITLE_PROMPT},
};

fn settings(ctx: &AppContext) -> Result<Settings> {
    Settings::from_json(
        &ctx.config
            .settings
            .clone()
            .ok_or(Error::Message("Invalid settings".into()))?,
    )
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
    let result = replace_mix_inner(ctx, mix_id, Some(mix_uuid), choice).await;

    if result.is_err() {
        realtime::emit_mix_replace_progress(
            &mix_uuid,
            &realtime::ProgressUpdate::failed(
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
    let result = rerender_mix_image_inner(ctx, mix_id, Some(mix_uuid), image_model).await;

    if result.is_err() {
        realtime::emit_mix_replace_progress(
            &mix_uuid,
            &realtime::ProgressUpdate::failed(
                "failed",
                "The image-only regeneration failed before the updated mix could be saved.",
            ),
        )
        .await;
    }

    result
}

async fn replace_mix_inner(
    ctx: &AppContext,
    mix_id: i32,
    progress_mix_uuid: Option<Uuid>,
    choice: ModelChoice,
) -> Result<mixes::Model> {
    let settings = settings(ctx)?;
    let img_gen = ServiceProvider::mix_img_service_for(&settings, choice.image_model.as_deref())
        .map_err(|e| Error::Message(format!("Unable to configure image generator: {e}")))?;
    let text_gen = ServiceProvider::mix_txt_service_for(&settings, choice.text_model.as_deref())
        .map_err(|e| Error::Message(format!("Unable to configure text generator: {e}")))?;

    emit_progress(
        progress_mix_uuid.as_ref(),
        "preparing",
        "Collecting the source artworks...",
    )
    .await;

    let art_ids = mixarts::Model::find_art_ids(&ctx.db, mix_id).await?;
    let source_arts = arts::Model::find_in(&ctx.db, art_ids).await?;
    if source_arts.is_empty() {
        return Err(Error::string("Mix has no linked source artworks"));
    }

    emit_progress(
        progress_mix_uuid.as_ref(),
        "prompting",
        "Writing a new shared prompt from the source artworks...",
    )
    .await;

    let image_prompt = MIX_IMAGE_PROMPT.replace("{{PROMPTS}}", &source_arts.to_formatted_prompts());
    let prompt = text_gen
        .generate(&image_prompt)
        .await
        .map_err(|e| Error::Message(format!("Failed to generate mix prompt: {e}")))?;

    emit_progress(
        progress_mix_uuid.as_ref(),
        "titling",
        "Prompt ready. Writing a new title...",
    )
    .await;

    let title_prompt = TITLE_PROMPT
        .replace("{{TITLES}}", &source_arts.to_formatted_titles())
        .replace("{{DESCRIPTION}}", &prompt);
    let title = text_gen
        .generate(&title_prompt)
        .await
        .map_err(|e| Error::Message(format!("Failed to generate title: {e}")))?;

    emit_progress(
        progress_mix_uuid.as_ref(),
        "rendering",
        "Title locked in. Rendering the mixed image now...",
    )
    .await;

    let image = img_gen
        .generate(&prompt)
        .await
        .map_err(|e| Error::Message(format!("Failed to generate image: {e}")))?;

    emit_progress(
        progress_mix_uuid.as_ref(),
        "saving",
        "Image finished. Saving the regenerated mix...",
    )
    .await;

    let mix_to_replace = mixes::Entity::find_by_id(mix_id)
        .one(&ctx.db)
        .await?
        .ok_or_else(|| Error::string(&format!("Mix with ID {mix_id} not found")))?;
    let mut mix_active_model: mixes::ActiveModel = mix_to_replace.into();
    mix_active_model.prompt = Set(prompt);
    mix_active_model.title = Set(title);
    mix_active_model.image = Set(image);
    mix_active_model.model = Set(img_gen.model_name());

    let updated_mix = mix_active_model
        .update(&ctx.db)
        .await
        .map_err(Error::from)?;

    emit_progress(
        progress_mix_uuid.as_ref(),
        "complete",
        "Regeneration finished. Reloading this mix with the new result...",
    )
    .await;

    Ok(updated_mix)
}

async fn rerender_mix_image_inner(
    ctx: &AppContext,
    mix_id: i32,
    progress_mix_uuid: Option<Uuid>,
    image_model: Option<String>,
) -> Result<mixes::Model> {
    let settings = settings(ctx)?;
    let img_gen = ServiceProvider::mix_img_service_for(&settings, image_model.as_deref())
        .map_err(|e| Error::Message(format!("Unable to configure image generator: {e}")))?;

    emit_progress(
        progress_mix_uuid.as_ref(),
        "preparing",
        "Loading the saved prompt and preparing a new render...",
    )
    .await;

    let mix_to_replace = mixes::Entity::find_by_id(mix_id)
        .one(&ctx.db)
        .await?
        .ok_or_else(|| Error::string(&format!("Mix with ID {mix_id} not found")))?;

    emit_progress(
        progress_mix_uuid.as_ref(),
        "rendering",
        "Using the saved prompt to generate a fresh image...",
    )
    .await;

    let image = img_gen
        .generate(&mix_to_replace.prompt)
        .await
        .map_err(|e| Error::Message(format!("Failed to generate image: {e}")))?;

    let mut mix_active_model: mixes::ActiveModel = mix_to_replace.into();
    mix_active_model.image = Set(image);
    mix_active_model.model = Set(img_gen.model_name());

    emit_progress(
        progress_mix_uuid.as_ref(),
        "saving",
        "Saving the new image and updated model...",
    )
    .await;

    let updated_mix = mix_active_model
        .update(&ctx.db)
        .await
        .map_err(Error::from)?;

    emit_progress(
        progress_mix_uuid.as_ref(),
        "complete",
        "The new image is ready. Reloading this mix now...",
    )
    .await;

    Ok(updated_mix)
}

async fn emit_progress(uuid: Option<&Uuid>, stage: &'static str, message: &str) {
    if let Some(uuid) = uuid {
        realtime::emit_mix_replace_progress(uuid, &realtime::ProgressUpdate::new(stage, message))
            .await;
    }
}
