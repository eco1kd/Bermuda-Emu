mod db;
mod http_auth;
mod tcp_lobby;

use std::net::SocketAddr;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "info".into()),
        )
        .init();

    let db = db::init("bermuda.db")?;
    tracing::info!("database ready");

    let http = tokio::spawn(async move {
        let app = http_auth::router(db);
        let addr: SocketAddr = "0.0.0.0:8080".parse().unwrap();
        tracing::info!("HTTP listening on {}", addr);
        let listener = tokio::net::TcpListener::bind(addr).await.unwrap();
        axum::serve(listener, app).await.unwrap();
    });

    let tcp = tokio::spawn(async move {
        tcp_lobby::run("0.0.0.0:9000").await.unwrap();
    });

    tokio::try_join!(http, tcp)?;
    Ok(())
}