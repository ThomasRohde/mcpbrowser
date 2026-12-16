const DEFAULT_SERVER = "http://127.0.0.1:47891";

const urlInput = document.getElementById("handoff-url");
const tokenInput = document.getElementById("handoff-token");
const syncAllBtn = document.getElementById("sync-all-btn");
const sendTabBtn = document.getElementById("send-tab-btn");
const connPill = document.getElementById("conn-pill");
const statusEl = document.getElementById("status");
const tabTitleEl = document.getElementById("tab-title");
const tabUrlEl = document.getElementById("tab-url");

let activeTab = null;

function setStatus(text, kind = "") {
  statusEl.textContent = text;
  statusEl.className = kind;
}

function normalizeBaseUrl(raw) {
  let u = (raw || DEFAULT_SERVER).trim().replace(/\/+$/, "");
  u = u.replace(/\/(handoff|sync-cookies|health)$/i, "");
  return u || DEFAULT_SERVER;
}

function mapSameSite(raw) {
  if (raw === "no_restriction") return "none";
  if (raw === "strict") return "strict";
  return "lax";
}

function convertCookie(c) {
  return {
    name: c.name,
    value: c.value,
    domain: c.domain,
    path: c.path || "/",
    expiresUnix: typeof c.expirationDate === "number" ? c.expirationDate : null,
    isHttpOnly: Boolean(c.httpOnly),
    isSecure: Boolean(c.secure),
    sameSite: mapSameSite(c.sameSite),
  };
}

async function checkHealth(baseUrl) {
  try {
    const resp = await fetch(`${baseUrl}/health`, { method: "GET" });
    if (resp.ok) {
      connPill.textContent = "mcpbrowser Online";
      connPill.className = "pill online";
      return true;
    }
  } catch (_) {}
  connPill.textContent = "mcpbrowser Offline";
  connPill.className = "pill";
  return false;
}

async function init() {
  const saved = await chrome.storage.local.get(["handoffUrl", "handoffToken"]);
  const baseUrl = normalizeBaseUrl(saved.handoffUrl || DEFAULT_SERVER);
  urlInput.value = baseUrl;
  if (saved.handoffToken) tokenInput.value = saved.handoffToken;

  checkHealth(baseUrl);

  const tabs = await chrome.tabs.query({ active: true, currentWindow: true });
  activeTab = tabs[0] || null;
  if (activeTab && activeTab.url) {
    tabTitleEl.textContent = activeTab.title || "Active Tab";
    tabUrlEl.textContent = activeTab.url;
  } else {
    tabTitleEl.textContent = "No active web tab detected";
    sendTabBtn.disabled = true;
  }
}

syncAllBtn.addEventListener("click", async () => {
  const baseUrl = normalizeBaseUrl(urlInput.value);
  const handoffToken = tokenInput.value.trim();

  if (!handoffToken) {
    setStatus("Paste the Pairing Token from mcpbrowser Settings first (saved once).", "err");
    return;
  }

  await chrome.storage.local.set({ handoffUrl: baseUrl, handoffToken });
  syncAllBtn.disabled = true;
  sendTabBtn.disabled = true;
  setStatus("Collecting all Edge login cookies...");

  try {
    const rawCookies = await chrome.cookies.getAll({});
    const cookies = rawCookies.map(convertCookie);
    setStatus(`Transferring ${cookies.length} cookies to mcpbrowser...`);

    const resp = await fetch(`${baseUrl}/sync-cookies`, {
      method: "POST",
      headers: {
        "Content-Type": "application/json",
        Authorization: `Bearer ${handoffToken}`,
      },
      body: JSON.stringify({ cookies }),
    });

    const data = await resp.json().catch(() => ({}));
    if (!resp.ok || !data.ok) {
      throw new Error(data.error || `HTTP ${resp.status}`);
    }

    connPill.textContent = "mcpbrowser Online";
    connPill.className = "pill online";
    setStatus(data.message || `Synced ${cookies.length} Edge login cookies!`, "ok");
  } catch (err) {
    setStatus(`Sync failed: ${err.message}`, "err");
  } finally {
    syncAllBtn.disabled = false;
    sendTabBtn.disabled = !activeTab || !activeTab.url;
  }
});

sendTabBtn.addEventListener("click", async () => {
  const baseUrl = normalizeBaseUrl(urlInput.value);
  const handoffToken = tokenInput.value.trim();

  if (!handoffToken) {
    setStatus("Paste the Pairing Token from mcpbrowser Settings first (saved once).", "err");
    return;
  }
  if (!activeTab || !activeTab.url || !/^https?:\/\//i.test(activeTab.url)) {
    setStatus("Only http:// and https:// tabs can be handed off.", "err");
    return;
  }

  await chrome.storage.local.set({ handoffUrl: baseUrl, handoffToken });
  syncAllBtn.disabled = true;
  sendTabBtn.disabled = true;
  setStatus("Sending active tab & cookies to mcpbrowser...");

  try {
    const rawCookies = await chrome.cookies.getAll({ url: activeTab.url });
    const cookies = rawCookies.map(convertCookie);

    const resp = await fetch(`${baseUrl}/handoff`, {
      method: "POST",
      headers: {
        "Content-Type": "application/json",
        Authorization: `Bearer ${handoffToken}`,
      },
      body: JSON.stringify({
        url: activeTab.url,
        cookies,
      }),
    });

    const data = await resp.json().catch(() => ({}));
    if (!resp.ok || !data.ok) {
      throw new Error(data.error || `HTTP ${resp.status}`);
    }

    setStatus(data.message || `Sent tab + ${cookies.length} cookies to mcpbrowser!`, "ok");
  } catch (err) {
    setStatus(`Handoff failed: ${err.message}`, "err");
  } finally {
    syncAllBtn.disabled = false;
    sendTabBtn.disabled = false;
  }
});

init();
