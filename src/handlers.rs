use axum::{
    extract::{State, Path},
    Json,
    http::StatusCode,
};
use std::sync::Arc;
use uuid::Uuid;

use crate::models::{SubmissionRequest, SubmissionResult, Verdict};
use crate::state::{AppState, Job};

pub async fn submit_code(
    State(state): State<Arc<AppState>>,
    Json(payload): Json<SubmissionRequest>,
) -> Result<Json<SubmissionResult>, (StatusCode, String)> {
    let job_id = Uuid::new_v4();
    
    // Create the initial pending result
   // Create the initial pending result
    let initial_result = SubmissionResult {
        id: job_id,
        verdict: Verdict::Pending,
        time_ms: None,
        memory_kb: None,
        failed_test: None, // ADD THIS
        message: None,
    };

    // Store it in our hashmap
    {
        let mut results = state.results.write().await;
        results.insert(job_id, initial_result.clone());
    }

    // Push the job to the queue
    let job = Job {
        id: job_id,
        request: payload,
    };

    if let Err(e) = state.job_queue.send(job).await {
        return Err((
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Failed to enqueue job: {}", e),
        ));
    }

    Ok(Json(initial_result))
}

pub async fn get_status(
    State(state): State<Arc<AppState>>,
    Path(id): Path<Uuid>,
) -> Result<Json<SubmissionResult>, StatusCode> {
    let results = state.results.read().await;
    
    match results.get(&id) {
        Some(result) => Ok(Json(result.clone())),
        None => Err(StatusCode::NOT_FOUND),
    }
}