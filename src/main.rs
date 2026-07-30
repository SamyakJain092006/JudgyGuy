// Declaring the core modules of this project
mod models;
mod state;
mod handlers;
mod worker;

// Imported libraries
use axum::{
    routing::{get, post, put, delete},
    Router,
};
use std::sync::Arc;
use tokio::sync::{mpsc, Semaphore};
use tracing::info;
use tower_http::cors::CorsLayer;
use crate::state::AppState;
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions};
use std::str::FromStr;
use std::time::Duration;

#[tokio::main]
async fn main() {
    // Handling logging output for the server
    tracing_subscriber::fmt::init();

    // Created MPSC, Multi-Processor Single Consumer, basically job-queue for submissions to wait while the concurrency deals with the queue
    let (tx, mut rx) = mpsc::channel(1000);

    

    // Connection to SQLite
    let db_options = SqliteConnectOptions::from_str("sqlite://judge_data.db?mode=rwc")
        .unwrap()
        .journal_mode(SqliteJournalMode::Wal) // Allows concurrent reads & writes
        .busy_timeout(Duration::from_secs(5));  // Waits up to 5s if DB is locked

    let db_pool = SqlitePoolOptions::new()
        .max_connections(5)
        .connect_with(db_options)
        .await
        .expect("Failed to connect to SQLite");

    // Create the table if it doesn't exist
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS problems (
            id TEXT PRIMARY KEY,
            title TEXT NOT NULL,
            description TEXT NOT NULL,
            time_limit_ms INTEGER NOT NULL,
            memory_limit_mb INTEGER NOT NULL,
            test_cases TEXT NOT NULL
        );"
    )
    .execute(&db_pool)
    .await
    .unwrap();

    sqlx::query(
        "CREATE TABLE IF NOT EXISTS submissions (
            id TEXT PRIMARY KEY,
            problem_id TEXT NOT NULL,
            verdict TEXT NOT NULL,
            time_ms INTEGER,
            memory_kb INTEGER,
            failed_test INTEGER,
            message TEXT,
            timestamp DATETIME DEFAULT CURRENT_TIMESTAMP
        );"
    )
    .execute(&db_pool)
    .await
    .unwrap();

    // Created a shared_state so that it can be safely shared across multiple threads and limited concurrency limiter to only 5 code submissions concurrently.
    let shared_state = Arc::new(AppState {
        db_pool,
        job_queue: tx,
        execution_semaphore: Arc::new(Semaphore::new(5)),
    });

    // Created the clone of the shared state, and started a infinte loop so that the server could hear for any job queues and run them simultaneously without blocking the main queue by cloning job_state and pushing it to the worker functions
    let state_for_worker = shared_state.clone();
    tokio::spawn(async move {
        while let Some(job) = rx.recv().await {
            let job_state = state_for_worker.clone();
            tokio::spawn(async move {
                worker::process_job(job, job_state).await;
            });
        }
    });

    // Created REST API using Axum and enabled CORS allowing any frontend to interact with the APIs. 
    let app = Router::new()
        .route("/problems", get(handlers::get_problems).post(handlers::create_problem))
        .route("/problems/:id", put(handlers::update_problem).delete(handlers::delete_problem))
        .route("/submissions", post(handlers::submit_code))
        .route("/status/:id", get(handlers::get_result))
        .layer(CorsLayer::permissive())
        .with_state(shared_state);

    // Finally binded the server to port 3000 (local host for now), and started the Axum web server
    let listener = tokio::net::TcpListener::bind("0.0.0.0:3000").await.unwrap();
    info!("Server listening on {}", listener.local_addr().unwrap());
    axum::serve(listener, app).await.unwrap();
}
