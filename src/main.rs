use axum::{routing::{get, post}, Router, Json};
use serde::Deserialize;
use std::net::SocketAddr;
use tower_http::cors::{CorsLayer, Any};

#[tokio::main]
async fn main() {
    let app = Router::new()
        .route("/health", get(health))
        .route("/auth/otp/request", post(request_otp))
        .route("/auth/otp/verify", post(verify_otp))
        .route("/rides", post(create_ride))
        .route("/rides/:id/accept", post(accept_ride))
        .layer(CorsLayer::new().allow_origin(Any).allow_methods(Any).allow_headers(Any));

    let port = std::env::var("PORT").unwrap_or("8787".to_string());
    let addr = SocketAddr::from(([0, 0, 0, 0], port.parse().unwrap()));
    println!("CORSSA API listening on {}", addr);
    let listener = tokio::net::TcpListener::bind(&addr).await.unwrap();
    axum::serve(listener, app).await.unwrap();
}

async fn health() -> Json<serde_json::Value> {
    Json(serde_json::json!({"status": "ok", "app": "CORSSA", "version": "1.0.0"}))
}

#[derive(Deserialize)]
struct OtpReq { phone: String }
async fn request_otp(Json(p): Json<OtpReq>) -> Json<serde_json::Value> {
    // Demo: الكود ديما 246810
    println!("OTP for {}: 246810", p.phone);
    Json(serde_json::json!({"ok": true, "otp": "246810", "message": "Code sent"}))
}

#[derive(Deserialize)]
struct VerifyReq { phone: String, code: String }
async fn verify_otp(Json(p): Json<VerifyReq>) -> Json<serde_json::Value> {
    if p.code == "246810" {
        Json(serde_json::json!({"ok": true, "token": "jwt_demo_token", "phone": p.phone, "role": "passenger"}))
    } else {
        Json(serde_json::json!({"ok": false, "error": "Code ghalet"}))
    }
}

#[derive(Deserialize)]
struct RideReq { from: String, to: String, price: f64 }
async fn create_ride(Json(r): Json<RideReq>) -> Json<serde_json::Value> {
    Json(serde_json::json!({
        "ok": true,
        "ride_id": "ride_123",
        "from": r.from, "to": r.to, "price": r.price,
        "status": "searching",
        "drivers_nearby": 12
    }))
}

async fn accept_ride() -> Json<serde_json::Value> {
    Json(serde_json::json!({
        "ok": true,
        "status": "matched",
        "agreed_price": 47,
        "driver": {"name": "Brahim", "rating": 4.9, "vehicle": "Hyundai Elantra • White • 12345-A-6"},
        "contact": "+212600000002"
    }))
               }
