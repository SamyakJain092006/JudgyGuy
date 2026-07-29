use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::PathBuf;
use std::sync::Arc;
use tokio::fs;
use tokio::process::Command;
use tokio::io::AsyncReadExt; // NEW: Required to cap the pipe streams
use nix::sys::resource::{setrlimit, Resource, rlim_t};

use crate::models::Verdict;
use crate::state::{AppState, Job};
use sqlx::Row;
use crate::models::{Problem, TestCase};

unsafe extern "C" {
    fn prctl(option: i32, arg2: u64, arg3: u64, arg4: u64, arg5: u64) -> i32;
}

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
        .arg("-static") // NEW: Embeds all shared libraries into the executable
        .arg(&source_path)
        .arg("-o")
        .arg(&executable_path)
        .output()
        .await;

    if let Ok(output) = compile_result {
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr).to_string();
            update_verdict(&state, &job, Verdict::CompileError, Some(stderr)).await;
            let _ = fs::remove_dir_all(&workspace).await;
            return;
        }
    } else {
        update_verdict(&state, &job, Verdict::InternalError, Some("Compiler missing".into())).await;
        let _ = fs::remove_dir_all(&workspace).await;
        return;
    }

    // --- DYNAMIC PROBLEM & LIMIT LOOKUP ---
    let problem_record = sqlx::query(
        "SELECT title, description, time_limit_ms, memory_limit_mb, test_cases FROM problems WHERE id = ?"
    )
    .bind(&job.request.problem_id)
    .fetch_optional(&state.db_pool)
    .await;

    let problem = match problem_record {
        Ok(Some(row)) => {
            let tc_str: String = row.get("test_cases");
            let test_cases: Vec<TestCase> = serde_json::from_str(&tc_str).unwrap_or_default();
            Problem {
                id: job.request.problem_id.clone(),
                title: row.get("title"),
                description: row.get("description"),
                time_limit_ms: row.get::<i64, _>("time_limit_ms") as u64,
                memory_limit_mb: row.get::<i64, _>("memory_limit_mb") as u64,
                test_cases,
            }
        },
        _ => {
            update_verdict(&state, &job, Verdict::InternalError, Some("Problem not found".into())).await;
            let _ = fs::remove_dir_all(&workspace).await;
            return;
        }
    };

    let mut handles = vec![];
    let time_limit = problem.time_limit_ms;
    let mem_limit_bytes = problem.memory_limit_mb * 1024 * 1024;

    for (index, tc) in problem.test_cases.into_iter().enumerate() {
        let jail_dir = workspace.clone();
        let state_clone = Arc::clone(&state);
        let handle = tokio::spawn(async move {
            let _permit = state_clone.execution_semaphore.acquire().await.unwrap();
            let start_time = std::time::Instant::now();

            // NEW: Instead of running the executable directly, we use the chroot warden
            let mut cmd = Command::new("chroot");
            
            // 1. Strip privileges: Run as the unprivileged 'nobody' user
            cmd.arg("--userspec=nobody:nogroup"); 
            
            // 2. Set the jail: Make the workspace act as the root '/' directory
            cmd.arg(&jail_dir);
            
            // 3. The target: Because the workspace is now '/', the path is just '/solution'
            cmd.arg("/solution"); 
        
            // Instantly assassinate the chroot process if the Tokio timeout triggers
            cmd.kill_on_drop(true); 
            
            cmd.stdin(std::process::Stdio::piped())
               .stdout(std::process::Stdio::piped())
               .stderr(std::process::Stdio::piped());

            unsafe {
                cmd.pre_exec(move || {
                    let _ = setrlimit(Resource::RLIMIT_AS, mem_limit_bytes, mem_limit_bytes);
                    let _ = setrlimit(Resource::RLIMIT_FSIZE, 0, 0);
                    let _ = setrlimit(Resource::RLIMIT_CORE, 0, 0);
                    
                    let cpu_secs = (time_limit / 1000) + 1;
                    let _ = setrlimit(Resource::RLIMIT_CPU, cpu_secs, cpu_secs);

                    prctl(4, 0, 0, 0, 0); 
                    Ok(())
                });
            }

            let mut child = match cmd.spawn() {
                Ok(c) => c,
                Err(e) => return (index, Verdict::InternalError, Some(e.to_string()), 0, 0),
            };

            let pid = child.id().unwrap_or(0);
            let status_path = format!("/proc/{}/status", pid);

            if let Some(mut stdin) = child.stdin.take() {
                use tokio::io::AsyncWriteExt;
                let _ = stdin.write_all(tc.input.as_bytes()).await;
            }

            let mem_sampler = tokio::spawn(async move {
                let mut peak_rss_kb = 0u64;
                if pid == 0 { return 0; }
                
                for _ in 0..150 {
                    if let Ok(status) = tokio::fs::read_to_string(&status_path).await {
                        for line in status.lines() {
                            if line.starts_with("VmHWM:") || line.starts_with("VmRSS:") {
                                let parts: Vec<&str> = line.split_whitespace().collect();
                                if parts.len() >= 2 {
                                    if let Ok(val) = parts[1].parse::<u64>() {
                                        if val > peak_rss_kb { peak_rss_kb = val; }
                                    }
                                }
                            }
                        }
                    } else {
                        break;
                    }
                    tokio::time::sleep(tokio::time::Duration::from_millis(10)).await;
                }
                peak_rss_kb
            });

           // DYNAMIC PER-PROBLEM TIME LIMIT (WITH APPORT BUFFER)
            // We add 2500ms so Tokio doesn't kill the process while the Linux crash reporter is analyzing it
            // NEW: Take ownership of the pipes so we can read them manually
            let stdout = child.stdout.take().unwrap();
            let stderr = child.stderr.take().unwrap();

            // NEW: Spawn a task to read exactly 64KB (65536 bytes) of stdout and stop
            let stdout_task = tokio::spawn(async move {
                let mut buf = Vec::new();
                let _ = stdout.take(64 * 1024).read_to_end(&mut buf).await;
                buf
            });

            // NEW: Spawn a task to read exactly 64KB of stderr and stop
            let stderr_task = tokio::spawn(async move {
                let mut buf = Vec::new();
                let _ = stderr.take(64 * 1024).read_to_end(&mut buf).await;
                buf
            });

            // DYNAMIC PER-PROBLEM TIME LIMIT
            let run_result = tokio::time::timeout(
                std::time::Duration::from_millis(time_limit + 2500),
                child.wait(), // CHANGED: We use wait() now instead of wait_with_output()
            ).await;

            let elapsed_ms = start_time.elapsed().as_millis() as u64;
            let sampled_mem_kb = mem_sampler.await.unwrap_or(0);
            
            // NEW: Retrieve our capped strings
            let stdout_bytes = stdout_task.await.unwrap_or_default();
            let stderr_bytes = stderr_task.await.unwrap_or_default();

            // Re-adjust elapsed time so it doesn't include the Apport delay on the frontend UI
            let final_time = if elapsed_ms > time_limit { time_limit } else { elapsed_ms };

            match run_result {
                Ok(Ok(exit_status)) => { // CHANGED: This is now an ExitStatus, not an Output
                    if exit_status.success() {
                        let program_output = String::from_utf8_lossy(&stdout_bytes).trim().to_string();
                        if program_output == tc.expected {
                            (index, Verdict::Accepted, None, final_time, sampled_mem_kb)
                        } else {
                            let msg = format!("Expected: {}, Got: {}", tc.expected, program_output);
                            (index, Verdict::WrongAnswer, Some(msg), final_time, sampled_mem_kb)
                        }
                    } else {
                        let mut verdict = Verdict::RuntimeError;
                        
                        if let Some(signal) = exit_status.signal() {
                            match signal {
                                24 => verdict = Verdict::TimeLimitExceeded, // SIGXCPU 
                                6 => verdict = Verdict::MemoryLimitExceeded,  // bad_alloc
                                9 | 11 => { 
                                    if sampled_mem_kb >= (problem.memory_limit_mb * 1024).saturating_sub(2048) {
                                        verdict = Verdict::MemoryLimitExceeded;
                                    } else if signal == 9 && elapsed_ms >= time_limit {
                                        verdict = Verdict::TimeLimitExceeded;
                                    }
                                }
                                _ => {}
                            }
                        }

                        let stderr_str = String::from_utf8_lossy(&stderr_bytes).to_string();
                        (index, verdict, Some(stderr_str), final_time, sampled_mem_kb)
                    }
                }
                Ok(Err(e)) => (index, Verdict::InternalError, Some(e.to_string()), final_time, sampled_mem_kb),
                Err(_) => (index, Verdict::TimeLimitExceeded, Some("Wall time limit exceeded".into()), final_time, sampled_mem_kb),
            }
        });

        handles.push(handle);
    }

    // --- EVALUATION & METRICS AGGREGATION ---
    let mut final_verdict = Verdict::Accepted;
    let mut final_message = None;
    let mut max_time_ms: u64 = 0;
    let mut max_mem_kb: u64 = 0;
    let mut failed_test_num = None;

    for handle in handles {
        if let Ok((index, case_verdict, case_message, case_time, case_mem)) = handle.await {
            if case_time > max_time_ms { max_time_ms = case_time; }
            if case_mem > max_mem_kb { max_mem_kb = case_mem; }
            
            if !matches!(case_verdict, Verdict::Accepted) && matches!(final_verdict, Verdict::Accepted) {
                final_verdict = case_verdict;
                final_message = case_message;
                failed_test_num = Some(index + 1);
            }
        }
    }

   // NEW: Save the final result permanently to the SQLite database
    let verdict_string = format!("{:?}", final_verdict);
    let job_id_str = job.id.to_string();

    let _ = sqlx::query(
        "UPDATE submissions 
         SET verdict = ?, time_ms = ?, memory_kb = ?, failed_test = ?, message = ? 
         WHERE id = ?"
    )
    .bind(&verdict_string)
    .bind(max_time_ms as i64)
    .bind(max_mem_kb as i64)
    .bind(failed_test_num.map(|n| n as i64))
    .bind(&final_message)
    .bind(&job_id_str)
    .execute(&state.db_pool)
    .await;

    let _ = fs::remove_dir_all(&workspace).await;
}

async fn update_verdict(state: &Arc<AppState>, job: &Job, verdict: Verdict, message: Option<String>) {
    let verdict_str = format!("{:?}", verdict);
    
    let _ = sqlx::query("UPDATE submissions SET verdict = ?, message = ? WHERE id = ?")
        .bind(verdict_str)
        .bind(message)
        .bind(job.id.to_string())
        .execute(&state.db_pool)
        .await;
}