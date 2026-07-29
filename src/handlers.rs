use axum::{
    extract::{State, Path},
    http::{StatusCode, HeaderMap},
    Json,
};
use std::sync::Arc;
use uuid::Uuid;
use jsonwebtoken::{decode, DecodingKey, Validation, Algorithm};
use serde::Deserialize;

use crate::models::{SubmissionRequest, SubmissionResult, Verdict};
use crate::state::{AppState, Job};

#[derive(Debug, Deserialize)]
pub struct FirebaseClaims {
    pub email: Option<String>,
    pub name: Option<String>, // Added to capture the custom username
}

// Decodes the Firebase JWT token sent from the browser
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
pub async fn submit_code(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(mut payload): Json<SubmissionRequest>,
) -> Result<Json<SubmissionResult>, (StatusCode, String)> {
    let job_id = Uuid::new_v4();
    let user_name = extract_user(&headers); // Extract from Firebase Token!
    payload.user_name = Some(user_name.clone());

    let initial_result = SubmissionResult {
        id: job_id,
        verdict: Verdict::Pending,
        time_ms: None,
        memory_kb: None,
        failed_test: None,
        message: None,
        user_name: user_name.clone(),
    };

    let mut results = state.results.write().await;
    results.insert(job_id, initial_result.clone());
    drop(results);

    let job = Job { id: job_id, request: payload };
    let _ = state.job_queue.send(job).await;

    Ok(Json(initial_result))
}

// ... (keep get_status the same)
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