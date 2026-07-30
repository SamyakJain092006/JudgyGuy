# ⚖️ JudgyGuy

A high-performance, asynchronous, sandboxed **Online Judge System** built with **Rust (Axum + Tokio)**, **SQLite (WAL Mode)**, and POSIX process isolation primitives. 

JudgyGuy accepts code submissions, queues jobs asynchronously, compiles C++17 solutions, executes them within isolated process sandboxes, and measures time and peak memory consumption with kernel-level precision.

---

## 🏗️ System Architecture

```mermaid
flowchart TD
    Client[Client / Frontend] -->| POST /submissions | API[Axum REST API]
    API -->| Insert Job | DB[(SQLite Database - WAL Mode)]
    WorkerPool[Tokio Async Worker Pool] -->| Poll/Process Job | DB
    WorkerPool -->| Write Main.cpp | Workspace["/tmp/judge_env_jobId/"]
    Workspace -->| Compile | GXX[g++ Compiler]
    
    subgraph Execution Sandbox
        GXX -->|Executable| Binary["/solution"]
        Binary -->|chroot + setrlimit + /usr/bin/time| Process[Sandboxed Process]
    end

    Process -->|Result & Peak RSS| WorkerPool
    WorkerPool -->|Update Verdict & Metrics| DB
```

---

## 📂 Directory Structure

```text
JudgyGuy/
├── src/                   # Rust backend source code
│   ├── main.rs            # Application entry point & Axum router
│   ├── handlers.rs        # API route handlers & request logic
│   ├── worker.rs          # Background job queue & execution logic
│   ├── state.rs           # Shared application state (DB pools, etc.)
│   └── models.rs          # Data structures and database schemas
├── index.html             # Frontend: Main submission interface
├── admin.html             # Frontend: Admin dashboard
├── auth.html              # Frontend: Authentication page
├── style.css              # Frontend styling
├── script.js              # Frontend logic
├── Cargo.toml             # Rust dependencies and project metadata
├── Cargo.lock             # Locked dependency versions
├── .gitignore             # Git ignore rules (excludes DB and target/)
└── README.md              # Project documentation
```

---

## ✨ Key Features

* **Asynchronous Job Pipeline:** Powered by Rust's `tokio` runtime and `axum` web framework, utilizing concurrency semaphores to regulate system load.
* **Kernel-Level Resource Constraints:** Uses POSIX `setrlimit` calls to enforce strict constraints on:
  * Address space memory (`RLIMIT_AS`)
  * File write size (`RLIMIT_FSIZE`)
  * CPU execution time (`RLIMIT_CPU`)
  * Core dumps (`RLIMIT_CORE`)
* **Process Group Isolation:** Spawns sandboxed processes in isolated process groups (`setpgid`), ensuring no orphan processes survive timed-out executions.
* **Precise Memory & Time Tracking:** Integrates `/usr/bin/time` to capture peak Physical RSS memory usage without background sampling overhead.
* **Concurrent SQLite Handling:** Configured with `WAL` (Write-Ahead Logging) mode and bounded execution pools to handle high-throughput concurrent writes without database locking.

---

## 🚦 Verdicts Supported

| Verdict | Description |
| :--- | :--- |
| **`Accepted`** | Output matches the expected test case output perfectly. |
| **`WrongAnswer`** | Output produced differs from expected test case output. |
| **`CompileError`** | Compilation via `g++` failed (compiler errors captured and stored). |
| **`TimeLimitExceeded`** | Execution exceeded assigned `time_limit_ms`. |
| **`MemoryLimitExceeded`** | Memory footprint exceeded assigned `memory_limit_mb`. |
| **`RuntimeError`** | Program crashed (e.g., Segmentation Fault, Illegal Instruction). |
| **`InternalError`** | System or file system level failure during setup/evaluation. |

---

## 🛠️ Tech Stack

* **Backend:** Rust, Axum, Tokio, SQLx, `nix` crate
* **Database:** SQLite3 (WAL Mode)
* **Execution & Tools:** C++17 (`g++`), GNU `/usr/bin/time`, POSIX `chroot`
* **Frontend:** HTML5, CSS3, Vanilla JavaScript

---

## 🚀 Getting Started

### Prerequisites

Ensure you are running on Linux (or WSL2 on Windows) with root/sudo privileges (required for `chroot` execution):

```bash
# Install GCC compiler and GNU time utility
sudo apt update
sudo apt install build-essential time sqlite3 -y
sudo apt install rustup
```

### Build & Run

1. **Clone the repository:**
   ```bash
   git clone [https://github.com/SamyakJain092006/JudgyGuy.git](https://github.com/SamyakJain092006/JudgyGuy.git)
   cd JudgyGuy
   ```

2. **Configure `.gitignore` & Database:**
   Ensure `judge_data.db` is initialized locally when running cargo.

3. **Run the server:**
   ```bash
   cargo run --release
   ```
   The backend server will launch on `http://localhost:3000`.

---

## 📡 API Reference

### 1. Submit Code
* **Endpoint:** `POST /submissions`
* **Content-Type:** `application/json`

```json
{
  "problemId": "problem_1",
  "language": "cpp",
  "sourceCode": "#include <iostream>\nint main() { std::cout << \"Hello\"; return 0; }",
  "userName": "Admin_User"
}
```

**Response (`200 OK`):**
```json
{
  "jobId": "c56a4180-65aa-42ec-a945-5d2cbd18a599"
}
```

---

## 📊 Benchmarking & Accuracy Testing

JudgyGuy includes automated Python stress test suites using `aiohttp` to measure throughput and accuracy under heavy concurrent load. 

### Accuracy Benchmark Matrix (500 Submissions Each)

| Failure Mode Test | Script | Expected Verdict | Concurrency | Total Time (s) | Pass Rate (%) |
| :--- | :--- | :--- | :--- | :--- | :--- |
| **Time Limit** | `test_tle.py` | `TimeLimitExceeded` | 5 active reqs | *360s* | --% |
| **Memory Limit** | `test_mle.py` | `MemoryLimitExceeded` | 5 active reqs | *58s* | 99% |
| **Runtime Crash** | `test_re.py` | `RuntimeError` | 5 active reqs | *80s* | 99% |

To run a stress test suite locally:
```bash
python3 test_tle.py
```

---

## 👨‍💻 Author

**Samyak Jain** 
* GitHub: [@SamyakJain092006](https://github.com/SamyakJain092006)
