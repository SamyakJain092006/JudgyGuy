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
                    // Update username display
                    document.getElementById('userDisplayName').textContent = user.displayName || user.email.split('@')[0];
                    
                    // Show Admin Button specifically for you
                    if (user.email === "samyakjain092006@gmail.com") {
                        const adminBtn = document.getElementById('adminBtn');
                        if (adminBtn) adminBtn.style.display = 'inline-block';
                    }
                } else {
                    window.location.href = "auth.html"; // Kick out unauthenticated users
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

async function fetchProblems() {
    try {
        const res = await fetch(`${API_BASE}/problems`);
        if (!res.ok) throw new Error("Failed to fetch");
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
        document.getElementById('probDesc').textContent = "Failed to connect to Rust backend. Is cargo run active?";
    }
}

window.updateProblemDetails = function() {
    const selectedId = document.getElementById('problemId').value;
    const p = loadedProblems[selectedId];
    if (!p) return;

    document.getElementById('probTitle').textContent = p.title;
    document.getElementById('probDesc').textContent = p.description;
    document.getElementById('probTime').textContent = `${p.time_limit_ms} ms`;
    document.getElementById('probMem').textContent = `${p.memory_limit_mb} MB`;
};

window.handleFileUpload = function(event) {
    const file = event.target.files[0];
    if (!file) return;
    const reader = new FileReader();
    reader.onload = function(e) {
        document.getElementById('sourceCode').value = e.target.result;
    };
    reader.readAsText(file);
};

window.submitCode = async function() {
    console.log("BUTTON CLICKED! Starting submission process...");
    
    const problemId = document.getElementById('problemId').value;
    const language = document.getElementById('language').value;
    const sourceCode = document.getElementById('sourceCode').value;
    const submitBtn = document.getElementById('submitBtn');
    const resultOutput = document.getElementById('resultOutput');
    const statusBadge = document.getElementById('statusBadge');
    const metricTime = document.getElementById('metricTime');
    const metricMemory = document.getElementById('metricMemory');
    
    // NEW: Prevent submission if no problem is selected (e.g., database is empty)
    if (!problemId) {
        alert("Error: No problem selected. Please create a problem in the Admin Panel first.");
        return; 
    }

    // 1. Disable button and update UI
    submitBtn.disabled = true;
    submitBtn.textContent = "Evaluating...";
    resultOutput.textContent = "Authenticating and sending code to backend queue...";
    statusBadge.style.display = 'none';
    metricTime.textContent = "-- ms";
    metricMemory.textContent = "-- MB";

    // 2. Put EVERYTHING inside the try...catch block
    try {
        let token = null;
        let currentUser = "Anonymous";
        
        // Fetch the token inside the try block so if it fails, it gets caught!
        if (window.firebaseAuth && window.firebaseAuth.currentUser) {
            token = await window.firebaseAuth.currentUser.getIdToken(true);
            currentUser = window.firebaseAuth.currentUser.displayName || window.firebaseAuth.currentUser.email.split('@')[0];
        }

        const headers = { 'Content-Type': 'application/json' };
        if (token) headers['Authorization'] = `Bearer ${token}`;

        const response = await fetch(`${API_BASE}/submissions`, {
            method: 'POST',
            headers: headers,
            body: JSON.stringify({ 
                problemId: problemId, 
                language: language, 
                sourceCode: sourceCode,
                userName: currentUser 
            })
        });

        if (!response.ok) {
            const errorText = await response.text(); 
            throw new Error(`Status ${response.status}: ${errorText}`);
        }
        
        const data = await response.json();
        
        // Start polling for results
        pollStatus(data.jobId, problemId, language, currentUser);

    } catch (error) {
        // 3. If ANYTHING fails (Firebase, Network, Backend), this will now catch it and fix the UI
        console.error("Submission Error:", error);
        resultOutput.textContent = `Error:\n${error.message}\n\nCheck your backend terminal (cargo run) to see if it crashed.`;
        
        // RE-ENABLE THE BUTTON!
        submitBtn.disabled = false;
        submitBtn.textContent = "Run Evaluation";
    }
};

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
            // CHANGED: time_ms to timeMs
            if (result.timeMs !== null && result.timeMs !== undefined) {
                timeDisplay = `${result.timeMs} ms`;
                metricTime.textContent = timeDisplay;
            }

            let memDisplay = "-- MB";
            // CHANGED: memory_kb to memoryKb
            if (result.memoryKb !== null && result.memoryKb !== undefined && result.memoryKb > 0) {
                memDisplay = `${(result.memoryKb / 1024).toFixed(2)} MB`;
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
                // CHANGED: failed_test to failedTest
                } else if (result.failedTest) {
                    resultOutput.textContent = `❌ Failed on Test Case #${result.failedTest}\n\nDetails: ${result.message || ''}`;
                } else {
                    resultOutput.textContent = result.message || "Execution failed.";
                }

                saveAttempt({
                    id: jobId.substring(0, 8),
                    timestamp: new Date().toLocaleTimeString([], {hour: '2-digit', minute:'2-digit', second:'2-digit'}),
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

// NEW: Foolproof event listener that completely blocks page reloads
document.getElementById('submitBtn').addEventListener('click', (event) => {
    event.preventDefault(); // 1. Stop any phantom page reloads
    console.log("Button click successfully intercepted!"); // 2. Prove the click works
    
    // 3. Trigger your main function manually
    window.submitCode(); 
});