use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::{mpsc, RwLock, Semaphore};
use uuid::Uuid;
use crate::models::{SubmissionResult, SubmissionRequest,Problem};
use sqlx::sqlite::SqlitePool;

// The payload sent from the API to the background worker
#[derive(Debug, Clone)]
pub struct Job {
    pub id: Uuid,
    pub request: SubmissionRequest,
}

pub struct AppState {
    pub job_queue: mpsc::Sender<Job>,
    pub execution_semaphore: Arc<Semaphore>,
    pub db_pool: SqlitePool,
}