mod auth;
mod db;
mod routes;
use auth::App;
use axum::{
    Json, Router,
    http::{
        Method,
        header::{AUTHORIZATION, CONTENT_TYPE},
    },
    middleware,
    routing::{get, post},
};
use routes::{offers, rides};
use std::{
    collections::HashMap,
    env,
    net::SocketAddr,
    sync::{Arc, Mutex},
};
use tower_http::{cors::CorsLayer, services::ServeDir};
#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let addr: SocketAddr = env::var("BIND_ADDR")
        .unwrap_or_else(|_| "127.0.0.1:8787".into())
        .parse()?;
    let demo = env::var("AUTH_MODE").as_deref() == Ok("demo");
    }
    let provider = if demo {
        None
    } else {
        Some(auth::Provider::from_env()?)
    };
    let db = sqlx::postgres::PgPoolOptions::new()
        .max_connections(12)
        .connect(&env::var("DATABASE_URL")?)
        .await?;
    sqlx::migrate!().run(&db).await?;
    let state = App {
        db,
        provider,
        limits: Arc::new(Mutex::new(HashMap::new())),
    };
    let private = Router::new()
        .route("/rides", post(rides::create))
        .route("/rides/near", get(rides::near))
        .route("/rides/active", get(rides::active))
        .route("/rides/{id}", get(rides::detail))
        .route("/rides/{id}/offers", post(offers::make))
        .route("/offers/{id}/counter", post(offers::counter))
        .route("/offers/{id}/accept", post(offers::accept))
        .route("/rides/{id}/close", post(rides::close))
        .route("/rides/{id}/withdraw", post(offers::withdraw))
        .route("/session/logout", post(auth::logout))
        .route_layer(middleware::from_fn_with_state(state.clone(), auth::guard));
    let mut app = Router::new()
        .merge(private)
        .route("/auth/start", post(auth::start))
        .route("/auth/verify", post(auth::verify))
        .route(
            "/health",
            get(|| async { Json(serde_json::json!({"status":"ok"})) }),
        )
        .with_state(state);
    if let Ok(dir) = env::var("WEB_DIR") {
        app = app.fallback_service(ServeDir::new(dir));
    }
    if let Ok(origin) = env::var("CORS_ORIGIN") {
        app = app.layer(
            CorsLayer::new()
                .allow_origin(origin.parse::<axum::http::HeaderValue>()?)
                .allow_methods([Method::GET, Method::POST])
                .allow_headers([CONTENT_TYPE, AUTHORIZATION]),
        );
    }
    let listener = tokio::net::TcpListener::bind(addr).await?;
    println!("Darb ready at http://{addr} (demo={demo})");
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .await?;
    Ok(())
}
