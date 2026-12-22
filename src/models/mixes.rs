pub use super::_entities::mixes::{self, ActiveModel, Entity, Model};
use base64::Engine;
use base64::engine::general_purpose;
use loco_rs::Error;
use loco_rs::model::{self, ModelError, ModelResult};
use sea_orm::{
    ActiveValue, EntityTrait, PaginatorTrait, QueryOrder, QuerySelect, entity::prelude::*,
};
pub type Mixes = Entity;

pub const BACKOFFICE_PAGE_SIZE: u64 = 24;

#[async_trait::async_trait]
impl ActiveModelBehavior for ActiveModel {
    // extend activemodel below (keep comment for generators)

    async fn before_save<C>(self, _db: &C, insert: bool) -> std::result::Result<Self, DbErr>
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

impl super::_entities::mixes::Model {
    /// Asynchronously creates a mix. Pass a transaction to save it together
    /// with its source links.
    ///
    /// # Errors
    ///
    /// When could not save the art into the DB
    pub async fn create<C: ConnectionTrait>(db: &C, params: &MixParams) -> ModelResult<Self> {
        let mix = mixes::ActiveModel {
            image: ActiveValue::set(params.image.clone()),
            prompt: ActiveValue::set(params.prompt.clone()),
            title: ActiveValue::set(params.title.clone()),
            model: ActiveValue::set(params.model.clone()),
            ..Default::default()
        }
        .insert(db)
        .await?;

        Ok(mix)
    }

    /// finds an art an returns just its base64 encoded image
    /// # Errors
    ///
    /// When db fails or when the item is missing
    pub async fn find_img_slice_by_id(db: &DatabaseConnection, id: u32) -> ModelResult<Vec<u8>> {
        let image = match mixes::Entity::find()
            .filter(model::query::condition().eq(mixes::Column::Id, id).build())
            .limit(1)
            .select_only()
            .column(mixes::Column::Image)
            .into_partial_model::<MixImage>()
            .one(db)
            .await
        {
            Ok(Some(MixImage { image })) => Ok(image),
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

    /// finds a paginated page of mixes for the backoffice list
    ///
    /// # Errors
    ///
    /// When could not find mixes or DB query error
    pub async fn find_backoffice_page(
        db: &DatabaseConnection,
        page: u64,
    ) -> Result<BackofficeMixList, Error> {
        let page = page.max(1);
        let paginator = mixes::Entity::find()
            .order_by_desc(mixes::Column::Id)
            .into_partial_model::<BackofficeMix>()
            .paginate(db, BACKOFFICE_PAGE_SIZE);
        let total_items = paginator.num_items().await?;
        let total_pages = paginator.num_pages().await?;
        let current_page = match total_pages {
            0 => 1,
            _ => page.min(total_pages),
        };
        let items = paginator.fetch_page(current_page.saturating_sub(1)).await?;

        Ok(BackofficeMixList {
            items,
            page: current_page,
            total_pages,
            total_items,
            previous_page: (current_page > 1).then_some(current_page - 1),
            next_page: (total_pages > 0 && current_page < total_pages).then_some(current_page + 1),
        })
    }

    /// finds the latest n mixes for the backoffice, without their images
    ///
    /// # Errors
    ///
    /// On DB query error
    pub async fn find_backoffice_latest(
        db: &DatabaseConnection,
        n: u64,
    ) -> ModelResult<Vec<BackofficeMix>> {
        Ok(mixes::Entity::find()
            .order_by_desc(mixes::Column::Id)
            .limit(n)
            .into_partial_model::<BackofficeMix>()
            .all(db)
            .await?)
    }

    /// finds one mix for the backoffice, without its image
    ///
    /// # Errors
    ///
    /// On DB query error
    pub async fn find_backoffice_mix(
        db: &DatabaseConnection,
        id: i32,
    ) -> ModelResult<Option<BackofficeMix>> {
        Ok(mixes::Entity::find_by_id(id)
            .into_partial_model::<BackofficeMix>()
            .one(db)
            .await?)
    }

    /// deletes a mix by its id
    ///
    /// # Errors
    ///
    /// When could not find the mix or DB delete error
    pub async fn delete_by_id(db: &DatabaseConnection, id: i32) -> ModelResult<()> {
        let mix = mixes::Entity::find_by_id(id)
            .one(db)
            .await?
            .ok_or_else(|| ModelError::EntityNotFound)?;

        mix.delete(db).await?;
        Ok(())
    }
}

pub struct MixParams {
    pub image: String,
    pub prompt: String,
    pub title: String,
    pub model: String,
}

/// `BackofficeMix` is a mix without its image.
#[derive(DerivePartialModel, serde::Serialize, serde::Deserialize, Debug, Clone)]
#[sea_orm(entity = "Entity")]
pub struct BackofficeMix {
    pub id: i32,
    pub uuid: Uuid,
    pub title: String,
    pub prompt: String,
    pub model: String,
    pub created_at: DateTimeWithTimeZone,
    pub updated_at: DateTimeWithTimeZone,
}

#[derive(serde::Serialize, serde::Deserialize, Debug)]
pub struct BackofficeMixList {
    pub items: Vec<BackofficeMix>,
    pub page: u64,
    pub total_pages: u64,
    pub total_items: u64,
    pub previous_page: Option<u64>,
    pub next_page: Option<u64>,
}

#[derive(DerivePartialModel)]
#[sea_orm(entity = "Entity")]
struct MixImage {
    pub image: String,
}
