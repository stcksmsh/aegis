// Report a problem, from Settings or a problem card Aegis has no fix for. The agent writes a
// short report with names, file names and ids taken out; the user can change it, then send it
// as a new GitHub issue or an email, or save the whole log to attach. Nothing leaves the
// computer until one of those buttons is clicked, and what is sent is the text as edited.
// Loaded after app.js and passphrase-sheet.js, whose functions these use.

const reportOverlay = document.getElementById("report-overlay");
const reportText = document.getElementById("report-text");
const reportStatus = document.getElementById("report-status");
const SUPPORT_EMAIL = "support.aegis@kostavukicevic.com";
let reportOpener = null;

function showReportStatus(text, failed = false) {
  reportStatus.textContent = text;
  reportStatus.classList.toggle("failed", failed);
}

async function openReport() {
  reportOpener = document.activeElement;
  reportText.value = "";
  showReportStatus(t("working"));
  // Saving needs the desktop app's save dialog.
  document.getElementById("report-save").classList.toggle("hidden", typeof tauriInvoke() !== "function");
  reportOverlay.classList.remove("hidden");
  setBackgroundInert(true);
  reportText.focus();
  try {
    const res = await fetch(`${API}/report`);
    if (!res.ok) throw new Error(`HTTP ${res.status}`);
    // Two empty lines on top, where the user says what happened.
    reportText.value = `\n\n${await res.text()}`;
    reportText.setSelectionRange(0, 0);
    reportText.scrollTop = 0;
    showReportStatus("");
  } catch {
    showReportStatus(t("agent_offline"), true);
  }
}

function closeReport() {
  reportOverlay.classList.add("hidden");
  reportText.value = "";
  setBackgroundInert(false);
  reportOpener?.focus?.();
  reportOpener = null;
}

// `to`: "github" or "email". The agent builds the address (shortening the log part to fit)
// and opens it; it refuses text too long for a link.
async function sendReport(to) {
  try {
    const res = await fetch(`${API}/report/open`, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ to, text: reportText.value }),
    });
    if (!res.ok) return showReportStatus((await res.text()).trim() || t("couldn_t_open_the_web_page"), true);
    // A computer without a mail app opens nothing: the address to write to instead.
    showReportStatus(to === "email" ? t("report_email_hint", { address: SUPPORT_EMAIL }) : t("report_github_hint"));
  } catch {
    showReportStatus(t("agent_offline"), true);
  }
}

async function saveFullLog() {
  const path = await tauriInvoke()("pick_log_file").catch(() => null);
  if (!path) return;
  try {
    const res = await fetch(`${API}/report/save`, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ path }),
    });
    const file = path.split(/[\\/]/).pop();
    if (res.ok) showReportStatus(t("saved_to_file", { file }));
    else showReportStatus((await res.text()).trim() || t("couldn_t_save_file", { file }), true);
  } catch {
    showReportStatus(t("agent_offline"), true);
  }
}

document.getElementById("report-problem").addEventListener("click", openReport);
// The one place Aegis mentions support: a quiet link, opened by the agent.
document.getElementById("support-aegis").addEventListener("click", () =>
  postPlain("/support-page", {}, t("couldn_t_open_the_web_page")),
);
document.getElementById("report-close").addEventListener("click", closeReport);
document.getElementById("report-github").addEventListener("click", () => sendReport("github"));
document.getElementById("report-email").addEventListener("click", () => sendReport("email"));
document.getElementById("report-save").addEventListener("click", saveFullLog);
reportOverlay.addEventListener("keydown", (e) => {
  if (e.key === "Escape") closeReport();
});
