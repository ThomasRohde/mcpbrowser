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
  u = u.replace(/\/(handoff|sync-cookies|health|challenge)$/i, "");
  return u || DEFAULT_SERVER;
}

function randomNonceHex(byteCount = 16) {
  const bytes = new Uint8Array(byteCount);
  crypto.getRandomValues(bytes);
  return Array.from(bytes, (b) => b.toString(16).padStart(2, "0")).join("");
}

async function computeHmacSha256Hex(secret, message) {
  const enc = new TextEncoder();
  const key = await crypto.subtle.importKey(
    "raw",
    enc.encode(secret),
    { name: "HMAC", hash: "SHA-256" },
    false,
    ["sign"]
  );
  const sig = await crypto.subtle.sign("HMAC", key, enc.encode(message));
  return Array.from(new Uint8Array(sig), (b) => b.toString(16).padStart(2, "0")).join("");
}

function constantTimeEqualHex(a, b) {
  if (typeof a !== "string" || typeof b !== "string" || a.length !== b.length) {
    return false;
  }
  let diff = 0;
  for (let i = 0; i < a.length; i++) {
    diff |= a.charCodeAt(i) ^ b.charCodeAt(i);
  }
  return diff === 0;
}

/**
 * Cryptographically verifies that the server listening at `baseUrl` possesses our
 * shared pairing token via HMAC-SHA256 over a fresh random nonce BEFORE we ever
 * transmit the Bearer token or any Edge cookies.
 */
async function verifyServerIdentity(baseUrl, handoffToken) {
  const nonce = randomNonceHex(16);
  const resp = await fetch(`${baseUrl}/challenge?nonce=${encodeURIComponent(nonce)}`, {
    method: "GET",
  });
  if (!resp.ok) {
    throw new Error(
      `Server at ${baseUrl} rejected identity challenge (HTTP ${resp.status}) — refusing to send cookies.`
    );
  }
  const data = await resp.json().catch(() => null);
  if (!data || !data.ok || data.app !== "mcpbrowser" || typeof data.proof !== "string") {
    throw new Error(
      `Server at ${baseUrl} did not return a valid mcpbrowser identity challenge — refusing to send cookies.`
    );
  }
  const expected = await computeHmacSha256Hex(handoffToken, nonce);
  if (!constantTimeEqualHex(data.proof.toLowerCase(), expected)) {
    throw new Error(
      `Server at ${baseUrl} failed pairing-token verification — refusing to send cookies! Check your Pairing Token & Server URL in mcpbrowser Settings.`
    );
  }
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

async function checkHealth(baseUrl, handoffToken = "") {
  try {
    const nonce = randomNonceHex(16);
    const resp = await fetch(`${baseUrl}/challenge?nonce=${encodeURIComponent(nonce)}`, {
      method: "GET",
    });
    if (resp.ok) {
      const data = await resp.json().catch(() => null);
      if (data && data.ok && data.app === "mcpbrowser" && typeof data.proof === "string") {
        if (handoffToken) {
          const expected = await computeHmacSha256Hex(handoffToken, nonce);
          if (constantTimeEqualHex(data.proof.toLowerCase(), expected)) {
            connPill.textContent = "mcpbrowser Verified";
            connPill.className = "pill online";
            return true;
          }
          connPill.textContent = "Token Mismatch";
          connPill.className = "pill";
          return false;
        }
        connPill.textContent = "mcpbrowser Detected";
        connPill.className = "pill online";
        return true;
      }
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
  const savedToken = (saved.handoffToken || "").trim();
  if (savedToken) tokenInput.value = savedToken;

  checkHealth(baseUrl, savedToken);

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
  setStatus("Verifying mcpbrowser server identity...");

  try {
    await verifyServerIdentity(baseUrl, handoffToken);
    setStatus("Collecting all Edge login cookies...");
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

    connPill.textContent = "mcpbrowser Verified";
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
  setStatus("Verifying mcpbrowser server identity...");

  try {
    await verifyServerIdentity(baseUrl, handoffToken);
    setStatus("Sending active tab & cookies to mcpbrowser...");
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

    connPill.textContent = "mcpbrowser Verified";
    connPill.className = "pill online";
    setStatus(data.message || `Sent tab + ${cookies.length} cookies to mcpbrowser!`, "ok");
  } catch (err) {
    setStatus(`Handoff failed: ${err.message}`, "err");
  } finally {
    syncAllBtn.disabled = false;
    sendTabBtn.disabled = false;
  }
});

init();
