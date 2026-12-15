use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared(
                "ALTER TABLE products ADD COLUMN IF NOT EXISTS affiliate_url text",
            )
            .await?;
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        // Take affiliate listings off the storefront before removing their links.
        manager
            .get_connection()
            .execute_unprepared(
                "UPDATE products SET product_type = 'physical', status = 'draft'
                    WHERE product_type = 'affiliate';
                 ALTER TABLE products DROP COLUMN IF EXISTS affiliate_url",
            )
            .await?;
        Ok(())
    }
}
