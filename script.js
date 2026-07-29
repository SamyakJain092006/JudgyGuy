const API_BASE = "http://localhost:3000";

let loadedProblems = {};

window.onload = function() {
    fetchProblems();
    renderHistory();
    
    // Auth Guard: Redirect to auth.html if not logged in
    setTimeout(() => {
        if(window.firebaseAuth && window.fbOnAuthStateChanged) {
            window.fbOnAuthStateChanged(window.firebaseAuth, (user) => {
                if (user) {
                    // Display the custom username (or fallback to email)
                    document.getElementById('userDisplayName').textContent = user.displayName || user.email.split('@')[0];
                } else {
                    window.location.href = "auth.html"; // KICK UNAUTHENTICATED USERS OUT
                }
            });
        }
    }, 500); 
};

window.handleLogout = async () => {
    try {
        await window.fbSignOut(window.firebaseAuth);
        window.location.href = "auth.html";
    } catch (e) {
        alert(`Logout Error: ${e.message}`);
    }
};

function handleFileUpload(event) {
    const file = event.target.files[0];
    if (!file) return;
    const reader = new FileReader();
    reader.onload = function(e) {
        document.getElementById('sourceCode').value = e.target.result;
    };
    reader.readAsText(file);
}

async function submitCode() {
    const problemId = document.getElementById('problemId').value;
    const language = document.getElementById('language').value;
    const sourceCode = document.getElementById('sourceCode').value;
    const submitBtn = document.getElementById('submitBtn');
    const resultOutput = document.getElementById('resultOutput');
    const statusBadge = document.getElementById('statusBadge');
    
    submitBtn.disabled = true;
    submitBtn.textContent = "Evaluating...";
    resultOutput.textContent = "Sending code to backend...";
    statusBadge.style.display = 'none';

    let token = null;
    let currentUser = "Anonymous";
    
    if (window.firebaseAuth && window.firebaseAuth.currentUser) {
        // Force refresh the token so the backend gets the newly updated displayName immediately after registration
        token = await window.firebaseAuth.currentUser.getIdToken(true);
        currentUser = window.firebaseAuth.currentUser.displayName || window.firebaseAuth.currentUser.email.split('@')[0];
    }

    const headers = { 'Content-Type': 'application/json' };
    if (token) headers['Authorization'] = `Bearer ${token}`;

    try {
        const response = await fetch(`${API_BASE}/submit`, {
            method: 'POST',
            headers: headers,
            body: JSON.stringify({ problem_id: problemId, language: language, source_code: sourceCode })
        });

        if (!response.ok) throw new Error(`Server error: ${response.status}`);
        const data = await response.json();
        pollStatus(data.id, problemId, language, currentUser);

    } catch (error) {
        resultOutput.textContent = `Connection Error: ${error.message}`;
        submitBtn.disabled = false;
        submitBtn.textContent = "Run Evaluation";
    }
}

function pollStatus(jobId, problemId, language, currentUser) {
    const statusBadge = document.getElementById('statusBadge');
    const resultOutput = document.getElementById('resultOutput');
    const metricTime = document.getElementById('metricTime');
    const metricMemory = document.getElementById('metricMemory');
    const submitBtn = document.getElementById('submitBtn');

    const interval = setInterval(async () => {
        try {
            const res = await fetch(`${API_BASE}/status/${jobId}`);
            if (!res.ok) return;

            const result = await res.json();

            statusBadge.style.display = 'inline-block';
            statusBadge.className = `status-badge status-${result.verdict}`;
            statusBadge.textContent = result.verdict;

            let timeDisplay = "-- ms";
            if (result.time_ms !== null && result.time_ms !== undefined) {
                timeDisplay = `${result.time_ms} ms`;
                metricTime.textContent = timeDisplay;
            }

            let memDisplay = "-- MB";
            if (result.memory_kb !== null && result.memory_kb !== undefined && result.memory_kb > 0) {
                memDisplay = `${(result.memory_kb / 1024).toFixed(2)} MB`;
                metricMemory.textContent = memDisplay;
            } else if (result.verdict === 'CompileError') {
                memDisplay = '-';
                metricMemory.textContent = memDisplay;
            }

            if (result.verdict !== 'Pending' && result.verdict !== 'Running') {
                clearInterval(interval);
                submitBtn.disabled = false;
                submitBtn.textContent = "Run Evaluation";

                if (result.verdict === 'Accepted') {
                    resultOutput.textContent = "All test cases passed successfully!";
                } else if (result.failed_test) {
                    resultOutput.textContent = `❌ Failed on Test Case #${result.failed_test}\n\nDetails: ${result.message || ''}`;
                } else {
                    resultOutput.textContent = result.message || "Execution failed.";
                }

                saveAttempt({
                    id: jobId.substring(0, 8),
                    timestamp: new Date().toLocaleTimeString([], {hour: '2-digit', minute:'2-digit', second:'2-digit'}),
                    // Prioritize the name returned by the Rust backend, fallback to the frontend's known user
                    who: result.user_name || currentUser,
                    problem: problemId,
                    lang: language,
                    verdict: result.verdict === 'Accepted' ? 'Accepted' : (result.failed_test ? `${result.verdict} (Test ${result.failed_test})` : result.verdict),
                    time: timeDisplay,
                    memory: memDisplay
                });
            }
        } catch (e) {
            console.error("Polling error:", e);
        }
    }, 500);
}

function saveAttempt(attempt) {
    let history = JSON.parse(localStorage.getItem('judgy_history') || '[]');
    history.unshift(attempt);
    if (history.length > 15) history.pop();
    localStorage.setItem('judgy_history', JSON.stringify(history));
    renderHistory();
}

function renderHistory() {
    const historyList = document.getElementById('historyList');
    const history = JSON.parse(localStorage.getItem('judgy_history') || '[]');

    if (history.length === 0) {
        historyList.innerHTML = `<tr><td colspan="8" style="text-align: center; color: var(--text-muted); padding: 2rem;">No prior attempts recorded.</td></tr>`;
        return;
    }

    historyList.innerHTML = history.map(item => `
        <tr>
            <td class="id-text">#${item.id || '---'}</td>
            <td>${item.timestamp || '-'}</td>
            <td><strong>${item.who || 'Anonymous'}</strong></td>
            <td>${item.problem || '-'}</td>
            <td>${item.lang || '-'}</td>
            <td class="verdict-text verdict-${item.verdict.split(' ')[0]}">${item.verdict || '-'}</td>
            <td>${item.time || '-'}</td>
            <td>${item.memory || '-'}</td>
        </tr>
    `).join('');
}

async function fetchProblems() {
    try {
        const res = await fetch(`${API_BASE}/problems`);
        const problems = await res.json();
        
        const select = document.getElementById('problemId');
        select.innerHTML = '';
        loadedProblems = {};

        problems.forEach(p => {
            loadedProblems[p.id] = p;
            const option = document.createElement('option');
            option.value = p.id;
            option.textContent = p.title;
            select.appendChild(option);
        });

        updateProblemDetails();
    } catch (e) {
        console.error("Failed to fetch problems:", e);
    }
}

function updateProblemDetails() {
    const selectedId = document.getElementById('problemId').value;
    const p = loadedProblems[selectedId];
    if (!p) return;

    document.getElementById('probTitle').textContent = p.title;
    document.getElementById('probDesc').textContent = p.description;
    document.getElementById('probTime').textContent = `${p.time_limit_ms} ms`;
    document.getElementById('probMem').textContent = `${p.memory_limit_mb} MB`;
}

async function submitNewProblem() {
    const id = document.getElementById('newProbId').value;
    const title = document.getElementById('newProbTitle').value;
    const description = document.getElementById('newProbDesc').value;
    const time_limit_ms = parseInt(document.getElementById('newProbTime').value);
    const memory_limit_mb = parseInt(document.getElementById('newProbMem').value);
    let test_cases = [];

    try {
        test_cases = JSON.parse(document.getElementById('newProbTestCases').value);
    } catch (e) {
        return alert("Invalid JSON in Test Cases field");
    }

    if (!id || !title) return alert("Fill all problem details");

    try {
        const res = await fetch(`${API_BASE}/problems`, {
            method: 'POST',
            headers: { 'Content-Type': 'application/json' },
            body: JSON.stringify({ id, title, description, time_limit_ms, memory_limit_mb, test_cases })
        });

        if (!res.ok) throw new Error(await res.text());

        alert("Problem uploaded successfully!");
        fetchProblems(); // Refresh problem dropdown
    } catch (e) {
        alert(`Error uploading problem: ${e.message}`);
    }
}