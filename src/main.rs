use axum::{routing::get, Json, Router, extract::State, http::StatusCode};
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::{PgPool, Row};
use std::net::SocketAddr;
use tower_http::cors::{Any, CorsLayer};

#[derive(Clone)]
struct AppState { db: PgPool }

#[derive(Deserialize)]
struct CreateRide {
    passenger_id: Option<String>,
    pickup_text: String,
    dropoff_text: String,
    proposed_price: f64,
    distance_km: Option<f64>,
    duration_min: Option<i32>,
}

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
        .route("/api/rides", get(get_rides).post(create_ride))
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
async fn create_ride(
    State(state): State<AppState>,
    Json(p): Json<CreateRide>,
) -> Result<(StatusCode, Json<Value>), (StatusCode, Json<Value>)> {
    let pid: Option<uuid::Uuid> = p.passenger_id
        .and_then(|s| uuid::Uuid::parse_str(&s).ok());

    let price = rust_decimal::Decimal::from_f64_retain(p.proposed_price)
        .unwrap_or(rust_decimal::Decimal::ZERO);
    let dist = p.distance_km.and_then(|v| rust_decimal::Decimal::from_f64_retain(v));

    let row = sqlx::query(
        r#"INSERT INTO rides (passenger_id, pickup_text, dropoff_text, proposed_price, distance_km, duration_min, status)
           VALUES ($1, $2, $3, $4, $5, $6, 'requested')
           RETURNING id, pickup_text, dropoff_text, proposed_price, status"#)
        .bind(pid)
        .bind(p.pickup_text)
        .bind(p.dropoff_text)
        .bind(price)
        .bind(dist)
        .bind(p.duration_min)
        .fetch_one(&state.db).await;

    match row {
        Ok(r) => {
            let id: uuid::Uuid = r.get("id");
            let pickup: String = r.get("pickup_text");
            let dropoff: String = r.get("dropoff_text");
            let proposed: rust_decimal::Decimal = r.get("proposed_price");
            let status: String = r.get("status");
            Ok((StatusCode::CREATED, Json(json!({
                "id": id.to_string(),
                "pickup_text": pickup,
                "dropoff_text": dropoff,
                "proposed_price": proposed.to_string(),
                "status": status
            }))))
        },
        Err(e) => Err((StatusCode::INTERNAL_SERVER_ERROR, Json(json!({"error": e.to_string()}))))
    }
}
async fn get_rides(State(state): State<AppState>) -> Json<Value> {
    let rows = sqlx::query(
        "SELECT id, pickup_text, dropoff_text, proposed_price, final_price, status, distance_km, duration_min FROM rides ORDER BY created_at DESC"
    ).fetch_all(&state.db).await.unwrap_or_default();

    let rides: Vec<Value> = rows.iter().map(|r| {
        let id: uuid::Uuid = r.get("id");
        let pickup: String = r.get("pickup_text");
        let dropoff: String = r.get("dropoff_text");
        let proposed: rust_decimal::Decimal = r.get("proposed_price");
        let final_price: Option<rust_decimal::Decimal> = r.try_get("final_price").ok().flatten();
        let status: String = r.get("status");
        let distance: Option<rust_decimal::Decimal> = r.try_get("distance_km").ok().flatten();
        let duration: Option<i32> = r.try_get("duration_min").ok().flatten();
        json!({
            "id": id.to_string(),
            "pickup_text": pickup,
            "dropoff_text": dropoff,
            "proposed_price": proposed.to_string(),
            "final_price": final_price.map(|v| v.to_string()),
            "status": status,
            "distance_km": distance.map(|v| v.to_string()),
            "duration_min": duration,
        })
    }).collect();

    Json(json!(rides))
}
