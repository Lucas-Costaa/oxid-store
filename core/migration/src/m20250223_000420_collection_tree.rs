use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        let db = manager.get_connection();
        db.execute_unprepared(
            "ALTER TABLE collections
                 ADD COLUMN IF NOT EXISTS parent_id uuid REFERENCES collections (id) ON DELETE SET NULL,
                 ADD COLUMN IF NOT EXISTS image_url text",
        )
        .await?;
        db.execute_unprepared(
            "CREATE INDEX IF NOT EXISTS idx_collections_parent ON collections (parent_id)",
        )
        .await?;
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared(
                "ALTER TABLE collections DROP COLUMN IF EXISTS parent_id, DROP COLUMN IF EXISTS image_url",
            )
            .await?;
        Ok(())
    }
}
