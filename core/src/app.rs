use std::path::Path;

use async_trait::async_trait;
use loco_rs::{
    app::{AppContext, Hooks, Initializer},
    bgworker::Queue,
    boot::{create_app, BootResult, StartMode},
    config::Config,
    controller::AppRoutes,
    environment::Environment,
    task::Tasks,
    Result,
};
use migration::Migrator;

use crate::{controllers, routes, services, tasks, workers};

pub struct App;

#[async_trait]
impl Hooks for App {
    fn app_name() -> &'static str {
        env!("CARGO_CRATE_NAME")
    }

    fn app_version() -> String {
        format!(
            "{} ({})",
            env!("CARGO_PKG_VERSION"),
            option_env!("BUILD_SHA").unwrap_or("dev")
        )
    }

    async fn boot(
        mode: StartMode,
        environment: &Environment,
        config: Config,
    ) -> Result<BootResult> {
        create_app::<Self, Migrator>(mode, environment, config).await
    }

    async fn before_run(ctx: &AppContext) -> Result<()> {
        services::storage::prepare(ctx)
            .map_err(|e| loco_rs::Error::string(&format!("failed to prepare the storage folder: {e}")))
    }

    async fn initializers(_ctx: &AppContext) -> Result<Vec<Box<dyn Initializer>>> {
        Ok(vec![
            Box::new(workers::release_expired_orders::ReservationReaperInitializer),
            Box::new(workers::webhook_dispatcher::WebhookDispatcherInitializer),
            Box::new(controllers::admin::spa::AdminTrailingSlashInitializer),
            Box::new(controllers::storefront::webhooks::OauthCallbackInitializer),
        ])
    }

    fn routes(_ctx: &AppContext) -> AppRoutes {
        routes::all()
    }

    async fn connect_workers(_ctx: &AppContext, _queue: &Queue) -> Result<()> {
        Ok(())
    }

    fn register_tasks(tasks: &mut Tasks) {
        tasks.register(tasks::create_admin::CreateAdmin);
        tasks.register(tasks::admin_login_code::AdminLoginCode);
        tasks.register(tasks::release_expired_orders::ReleaseExpiredOrders);
    }

    async fn truncate(_ctx: &AppContext) -> Result<()> {
        Ok(())
    }

    async fn seed(_ctx: &AppContext, _base: &Path) -> Result<()> {
        Ok(())
    }
}
