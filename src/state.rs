use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::{mpsc, RwLock};
use uuid::Uuid;
use crate::models::{SubmissionResult, SubmissionRequest};

// The payload sent from the API to the background worker
#[derive(Debug, Clone)]
pub struct Job {
    pub id: Uuid,
    pub request: SubmissionRequest,
}

pub struct AppState {
    // Stores the status of all submissions
    pub results: RwLock<HashMap<Uuid, SubmissionResult>>,
    // Sender channel to push new jobs to the worker pool
    pub job_queue: mpsc::Sender<Job>,
}