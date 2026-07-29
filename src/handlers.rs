use axum::{
    extract::{State, Path},
    http::{StatusCode, HeaderMap},
    Json,
};
use std::sync::Arc;
use uuid::Uuid;
use jsonwebtoken::{decode, DecodingKey, Validation, Algorithm};
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::Row; // NEW: Required to pull values out of dynamic database rows
use crate::models::{SubmissionRequest, SubmissionResult, Verdict};
use crate::state::{AppState, Job};
use crate::models::{Problem, CreateProblemRequest, TestCase};

#[derive(Debug, Deserialize)]
pub struct FirebaseClaims {
    pub email: Option<String>,
    pub name: Option<String>, // Added to capture the custom username
}

// Decodes the Firebase JWT token sent from the browser
fn is_admin(headers: &HeaderMap) -> bool {
    if let Some(auth_header) = headers.get("authorization") {
        if let Ok(auth_str) = auth_header.to_str() {
            if auth_str.starts_with("Bearer ") {
                let token = &auth_str[7..];
                let mut validation = Validation::new(Algorithm::RS256);
                validation.insecure_disable_signature_validation();
                validation.validate_exp = false;
                validation.validate_aud = false;

                if let Ok(token_data) = decode::<FirebaseClaims>(
                    token,
                    &DecodingKey::from_secret(&[]),
                    &validation,
                ) {
                    if let Some(email) = token_data.claims.email {
                        // STRICT ADMIN CHECK
                        return email.to_lowercase() == "samyakjain092006@gmail.com";
                    }
                }
            }
        }
    }
    false
}

fn extract_user(headers: &HeaderMap) -> String {
    if let Some(auth_header) = headers.get("authorization") {
        if let Ok(auth_str) = auth_header.to_str() {
            if auth_str.starts_with("Bearer ") {
                let token = &auth_str[7..];
                
                let mut validation = Validation::new(Algorithm::RS256);
                validation.insecure_disable_signature_validation();
                validation.validate_exp = false;
                validation.validate_aud = false;

                if let Ok(token_data) = decode::<FirebaseClaims>(
                    token,
                    &DecodingKey::from_secret(&[]),
                    &validation,
                ) {
                    // 1. Try to use the custom username first
                    if let Some(name) = token_data.claims.name {
                        if !name.trim().is_empty() {
                            return name;
                        }
                    }
                    // 2. Fallback to email prefix if username is missing
                    if let Some(email) = token_data.claims.email {
                        return email.split('@').next().unwrap_or("User").to_string();
                    }
                }
            }
        }
    }
    "Anonymous".to_string()
}

// GET /problems - List all available problems with their descriptions & limits
pub async fn get_problems(State(state): State<Arc<AppState>>) -> Json<Vec<Problem>> {
    let rows = sqlx::query("SELECT * FROM problems").fetch_all(&state.db_pool).await.unwrap_or_default();
    let mut problems = Vec::new();
    
    for row in rows {
        let tc_str: String = row.get("test_cases");
        let test_cases: Vec<TestCase> = serde_json::from_str(&tc_str).unwrap_or_default();
        problems.push(Problem {
            id: row.get("id"),
            title: row.get("title"),
            description: row.get("description"),
            time_limit_ms: row.get::<i64, _>("time_limit_ms") as u64,
            memory_limit_mb: row.get::<i64, _>("memory_limit_mb") as u64,
            test_cases,
        });
    }
    Json(problems)
}

pub async fn create_problem(
    headers: HeaderMap,
    State(state): State<Arc<AppState>>,
    Json(payload): Json<CreateProblemRequest>,
) -> Result<Json<Problem>, (StatusCode, String)> {
    if !is_admin(&headers) { return Err((StatusCode::FORBIDDEN, "Admin access required".into())); }
    
    let tc_json = serde_json::to_string(&payload.test_cases).unwrap_or_else(|_| "[]".to_string());
    
    let res = sqlx::query("INSERT INTO problems (id, title, description, time_limit_ms, memory_limit_mb, test_cases) VALUES (?, ?, ?, ?, ?, ?)")
        .bind(&payload.id).bind(&payload.title).bind(&payload.description)
        .bind(payload.time_limit_ms as i64).bind(payload.memory_limit_mb as i64).bind(&tc_json)
        .execute(&state.db_pool).await;

    if res.is_err() { return Err((StatusCode::BAD_REQUEST, "Problem ID already exists".into())); }

    Ok(Json(Problem {
        id: payload.id, title: payload.title, description: payload.description,
        time_limit_ms: payload.time_limit_ms, memory_limit_mb: payload.memory_limit_mb, test_cases: payload.test_cases,
    }))
}

pub async fn update_problem(
    headers: HeaderMap,
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Json(payload): Json<CreateProblemRequest>,
) -> Result<Json<Problem>, (StatusCode, String)> {
    if !is_admin(&headers) { return Err((StatusCode::FORBIDDEN, "Admin access required".into())); }
    
    let tc_json = serde_json::to_string(&payload.test_cases).unwrap_or_else(|_| "[]".to_string());
    
    let res = sqlx::query("UPDATE problems SET title = ?, description = ?, time_limit_ms = ?, memory_limit_mb = ?, test_cases = ? WHERE id = ?")
        .bind(&payload.title).bind(&payload.description).bind(payload.time_limit_ms as i64)
        .bind(payload.memory_limit_mb as i64).bind(&tc_json).bind(&id)
        .execute(&state.db_pool).await;

    if res.is_err() || res.unwrap().rows_affected() == 0 { return Err((StatusCode::NOT_FOUND, "Problem not found".into())); }

    Ok(Json(Problem {
        id: payload.id, title: payload.title, description: payload.description,
        time_limit_ms: payload.time_limit_ms, memory_limit_mb: payload.memory_limit_mb, test_cases: payload.test_cases,
    }))
}


pub async fn delete_problem(
    headers: HeaderMap,
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Result<StatusCode, (StatusCode, String)> {
    if !is_admin(&headers) { return Err((StatusCode::FORBIDDEN, "Admin access required".into())); }
    
    let res = sqlx::query("DELETE FROM problems WHERE id = ?").bind(&id).execute(&state.db_pool).await;
    
    if res.is_ok() && res.unwrap().rows_affected() > 0 { Ok(StatusCode::NO_CONTENT) } 
    else { Err((StatusCode::NOT_FOUND, "Problem not found".into())) }
}

pub async fn submit_code(
    State(state): State<Arc<AppState>>,
    Json(payload): Json<SubmissionRequest>,
) -> Result<Json<Value>, StatusCode> {
    let job_id = Uuid::new_v4();
    let job_id_str = job_id.to_string();

    // 1. Immediately log the submission to SQLite as 'Pending'
    let insert_result = sqlx::query(
        "INSERT INTO submissions (id, problem_id, verdict) VALUES (?, ?, 'Pending')"
    )
    .bind(&job_id_str)
    .bind(&payload.problem_id)
    .execute(&state.db_pool)
    .await;

    if insert_result.is_err() {
        return Err(StatusCode::INTERNAL_SERVER_ERROR);
    }

    // 2. Send the job payload to the background Tokio worker
    let job = Job {
        id: job_id,
        request: payload,
    };

    if state.job_queue.send(job).await.is_err() {
        // If the queue is dead, update the database to reflect the failure
        let _ = sqlx::query("UPDATE submissions SET verdict = 'InternalError' WHERE id = ?")
            .bind(&job_id_str)
            .execute(&state.db_pool)
            .await;
            
        return Err(StatusCode::INTERNAL_SERVER_ERROR);
    }

    // 3. Return the UUID to the frontend
    Ok(Json(json!({
        "success": true,
        "jobId": job_id_str // CHANGED from job_id to jobId
    })))
}


pub async fn get_result(
    State(state): State<Arc<AppState>>,
    Path(id): Path<Uuid>,
) -> Result<Json<Value>, StatusCode> {
    let job_id_str = id.to_string();

    // Changed sqlx::query! to sqlx::query with .bind()
    let record = sqlx::query(
        "SELECT verdict, time_ms, memory_kb, failed_test, message FROM submissions WHERE id = ?"
    )
    .bind(&job_id_str)
    .fetch_optional(&state.db_pool)
    .await;

    match record {
        Ok(Some(row)) => {
            let response = json!({
                "id": job_id_str,
                "verdict": row.get::<String, _>("verdict"),
                "timeMs": row.get::<Option<i64>, _>("time_ms"),       // CHANGED to timeMs
                "memoryKb": row.get::<Option<i64>, _>("memory_kb"),   // CHANGED to memoryKb
                "failedTest": row.get::<Option<i64>, _>("failed_test"), // CHANGED to failedTest
                "message": row.get::<Option<String>, _>("message"),
            });
            Ok(Json(response))
        }
        Ok(None) => Err(StatusCode::NOT_FOUND),
        Err(_) => Err(StatusCode::INTERNAL_SERVER_ERROR),
    }
}