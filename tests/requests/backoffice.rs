use std::net::SocketAddr;

use axum_test::{TestServer, TestServerConfig};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use loco_rs::testing::request::boot_test;
use oxidized_canvas::{
    app::App,
    models::{
        arts::{self, ArtParams},
        mixarts::{self, MixArtParams},
        mixes::{self, MixParams},
    },
    services::{backoffice_auth, regen_jobs},
};
use sea_orm::EntityTrait;
use serde::Serialize;
use serial_test::serial;
use uuid::Uuid;

#[derive(Serialize)]
struct LoginBody<'a> {
    password: &'a str,
}

#[derive(Serialize)]
struct EditArtBody<'a> {
    title: &'a str,
    prompt: &'a str,
    model: &'a str,
}

#[derive(Serialize)]
struct RegenBody<'a> {
    text_model: &'a str,
    image_model: &'a str,
}

#[tokio::test]
#[serial]
async fn redirects_unauthenticated_backoffice_requests_to_login() {
    let (_ctx, server) = boot_server().await;

    let response = server.get("/backoffice").await;
    let body = response.text();

    assert_eq!(response.status_code(), 303, "{body}");
    response.assert_header("location", "/backoffice/login");
}

#[tokio::test]
#[serial]
async fn can_render_backoffice_login_page_directly() {
    let (_ctx, server) = boot_server().await;

    let response = server.get("/backoffice/login").await;
    let body = response.text();

    assert_eq!(response.status_code(), 200, "{body}");
    assert!(body.contains("Unlock Backoffice"), "{body}");
}

#[tokio::test]
#[serial]
async fn can_log_in_and_edit_art_metadata() {
    let (ctx, server) = boot_server().await;
    let art = arts::Model::create(
        &ctx.db,
        &ArtParams {
            image: STANDARD.encode("fake-image-bytes"),
            prompt: "Original prompt".to_string(),
            title: "Original title".to_string(),
            model: Some("seed-model".to_string()),
        },
    )
    .await
    .unwrap();

    let login = server
        .post("/backoffice/login")
        .form(&LoginBody {
            password: "change_me",
        })
        .await;

    assert_eq!(login.status_code(), 303);
    login.assert_header("location", "/backoffice");

    let details = server.get(&format!("/backoffice/arts/{}", art.id)).await;
    let body = details.text();
    assert_eq!(details.status_code(), 200, "{body}");
    assert!(body.contains("Original title"), "{body}");

    let save = server
        .post(&format!("/backoffice/arts/{}", art.id))
        .form(&EditArtBody {
            title: "Retitled in backoffice",
            prompt: "Updated prompt from the backoffice edit form",
            model: "manual-override",
        })
        .await;

    assert_eq!(save.status_code(), 303);
    save.assert_header("location", format!("/backoffice/arts/{}?saved=1", art.id));

    let saved = server
        .get(&format!("/backoffice/arts/{}?saved=1", art.id))
        .await;
    assert!(saved.text().contains("Changes saved."));

    let updated = arts::Entity::find_by_id(art.id)
        .one(&ctx.db)
        .await
        .unwrap()
        .unwrap();

    assert_eq!(updated.title, "Retitled in backoffice");
    assert_eq!(
        updated.prompt,
        "Updated prompt from the backoffice edit form"
    );
    assert_eq!(updated.model.as_deref(), Some("manual-override"));
}

#[tokio::test]
#[serial]
async fn can_delete_art_from_backoffice() {
    let (ctx, mut server) = boot_server().await;
    let art = arts::Model::create(
        &ctx.db,
        &ArtParams {
            image: STANDARD.encode("fake-image-bytes"),
            prompt: "Prompt to delete".to_string(),
            title: "Delete me".to_string(),
            model: Some("seed-model".to_string()),
        },
    )
    .await
    .unwrap();

    server.add_cookie(backoffice_auth::session_cookie(&ctx).unwrap());

    let delete = server
        .post(&format!("/backoffice/arts/{}/delete", art.id))
        .await;
    let body = delete.text();

    assert_eq!(delete.status_code(), 303, "{body}");
    let location = delete.header("location");
    assert!(
        location.to_str().unwrap().starts_with("/backoffice/arts"),
        "{location:?}"
    );

    let deleted = arts::Entity::find_by_id(art.id).one(&ctx.db).await.unwrap();
    assert!(deleted.is_none());
}

#[tokio::test]
#[serial]
async fn can_view_and_delete_mix_from_backoffice() {
    let (ctx, mut server) = boot_server().await;
    let art = arts::Model::create(
        &ctx.db,
        &ArtParams {
            image: STANDARD.encode("fake-image-bytes"),
            prompt: "Prompt for source art".to_string(),
            title: "Source art".to_string(),
            model: Some("seed-model".to_string()),
        },
    )
    .await
    .unwrap();
    let mix = mixes::Model::create(
        &ctx.db,
        &MixParams {
            image: STANDARD.encode("fake-mix-image-bytes"),
            prompt: "Mix prompt".to_string(),
            title: "Mix title".to_string(),
            model: "mix-model".to_string(),
        },
    )
    .await
    .unwrap();
    mixarts::Model::create(
        &ctx.db,
        &MixArtParams {
            mix_id: mix.id,
            art_ids: vec![art.id],
        },
    )
    .await
    .unwrap();

    server.add_cookie(backoffice_auth::session_cookie(&ctx).unwrap());

    let details = server.get(&format!("/backoffice/mixes/{}", mix.id)).await;
    let body = details.text();
    assert_eq!(details.status_code(), 200, "{body}");
    assert!(body.contains("Mix title"), "{body}");
    assert!(body.contains("Art #"), "{body}");

    let list = server.get("/backoffice/mixes").await;
    let body = list.text();
    assert_eq!(list.status_code(), 200, "{body}");
    assert!(
        body.contains(&format!("/backoffice/mixes/{}/thumb", mix.id)),
        "{body}"
    );

    let delete = server
        .post(&format!("/backoffice/mixes/{}/delete", mix.id))
        .await;
    let body = delete.text();

    assert_eq!(delete.status_code(), 303, "{body}");
    delete.assert_header("location", "/backoffice/mixes?deleted=1");

    let list = server.get("/backoffice/mixes?deleted=1").await;
    assert!(list.text().contains("1 mix deleted."));

    let deleted = mixes::Entity::find_by_id(mix.id)
        .one(&ctx.db)
        .await
        .unwrap();
    assert!(deleted.is_none());
}

#[tokio::test]
#[serial]
async fn art_regen_rejects_a_model_outside_the_pool() {
    let (ctx, mut server) = boot_server().await;
    let art = arts::Model::create(
        &ctx.db,
        &ArtParams {
            image: STANDARD.encode("fake-image-bytes"),
            prompt: "Prompt kept intact".to_string(),
            title: "Title kept intact".to_string(),
            model: Some("seed-model".to_string()),
        },
    )
    .await
    .unwrap();

    server.add_cookie(backoffice_auth::session_cookie(&ctx).unwrap());

    let replace = server
        .post(&format!("/backoffice/arts/{}/replace", art.id))
        .form(&RegenBody {
            text_model: "rogue/text-model",
            image_model: "",
        })
        .await;
    let body = replace.text();
    assert_eq!(replace.status_code(), 422, "{body}");
    assert!(
        body.contains("is not in the configured text model pool"),
        "{body}"
    );

    let rerender = server
        .post(&format!("/backoffice/arts/{}/rerender", art.id))
        .form(&RegenBody {
            text_model: "",
            image_model: "rogue/image-model",
        })
        .await;
    let body = rerender.text();
    assert_eq!(rerender.status_code(), 422, "{body}");
    assert!(
        body.contains("is not in the configured image model pool"),
        "{body}"
    );

    let unchanged = arts::Entity::find_by_id(art.id)
        .one(&ctx.db)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(unchanged.title, "Title kept intact");
    assert_eq!(unchanged.prompt, "Prompt kept intact");
}

#[tokio::test]
#[serial]
async fn art_regen_queues_when_choices_are_valid_or_random() {
    let (ctx, mut server) = boot_server().await;
    let art = arts::Model::create(
        &ctx.db,
        &ArtParams {
            image: STANDARD.encode("fake-image-bytes"),
            prompt: "Prompt for regen".to_string(),
            title: "Regen me".to_string(),
            model: Some("seed-model".to_string()),
        },
    )
    .await
    .unwrap();

    server.add_cookie(backoffice_auth::session_cookie(&ctx).unwrap());

    let rerender = server
        .post(&format!("/backoffice/arts/{}/rerender", art.id))
        .form(&RegenBody {
            text_model: "",
            image_model: "",
        })
        .await;
    assert_eq!(rerender.status_code(), 303);
    rerender.assert_header("location", format!("/backoffice/arts/{}?queued=1", art.id));

    let scripted_art = seed_art(&ctx, "Regen me from the page script").await;
    let replace = server
        .post(&format!("/backoffice/arts/{}/replace", scripted_art.id))
        .add_header("x-requested-with", "XMLHttpRequest")
        .form(&RegenBody {
            text_model: "",
            image_model: "",
        })
        .await;
    assert_eq!(replace.status_code(), 202);
    assert!(replace.text().contains("Regeneration started."));
}

#[tokio::test]
#[serial]
async fn art_detail_renders_pool_selects() {
    let (ctx, mut server) = boot_server().await;
    let art = arts::Model::create(
        &ctx.db,
        &ArtParams {
            image: STANDARD.encode("fake-image-bytes"),
            prompt: "Prompt".to_string(),
            title: "Selects page".to_string(),
            model: Some("seed-model".to_string()),
        },
    )
    .await
    .unwrap();

    server.add_cookie(backoffice_auth::session_cookie(&ctx).unwrap());

    let details = server.get(&format!("/backoffice/arts/{}", art.id)).await;
    let body = details.text();
    assert_eq!(details.status_code(), 200, "{body}");
    assert!(body.contains(r#"name="text_model""#), "{body}");
    assert!(body.contains(r#"name="image_model""#), "{body}");
    assert!(body.contains("Random from the pool"), "{body}");
}

#[tokio::test]
#[serial]
async fn mix_regen_validates_then_queues() {
    let (ctx, mut server) = boot_server().await;
    let art = arts::Model::create(
        &ctx.db,
        &ArtParams {
            image: STANDARD.encode("fake-image-bytes"),
            prompt: "Source prompt".to_string(),
            title: "Source art".to_string(),
            model: Some("seed-model".to_string()),
        },
    )
    .await
    .unwrap();
    let mix = mixes::Model::create(
        &ctx.db,
        &MixParams {
            image: STANDARD.encode("fake-mix-image-bytes"),
            prompt: "Mix prompt to regen".to_string(),
            title: "Mix to regen".to_string(),
            model: "mix-model".to_string(),
        },
    )
    .await
    .unwrap();
    mixarts::Model::create(
        &ctx.db,
        &MixArtParams {
            mix_id: mix.id,
            art_ids: vec![art.id],
        },
    )
    .await
    .unwrap();

    server.add_cookie(backoffice_auth::session_cookie(&ctx).unwrap());

    let bad_replace = server
        .post(&format!("/backoffice/mixes/{}/replace", mix.id))
        .form(&RegenBody {
            text_model: "rogue/mix-model",
            image_model: "",
        })
        .await;
    let body = bad_replace.text();
    assert_eq!(bad_replace.status_code(), 422, "{body}");
    assert!(
        body.contains("is not in the configured text model pool"),
        "{body}"
    );

    let detail = server.get(&format!("/backoffice/mixes/{}", mix.id)).await;
    let body = detail.text();
    assert_eq!(detail.status_code(), 200, "{body}");
    assert!(body.contains(r#"name="text_model""#), "{body}");
    assert!(body.contains(r#"name="image_model""#), "{body}");

    let rerender = server
        .post(&format!("/backoffice/mixes/{}/rerender", mix.id))
        .form(&RegenBody {
            text_model: "",
            image_model: "",
        })
        .await;
    assert_eq!(rerender.status_code(), 303);
    rerender.assert_header("location", format!("/backoffice/mixes/{}?queued=1", mix.id));

    let replace = server
        .post(&format!("/backoffice/mixes/{}/replace", mix.id))
        .form(&RegenBody {
            text_model: "",
            image_model: "",
        })
        .await;
    let body = replace.text();
    match replace.status_code().as_u16() {
        303 => replace.assert_header("location", format!("/backoffice/mixes/{}?queued=1", mix.id)),
        409 => assert!(body.contains("already running for this mix"), "{body}"),
        status => panic!("unexpected status {status}: {body}"),
    }
}

#[tokio::test]
#[serial]
async fn wrong_password_shows_an_error() {
    let (_ctx, server) = boot_server().await;

    let login = server
        .post("/backoffice/login")
        .form(&LoginBody {
            password: "not-the-password",
        })
        .await;
    let body = login.text();

    assert_eq!(login.status_code(), 401, "{body}");
    assert!(body.contains(r#"role="alert""#), "{body}");
    assert!(body.contains("That password is not correct."), "{body}");
}

#[tokio::test]
#[serial]
async fn dashboard_renders_latest_arts() {
    let (ctx, mut server) = boot_server().await;
    let art = seed_art(&ctx, "Dashboard art").await;

    server.add_cookie(backoffice_auth::session_cookie(&ctx).unwrap());

    let dashboard = server.get("/backoffice").await;
    let body = dashboard.text();
    assert_eq!(dashboard.status_code(), 200, "{body}");
    assert!(body.contains("Latest arts"), "{body}");
    assert!(
        body.contains(&format!("/backoffice/arts/{}/thumb", art.id)),
        "{body}"
    );
}

#[tokio::test]
#[serial]
async fn arts_list_searches_and_shows_an_empty_state() {
    let (ctx, mut server) = boot_server().await;
    let token = Uuid::new_v4().simple().to_string();
    let art = seed_art(&ctx, &format!("Listed {token}")).await;

    server.add_cookie(backoffice_auth::session_cookie(&ctx).unwrap());

    let found = server.get(&format!("/backoffice/arts?q={token}")).await;
    let body = found.text();
    assert_eq!(found.status_code(), 200, "{body}");
    assert!(body.contains("1 result for"), "{body}");
    assert!(
        body.contains(&format!(r#"href="/backoffice/arts/{}?q={token}""#, art.id)),
        "{body}"
    );
    assert!(
        body.contains(&format!("/backoffice/arts/{}/thumb", art.id)),
        "{body}"
    );
    assert!(
        body.contains(&format!(r#"name="ids" value="{}""#, art.id)),
        "{body}"
    );
    assert!(!body.contains(&art.image), "the list must not carry images");

    let empty = server
        .get(&format!("/backoffice/arts?q=nothing-{token}"))
        .await;
    let body = empty.text();
    assert_eq!(empty.status_code(), 200, "{body}");
    assert!(body.contains("No art matches"), "{body}");

    let bad_page = server.get("/backoffice/arts?page=abc").await;
    assert_eq!(bad_page.status_code(), 200);
}

#[tokio::test]
#[serial]
async fn arts_list_paginates_within_a_search() {
    let (ctx, mut server) = boot_server().await;
    let token = Uuid::new_v4().simple().to_string();
    for index in 0..=arts::BACKOFFICE_PAGE_SIZE {
        seed_art(&ctx, &format!("Paged {token} {index}")).await;
    }

    server.add_cookie(backoffice_auth::session_cookie(&ctx).unwrap());

    let first = server.get(&format!("/backoffice/arts?q={token}")).await;
    let body = first.text();
    assert!(body.contains("Page 1 of 2"), "{body}");
    assert!(
        body.contains(&format!(
            r#"rel="next" href="/backoffice/arts?page=2&q={token}""#
        )),
        "{body}"
    );
    assert!(!body.contains(r#"rel="prev""#), "{body}");

    let second = server
        .get(&format!("/backoffice/arts?q={token}&page=2"))
        .await;
    let body = second.text();
    assert!(body.contains("Page 2 of 2"), "{body}");
    assert!(body.contains(r#"rel="prev""#), "{body}");
    assert!(body.contains(&format!("Paged {token} 0")), "{body}");
}

#[tokio::test]
#[serial]
async fn art_detail_keeps_the_place_in_the_list() {
    let (ctx, mut server) = boot_server().await;
    let token = Uuid::new_v4().simple().to_string();
    let oldest = seed_art(&ctx, &format!("Oldest {token}")).await;
    let middle = seed_art(&ctx, &format!("Middle {token}")).await;
    let newest = seed_art(&ctx, &format!("Newest {token}")).await;
    seed_art(&ctx, "Not in the search").await;

    server.add_cookie(backoffice_auth::session_cookie(&ctx).unwrap());

    let details = server
        .get(&format!("/backoffice/arts/{}?q={token}", middle.id))
        .await;
    let body = details.text();
    assert_eq!(details.status_code(), 200, "{body}");
    assert!(
        body.contains(&format!(
            r#"href="/backoffice/arts?q={token}#art-{}""#,
            middle.id
        )),
        "{body}"
    );
    assert!(
        body.contains(&format!(
            r#"rel="prev" href="/backoffice/arts/{}?q={token}""#,
            newest.id
        )),
        "{body}"
    );
    assert!(
        body.contains(&format!(
            r#"rel="next" href="/backoffice/arts/{}?q={token}""#,
            oldest.id
        )),
        "{body}"
    );
}

#[tokio::test]
#[serial]
async fn deleting_an_art_opens_the_next_one_in_the_list() {
    let (ctx, mut server) = boot_server().await;
    let token = Uuid::new_v4().simple().to_string();
    let older = seed_art(&ctx, &format!("Older {token}")).await;
    let newer = seed_art(&ctx, &format!("Newer {token}")).await;

    server.add_cookie(backoffice_auth::session_cookie(&ctx).unwrap());

    let delete = server
        .post(&format!("/backoffice/arts/{}/delete?q={token}", newer.id))
        .await;
    assert_eq!(delete.status_code(), 303);
    delete.assert_header(
        "location",
        format!(
            "/backoffice/arts/{}?deleted={}&q={token}",
            older.id, newer.id
        ),
    );

    let next = server
        .get(&format!(
            "/backoffice/arts/{}?deleted={}&q={token}",
            older.id, newer.id
        ))
        .await;
    assert!(next.text().contains(&format!("Art #{} deleted.", newer.id)));

    let last = server
        .post(&format!("/backoffice/arts/{}/delete?q={token}", older.id))
        .await;
    last.assert_header("location", format!("/backoffice/arts?deleted=1&q={token}"));
}

#[tokio::test]
#[serial]
async fn bulk_delete_removes_only_the_selected_arts() {
    let (ctx, mut server) = boot_server().await;
    let token = Uuid::new_v4().simple().to_string();
    let first = seed_art(&ctx, &format!("First {token}")).await;
    let second = seed_art(&ctx, &format!("Second {token}")).await;
    let kept = seed_art(&ctx, &format!("Kept {token}")).await;

    server.add_cookie(backoffice_auth::session_cookie(&ctx).unwrap());

    let delete = server
        .post(&format!("/backoffice/arts/bulk-delete?q={token}"))
        .form(&[
            ("ids", first.id.to_string()),
            ("ids", second.id.to_string()),
        ])
        .await;
    assert_eq!(delete.status_code(), 303);
    delete.assert_header("location", format!("/backoffice/arts?deleted=2&q={token}"));

    let list = server
        .get(&format!("/backoffice/arts?deleted=2&q={token}"))
        .await;
    let body = list.text();
    assert!(body.contains("2 arts deleted."), "{body}");
    assert!(body.contains(&format!("Kept {token}")), "{body}");

    for id in [first.id, second.id] {
        assert!(
            arts::Entity::find_by_id(id)
                .one(&ctx.db)
                .await
                .unwrap()
                .is_none()
        );
    }
    assert!(
        arts::Entity::find_by_id(kept.id)
            .one(&ctx.db)
            .await
            .unwrap()
            .is_some()
    );
}

#[tokio::test]
#[serial]
async fn bulk_delete_needs_a_session() {
    let (ctx, server) = boot_server().await;
    let art = seed_art(&ctx, "Not deleted without a session").await;

    let delete = server
        .post("/backoffice/arts/bulk-delete")
        .form(&[("ids", art.id.to_string())])
        .await;
    assert_eq!(delete.status_code(), 303);
    delete.assert_header("location", "/backoffice/login");

    assert!(
        arts::Entity::find_by_id(art.id)
            .one(&ctx.db)
            .await
            .unwrap()
            .is_some()
    );
}

#[tokio::test]
#[serial]
async fn saving_an_empty_title_keeps_the_edit_on_the_page() {
    let (ctx, mut server) = boot_server().await;
    let art = seed_art(&ctx, "Title that stays").await;

    server.add_cookie(backoffice_auth::session_cookie(&ctx).unwrap());

    let save = server
        .post(&format!("/backoffice/arts/{}", art.id))
        .form(&EditArtBody {
            title: "   ",
            prompt: "A prompt the operator typed",
            model: "",
        })
        .await;
    let body = save.text();
    assert_eq!(save.status_code(), 422, "{body}");
    assert!(body.contains("Enter a title."), "{body}");
    assert!(body.contains("A prompt the operator typed"), "{body}");

    let unchanged = arts::Entity::find_by_id(art.id)
        .one(&ctx.db)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(unchanged.title, "Title that stays");
}

#[tokio::test]
#[serial]
async fn missing_items_render_a_not_found_page() {
    let (ctx, mut server) = boot_server().await;
    server.add_cookie(backoffice_auth::session_cookie(&ctx).unwrap());

    for path in [
        "/backoffice/arts/2147483000",
        "/backoffice/mixes/2147483000",
    ] {
        let missing = server.get(path).await;
        let body = missing.text();
        assert_eq!(missing.status_code(), 404, "{body}");
        assert!(body.contains("Page not found"), "{body}");
    }

    let delete = server.post("/backoffice/arts/2147483000/delete").await;
    assert_eq!(delete.status_code(), 404);
}

#[tokio::test]
#[serial]
async fn a_running_regeneration_blocks_a_second_one() {
    let (ctx, mut server) = boot_server().await;
    let art = seed_art(&ctx, "Already regenerating").await;
    let job = regen_jobs::start(art.uuid).expect("no job runs yet");

    server.add_cookie(backoffice_auth::session_cookie(&ctx).unwrap());

    let rerender = server
        .post(&format!("/backoffice/arts/{}/rerender", art.id))
        .form(&RegenBody {
            text_model: "",
            image_model: "",
        })
        .await;
    let body = rerender.text();
    assert_eq!(rerender.status_code(), 409, "{body}");
    assert!(body.contains("already running for this art"), "{body}");
    assert!(body.contains(r#"data-state="running""#), "{body}");

    let status = server
        .get(&format!("/backoffice/arts/{}/status", art.id))
        .await;
    assert!(status.text().contains(r#""running":true"#));

    drop(job);

    let status = server
        .get(&format!("/backoffice/arts/{}/status", art.id))
        .await;
    assert!(status.text().contains(r#""running":false"#));
    let details = server.get(&format!("/backoffice/arts/{}", art.id)).await;
    assert!(details.text().contains(r#"data-state="idle""#));
}

#[tokio::test]
#[serial]
async fn the_page_script_gets_json_answers_for_regeneration() {
    let (ctx, mut server) = boot_server().await;
    let art = seed_art(&ctx, "Scripted regeneration").await;

    let no_session = server
        .post(&format!("/backoffice/arts/{}/rerender", art.id))
        .add_header("x-requested-with", "XMLHttpRequest")
        .form(&RegenBody {
            text_model: "",
            image_model: "",
        })
        .await;
    assert_eq!(no_session.status_code(), 401);
    assert!(no_session.text().contains("Your session ended."));

    let status = server
        .get(&format!("/backoffice/arts/{}/status", art.id))
        .await;
    assert_eq!(status.status_code(), 401);

    server.add_cookie(backoffice_auth::session_cookie(&ctx).unwrap());

    let rejected = server
        .post(&format!("/backoffice/arts/{}/rerender", art.id))
        .add_header("x-requested-with", "XMLHttpRequest")
        .form(&RegenBody {
            text_model: "",
            image_model: "rogue/image-model",
        })
        .await;
    let body = rejected.text();
    assert_eq!(rejected.status_code(), 422, "{body}");
    assert!(
        body.contains(
            r#""message":"'rogue/image-model' is not in the configured image model pool.""#
        ),
        "{body}"
    );
}

#[tokio::test]
#[serial]
async fn thumbnails_are_small_jpegs() {
    let (ctx, mut server) = boot_server().await;
    let mut png = std::io::Cursor::new(Vec::new());
    image::RgbImage::from_pixel(960, 960, image::Rgb([95, 179, 161]))
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
    let art = arts::Model::create(
        &ctx.db,
        &ArtParams {
            image: STANDARD.encode(png.get_ref()),
            prompt: "Prompt".to_string(),
            title: "Real image".to_string(),
            model: None,
        },
    )
    .await
    .unwrap();
    let undecodable = seed_art(&ctx, "Not an image").await;

    let no_session = server
        .get(&format!("/backoffice/arts/{}/thumb", art.id))
        .await;
    assert_eq!(no_session.status_code(), 303);

    server.add_cookie(backoffice_auth::session_cookie(&ctx).unwrap());

    let thumb = server
        .get(&format!("/backoffice/arts/{}/thumb", art.id))
        .await;
    assert_eq!(thumb.status_code(), 200);
    thumb.assert_header("content-type", "image/jpeg");
    let decoded = image::load_from_memory(thumb.as_bytes()).unwrap();
    assert_eq!((decoded.width(), decoded.height()), (480, 480));

    let original = server
        .get(&format!("/backoffice/arts/{}/thumb", undecodable.id))
        .await;
    assert_eq!(original.status_code(), 200);
    assert_eq!(original.as_bytes().as_ref(), b"fake-image-bytes");
}

async fn seed_art(ctx: &loco_rs::app::AppContext, title: &str) -> arts::Model {
    arts::Model::create(
        &ctx.db,
        &ArtParams {
            image: STANDARD.encode("fake-image-bytes"),
            prompt: "Seeded prompt".to_string(),
            title: title.to_string(),
            model: Some("seed-model".to_string()),
        },
    )
    .await
    .unwrap()
}

async fn boot_server() -> (loco_rs::app::AppContext, TestServer) {
    let boot = boot_test::<App>().await.unwrap();
    let config = TestServerConfig {
        default_content_type: Some("application/json".to_string()),
        save_cookies: true,
        ..Default::default()
    };
    let server = TestServer::new_with_config(
        boot.router
            .unwrap()
            .into_make_service_with_connect_info::<SocketAddr>(),
        config,
    )
    .unwrap();

    (boot.app_context, server)
}
