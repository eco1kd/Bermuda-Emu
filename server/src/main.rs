mod bots;
mod db;
mod game_server;
mod http_auth;
mod items;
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
    let matches = bots::new_registry();
    tracing::info!("database ready");
    tracing::info!("item catalog: {} items", items::all_item_ids().len());

    let http_db = db.clone();
    let http = tokio::spawn(async move {
        let app = http_auth::router(http_db);
        let addr: SocketAddr = "0.0.0.0:8080".parse().unwrap();
        tracing::info!("HTTP listening on {}", addr);
        let listener = tokio::net::TcpListener::bind(addr).await.unwrap();
        axum::serve(listener, app).await.unwrap();
    });

    let tcp_db = db.clone();
    let tcp_matches = matches.clone();
    let tcp = tokio::spawn(async move {
        tcp_lobby::run("0.0.0.0:9000", tcp_db, tcp_matches)
            .await
            .unwrap();
    });

    let game_matches = matches.clone();
    let game = tokio::spawn(async move {
        game_server::run("0.0.0.0:9100", game_matches)
            .await
            .unwrap();
    });

    tokio::try_join!(http, tcp, game)?;
    Ok(())
}