mod models;
mod state;
mod handlers;
mod worker;

use axum::{
    routing::{get, post},
    Router,
};
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::{mpsc, RwLock};
use tracing::info;
use tower_http::cors::CorsLayer;

use crate::state::AppState;

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt::init();

    // Create the channel (buffer size of 1000)
    let (tx, mut rx) = mpsc::channel(1000);

    let shared_state = Arc::new(AppState {
        results: RwLock::new(HashMap::new()),
        job_queue: tx,
    });

    // Spawn the background worker pool
    let state_for_worker = shared_state.clone();
    tokio::spawn(async move {
        while let Some(job) = rx.recv().await {
            info!("Worker received job: {}", job.id);
            
            let job_state = state_for_worker.clone();
            tokio::spawn(async move {
                worker::process_job(job, job_state).await;
            });
        }
    });

    // Build the Axum router with CORS enabled
    let app = Router::new()
        .route("/submit", post(handlers::submit_code))
        .route("/status/:id", get(handlers::get_status))
        .layer(CorsLayer::permissive())
        .with_state(shared_state);

    let listener = tokio::net::TcpListener::bind("0.0.0.0:3000").await.unwrap();
    info!("Server listening on {}", listener.local_addr().unwrap());
    axum::serve(listener, app).await.unwrap();
}