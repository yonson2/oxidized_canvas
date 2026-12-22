use loco_rs::{boot::run_task, task, testing::request::boot_test};
use oxidized_canvas::{
    app::App,
    models::{
        arts::{self, ArtParams},
        mixes::{self, MixParams},
    },
};
use sea_orm::EntityTrait;
use serial_test::serial;

async fn create_art(ctx: &loco_rs::app::AppContext, title: &str, prompt: &str) -> arts::Model {
    arts::Model::create(
        &ctx.db,
        &ArtParams {
            image: "aW1hZ2U=".to_string(),
            prompt: prompt.to_string(),
            title: title.to_string(),
            model: None,
        },
    )
    .await
    .unwrap()
}

async fn reload(ctx: &loco_rs::app::AppContext, id: i32) -> arts::Model {
    arts::Entity::find_by_id(id)
        .one(&ctx.db)
        .await
        .unwrap()
        .unwrap()
}

async fn run(ctx: &loco_rs::app::AppContext, args: Vec<(String, String)>) {
    run_task::<App>(
        ctx,
        Some(&"clean_texts".to_string()),
        &task::Vars::from_cli_args(args),
    )
    .await
    .unwrap();
}

#[tokio::test]
#[serial]
async fn clean_texts_is_a_dry_run_by_default() {
    let boot = boot_test::<App>().await.unwrap();
    let ctx = &boot.app_context;
    let art = create_art(ctx, "**Doppler Hush, One Ember**", "\"A ferry\"").await;

    run(ctx, vec![]).await;

    let after = reload(ctx, art.id).await;
    assert_eq!(after.title, "**Doppler Hush, One Ember**");
    assert_eq!(after.prompt, "\"A ferry\"");
}

#[tokio::test]
#[serial]
async fn clean_texts_applies_and_keeps_updated_at() {
    let boot = boot_test::<App>().await.unwrap();
    let ctx = &boot.app_context;
    let bold = create_art(ctx, "**Doppler Hush, One Ember**", "\"A ferry in fog\"").await;
    let quoted = create_art(ctx, "\n\"Cobblestone Dawn\"", "Etching of a pier").await;
    let heading = create_art(ctx, "# Gravity's Brief Pardon", "Gouache").await;
    let clean = create_art(ctx, "Low Tide, Tuesday", "Linocut").await;
    let mix = mixes::Model::create(
        &ctx.db,
        &MixParams {
            image: "aW1hZ2U=".to_string(),
            prompt: "'A blended pier'".to_string(),
            title: "\"Mixed Tide\"".to_string(),
            model: "mix-model".to_string(),
        },
    )
    .await
    .unwrap();

    run(ctx, vec![("apply".to_string(), "true".to_string())]).await;

    let bold_after = reload(ctx, bold.id).await;
    assert_eq!(bold_after.title, "Doppler Hush, One Ember");
    assert_eq!(bold_after.prompt, "A ferry in fog");
    assert_eq!(bold_after.updated_at, bold.updated_at);
    assert_eq!(reload(ctx, quoted.id).await.title, "Cobblestone Dawn");
    assert_eq!(
        reload(ctx, heading.id).await.title,
        "Gravity's Brief Pardon"
    );
    assert_eq!(reload(ctx, clean.id).await, clean);

    let mix_after = mixes::Entity::find_by_id(mix.id)
        .one(&ctx.db)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(mix_after.title, "Mixed Tide");
    assert_eq!(mix_after.prompt, "A blended pier");
    assert_eq!(mix_after.updated_at, mix.updated_at);
}
