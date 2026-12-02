use axum::{routing::get, Json, Router, extract::State};
use serde_json::{json, Value};
use sqlx::PgPool;
use std::net::SocketAddr;
use tower_http::cors::{Any, CorsLayer};

#[derive(Clone)]
struct AppState { db: PgPool }

#[tokio::main]
async fn main() {
    let db_url = std::env::var("DATABASE_URL").expect("DATABASE_URL must be set");
    let db = PgPool::connect(&db_url).await.expect("Failed to connect to Neon");

    let cors = CorsLayer::new().allow_origin(Any).allow_methods(Any).allow_headers(Any);
    let state = AppState { db };

    let app = Router::new()
        .route("/", get(root))
        .route("/health", get(health))
        .route("/api/drivers", get(get_drivers))
        .route("/api/vehicles", get(get_vehicles))
        .route("/api/rides", get(get_rides))
        .with_state(state)
        .layer(cors);

    let port = std::env::var("PORT").unwrap_or("8080".to_string()).parse::<u16>().unwrap();
    let addr = SocketAddr::from(([0, 0, 0, 0], port));
    println!("CORSSA API on {}", addr);
    let listener = tokio::net::TcpListener::bind(&addr).await.unwrap();
    axum::serve(listener, app).await.unwrap();
}

async fn root() -> Json<Value> {
    Json(json!({"app":"CORSSA","status":"ok","version":"1.0.0"}))
}
async fn health(State(s): State<AppState>) -> Json<Value> {
    let count: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM users").fetch_one(&s.db).await.unwrap_or((0,));
    Json(json!({"status":"ok","db":"connected","users": count.0}))
}
async fn get_drivers(State(s): State<AppState>) -> Json<Value> {
    let rows = sqlx::query_as::<_, (String, String, String, f64, i32)>(
        "SELECT name, phone, role, rating, total_rides FROM users WHERE role='driver'"
    ).fetch_all(&s.db).await.unwrap_or_default();
    let drivers: Vec<Value> = rows.iter().map(|(name, phone, role, rating, rides)| {
        json!({"name":name,"phone":phone,"role":role,"rating":rating,"total_rides":rides})
    }).collect();
    Json(json!(drivers))
}
async fn get_vehicles(State(s): State<AppState>) -> Json<Value> {
    let rows = sqlx::query_as::<_, (String, String, String, String, bool)>(
        "SELECT brand, model, color, plate, is_active FROM vehicles"
    ).fetch_all(&s.db).await.unwrap_or_default();
    let v: Vec<Value> = rows.iter().map(|(b,m,c,p,a)| json!({"brand":b,"model":m,"color":c,"plate":p,"is_active":a})).collect();
    Json(json!(v))
}
async fn get_rides(State(s): State<AppState>) -> Json<Value> {
    let rows = sqlx::query_as::<_, (String, String, String)>(
        "SELECT pickup_text, dropoff_text, status FROM rides ORDER BY created_at DESC LIMIT 20"
    ).fetch_all(&s.db).await.unwrap_or_default();
    let r: Vec<Value> = rows.iter().map(|(p,d,st)| json!({"pickup":p,"dropoff":d,"status":st})).collect();
    Json(json!(r))
}
