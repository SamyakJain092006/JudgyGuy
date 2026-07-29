use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::PathBuf;
use std::sync::Arc;
use tokio::fs;
use tokio::process::Command;
use nix::sys::resource::{setrlimit, Resource, rlim_t};

use crate::models::Verdict;
use crate::state::{AppState, Job};

pub async fn process_job(job: Job, state: Arc<AppState>) {
    update_verdict(&state, &job, Verdict::Running, None).await;

    let workspace = PathBuf::from(format!("/tmp/judge_env_{}", job.id));
    if let Err(_e) = fs::create_dir_all(&workspace).await {
        update_verdict(&state, &job, Verdict::InternalError, Some("FS Error".into())).await;
        return;
    }

    let source_path = workspace.join("main.cpp");
    if let Err(_) = fs::write(&source_path, &job.request.source_code).await {
        update_verdict(&state, &job, Verdict::InternalError, Some("FS Error".into())).await;
        return;
    }

    // --- COMPILATION PHASE ---
    let executable_path = workspace.join("solution");
    let compile_result = Command::new("g++")
        .arg("-O2")
        .arg("-std=c++17")
        .arg(&source_path)
        .arg("-o")
        .arg(&executable_path)
        .output()
        .await;

    if let Ok(output) = compile_result {
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr).to_string();
            update_verdict(&state, &job, Verdict::CompileError, Some(stderr)).await;
            return;
        }
    } else {
        update_verdict(&state, &job, Verdict::InternalError, Some("Compiler missing".into())).await;
        return;
    }

    // --- DYNAMIC TEST CASE LOADER ---
    struct TestCase {
        input: String,
        expected: String,
    }

    // Load test cases based on the problem_id requested
    let test_cases = match job.request.problem_id.as_str() {
        "problem_sum" => vec![
            TestCase { input: "5 10\n".into(), expected: "15".into() },
            TestCase { input: "100 200\n".into(), expected: "300".into() },
        ],
        "problem_mult" => vec![
            TestCase { input: "4 5\n".into(), expected: "20".into() },
            TestCase { input: "3 7\n".into(), expected: "21".into() },
        ],
        _ => vec![ // Default fallback test cases
            TestCase { input: "1 2\n".into(), expected: "3".into() },
        ],
    };

    let mut handles = vec![];

    for (index, tc) in test_cases.into_iter().enumerate() {
        let exe_path = executable_path.clone();
        
        let handle = tokio::spawn(async move {
            let start_time = std::time::Instant::now(); // Start timer

            let mut cmd = Command::new(&exe_path);
            cmd.stdin(std::process::Stdio::piped())
               .stdout(std::process::Stdio::piped())
               .stderr(std::process::Stdio::piped());

            unsafe {
                cmd.pre_exec(move || {
                    let mem_limit: rlim_t = 1024 * 1024 * 1024;
                    let _ = setrlimit(Resource::RLIMIT_AS, mem_limit, mem_limit);
                    let _ = setrlimit(Resource::RLIMIT_FSIZE, 0, 0);
                    let _ = setrlimit(Resource::RLIMIT_CORE, 0, 0);
                    Ok(())
                });
            }

            let mut child = match cmd.spawn() {
                Ok(c) => c,
                Err(e) => return (index, Verdict::InternalError, Some(e.to_string()), 0),
            };

            if let Some(mut stdin) = child.stdin.take() {
                use tokio::io::AsyncWriteExt;
                let _ = stdin.write_all(tc.input.as_bytes()).await;
            }

            let run_result = tokio::time::timeout(
                std::time::Duration::from_millis(1500),
                child.wait_with_output(),
            ).await;

            let elapsed_ms = start_time.elapsed().as_millis() as u64; // Measure duration

            match run_result {
                Ok(Ok(output)) => {
                    if output.status.success() {
                        let program_output = String::from_utf8_lossy(&output.stdout).trim().to_string();
                        if program_output == tc.expected {
                            (index, Verdict::Accepted, None, elapsed_ms)
                        } else {
                            let msg = format!("Test {} Failed. Expected: {}, Got: {}", index + 1, tc.expected, program_output);
                            (index, Verdict::WrongAnswer, Some(msg), elapsed_ms)
                        }
                    } else {
                        let verdict = if let Some(signal) = output.status.signal() {
                            match signal {
                                24 => Verdict::TimeLimitExceeded,
                                9 | 11 => Verdict::MemoryLimitExceeded,
                                _ => Verdict::RuntimeError,
                            }
                        } else {
                            Verdict::RuntimeError
                        };
                        let stderr = String::from_utf8_lossy(&output.stderr).to_string();
                        (index, verdict, Some(stderr), elapsed_ms)
                    }
                }
                Ok(Err(e)) => (index, Verdict::InternalError, Some(e.to_string()), elapsed_ms),
                Err(_) => (index, Verdict::TimeLimitExceeded, Some("Wall time limit exceeded".into()), elapsed_ms),
            }
        });

        handles.push(handle);
    }

    // --- EVALUATION & METRICS AGGREGATION ---
    let mut final_verdict = Verdict::Accepted;
    let mut final_message = None;
    let mut max_time_ms: u64 = 0;

    for handle in handles {
        if let Ok((_index, case_verdict, case_message, case_time)) = handle.await {
            if case_time > max_time_ms {
                max_time_ms = case_time; // Track the longest running test case
            }
            if !matches!(case_verdict, Verdict::Accepted) {
                final_verdict = case_verdict;
                final_message = case_message;
                break;
            }
        }
    }

    // Update state with verdict, message, and execution time metrics
    {
        let mut results = state.results.write().await;
        if let Some(result) = results.get_mut(&job.id) {
            result.verdict = final_verdict;
            result.message = final_message;
            result.time_ms = Some(max_time_ms);
        }
    }

    let _ = fs::remove_dir_all(&workspace).await;
}

// Helper function to cleanly update the shared state map
async fn update_verdict(state: &Arc<AppState>, job: &Job, verdict: Verdict, message: Option<String>) {
    let mut results = state.results.write().await;
    if let Some(result) = results.get_mut(&job.id) {
        result.verdict = verdict;
        result.message = message;
    }
}