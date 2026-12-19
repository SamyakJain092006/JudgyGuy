# JudgyGuy

JudgyGuy is a small online judge I built in Rust. You submit C++ code, it gets queued, compiled, run against a problem's test cases inside a locked-down process, and you get back a verdict along with the time and memory your solution used.

It's built on Axum and Tokio for the server, SQLite for storage, and plain Linux primitives (`chroot`, `setrlimit`, process groups) for the sandbox. The frontend is just HTML, CSS and vanilla JS, with Firebase handling sign-in.

## How it works

```mermaid
flowchart TD
    Client[Browser] -->|POST /submissions| API[Axum API]
    API -->|save as Pending| DB[(SQLite, WAL mode)]
    API -->|push job| Queue[Tokio channel]
    Queue --> Worker[Worker task]
    Worker -->|write main.cpp| Workspace["/tmp/judge_env_&lt;jobId&gt;/"]
    Workspace -->|g++ -std=c++17 -static| Binary[solution]

    subgraph Sandbox
        Binary -->|chroot + setrlimit + /usr/bin/time| Run[Run each test case]
    end

    Run -->|verdict, time, peak memory| Worker
    Worker -->|update result| DB
    Client -->|poll GET /status/:id| API
```

1. A submission comes in, gets a UUID, is stored as `Pending`, and is pushed onto an in-memory job queue. The API answers right away with the job ID.
2. A worker picks it up, writes the source to a fresh folder under `/tmp`, and compiles it with `g++ -std=c++17 -static`. The binary is static because it has to run inside an empty `chroot` with no libraries.
3. Each test case runs in its own process, as `nobody`, chrooted into that folder, with limits on memory, CPU time, file size and core dumps. A semaphore keeps at most 5 programs running at once across the whole server.
4. `/usr/bin/time` records the peak memory (max RSS). A wall-clock timeout kills the whole process group if the program hangs, so nothing is left running behind it.
5. The first failing test decides the verdict. The result, the slowest time, the highest memory and the failing test number go back into SQLite, and the temp folder is deleted.

The frontend just keeps polling `/status/:id` until the verdict is final.

## Verdicts

| Verdict | Meaning |
| :--- | :--- |
| `Accepted` | Output matched the expected output on every test case. |
| `WrongAnswer` | Output didn't match. The message shows what was expected and what was produced. |
| `CompileError` | `g++` failed. The compiler output is saved as the message. |
| `TimeLimitExceeded` | Took longer than the problem's `time_limit_ms`. |
| `MemoryLimitExceeded` | Went over the problem's `memory_limit_mb`. |
| `RuntimeError` | Crashed or exited with a non-zero code (segfault, abort, etc.). |
| `InternalError` | Something went wrong on the judge's side (filesystem, missing compiler, unknown problem). |

While a submission is being judged it shows as `Pending` and then `Running`.

## Project layout

```text
JudgyGuy/
├── src/
│   ├── main.rs        # Server setup, DB tables, routes, job queue
│   ├── handlers.rs    # API handlers and Firebase token parsing
│   ├── worker.rs      # Compiling, sandboxing, running and judging
│   ├── models.rs      # Request/response structs and the Verdict enum
│   └── state.rs       # Shared state (DB pool, queue, semaphore)
├── index.html         # Problem list and code submission page
├── auth.html          # Sign-in page
├── admin.html         # Add, edit and delete problems
├── script.js          # Frontend logic
├── style.css
└── Cargo.toml
```

## Running it locally

You'll need Linux (WSL2 works too) and root access, because the sandbox uses `chroot`.

### 1. Install dependencies

```bash
sudo apt update
sudo apt install build-essential time sqlite3
```

Install Rust through [rustup](https://rustup.rs). The project uses the 2024 edition, so you need Rust 1.85 or newer.

`build-essential` includes the static C++ libraries that `-static` needs. On distros other than Debian or Ubuntu you may need to install them yourself (for example `glibc-static` and `libstdc++-static` on Fedora).

### 2. Build and start the server

```bash
git clone https://github.com/SamyakJain092006/JudgyGuy.git
cd JudgyGuy
cargo build --release
sudo ./target/release/judge_backend
```

Build as your normal user and only run the binary with `sudo`. Running `sudo cargo ...` usually fails because root doesn't have your Rust toolchain.

The server listens on `http://localhost:3000`. On first run it creates `judge_data.db` in the current folder along with the tables it needs. The database is gitignored.

### 3. Open the frontend

Firebase sign-in won't work from a `file://` URL, so serve the folder over HTTP:

```bash
python3 -m http.server 8080
```

Then open `http://localhost:8080`. The frontend expects the API at `http://localhost:3000`. That's set as `API_BASE` in `script.js` and `admin.html`.

## API

All request and response bodies are JSON.

### Problems

| Method | Route | Auth | What it does |
| :--- | :--- | :--- | :--- |
| `GET` | `/problems` | none | List all problems |
| `POST` | `/problems` | admin | Create a problem |
| `PUT` | `/problems/:id` | admin | Update a problem |
| `DELETE` | `/problems/:id` | admin | Delete a problem |

Admin routes need an `Authorization: Bearer <Firebase ID token>` header. Creating or updating a problem looks like this:

```json
{
  "id": "sum_two",
  "title": "Sum of Two Numbers",
  "description": "Read a and b, print a + b.",
  "time_limit_ms": 1000,
  "memory_limit_mb": 256,
  "test_cases": [
    { "input": "2 3", "expected": "5" },
    { "input": "10 -4", "expected": "6" }
  ]
}
```

### Submitting code

`POST /submissions`

```json
{
  "problemId": "sum_two",
  "language": "cpp",
  "sourceCode": "#include <iostream>\nint main() { long long a, b; std::cin >> a >> b; std::cout << a + b; }",
  "userName": "samyak"
}
```

You get back a job ID right away:

```json
{ "success": true, "jobId": "c56a4180-65aa-42ec-a945-5d2cbd18a599" }
```

Only C++17 is supported for now. The `language` field is accepted but not used yet.

### Checking a result

`GET /status/:jobId`

```json
{
  "id": "c56a4180-65aa-42ec-a945-5d2cbd18a599",
  "verdict": "Accepted",
  "timeMs": 4,
  "memoryKb": 1620,
  "failedTest": null,
  "message": null
}
```

`timeMs` and `memoryKb` are the worst values across all test cases. `failedTest` is 1-based.

## Stress testing

I tested accuracy with some Python scripts (using `aiohttp`) that send 500 submissions per failure mode, 5 at a time:

| Failure mode | Expected verdict | Total time | Correct verdicts |
| :--- | :--- | :--- | :--- |
| Memory limit | `MemoryLimitExceeded` | ~58s | 99% |
| Runtime crash | `RuntimeError` | ~80s | 99% |
| Time limit | `TimeLimitExceeded` | ~360s | not measured yet |

The scripts aren't in this repo yet.

## Known limitations

This is a learning project, not something to put on the open internet as is. Things I know about:

- **Firebase tokens aren't verified.** The backend decodes the JWT without checking its signature or expiry, so anyone can forge an admin token. Verifying against Google's public keys is the proper fix.
- **There's one admin, and it's hardcoded.** The admin email lives in `is_admin()` in `src/handlers.rs`. Change it there if you run your own copy.
- **The sandbox is basic.** `chroot` with `setrlimit` and an unprivileged user stops the common problems, but there's no seccomp, no namespaces and no cgroups, so it isn't safe against code written to break out on purpose.
- **Output checking is strict.** Your output is trimmed and then compared exactly to the expected text. Extra spaces or different line breaks inside the output count as a wrong answer.
- **The job queue lives in memory.** If the server restarts, jobs that were still queued are lost and stay `Pending` in the database.

## Tech stack

- **Backend:** Rust, Axum, Tokio, SQLx, `nix`
- **Database:** SQLite in WAL mode
- **Judging:** `g++` (C++17), GNU `time`, `chroot`, `setrlimit`
- **Frontend:** HTML, CSS, vanilla JS, Firebase Auth

## Author

Samyak Jain ([@SamyakJain092006](https://github.com/SamyakJain092006))
