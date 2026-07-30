use std::os::unix::process::{CommandExt, ExitStatusExt}; // Gives us Linux specific extensions, 
use std::path::PathBuf; // Use it to dynamically construct the temp workspace paths
use std::sync::Arc;
use tokio::fs; // Rust's standard file system module
use tokio::process::Command; // Used to execute g++ compiler and the chroot environment
use tokio::io::AsyncReadExt; // Used to read methods for I/O Streams
use nix::sys::resource::{setrlimit, Resource, rlim_t}; // Used to call APIs, and set resource limit and to apply limit to various problems

use crate::models::Verdict;
use crate::state::{AppState, Job};
use sqlx::Row;
use crate::models::{Problem, TestCase};

unsafe extern "C" {
    fn prctl(option: i32, arg2: u64, arg3: u64, arg4: u64, arg5: u64) -> i32;
    fn setpgid(pid: i32, pgid: i32) -> i32; // To isolate processes
    fn kill(pid: i32, sig: i32) -> i32;     // To assassinate process groups
}

pub async fn process_job(job: Job, state: Arc<AppState>) {
    update_verdict(&state, &job, Verdict::Running, None).await;

    // Constructs a unique path in the /tmp directory using the job's UUID
    let workspace = PathBuf::from(format!("/tmp/judge_env_{}", job.id));
    if let Err(_e) = fs::create_dir_all(&workspace).await {
        update_verdict(&state, &job, Verdict::InternalError, Some("FS Error".into())).await;
        return;
    }

    // Writes the user's raw source codein /judge_env_<UUID>/main.cpp
    let source_path = workspace.join("main.cpp");
    if let Err(_) = fs::write(&source_path, &job.request.source_code).await {
        update_verdict(&state, &job, Verdict::InternalError, Some("FS Error".into())).await;
        return;
    }


    // --- COMPILATION PHASE ---
    let executable_path = workspace.join("solution");
    let compile_result = Command::new("g++")
        .arg("-std=c++17")
        .arg("-static")
        .arg(&source_path)
        .arg("-o")
        .arg(&executable_path)
        .output()
        .await;

    // Checks if the compiler process executed succesfully by checking the return exit code and deletes the workspace to free up disk space, and stops ececution
    if let Ok(output) = compile_result {
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr).to_string();
            update_verdict(&state, &job, Verdict::CompileError, Some(stderr)).await;
            let _ = fs::remove_dir_all(&workspace).await;
            return;
        }
    } 
    else {
        update_verdict(&state, &job, Verdict::InternalError, Some("Compiler missing".into())).await;
        let _ = fs::remove_dir_all(&workspace).await;
        return;
    }

    // --- DYNAMIC PROBLEM & LIMIT LOOKUP ---
    // Queries the SQLite db for the specific problem's time limit, memory limit and JSON test cases
    let problem_record = sqlx::query(
        "SELECT title, description, time_limit_ms, memory_limit_mb, test_cases FROM problems WHERE id = ?"
    )
    .bind(&job.request.problem_id)
    .fetch_optional(&state.db_pool)
    .await;

    // Maps the db row into a clean Problem struct, if possible:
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

    // Initializes a vector to hold the tasks for each test cases, and converts the memory limit from MB into Bytes for Linux kernel
    let mut handles = vec![];
    let time_limit = problem.time_limit_ms;
    let mem_limit_bytes = problem.memory_limit_mb * 1024 * 1024;

    for (index, tc) in problem.test_cases.into_iter().enumerate() {
        let jail_dir = workspace.clone();
        let state_clone = Arc::clone(&state);
        let handle = tokio::spawn(async move {
            let _permit = state_clone.execution_semaphore.acquire().await.unwrap();
            let start_time = std::time::Instant::now();
            
            // Define where the kernel will write our peak physical memory
            let mem_file = jail_dir.join(format!("mem_{}.txt", index));

            // Wrap the entire execution in the GNU time utility
            let mut cmd = Command::new("/usr/bin/time");
            cmd.arg("-f").arg("%M");       // Extract strictly Max RSS (Physical RAM) in Kilobytes
            cmd.arg("-o").arg(&mem_file);  // Output directly to our secure workspace
            cmd.arg("chroot");
            cmd.arg("--userspec=nobody:nogroup"); 
            cmd.arg(&jail_dir);
            cmd.arg("/solution"); 

            // Opens data pipes to feed data into your program's input and read its output
            cmd.stdin(std::process::Stdio::piped())
               .stdout(std::process::Stdio::piped())
               .stderr(std::process::Stdio::piped());

            unsafe {
                cmd.pre_exec(move || {
                    setpgid(0, 0); 
                    
                    let _ = setrlimit(Resource::RLIMIT_AS, mem_limit_bytes, mem_limit_bytes);
                    
                    // Allow up to 2MB so GNU time can safely write mem_*.txt
                    let _ = setrlimit(Resource::RLIMIT_FSIZE, 2 * 1024 * 1024, 2 * 1024 * 1024); 
                    
                    let _ = setrlimit(Resource::RLIMIT_CORE, 0, 0);
                    
                    let cpu_secs = (time_limit / 1000) + 1;
                    let _ = setrlimit(Resource::RLIMIT_CPU, cpu_secs, cpu_secs);

                    Ok(())
                });
            }

            // Starts the process and captures the process ID (pid) so it can be killed later
            let mut child = match cmd.spawn() {
                Ok(c) => c,
                Err(e) => return (index, Verdict::InternalError, Some(e.to_string()), 0, 0),
            };

            let pid = child.id().unwrap_or(0) as i32; // Needed to target the process group

            if let Some(mut stdin) = child.stdin.take() {
                use tokio::io::AsyncWriteExt;
                let _ = stdin.write_all(tc.input.as_bytes()).await;
            }

            let stdout = child.stdout.take().unwrap();
            let stderr = child.stderr.take().unwrap();

            // Spawns a side-task to read the program's output
            let stdout_task = tokio::spawn(async move {
                let mut buf = Vec::new();
                let _ = stdout.take(64 * 1024).read_to_end(&mut buf).await;
                buf
            });

            let stderr_task = tokio::spawn(async move {
                let mut buf = Vec::new();
                let _ = stderr.take(64 * 1024).read_to_end(&mut buf).await;
                buf
            });

            //  Wraps the process execution in a clock timeout and gives grace 500 ms for GNU time and chroot overhead.
            let run_result = tokio::time::timeout(
                std::time::Duration::from_millis(time_limit + 500),
                child.wait(), 
            ).await;

            let elapsed_ms = start_time.elapsed().as_millis() as u64;
            
            let sampled_mem_kb = if let Ok(mem_str) = tokio::fs::read_to_string(&mem_file).await {
                mem_str.trim().parse::<u64>().unwrap_or(0)
            } else {
                0
            };

            let final_time = if elapsed_ms > time_limit { time_limit } else { elapsed_ms };

            let stdout_bytes = stdout_task.await.unwrap_or_default();
            let stderr_bytes = stderr_task.await.unwrap_or_default();

            match run_result {
                Ok(Ok(exit_status)) => { 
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
                        let code = exit_status.code().unwrap_or(0);
                        
                        // GNU time shifts fatal kernel signals by 128
                        let signal = if let Some(sig) = exit_status.signal() {
                            sig
                        } else if code > 128 {
                            code - 128
                        } else {
                            0
                        };
                        
                        match signal {
                            24 => verdict = Verdict::TimeLimitExceeded,  
                            6 => verdict = Verdict::MemoryLimitExceeded,  
                            9 | 11 => { 
                                if sampled_mem_kb >= (problem.memory_limit_mb * 1024).saturating_sub(2048) {
                                    verdict = Verdict::MemoryLimitExceeded;
                                } else if signal == 9 && elapsed_ms >= time_limit {
                                    verdict = Verdict::TimeLimitExceeded;
                                }
                            }
                            _ => {}
                        }

                        let stderr_str = String::from_utf8_lossy(&stderr_bytes).to_string();
                        (index, verdict, Some(stderr_str), final_time, sampled_mem_kb)
                    }
                }
                Ok(Err(e)) => (index, Verdict::InternalError, Some(e.to_string()), final_time, sampled_mem_kb),
                Err(_) => {
                    // Assassinate the entire process group (-pid) so no orphans survive
                    unsafe { kill(-pid, 9); } 
                    (index, Verdict::TimeLimitExceeded, Some("Wall time limit exceeded".into()), final_time, sampled_mem_kb)
                }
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

   // Save the final result permanently to the SQLite database
    // Save final result
    let verdict_string = format!("{:?}", final_verdict);
    let job_id_str = job.id.to_string();

    if let Err(e) = sqlx::query(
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
    .await
    {
        tracing::error!("❌ Failed to save final verdict for job {}: {:?}", job.id, e);
    }

    let _ = fs::remove_dir_all(&workspace).await;
}

async fn update_verdict(state: &Arc<AppState>, job: &Job, verdict: Verdict, message: Option<String>) {
    let verdict_str = format!("{:?}", verdict);
    
    if let Err(e) = sqlx::query("UPDATE submissions SET verdict = ?, message = ? WHERE id = ?")
        .bind(verdict_str)
        .bind(message)
        .bind(job.id.to_string())
        .execute(&state.db_pool)
        .await 
    {
        tracing::error!("❌ Failed to update running verdict for job {}: {:?}", job.id, e);
    }
}