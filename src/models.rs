use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Deserialize, Clone)]
pub struct SubmissionRequest {
    pub language: String,
    pub source_code: String,
    pub problem_id: String,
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
    pub message: Option<String>,
}