use std::sync::Arc;
use tokio::sync::{mpsc, Semaphore};
use uuid::Uuid; // Universally Uniqie Identifier
use crate::models::{SubmissionResult, SubmissionRequest,Problem};
use sqlx::sqlite::SqlitePool;

// The payload sent from the API to the background worker for each job processing
#[derive(Debug, Clone)]
pub struct Job {
    pub id: Uuid,
    pub request: SubmissionRequest,
}

// Stores all the global shared, thread-safe resources which can be asked for by main_func for job processing, thereby handling ownership in an efficient way.
pub struct AppState {
    pub job_queue: mpsc::Sender<Job>,
    pub execution_semaphore: Arc<Semaphore>,
    pub db_pool: SqlitePool,
}