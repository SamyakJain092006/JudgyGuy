const API_BASE = "http://localhost:3000";

window.onload = function() {
    renderHistory();
    
    // Firebase Auth State Listener
    setTimeout(() => {
        if(window.firebaseAuth && window.fbOnAuthStateChanged) {
            window.fbOnAuthStateChanged(window.firebaseAuth, (user) => {
                if (user) {
                    document.getElementById('loggedOutView').style.display = 'none';
                    document.getElementById('loggedInView').style.display = 'block';
                    // Use the part before the @ in the email as the display name
                    document.getElementById('userDisplayName').textContent = user.email.split('@')[0];
                } else {
                    document.getElementById('loggedOutView').style.display = 'block';
                    document.getElementById('loggedInView').style.display = 'none';
                }
            });
        } else {
            console.warn("Firebase SDK not loaded yet.");
        }
    }, 500); 
};

async function handleRegister() {
    const email = document.getElementById('authEmail').value;
    const password = document.getElementById('authPassword').value;
    if (!email || !password) return alert("Please fill in both email and password.");

    try {
        await window.fbCreateUser(window.firebaseAuth, email, password);
        alert("Registered and logged in successfully!");
    } catch (e) {
        alert(`Registration Error: ${e.message}`);
    }
}

async function handleLogin() {
    const email = document.getElementById('authEmail').value;
    const password = document.getElementById('authPassword').value;
    if (!email || !password) return alert("Please fill in both email and password.");

    try {
        await window.fbSignIn(window.firebaseAuth, email, password);
    } catch (e) {
        alert(`Login Error: ${e.message}`);
    }
}

async function handleLogout() {
    try {
        await window.fbSignOut(window.firebaseAuth);
    } catch (e) {
        alert(`Logout Error: ${e.message}`);
    }
}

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
    const metricTime = document.getElementById('metricTime');
    const metricMemory = document.getElementById('metricMemory');

    submitBtn.disabled = true;
    submitBtn.textContent = "Evaluating...";
    resultOutput.textContent = "Sending code to backend queue...";
    statusBadge.style.display = 'none';
    metricTime.textContent = "-- ms";
    metricMemory.textContent = "-- MB";

    // 1. Fetch Firebase Auth Token dynamically
    let token = null;
    let currentUser = "Anonymous";
    
    if (window.firebaseAuth && window.firebaseAuth.currentUser) {
        token = await window.firebaseAuth.currentUser.getIdToken();
        currentUser = window.firebaseAuth.currentUser.email.split('@')[0];
    }

    // 2. Attach token to headers
    const headers = { 'Content-Type': 'application/json' };
    if (token) {
        headers['Authorization'] = `Bearer ${token}`;
    }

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
        resultOutput.textContent = `Connection Error: ${error.message}\nEnsure the Rust server is running.`;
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