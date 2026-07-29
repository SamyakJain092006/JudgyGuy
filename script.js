const API_BASE = "http://localhost:3000";

// Load history from localStorage on startup
window.onload = function() {
    renderHistory();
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
    const metricTime = document.getElementById('metricTime');
    const metricMemory = document.getElementById('metricMemory');

    submitBtn.disabled = true;
    submitBtn.textContent = "Evaluating...";
    resultOutput.textContent = "Sending code to backend queue...";
    statusBadge.style.display = 'none';
    metricTime.textContent = "-- ms";
    metricMemory.textContent = "Normal";

    try {
        const response = await fetch(`${API_BASE}/submit`, {
            method: 'POST',
            headers: { 'Content-Type': 'application/json' },
            body: JSON.stringify({ problem_id: problemId, language: language, source_code: sourceCode })
        });

        if (!response.ok) {
            throw new Error(`Server error: ${response.status}`);
        }

        const data = await response.json();
        
        // Pass language down to pollStatus
        pollStatus(data.id, problemId, language);

    } catch (error) {
        resultOutput.textContent = `Connection Error: ${error.message}\nEnsure the Rust server is running.`;
        submitBtn.disabled = false;
        submitBtn.textContent = "Run Evaluation";
    }
}

function pollStatus(jobId, problemId, language) {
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

            let memDisplay = 'Within Limits';
            if (result.verdict === 'MemoryLimitExceeded') {
                memDisplay = 'Exceeded';
                metricMemory.textContent = memDisplay;
            } else if (result.verdict === 'TimeLimitExceeded') {
                memDisplay = 'Timeout';
                metricMemory.textContent = memDisplay;
            } else if (result.verdict === 'CompileError') {
                memDisplay = '-';
                metricMemory.textContent = memDisplay;
            }

            if (result.verdict !== 'Pending' && result.verdict !== 'Running') {
                clearInterval(interval);
                submitBtn.disabled = false;
                submitBtn.textContent = "Run Evaluation";

                resultOutput.textContent = result.message || "Execution completed successfully with no errors.";

                // Compile data for the new table format
                saveAttempt({
                    id: jobId.substring(0, 8), // Short UUID
                    timestamp: new Date().toLocaleTimeString([], {hour: '2-digit', minute:'2-digit', second:'2-digit'}),
                    who: "Anonymous",          // Placeholder for username
                    problem: problemId,
                    lang: language,
                    verdict: result.verdict,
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
    if (history.length > 15) history.pop(); // Keep last 15 entries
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
            <td>${item.who || 'Anonymous'}</td>
            <td>${item.problem || '-'}</td>
            <td>${item.lang || '-'}</td>
            <td class="verdict-text verdict-${item.verdict}">${item.verdict || '-'}</td>
            <td>${item.time || '-'}</td>
            <td>${item.memory || '-'}</td>
        </tr>
    `).join('');
}