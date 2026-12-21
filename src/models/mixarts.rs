pub use super::_entities::mixarts::{self, ActiveModel, Entity, Model};
use loco_rs::model::ModelResult;
use sea_orm::{ActiveValue, QuerySelect, entity::prelude::*};
pub type Mixarts = Entity;

#[async_trait::async_trait]
impl ActiveModelBehavior for ActiveModel {
    // extend activemodel below (keep comment for generators)

    async fn before_save<C>(self, _db: &C, insert: bool) -> std::result::Result<Self, DbErr>
    where
        C: ConnectionTrait,
    {
        if !insert && self.updated_at.is_unchanged() {
            let mut this = self;
            this.updated_at = sea_orm::ActiveValue::Set(chrono::Utc::now().into());
            Ok(this)
        } else {
            Ok(self)
        }
    }
}

impl super::_entities::mixarts::Model {
    /// Asynchronously creates the mix-art association. Pass a transaction so
    /// a failure does not leave some links behind.
    ///
    /// # Errors
    ///
    /// When could not save the art into the DB
    pub async fn create<C: ConnectionTrait>(db: &C, params: &MixArtParams) -> ModelResult<()> {
        for &art_id in &params.art_ids {
            mixarts::ActiveModel {
                art_id: ActiveValue::set(art_id),
                mix_id: ActiveValue::set(params.mix_id),
                ..Default::default()
            }
            .insert(db)
            .await?;
        }

        Ok(())
    }

    /// Asynchronously finds all art ids related with a mix
    ///
    /// # Errors
    ///
    /// When could not save the art into the DB
    pub async fn find_art_ids(db: &DatabaseConnection, mix_id: i32) -> ModelResult<Vec<i32>> {
        let ids = mixarts::Entity::find()
            .filter(mixarts::Column::MixId.eq(mix_id))
            .select_only()
            .column(mixarts::Column::ArtId)
            .into_partial_model::<ArtId>()
            .all(db)
            .await?
            .iter()
            .map(|a| a.art_id)
            .collect();

        Ok(ids)
    }
}

pub struct MixArtParams {
    pub mix_id: i32,
    pub art_ids: Vec<i32>,
}

#[derive(DerivePartialModel)]
#[sea_orm(entity = "Entity")]
struct ArtId {
    pub art_id: i32,
}
