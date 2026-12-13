use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        let db = manager.get_connection();
        // Hosts the owner accepted when turning the plugin on. Plugins already on keep what their
        // installed manifest asks for, so nothing stops working on upgrade.
        db.execute_unprepared(
            "ALTER TABLE plugins ADD COLUMN IF NOT EXISTS approved_hosts JSONB;
             UPDATE plugins SET approved_hosts = COALESCE(manifest::jsonb -> 'permissions', '[]'::jsonb)
             WHERE is_active AND approved_hosts IS NULL;
             CREATE TABLE IF NOT EXISTS plugin_outbound_log (
                 id BIGSERIAL PRIMARY KEY,
                 plugin_slug TEXT NOT NULL,
                 function TEXT NOT NULL,
                 method TEXT NOT NULL,
                 host TEXT NOT NULL,
                 port INTEGER,
                 request_bytes BIGINT NOT NULL DEFAULT 0,
                 response_bytes BIGINT NOT NULL DEFAULT 0,
                 status INTEGER,
                 outcome TEXT NOT NULL,
                 created_at TIMESTAMPTZ NOT NULL DEFAULT now()
             );
             CREATE INDEX IF NOT EXISTS idx_plugin_outbound_log_plugin
                 ON plugin_outbound_log (plugin_slug, created_at DESC);
             CREATE INDEX IF NOT EXISTS idx_plugin_outbound_log_created
                 ON plugin_outbound_log (created_at);",
        )
        .await?;
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared(
                "DROP TABLE IF EXISTS plugin_outbound_log;
                 ALTER TABLE plugins DROP COLUMN IF EXISTS approved_hosts;",
            )
            .await?;
        Ok(())
    }
}
