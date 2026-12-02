use axum::{extract::{Path, Query, State}, http::{HeaderMap, StatusCode}, routing::{get, post}, Json, Router};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::{PgPool, Row};
use std::{collections::HashMap, sync::Arc};
use tower_http::cors::{Any, CorsLayer};
use uuid::Uuid;

#[derive(Clone)]
struct AppState { db: PgPool }

#[tokio::main]
async fn main() {
    let db_url = std::env::var("DATABASE_URL").expect("DATABASE_URL missing");
    let db = PgPool::connect(&db_url).await.expect("DB connect failed");

    // Tables
    sqlx::query(
        r#"CREATE TABLE IF NOT EXISTS users (
            id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
            phone TEXT UNIQUE NOT NULL,
            role TEXT NOT NULL,
            created_at TIMESTAMPTZ DEFAULT NOW()
        );
        CREATE TABLE IF NOT EXISTS codes (
            phone TEXT PRIMARY KEY,
            code TEXT NOT NULL,
            created_at TIMESTAMPTZ DEFAULT NOW()
        );
        CREATE TABLE IF NOT EXISTS rides (
            id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
            passenger_phone TEXT,
            driver_phone TEXT,
            from_name TEXT, from_lat DOUBLE PRECISION, from_lng DOUBLE PRECISION,
            to_name TEXT, to_lat DOUBLE PRECISION, to_lng DOUBLE PRECISION,
            price_wanted INTEGER,
            status TEXT DEFAULT 'open',
            created_at TIMESTAMPTZ DEFAULT NOW()
        );
        CREATE TABLE IF NOT EXISTS offers (
            id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
            ride_id UUID REFERENCES rides(id),
            driver_phone TEXT,
            price INTEGER,
            lat DOUBLE PRECISION, lng DOUBLE PRECISION,
            status TEXT DEFAULT 'pending',
            created_at TIMESTAMPTZ DEFAULT NOW()
        );"#
    ).execute(&db).await.unwrap();

    let state = Arc::new(AppState { db });
    let app = Router::new()
        .route("/health", get(|| async { "ok" }))
        .route("/auth/start", post(auth_start))
        .route("/auth/verify", post(auth_verify))
        .route("/session/logout", post(|_: HeaderMap| async { Json(json!({"ok": true})) }))
        .route("/rides", post(create_ride).get(list_rides))
        .route("/rides/active", get(active_ride))
        .route("/rides/near", get(near_rides))
        .route("/rides/:id", get(get_ride))
        .route("/rides/:id/offers", post(create_offer))
        .route("/rides/:id/withdraw", post(withdraw))
        .route("/rides/:id/close", post(close_ride))
        .route("/api/rides", post(create_ride_compat).get(list_rides))
        .layer(CorsLayer::new().allow_origin(Any).allow_methods(Any).allow_headers(Any))
        .with_state(state);

    let port = std::env::var("PORT").unwrap_or("8080".into());
    let listener = tokio::net::TcpListener::bind(format!("0.0.0.0:{port}")).await.unwrap();
    println!("CORSSA listening on {port}");
    axum::serve(listener, app).await.unwrap();
}

// --- Helpers ---
fn phone_from(headers: &HeaderMap) -> Option<String> {
    headers.get("authorization")?.to_str().ok()?.strip_prefix("Bearer ")?.to_string().into()
}

#[derive(Deserialize)] struct StartReq { phone: String }
async fn auth_start(State(s): State<Arc<AppState>>, Json(b): Json<StartReq>) -> Json<Value> {
    // Demo code fixe: 246810 - f production sift SMS
    let _ = sqlx::query("INSERT INTO codes(phone, code) VALUES($1,'246810') ON CONFLICT(phone) DO UPDATE SET code='246810', created_at=NOW()")
        .bind(&b.phone).execute(&s.db).await;
    Json(json!({"ok": true, "demo": true}))
}

#[derive(Deserialize)] struct VerifyReq { phone: String, role: String, code: String }
async fn auth_verify(State(s): State<Arc<AppState>>, Json(b): Json<VerifyReq>) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    let row = sqlx::query("SELECT code FROM codes WHERE phone=$1").bind(&b.phone).fetch_optional(&s.db).await.unwrap();
    let ok = row.map(|r| r.get::<String, _>("code") == b.code).unwrap_or(false);
    if !ok {
        return Err((StatusCode::BAD_REQUEST, Json(json!({"error": "Incorrect or expired code"}))));
    }
    // Check role conflict
    let existing = sqlx::query("SELECT role FROM users WHERE phone=$1").bind(&b.phone).fetch_optional(&s.db).await.unwrap();
    if let Some(r) = existing {
        if r.get::<String, _>("role") != b.role {
            return Err((StatusCode::BAD_REQUEST, Json(json!({"error": "This number is registered under the other role."}))));
        }
    } else {
        let _ = sqlx::query("INSERT INTO users(phone, role) VALUES($1,$2)").bind(&b.phone).bind(&b.role).execute(&s.db).await;
    }
    // Token = phone (simple, demo)
    Ok(Json(json!({"token": b.phone, "role": b.role})))
}

#[derive(Deserialize)] struct CreateRide { from_name: String, from_lat: f64, from_lng: f64, to_name: String, to_lat: f64, to_lng: f64, price_wanted: i32 }
async fn create_ride(State(s): State<Arc<AppState>>, h: HeaderMap, Json(b): Json<CreateRide>) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    let phone = phone_from(&h).unwrap_or_default();
    // Check active
    let active = sqlx::query("SELECT id FROM rides WHERE passenger_phone=$1 AND status IN ('open','matched')").bind(&phone).fetch_optional(&s.db).await.unwrap();
    if active.is_some() {
        return Err((StatusCode::BAD_REQUEST, Json(json!({"error": "There is already an active ride or offer."}))));
    }
    let id = Uuid::new_v4();
    sqlx::query("INSERT INTO rides(id, passenger_phone, from_name, from_lat, from_lng, to_name, to_lat, to_lng, price_wanted, status) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,'open')")
        .bind(id).bind(&phone).bind(&b.from_name).bind(b.from_lat).bind(b.from_lng).bind(&b.to_name).bind(b.to_lat).bind(b.to_lng).bind(b.price_wanted)
        .execute(&s.db).await.unwrap();
    Ok(Json(json!({"id": id})))
}

// Compat l Web l-9dim
#[derive(Deserialize)] struct CompatRide { pickup_text: Option<String>, dropoff_text: Option<String>, proposed_price: Option<f64>, distance_km: Option<f64>, duration_min: Option<i32> }
async fn create_ride_compat(State(s): State<Arc<AppState>>, Json(b): Json<CompatRide>) -> Json<Value> {
    let id = Uuid::new_v4();
    let price = b.proposed_price.unwrap_or(0.0) as i32;
    sqlx::query("INSERT INTO rides(id, passenger_phone, from_name, from_lat, from_lng, to_name, to_lat, to_lng, price_wanted, status) VALUES($1,'web',$2,0,0,$3,0,0,$4,'open')")
        .bind(id).bind(b.pickup_text.unwrap_or_default()).bind(b.dropoff_text.unwrap_or_default()).bind(price)
        .execute(&s.db).await.unwrap();
    Json(json!({"id": id, "status": "requested"}))
}

async fn list_rides(State(s): State<Arc<AppState>>) -> Json<Value> {
    let rows = sqlx::query("SELECT id, from_name, to_name, price_wanted, status FROM rides ORDER BY created_at DESC LIMIT 50").fetch_all(&s.db).await.unwrap();
    let list: Vec<Value> = rows.iter().map(|r| json!({
        "id": r.get::<Uuid,_>("id").to_string(),
        "pickup_text": r.get::<Option<String>,_>("from_name"),
        "dropoff_text": r.get::<Option<String>,_>("to_name"),
        "proposed_price": r.get::<Option<i32>,_>("price_wanted"),
        "status": r.get::<Option<String>,_>("status"),
    })).collect();
    Json(json!(list))
}

async fn active_ride(State(s): State<Arc<AppState>>, h: HeaderMap) -> Json<Value> {
    let phone = phone_from(&h).unwrap_or_default();
    let row = sqlx::query("SELECT id FROM rides WHERE (passenger_phone=$1 OR driver_phone=$1) AND status IN ('open','matched') ORDER BY created_at DESC LIMIT 1")
        .bind(&phone).fetch_optional(&s.db).await.unwrap();
    match row {
        Some(r) => Json(json!({"id": r.get::<Uuid,_>("id").to_string()})),
        None => Json(json!({"id": serde_json::Value::Null})),
    }
}

async fn get_ride(State(s): State<Arc<AppState>>, Path(id): Path<String>) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    let uid = Uuid::parse_str(&id).unwrap_or(Uuid::nil());
    let r = sqlx::query("SELECT * FROM rides WHERE id=$1").bind(uid).fetch_optional(&s.db).await.unwrap();
    let Some(r) = r else { return Err((StatusCode::NOT_FOUND, Json(json!({"error": "not found"})))); };
    let offers = sqlx::query("SELECT * FROM offers WHERE ride_id=$1 AND status='pending' ORDER BY created_at").bind(uid).fetch_all(&s.db).await.unwrap();
    let off: Vec<Value> = offers.iter().map(|o| json!({
        "id": o.get::<Uuid,_>("id").to_string(),
        "price": o.get::<i32,_>("price"),
        "driver_phone": o.get::<Option<String>,_>("driver_phone"),
    })).collect();
    Ok(Json(json!({
        "ride": {
            "id": id,
            "from_name": r.get::<Option<String>,_>("from_name"),
            "to_name": r.get::<Option<String>,_>("to_name"),
            "price_wanted": r.get::<Option<i32>,_>("price_wanted"),
            "status": r.get::<Option<String>,_>("status"),
        },
        "offers": off
    })))
}

async fn near_rides(State(s): State<Arc<AppState>>, Query(q): Query<HashMap<String, String>>) -> Json<Value> {
    let lat: f64 = q.get("lat").and_then(|v| v.parse().ok()).unwrap_or(0.0);
    let lng: f64 = q.get("lng").and_then(|v| v.parse().ok()).unwrap_or(0.0);
    let rows = sqlx::query("SELECT id, from_name, to_name, from_lat, from_lng, price_wanted FROM rides WHERE status='open' ORDER BY created_at DESC LIMIT 30").fetch_all(&s.db).await.unwrap();
    let list: Vec<Value> = rows.iter().map(|r| {
        let fla = r.get::<Option<f64>,_>("from_lat").unwrap_or(0.0);
        let flo = r.get::<Option<f64>,_>("from_lng").unwrap_or(0.0);
        let km = ((fla-lat).powi(2) + (flo-lng).powi(2)).sqrt() * 111.0;
        json!({
            "id": r.get::<Uuid,_>("id").to_string(),
            "from_name": r.get::<Option<String>,_>("from_name"),
            "to_name": r.get::<Option<String>,_>("to_name"),
            "price_wanted": r.get::<Option<i32>,_>("price_wanted"),
            "km": (km*10.0).round()/10.0,
        })
    }).filter(|v| v["km"].as_f64().unwrap_or(999.0) <= 10.0).collect();
    Json(json!({"rides": list}))
}

#[derive(Deserialize)] struct OfferReq { price: i32, lat: f64, lng: f64 }
async fn create_offer(State(s): State<Arc<AppState>>, h: HeaderMap, Path(id): Path<String>, Json(b): Json<OfferReq>) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    let phone = phone_from(&h).unwrap_or_default();
    let uid = Uuid::parse_str(&id).unwrap_or(Uuid::nil());
    let _ = sqlx::query("INSERT INTO offers(ride_id, driver_phone, price, lat, lng) VALUES($1,$2,$3,$4,$5)")
        .bind(uid).bind(&phone).bind(b.price).bind(b.lat).bind(b.lng).execute(&s.db).await;
    Ok(Json(json!({"ok": true})))
}

async fn withdraw(State(s): State<Arc<AppState>>, h: HeaderMap, Path(id): Path<String>) -> Json<Value> {
    let phone = phone_from(&h).unwrap_or_default();
    let uid = Uuid::parse_str(&id).unwrap_or(Uuid::nil());
    let _ = sqlx::query("UPDATE offers SET status='withdrawn' WHERE ride_id=$1 AND driver_phone=$2").bind(uid).bind(&phone).execute(&s.db).await;
    Json(json!({"ok": true}))
}

async fn close_ride(State(s): State<Arc<AppState>>, Path(id): Path<String>) -> Json<Value> {
    let uid = Uuid::parse_str(&id).unwrap_or(Uuid::nil());
    let _ = sqlx::query("UPDATE rides SET status='closed' WHERE id=$1").bind(uid).execute(&s.db).await;
    Json(json!({"ok": true}))
}
