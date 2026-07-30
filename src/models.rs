use serde::{Deserialize, Serialize}; // Standard lib which converts json to rust struts and vice versa
use uuid::Uuid;

// These are all the struts used for the working of the program

// Stores and Represents a single input/output pair used to grade a user's code.
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct TestCase {
    pub input: String,
    pub expected: String,
}

// Stores and Represents the struct in which the problem created is stored along with all the details
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Problem {
    pub id: String,
    pub title: String,
    pub description: String,
    pub time_limit_ms: u64,
    pub memory_limit_mb: u64,
    pub test_cases: Vec<TestCase>,
}

// Represents the request format to create a problem statement
#[derive(Debug, Deserialize)]
pub struct CreateProblemRequest {
    pub id: String,
    pub title: String,
    pub description: String,
    pub time_limit_ms: u64,
    pub memory_limit_mb: u64,
    pub test_cases: Vec<TestCase>,
}

// Represents the request for the submission details by an user
#[derive(Debug, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct SubmissionRequest {
    pub language: String,
    pub source_code: String,
    pub problem_id: String,
    pub user_name: Option<String>,
}

// This enum stores  a specific set of variants to be used as a verdict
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

// Stores and Represents all the details related to the submission results
#[derive(Debug, Serialize, Clone)]
pub struct SubmissionResult {
    pub id: Uuid,
    pub verdict: Verdict,
    pub time_ms: Option<u64>,
    pub memory_kb: Option<u64>,
    pub failed_test: Option<usize>,
    pub message: Option<String>,
    pub user_name: String,
}