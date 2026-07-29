use serde::{Deserialize, Serialize};
use uuid::Uuid;


#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct TestCase {
    pub input: String,
    pub expected: String,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Problem {
    pub id: String,
    pub title: String,
    pub description: String,
    pub time_limit_ms: u64,
    pub memory_limit_mb: u64,
    pub test_cases: Vec<TestCase>,
}

#[derive(Debug, Deserialize)]
pub struct CreateProblemRequest {
    pub id: String,
    pub title: String,
    pub description: String,
    pub time_limit_ms: u64,
    pub memory_limit_mb: u64,
    pub test_cases: Vec<TestCase>,
}


#[derive(Debug, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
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