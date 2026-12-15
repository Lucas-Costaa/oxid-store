use sea_orm::entity::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel, Serialize, Deserialize)]
#[sea_orm(table_name = "products")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub id: Uuid,
    pub title: String,
    #[sea_orm(unique)]
    pub slug: String,
    pub description: Option<String>,
    pub brand: Option<String>,
    pub manufacturer_id: Option<Uuid>,
    pub ncm: Option<String>,
    pub origin_code: Option<String>,
    pub external_id: Option<String>,
    pub seo_title: Option<String>,
    pub seo_description: Option<String>,
    pub status: String,
    /// `physical` (default) or `digital`. A digital product ships no goods and has no stock.
    pub product_type: String,
    pub affiliate_url: Option<String>,
    /// A digital product that is only sold through its plans, never as a single purchase.
    pub subscription_only: bool,
    /// No public price: the customer asks for it (price request link). Cannot be bought online.
    pub price_on_request: bool,
    /// `none` (default), `generated`, or `list`. Only digital products may enable license keys.
    pub license_mode: String,
    #[sea_orm(column_type = "JsonBinary")]
    pub metadata: Json,
    pub created_at: DateTimeWithTimeZone,
    pub updated_at: DateTimeWithTimeZone,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {
    #[sea_orm(
        belongs_to = "super::manufacturers::Entity",
        from = "Column::ManufacturerId",
        to = "super::manufacturers::Column::Id",
        on_update = "Cascade",
        on_delete = "Restrict"
    )]
    Manufacturer,
    #[sea_orm(has_many = "super::product_variants::Entity")]
    Variants,
    #[sea_orm(has_many = "super::product_images::Entity")]
    Images,
}

impl Related<super::manufacturers::Entity> for Entity {
    fn to() -> RelationDef {
        Relation::Manufacturer.def()
    }
}

impl Related<super::product_variants::Entity> for Entity {
    fn to() -> RelationDef {
        Relation::Variants.def()
    }
}

impl Related<super::product_images::Entity> for Entity {
    fn to() -> RelationDef {
        Relation::Images.def()
    }
}

impl ActiveModelBehavior for ActiveModel {}
