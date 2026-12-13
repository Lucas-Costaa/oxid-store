use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        let db = manager.get_connection();
        // Append only: the latest row of a customer is their current choice. A row without a
        // customer is a guest checkout, linked to the account once the e-mail is proven.
        db.execute_unprepared(
            "CREATE TABLE IF NOT EXISTS marketing_opt_ins (
                 id uuid PRIMARY KEY,
                 customer_id uuid REFERENCES users (id) ON DELETE CASCADE,
                 order_id uuid REFERENCES orders (id) ON DELETE CASCADE,
                 email varchar(255) NOT NULL,
                 opted_in boolean NOT NULL,
                 origin varchar(16) NOT NULL CHECK (origin IN ('signup', 'checkout', 'account')),
                 created_at timestamptz NOT NULL DEFAULT clock_timestamp()
             )",
        )
        .await?;
        db.execute_unprepared(
            "CREATE INDEX IF NOT EXISTS idx_marketing_opt_ins_customer
                 ON marketing_opt_ins (customer_id, created_at DESC)",
        )
        .await?;
        db.execute_unprepared(
            "CREATE INDEX IF NOT EXISTS idx_marketing_opt_ins_order ON marketing_opt_ins (order_id)",
        )
        .await?;
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared("DROP TABLE IF EXISTS marketing_opt_ins")
            .await?;
        Ok(())
    }
}
