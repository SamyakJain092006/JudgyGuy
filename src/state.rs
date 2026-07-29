use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::{mpsc, RwLock, Semaphore};
use uuid::Uuid;
use crate::models::{SubmissionResult, SubmissionRequest,Problem};

// The payload sent from the API to the background worker
#[derive(Debug, Clone)]
pub struct Job {
    pub id: Uuid,
    pub request: SubmissionRequest,
}

pub struct AppState {
    pub results: RwLock<HashMap<Uuid, SubmissionResult>>,
    pub job_queue: mpsc::Sender<Job>,
    pub problems: RwLock<HashMap<String, Problem>>,
    pub execution_semaphore: Arc<Semaphore>,
}