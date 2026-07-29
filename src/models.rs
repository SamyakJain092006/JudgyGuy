use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Deserialize, Clone)]
pub struct SubmissionRequest {
    pub language: String,
    pub source_code: String,
    pub problem_id: String,
    pub user_name: Option<String>, // Added to accept the extracted Firebase user
}

#[derive(Debug, Serialize, Clone)]
pub enum Verdict {
    Pending,
    Running,
    Accepted,
    WrongAnswer,
    TimeLimitExceeded,
    MemoryLimitExceeded,
    RuntimeError,
    CompileError,
    InternalError,
}

#[derive(Debug, Serialize, Clone)]
pub struct SubmissionResult {
    pub id: Uuid,
    pub verdict: Verdict,
    pub time_ms: Option<u64>,
    pub memory_kb: Option<u64>,
    pub failed_test: Option<usize>,
    pub message: Option<String>,
    pub user_name: String, // Added to return the user to the frontend history table
}