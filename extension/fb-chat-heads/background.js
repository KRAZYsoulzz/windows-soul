// Windows Soul Chat Heads — MV3 service worker
// Keeps a single Condvar-backed HTTP long-poll open to 127.0.0.1:47891 for <5ms inline replies.
const BRIDGE = "http://127.0.0.1:47891";
let polling = false;

async function findFacebookTab() {
  const tabs = await chrome.tabs.query({
    url: ["https://www.facebook.com/*", "https://facebook.com/*"],
  });
  if (!tabs.length) return null;
  return (
    tabs.find((t) => (t.url || "").includes("/messages")) ||
    tabs.find((t) => t.active) ||
    tabs[0]
  );
}

async function ack(replyId, ok, error = "") {
  try {
    await fetch(`${BRIDGE}/ack`, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ reply_id: replyId, ok, error }),
    });
  } catch {
    // Bridge restarting or closed.
  }
}

async function handleReply(reply) {
  const tab = await findFacebookTab();
  if (!tab || !tab.id) {
    await ack(reply.id, false, "Open facebook.com/messages in your browser");
    return;
  }
  try {
    const res = await chrome.tabs.sendMessage(tab.id, {
      type: "SEND_REPLY",
      reply,
    });
    if (res && res.ok) {
      await ack(reply.id, true);
    } else {
      await ack(reply.id, false, (res && res.error) || "Could not locate Messenger composer");
    }
  } catch (err) {
    await ack(reply.id, false, "Refresh your Facebook tab once to connect");
  }
}

async function focusFacebookTab() {
  const tab = await findFacebookTab();
  if (!tab || !tab.id) return;
  try {
    await chrome.tabs.update(tab.id, { active: true });
    if (tab.windowId != null) {
      await chrome.windows.update(tab.windowId, { focused: true });
    }
  } catch {
    // Ignore focus errors.
  }
}

async function pollLoop() {
  if (polling) return;
  polling = true;
  while (true) {
    try {
      const res = await fetch(`${BRIDGE}/poll?wait=25`, { cache: "no-store" });
      if (!res.ok) throw new Error(`HTTP ${res.status}`);
      const data = await res.json();
      if (data.focus) await focusFacebookTab();
      if (data.reply) await handleReply(data.reply);
    } catch {
      // Windows Soul not running yet — back off cleanly.
      await new Promise((r) => setTimeout(r, 2500));
    }
  }
}

chrome.runtime.onMessage.addListener((msg, _sender, sendResponse) => {
  if (msg?.type === "SYNC_THREADS") {
    fetch(`${BRIDGE}/sync`, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ threads: msg.threads }),
    })
      .then((res) => sendResponse({ ok: res.ok }))
      .catch(() => sendResponse({ ok: false }));
    return true;
  } else if (msg?.type === "NEW_MESSAGE") {
    fetch(`${BRIDGE}/message`, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(msg.payload),
    })
      .then((res) => sendResponse({ ok: res.ok }))
      .catch(() => sendResponse({ ok: false }));
    return true;
  }
  return false;
});

chrome.runtime.onStartup.addListener(pollLoop);
chrome.runtime.onInstalled.addListener(pollLoop);
pollLoop();
