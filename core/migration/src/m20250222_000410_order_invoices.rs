use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        let db = manager.get_connection();
        db.execute_unprepared(
            "ALTER TABLE store_settings
                 ADD COLUMN IF NOT EXISTS require_customer_document boolean NOT NULL DEFAULT false",
        )
        .await?;
        // One invoice per order: a reissue replaces it, and the audit log keeps the old one.
        db.execute_unprepared(
            "CREATE TABLE IF NOT EXISTS order_invoices (
                 order_id uuid PRIMARY KEY REFERENCES orders (id) ON DELETE CASCADE,
                 status varchar(16) NOT NULL
                     CHECK (status IN ('pending', 'authorized', 'rejected', 'canceled')),
                 number varchar(9),
                 series varchar(3),
                 access_key varchar(44),
                 danfe_url text,
                 xml_url text,
                 created_at timestamptz NOT NULL DEFAULT now(),
                 updated_at timestamptz NOT NULL DEFAULT now()
             )",
        )
        .await?;
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        let db = manager.get_connection();
        db.execute_unprepared("DROP TABLE IF EXISTS order_invoices")
            .await?;
        db.execute_unprepared(
            "ALTER TABLE store_settings DROP COLUMN IF EXISTS require_customer_document",
        )
        .await?;
        Ok(())
    }
}
