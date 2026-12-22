use base64::{Engine as _, engine::general_purpose};
use loco_rs::Error;
use loco_rs::model::ModelResult;
use loco_rs::prelude::ActiveModelTrait;
use loco_rs::prelude::ActiveValue;
use loco_rs::prelude::ModelError;
use loco_rs::prelude::model;
use sea_orm::FromQueryResult;
use sea_orm::TransactionTrait;
use sea_orm::{
    ColumnTrait, Condition, EntityTrait, Order, PaginatorTrait, QueryFilter, QueryOrder,
    QuerySelect, entity::prelude::*,
};
use serde::Deserialize;
use serde::Serialize;

use super::_entities::mixes;

pub use super::_entities::arts::{self, ActiveModel, Entity, Model};

pub const PAGE_SIZE: u64 = 5;
pub const BACKOFFICE_PAGE_SIZE: u64 = 24;

#[must_use]
pub fn image_version(updated_at: &DateTimeWithTimeZone) -> String {
    updated_at.format("%s-%f").to_string()
}

#[must_use]
pub fn image_url(id: i32, updated_at: &DateTimeWithTimeZone) -> String {
    format!("/img/{id}.webp?v={}", image_version(updated_at))
}

#[async_trait::async_trait]
impl ActiveModelBehavior for super::_entities::arts::ActiveModel {
    async fn before_save<C>(self, _db: &C, insert: bool) -> Result<Self, DbErr>
    where
        C: ConnectionTrait,
    {
        let mut this = self;
        if insert {
            this.uuid = ActiveValue::Set(Uuid::new_v4());
        } else if this.updated_at.is_unchanged() {
            this.updated_at = ActiveValue::Set(chrono::Utc::now().into());
        }
        Ok(this)
    }
}

impl super::_entities::arts::Model {
    /// Asynchronously creates an art.
    /// database.
    ///
    /// # Errors
    ///
    /// When could not save the art into the DB
    pub async fn create(db: &DatabaseConnection, params: &ArtParams) -> ModelResult<Self> {
        let txn = db.begin().await?;

        let art = arts::ActiveModel {
            image: ActiveValue::set(params.image.clone()),
            prompt: ActiveValue::set(params.prompt.clone()),
            title: ActiveValue::set(params.title.clone()),
            model: ActiveValue::set(params.model.clone()),
            ..Default::default()
        }
        .insert(&txn)
        .await?;

        txn.commit().await?;

        Ok(art)
    }

    ///
    /// fetches the most recently created `arts::Model`
    ///
    /// # Errors
    ///
    /// When could not find art or DB query error
    pub async fn find_latest(db: &DatabaseConnection) -> ModelResult<Self> {
        let arts = arts::Entity::find()
            .order_by_desc(arts::Column::CreatedAt)
            .limit(1)
            .one(db)
            .await?;

        arts.ok_or_else(|| ModelError::EntityNotFound)
    }

    /// finds just the latest id (to see if we should display the "next" button)
    ///
    /// # Errors
    ///
    /// When could not find latest art or DB query error
    pub async fn find_latest_id(db: &DatabaseConnection) -> ModelResult<i32> {
        let ArtId { id } = arts::Entity::find()
            .order_by_desc(arts::Column::CreatedAt)
            .limit(1)
            .select_only()
            .column(arts::Column::Id)
            .into_partial_model::<ArtId>()
            .one(db)
            .await?
            .ok_or_else(|| ModelError::EntityNotFound)?;

        Ok(id)
    }

    /// finds all of the arts with the specified ids
    ///
    /// # Errors
    ///
    /// On DB query error
    pub async fn find_in(db: &DatabaseConnection, ids: Vec<i32>) -> ModelResult<Vec<Self>> {
        let arts = arts::Entity::find()
            .filter(arts::Column::Id.is_in(ids))
            .order_by_asc(arts::Column::Id)
            .all(db)
            .await?;

        Ok(arts)
    }

    /// finds the ids of all of the created arts
    ///
    /// # Errors
    ///
    /// When could not find arts or DB query error
    pub async fn find_ids(db: &DatabaseConnection) -> ModelResult<Vec<i32>> {
        let ids = arts::Entity::find()
            .order_by_asc(arts::Column::CreatedAt)
            .select_only()
            .column(arts::Column::Id)
            .into_partial_model::<ArtId>()
            .all(db)
            .await?
            .iter()
            .map(|a| a.id)
            .collect();

        Ok(ids)
    }

    /// finds n arts at random
    ///
    /// # Errors
    ///
    /// When could not find art or DB query error
    pub async fn find_n_random(
        db: &DatabaseConnection,
        n: u64,
        exclude: &[i32],
    ) -> ModelResult<Vec<Self>> {
        let arts = arts::Entity::find()
            .filter(arts::Column::Id.is_not_in(exclude.iter().copied()))
            .order_by(Expr::cust("RANDOM()"), Order::Asc)
            .limit(n)
            .all(db)
            .await?;

        Ok(arts)
    }

    /// finds the n arts whose content changed last (most recent first). A
    /// regenerated art counts as recent, unlike in [`Self::find_backoffice_latest`].
    ///
    /// # Errors
    ///
    /// On DB query error
    pub async fn find_n_recently_updated(
        db: &DatabaseConnection,
        n: u64,
    ) -> ModelResult<Vec<Self>> {
        Ok(arts::Entity::find()
            .order_by_desc(arts::Column::UpdatedAt)
            .limit(n)
            .all(db)
            .await?)
    }

    /// finds an art an returns just its base64 encoded image
    /// # Errors
    ///
    /// When db fails or when the item is missing
    pub async fn find_img_slice_by_id(db: &DatabaseConnection, id: u32) -> ModelResult<Vec<u8>> {
        let image = match arts::Entity::find()
            .filter(model::query::condition().eq(arts::Column::Id, id).build())
            .limit(1)
            .select_only()
            .column(arts::Column::Image)
            .into_partial_model::<ArtImage>()
            .one(db)
            .await
        {
            Ok(Some(ArtImage { image })) => Ok(image),
            Ok(None) => Err(ModelError::EntityNotFound),
            Err(e) => {
                tracing::error!(error = e.to_string(), "Error querying db");
                return Err(ModelError::DbErr(e));
            }
        }?;

        let img = match general_purpose::STANDARD.decode(image) {
            Ok(bytes) => bytes,
            Err(e) => return Err(ModelError::Any(Box::new(e))),
        };

        Ok(img)
    }

    /// finds the ids and titles of all of the created arts
    ///
    /// # Errors
    ///
    /// When could not find arts or DB query error
    pub async fn find_all_title_ids(db: &DatabaseConnection) -> ModelResult<Vec<ArtTitleId>> {
        let title_ids = arts::Entity::find()
            .select_only()
            .columns([
                arts::Column::Id,
                arts::Column::Title,
                arts::Column::UpdatedAt,
            ])
            .order_by_desc(arts::Column::CreatedAt)
            .into_partial_model::<ArtTitleId>()
            .all(db)
            .await?;

        Ok(title_ids)
    }

    /// fetches `arts::Model`s before the given id.
    /// the returned data is paginated.
    ///
    /// # Errors
    ///
    /// When could not find arts or DB query error
    pub async fn find_before_id(
        db: &DatabaseConnection,
        id: i32,
    ) -> Result<Vec<ArtTitleId>, Error> {
        let arts = arts::Entity::find()
            .select_only()
            .columns([
                arts::Column::Id,
                arts::Column::Title,
                arts::Column::UpdatedAt,
            ])
            .cursor_by(arts::Column::Id)
            .into_partial_model::<ArtTitleId>()
            .before(id)
            .last(PAGE_SIZE)
            .all(db)
            .await?;

        Ok(arts.into_iter().rev().collect())
    }

    /// fetches `arts::Model`s before the given id.
    /// the returned data is paginated.
    ///
    /// # Errors
    ///
    /// When could not find arts or DB query error
    pub async fn find_after_id(db: &DatabaseConnection, id: i32) -> Result<Vec<ArtTitleId>, Error> {
        let arts = arts::Entity::find()
            .select_only()
            .columns([
                arts::Column::Id,
                arts::Column::Title,
                arts::Column::UpdatedAt,
            ])
            .cursor_by(arts::Column::Id)
            .into_partial_model::<ArtTitleId>()
            .after(id)
            .first(PAGE_SIZE)
            .all(db)
            .await?;

        Ok(arts)
    }

    /// finds a paginated page of arts for the backoffice list
    ///
    /// # Errors
    ///
    /// When could not find arts or DB query error
    pub async fn find_backoffice_page(
        db: &DatabaseConnection,
        page: u64,
        search: Option<&str>,
    ) -> Result<BackofficeArtList, Error> {
        let page = page.max(1);
        let search = search_term(search);

        let paginator = backoffice_list_query(search)
            .order_by_desc(arts::Column::Id)
            .into_partial_model::<BackofficeArt>()
            .paginate(db, BACKOFFICE_PAGE_SIZE);
        let total_items = paginator.num_items().await?;
        let total_pages = paginator.num_pages().await?;
        let current_page = match total_pages {
            0 => 1,
            _ => page.min(total_pages),
        };
        let items = paginator.fetch_page(current_page.saturating_sub(1)).await?;

        Ok(BackofficeArtList {
            items,
            page: current_page,
            total_pages,
            total_items,
            query: search.map(ToOwned::to_owned),
            has_previous: current_page > 1,
            has_next: total_pages > 0 && current_page < total_pages,
            previous_page: (current_page > 1).then_some(current_page - 1),
            next_page: (total_pages > 0 && current_page < total_pages).then_some(current_page + 1),
        })
    }

    /// finds the latest n arts for the backoffice, without their images
    ///
    /// # Errors
    ///
    /// On DB query error
    pub async fn find_backoffice_latest(
        db: &DatabaseConnection,
        n: u64,
    ) -> ModelResult<Vec<BackofficeArt>> {
        Ok(backoffice_list_query(None)
            .order_by_desc(arts::Column::Id)
            .limit(n)
            .into_partial_model::<BackofficeArt>()
            .all(db)
            .await?)
    }

    /// finds one art for the backoffice, without its image
    ///
    /// # Errors
    ///
    /// On DB query error
    pub async fn find_backoffice_art(
        db: &DatabaseConnection,
        id: i32,
    ) -> ModelResult<Option<BackofficeArt>> {
        Ok(arts::Entity::find_by_id(id)
            .into_partial_model::<BackofficeArt>()
            .one(db)
            .await?)
    }

    /// collects counters and date bounds for the backoffice dashboard
    ///
    /// # Errors
    ///
    /// When could not count arts or DB query error
    pub async fn backoffice_stats(db: &DatabaseConnection) -> Result<BackofficeStats, Error> {
        use sea_orm::ExprTrait;

        let now = chrono::Utc::now();
        let total_arts = arts::Entity::find().count(db).await?;
        let total_mixes = mixes::Entity::find().count(db).await?;
        let arts_last_7_days = arts::Entity::find()
            .filter(arts::Column::CreatedAt.gte(now - chrono::Duration::days(7)))
            .count(db)
            .await?;
        let arts_last_30_days = arts::Entity::find()
            .filter(arts::Column::CreatedAt.gte(now - chrono::Duration::days(30)))
            .count(db)
            .await?;
        let updated_last_30_days = arts::Entity::find()
            .filter(arts::Column::UpdatedAt.gte(now - chrono::Duration::days(30)))
            .count(db)
            .await?;
        let newest_art_at = arts::Entity::find()
            .order_by_desc(arts::Column::CreatedAt)
            .limit(1)
            .select_only()
            .column(arts::Column::CreatedAt)
            .into_partial_model::<ArtCreatedAt>()
            .one(db)
            .await?
            .map(|art| art.created_at);
        let oldest_art_at = arts::Entity::find()
            .order_by_asc(arts::Column::CreatedAt)
            .limit(1)
            .select_only()
            .column(arts::Column::CreatedAt)
            .into_partial_model::<ArtCreatedAt>()
            .one(db)
            .await?
            .map(|art| art.created_at);
        let newest_update_at = arts::Entity::find()
            .order_by_desc(arts::Column::UpdatedAt)
            .limit(1)
            .select_only()
            .column(arts::Column::UpdatedAt)
            .into_partial_model::<ArtUpdatedAt>()
            .one(db)
            .await?
            .map(|art| art.updated_at);
        let models = arts::Entity::find()
            .select_only()
            .column(arts::Column::Model)
            .column_as(Expr::col(arts::Column::Id).count(), "count")
            .group_by(arts::Column::Model)
            .order_by_desc(Expr::col(arts::Column::Id).count())
            .into_model::<BackofficeModelStat>()
            .all(db)
            .await?;

        Ok(BackofficeStats {
            total_arts,
            total_mixes,
            arts_last_7_days,
            arts_last_30_days,
            updated_last_30_days,
            newest_art_at,
            oldest_art_at,
            newest_update_at,
            models,
        })
    }

    /// updates the editable fields of an art
    ///
    /// # Errors
    ///
    /// When could not find the art or DB update error
    pub async fn update_details(
        db: &DatabaseConnection,
        id: i32,
        params: &ArtUpdateParams,
    ) -> ModelResult<Self> {
        let art = arts::Entity::find_by_id(id)
            .one(db)
            .await?
            .ok_or_else(|| ModelError::EntityNotFound)?;

        let mut art_active_model: ActiveModel = art.into();
        art_active_model.title = ActiveValue::set(params.title.clone());
        art_active_model.prompt = ActiveValue::set(params.prompt.clone());
        art_active_model.model = ActiveValue::set(params.model.clone());
        art_active_model.updated_at = ActiveValue::set(chrono::Utc::now().into());

        art_active_model.update(db).await.map_err(Into::into)
    }

    /// deletes an art by its id
    ///
    /// # Errors
    ///
    /// When could not find the art or DB delete error
    pub async fn delete_by_id(db: &DatabaseConnection, id: i32) -> ModelResult<()> {
        let art = arts::Entity::find_by_id(id)
            .one(db)
            .await?
            .ok_or_else(|| ModelError::EntityNotFound)?;

        art.delete(db).await?;
        Ok(())
    }

    /// deletes several arts at once and returns how many were removed
    ///
    /// # Errors
    ///
    /// On DB delete error
    pub async fn delete_many(db: &DatabaseConnection, ids: &[i32]) -> ModelResult<u64> {
        let result = arts::Entity::delete_many()
            .filter(arts::Column::Id.is_in(ids.iter().copied()))
            .exec(db)
            .await?;
        Ok(result.rows_affected)
    }

    /// finds the id of the art listed just before the given one in the
    /// backoffice list (newest first), within the same search
    ///
    /// # Errors
    ///
    /// On DB query error
    pub async fn find_previous_id(
        db: &DatabaseConnection,
        id: i32,
        search: Option<&str>,
    ) -> ModelResult<Option<i32>> {
        Ok(backoffice_list_query(search_term(search))
            .filter(arts::Column::Id.gt(id))
            .order_by_asc(arts::Column::Id)
            .select_only()
            .column(arts::Column::Id)
            .into_partial_model::<ArtId>()
            .one(db)
            .await?
            .map(|art| art.id))
    }

    /// finds the id of the art listed just after the given one in the
    /// backoffice list (newest first), within the same search
    ///
    /// # Errors
    ///
    /// On DB query error
    pub async fn find_next_id(
        db: &DatabaseConnection,
        id: i32,
        search: Option<&str>,
    ) -> ModelResult<Option<i32>> {
        Ok(backoffice_list_query(search_term(search))
            .filter(arts::Column::Id.lt(id))
            .order_by_desc(arts::Column::Id)
            .select_only()
            .column(arts::Column::Id)
            .into_partial_model::<ArtId>()
            .one(db)
            .await?
            .map(|art| art.id))
    }
}

pub struct ArtParams {
    pub image: String,
    pub prompt: String,
    pub title: String,
    pub model: Option<String>,
}

pub struct ArtUpdateParams {
    pub title: String,
    pub prompt: String,
    pub model: Option<String>,
}

#[derive(Serialize, Deserialize, Debug)]
pub struct BackofficeArtList {
    pub items: Vec<BackofficeArt>,
    pub page: u64,
    pub total_pages: u64,
    pub total_items: u64,
    pub query: Option<String>,
    pub has_previous: bool,
    pub has_next: bool,
    pub previous_page: Option<u64>,
    pub next_page: Option<u64>,
}

/// `BackofficeArt` is an art without its image: the backoffice lists and
/// edits arts, and loads each image through its own URL.
#[derive(DerivePartialModel, Serialize, Deserialize, Debug, Clone)]
#[sea_orm(entity = "Entity")]
pub struct BackofficeArt {
    pub id: i32,
    pub uuid: Uuid,
    pub title: String,
    pub prompt: String,
    pub model: Option<String>,
    pub created_at: DateTimeWithTimeZone,
    pub updated_at: DateTimeWithTimeZone,
}

#[derive(Serialize, Deserialize, Debug)]
pub struct BackofficeStats {
    pub total_arts: u64,
    pub total_mixes: u64,
    pub arts_last_7_days: u64,
    pub arts_last_30_days: u64,
    pub updated_last_30_days: u64,
    pub newest_art_at: Option<DateTimeWithTimeZone>,
    pub oldest_art_at: Option<DateTimeWithTimeZone>,
    pub newest_update_at: Option<DateTimeWithTimeZone>,
    pub models: Vec<BackofficeModelStat>,
}

#[derive(FromQueryResult, Serialize, Deserialize, Debug)]
pub struct BackofficeModelStat {
    pub model: Option<String>,
    pub count: i64,
}

#[derive(DerivePartialModel)]
#[sea_orm(entity = "Entity")]
struct ArtId {
    pub id: i32,
}

#[derive(DerivePartialModel)]
#[sea_orm(entity = "Entity")]
struct ArtImage {
    pub image: String,
}

#[derive(DerivePartialModel)]
#[sea_orm(entity = "Entity")]
struct ArtCreatedAt {
    pub created_at: DateTimeWithTimeZone,
}

#[derive(DerivePartialModel)]
#[sea_orm(entity = "Entity")]
struct ArtUpdatedAt {
    pub updated_at: DateTimeWithTimeZone,
}

#[derive(DerivePartialModel, Serialize, Deserialize, Debug)]
#[sea_orm(entity = "Entity")]
pub struct ArtTitleId {
    pub id: i32,
    pub title: String,
    pub updated_at: DateTimeWithTimeZone,
}

impl From<arts::Model> for ArtTitleId {
    fn from(value: arts::Model) -> Self {
        Self {
            id: value.id,
            title: value.title,
            updated_at: value.updated_at,
        }
    }
}

fn search_term(search: Option<&str>) -> Option<&str> {
    search.map(str::trim).filter(|term| !term.is_empty())
}

/// The backoffice lists arts newest first. It orders them by id, which grows
/// with the creation time, so that the list and the previous / next links
/// of a detail page use one order.
fn backoffice_list_query(search: Option<&str>) -> Select<Entity> {
    let query = arts::Entity::find();
    match search {
        Some(term) => query.filter(backoffice_search_condition(term)),
        None => query,
    }
}

fn backoffice_search_condition(term: &str) -> Condition {
    let mut condition = Condition::any()
        .add(arts::Column::Title.contains(term))
        .add(arts::Column::Prompt.contains(term))
        .add(arts::Column::Model.contains(term));

    if let Ok(id) = term.parse::<i32>() {
        condition = condition.add(arts::Column::Id.eq(id));
    }

    condition
}
