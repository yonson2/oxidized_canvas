use loco_rs::prelude::*;
use sea_orm::{ActiveModelTrait, EntityTrait, Set};

use crate::{
    common::settings::Settings,
    models::arts::{self, ArtParams},
    services::{
        realtime,
        service_provider::{ModelChoice, ServiceProvider},
    },
    tasks::art_prompts::{IMAGE_PROMPT, SAMPLE_PROMPTS, SAMPLE_TITLES, TITLE_PROMPT},
};
use uuid::Uuid;

fn settings(ctx: &AppContext) -> Result<Settings> {
    Settings::from_json(
        &ctx.config
            .settings
            .clone()
            .ok_or(Error::Message("Invalid settings".into()))?,
    )
}

/// generates a new art (prompt, title, image) and saves it
///
/// # Errors
///
/// If the app settings cannot be loaded, a model service cannot be built,
/// or any generation or DB step fails.
pub async fn create_art(ctx: &AppContext) -> Result<arts::Model> {
    let settings = settings(ctx)?;
    let img_gen = ServiceProvider::random_img_service(&settings)
        .map_err(|e| Error::Message(format!("Unable to configure image generator: {e}")))?;
    let text_gen = ServiceProvider::random_txt_service(&settings)
        .map_err(|e| Error::Message(format!("Unable to configure text generator: {e}")))?;

    let random_arts = arts::Model::find_n_random(&ctx.db, 5).await?;
    let latest_arts = arts::Model::find_n_latest(&ctx.db, 5).await?;
    let image_generator_prompt = match (random_arts.len(), latest_arts.len()) {
        (0, 0) => IMAGE_PROMPT.replace("{{PROMPTS}}", SAMPLE_PROMPTS),
        _ => gen_create_img_prompt(&random_arts, &latest_arts),
    };

    let prompt = text_gen
        .generate(&image_generator_prompt)
        .await
        .map_err(|e| Error::Message(format!("Unable to generate prompt for image: {e}")))?;

    let title_generator_prompt = match (random_arts.len(), latest_arts.len()) {
        (0, 0) => TITLE_PROMPT
            .replace("{{TITLES}}", SAMPLE_TITLES)
            .replace("{{DESCRIPTION}}", &prompt),
        _ => gen_create_title_prompt(&prompt, &random_arts, &latest_arts),
    };

    let title = text_gen
        .generate(&title_generator_prompt)
        .await
        .map_err(|e| Error::Message(format!("Unable to generate title: {e}")))?;

    let image = img_gen
        .generate(&prompt)
        .await
        .map_err(|e| Error::Message(format!("Unable to generate image: {e}")))?;

    arts::Model::create(
        &ctx.db,
        &ArtParams {
            image,
            prompt,
            title,
            model: Some(img_gen.model_name()),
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
    let result = replace_art_inner(ctx, art_id, Some(art_uuid), choice).await;

    if result.is_err() {
        realtime::emit_art_replace_progress(
            &art_uuid,
            &realtime::ProgressUpdate::failed(
                "failed",
                "The regeneration failed before the updated art could be saved.",
            ),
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
    let result = rerender_art_image_inner(ctx, art_id, Some(art_uuid), image_model).await;

    if result.is_err() {
        realtime::emit_art_replace_progress(
            &art_uuid,
            &realtime::ProgressUpdate::failed(
                "failed",
                "The image-only regeneration failed before the updated art could be saved.",
            ),
        )
        .await;
    }

    result
}

async fn replace_art_inner(
    ctx: &AppContext,
    art_id: i32,
    progress_art_uuid: Option<Uuid>,
    choice: ModelChoice,
) -> Result<arts::Model> {
    let settings = settings(ctx)?;
    let img_gen = ServiceProvider::img_service_for(&settings, choice.image_model.as_deref())
        .map_err(|e| Error::Message(format!("Unable to configure image generator: {e}")))?;
    let text_gen = ServiceProvider::txt_service_for(&settings, choice.text_model.as_deref())
        .map_err(|e| Error::Message(format!("Unable to configure text generator: {e}")))?;

    if let Some(art_uuid) = progress_art_uuid.as_ref() {
        realtime::emit_art_replace_progress(
            art_uuid,
            &realtime::ProgressUpdate::new(
                "preparing",
                "Preparing a fresh prompt from the latest gallery context...",
            ),
        )
        .await;
    }

    let art_to_replace = arts::Entity::find_by_id(art_id)
        .one(&ctx.db)
        .await?
        .ok_or_else(|| Error::string(&format!("Art with ID {art_id} not found")))?;

    let recent_arts = arts::Model::find_n_latest(&ctx.db, 10).await?;
    let image_generator_prompt = if recent_arts.len() > 1 {
        gen_replace_img_prompt(&recent_arts)
    } else {
        IMAGE_PROMPT.replace("{{PROMPTS}}", SAMPLE_PROMPTS)
    };

    let prompt = text_gen
        .generate(&image_generator_prompt)
        .await
        .map_err(|e| Error::Message(format!("Failed to generate image prompt: {e}")))?;

    if let Some(art_uuid) = progress_art_uuid.as_ref() {
        realtime::emit_art_replace_progress(
            art_uuid,
            &realtime::ProgressUpdate::new(
                "rendering",
                "Prompt ready. Generating the replacement image now...",
            ),
        )
        .await;
    }

    let image = img_gen
        .generate(&prompt)
        .await
        .map_err(|e| Error::Message(format!("Failed to generate image: {e}")))?;

    if let Some(art_uuid) = progress_art_uuid.as_ref() {
        realtime::emit_art_replace_progress(
            art_uuid,
            &realtime::ProgressUpdate::new(
                "titling",
                "Image rendered. Writing a new title and final metadata...",
            ),
        )
        .await;
    }

    let title_generator_prompt = if recent_arts.len() > 1 {
        gen_replace_title_prompt(&prompt, &recent_arts)
    } else {
        TITLE_PROMPT
            .replace("{{TITLES}}", SAMPLE_TITLES)
            .replace("{{DESCRIPTION}}", &prompt)
    };

    let title = text_gen
        .generate(&title_generator_prompt)
        .await
        .map_err(|e| Error::Message(format!("Failed to generate title: {e}")))?;

    let mut art_active_model: arts::ActiveModel = art_to_replace.into();
    art_active_model.prompt = Set(prompt);
    art_active_model.image = Set(image);
    art_active_model.title = Set(title);
    art_active_model.model = Set(Some(img_gen.model_name()));
    art_active_model.updated_at = Set(chrono::Utc::now().into());

    if let Some(art_uuid) = progress_art_uuid.as_ref() {
        realtime::emit_art_replace_progress(
            art_uuid,
            &realtime::ProgressUpdate::new(
                "saving",
                "Saving the regenerated art and refreshing the page...",
            ),
        )
        .await;
    }

    let updated_art = art_active_model
        .update(&ctx.db)
        .await
        .map_err(Error::from)?;

    if let Some(art_uuid) = progress_art_uuid.as_ref() {
        realtime::emit_art_replace_progress(
            art_uuid,
            &realtime::ProgressUpdate::done(
                "complete",
                "Regeneration finished. Reloading this art with the new result...",
            ),
        )
        .await;
    }

    Ok(updated_art)
}

async fn rerender_art_image_inner(
    ctx: &AppContext,
    art_id: i32,
    progress_art_uuid: Option<Uuid>,
    image_model: Option<String>,
) -> Result<arts::Model> {
    let settings = settings(ctx)?;
    let img_gen = ServiceProvider::img_service_for(&settings, image_model.as_deref())
        .map_err(|e| Error::Message(format!("Unable to configure image generator: {e}")))?;

    if let Some(art_uuid) = progress_art_uuid.as_ref() {
        realtime::emit_art_replace_progress(
            art_uuid,
            &realtime::ProgressUpdate::new(
                "preparing",
                "Loading the saved prompt and picking a model for a new render...",
            ),
        )
        .await;
    }

    let art_to_replace = arts::Entity::find_by_id(art_id)
        .one(&ctx.db)
        .await?
        .ok_or_else(|| Error::string(&format!("Art with ID {art_id} not found")))?;

    if let Some(art_uuid) = progress_art_uuid.as_ref() {
        realtime::emit_art_replace_progress(
            art_uuid,
            &realtime::ProgressUpdate::new(
                "rendering",
                "Using the saved prompt to generate a fresh image...",
            ),
        )
        .await;
    }

    let image = img_gen
        .generate(&art_to_replace.prompt)
        .await
        .map_err(|e| Error::Message(format!("Failed to generate image: {e}")))?;

    let mut art_active_model: arts::ActiveModel = art_to_replace.into();
    art_active_model.image = Set(image);
    art_active_model.model = Set(Some(img_gen.model_name()));
    art_active_model.updated_at = Set(chrono::Utc::now().into());

    if let Some(art_uuid) = progress_art_uuid.as_ref() {
        realtime::emit_art_replace_progress(
            art_uuid,
            &realtime::ProgressUpdate::new("saving", "Saving the new image and updated model..."),
        )
        .await;
    }

    let updated_art = art_active_model
        .update(&ctx.db)
        .await
        .map_err(Error::from)?;

    if let Some(art_uuid) = progress_art_uuid.as_ref() {
        realtime::emit_art_replace_progress(
            art_uuid,
            &realtime::ProgressUpdate::done(
                "complete",
                "The new image is ready. Reloading this art now...",
            ),
        )
        .await;
    }

    Ok(updated_art)
}

fn gen_create_title_prompt(
    desc: &str,
    random_arts: &[arts::Model],
    latest_arts: &[arts::Model],
) -> String {
    let titles = random_arts
        .iter()
        .chain(latest_arts.iter())
        .map(|art| art.title.clone())
        .collect::<Vec<String>>()
        .join(", ");

    TITLE_PROMPT
        .replace("{{TITLES}}", &titles)
        .replace("{{DESCRIPTION}}", desc)
}

fn gen_create_img_prompt(random_arts: &[arts::Model], latest_arts: &[arts::Model]) -> String {
    let mut prompts = Vec::new();

    if !random_arts.is_empty() {
        prompts.push("Previous prompts for inspiration (try to vary from these):".to_string());
        prompts.extend(
            random_arts
                .iter()
                .enumerate()
                .map(|(i, art)| format!(" - inspiration {}: {}", i + 1, art.prompt.clone())),
        );
    }

    if !latest_arts.is_empty() {
        prompts.push(
            "\nRecent prompts to actively differentiate from (be distinctly different from these):"
                .to_string(),
        );
        prompts.extend(
            latest_arts
                .iter()
                .enumerate()
                .map(|(i, art)| format!(" - recent {}: {}", i + 1, art.prompt.clone())),
        );
    }

    IMAGE_PROMPT.replace("{{PROMPTS}}", &prompts.join("\n"))
}

fn gen_replace_title_prompt(desc: &str, arts: &[arts::Model]) -> String {
    let titles = arts
        .iter()
        .map(|art| art.title.clone())
        .collect::<Vec<String>>()
        .join(", ");

    TITLE_PROMPT
        .replace("{{TITLES}}", &titles)
        .replace("{{DESCRIPTION}}", desc)
}

fn gen_replace_img_prompt(arts: &[arts::Model]) -> String {
    let prompts = arts
        .iter()
        .enumerate()
        .map(|(i, art)| format!(" - prompt {}: {}", i + 1, art.prompt.clone()))
        .collect::<Vec<String>>()
        .join("\n");

    IMAGE_PROMPT.replace("{{PROMPTS}}", &prompts)
}
