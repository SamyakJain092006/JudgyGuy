mod models;
mod state;
mod handlers;
mod worker;

use axum::{
    routing::{get, post,put,delete},
    Router,
};
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::{mpsc, RwLock, Semaphore};
use tracing::info;
use tower_http::cors::CorsLayer;
use crate::models::{Problem, TestCase};
use crate::state::AppState;

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt::init();

    let (tx, mut rx) = mpsc::channel(1000);

    // Seed initial problems into memory
    let mut initial_problems = HashMap::new();
    initial_problems.insert(
        "problem_sum".to_string(),
        Problem {
            id: "problem_sum".to_string(),
            title: "Problem Sum".to_string(),
            description: "Given two integers a and b, output their sum.".to_string(),
            time_limit_ms: 1000,
            memory_limit_mb: 256,
            test_cases: vec![
                TestCase { input: "5 10\n".into(), expected: "15".into() },
                TestCase { input: "100 200\n".into(), expected: "300".into() },
            ],
        },
    );
    initial_problems.insert(
        "problem_mult".to_string(),
        Problem {
            id: "problem_mult".to_string(),
            title: "Problem Multiplication".to_string(),
            description: "Given two integers a and b, output their product.".to_string(),
            time_limit_ms: 2000,
            memory_limit_mb: 512,
            test_cases: vec![
                TestCase { input: "4 5\n".into(), expected: "20".into() },
                TestCase { input: "3 7\n".into(), expected: "21".into() },
            ],
        },
    );

    let shared_state = Arc::new(AppState {
        results: RwLock::new(HashMap::new()),
        job_queue: tx,
        problems: RwLock::new(initial_problems),
        execution_semaphore: Arc::new(Semaphore::new(4)),
    });

    let state_for_worker = shared_state.clone();
    tokio::spawn(async move {
        while let Some(job) = rx.recv().await {
            let job_state = state_for_worker.clone();
            tokio::spawn(async move {
                worker::process_job(job, job_state).await;
            });
        }
    });

    let app = Router::new()
        .route("/problems", get(handlers::get_problems).post(handlers::create_problem))
        .route("/problems/:id", put(handlers::update_problem).delete(handlers::delete_problem)) // ADD THIS LINE
        .route("/submit", post(handlers::submit_code))
        .route("/status/:id", get(handlers::get_status))
        .layer(CorsLayer::permissive())
        .with_state(shared_state);

    let listener = tokio::net::TcpListener::bind("0.0.0.0:3000").await.unwrap();
    info!("Server listening on {}", listener.local_addr().unwrap());
    axum::serve(listener, app).await.unwrap();
}