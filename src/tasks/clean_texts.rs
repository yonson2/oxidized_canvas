//! Removes wrapping quotes and Markdown that older generations saved in art
//! and mix titles and prompts.
//!
//! ```sh
//! cargo loco task clean_texts             # dry run: list the changes
//! cargo loco task clean_texts apply:true  # write them
//! ```
//!
//! Only the text columns change. `updated_at` stays, so image cache keys and
//! the "recently generated" context are not affected.

use loco_rs::prelude::*;
use sea_orm::{FromQueryResult, QuerySelect, sea_query::Expr};

use crate::{
    models::_entities::{arts, mixes},
    services::prompts::{clean_prompt, clean_title},
};

pub struct CleanTexts;

#[derive(Debug, FromQueryResult)]
struct Texts {
    id: i32,
    title: String,
    prompt: String,
}

#[async_trait]
impl Task for CleanTexts {
    fn task(&self) -> TaskInfo {
        TaskInfo {
            name: "clean_texts".to_string(),
            detail: "Strips wrapping quotes and Markdown from saved titles and prompts. \
                     Dry run unless apply:true"
                .to_string(),
        }
    }

    async fn run(&self, ctx: &AppContext, vars: &task::Vars) -> Result<()> {
        let apply = vars.cli_arg("apply").is_ok_and(|v| v == "true");

        let rows = arts::Entity::find()
            .select_only()
            .columns([arts::Column::Id, arts::Column::Title, arts::Column::Prompt])
            .into_model::<Texts>()
            .all(&ctx.db)
            .await?;
        let mut changed = 0;
        for row in rows {
            let Some((title, prompt)) = cleaned("art", &row) else {
                continue;
            };
            changed += 1;
            if apply {
                arts::Entity::update_many()
                    .col_expr(arts::Column::Title, Expr::value(title))
                    .col_expr(arts::Column::Prompt, Expr::value(prompt))
                    .filter(arts::Column::Id.eq(row.id))
                    .exec(&ctx.db)
                    .await?;
            }
        }

        let rows = mixes::Entity::find()
            .select_only()
            .columns([
                mixes::Column::Id,
                mixes::Column::Title,
                mixes::Column::Prompt,
            ])
            .into_model::<Texts>()
            .all(&ctx.db)
            .await?;
        for row in rows {
            let Some((title, prompt)) = cleaned("mix", &row) else {
                continue;
            };
            changed += 1;
            if apply {
                mixes::Entity::update_many()
                    .col_expr(mixes::Column::Title, Expr::value(title))
                    .col_expr(mixes::Column::Prompt, Expr::value(prompt))
                    .filter(mixes::Column::Id.eq(row.id))
                    .exec(&ctx.db)
                    .await?;
            }
        }

        let verb = if apply {
            "cleaned"
        } else {
            "would clean (dry run)"
        };
        println!("{changed} rows {verb}");
        Ok(())
    }
}

/// `cleaned` returns the clean title and prompt of `row`, or `None` when
/// both are already clean.
fn cleaned(kind: &str, row: &Texts) -> Option<(String, String)> {
    let title = clean_title(&row.title);
    let prompt = clean_prompt(&row.prompt);
    if title == row.title && prompt == row.prompt {
        return None;
    }
    if title != row.title {
        println!("{kind} {}: {:?} -> {title:?}", row.id, row.title);
    }
    Some((title, prompt))
}
