use sqlx::postgres::PgPoolOptions;
use taskflow::{build_app, config::Config, state::AppState};
use tokio::net::TcpListener;
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let config = Config::from_env();
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .init();

    let db = PgPoolOptions::new()
        .max_connections(10)
        .connect(&config.database_url)
        .await?;
    sqlx::migrate!().run(&db).await?;

    let listener = TcpListener::bind((config.server_host.as_str(), config.server_port)).await?;
    tracing::info!(address = %listener.local_addr()?, "TaskFlow listening");
    axum::serve(listener, build_app(AppState::new(db, config)))
        .with_graceful_shutdown(async {
            if let Err(error) = tokio::signal::ctrl_c().await {
                tracing::error!(%error, "Could not listen for shutdown signal");
            }
        })
        .await?;
    Ok(())
}
