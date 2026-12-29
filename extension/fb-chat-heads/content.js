// Windows Soul Chat Heads — Facebook Web content script
// Uses resilient semantic selectors (aria/role/href) instead of fragile obfuscated CSS classes.
(() => {
  let syncTimer = null;
  let lastSnapshot = "";
  let knownMessages = new Map(); // threadId -> Set<string>

  const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

  function threadIdFromHref(href) {
    if (!href) return "";
    const m = href.match(/\/messages\/(?:e2ee\/)?t\/([^/?#]+)/i);
    return m ? m[1] : "";
  }

  function activeThreadId() {
    return threadIdFromHref(location.pathname);
  }

  function cleanText(s) {
    return (s || "").replace(/\s+/g, " ").trim();
  }

  function extractThreadList() {
    const out = [];
    const seen = new Set();
    const links = document.querySelectorAll('a[href*="/messages/t/"], a[href*="/messages/e2ee/t/"]');
    for (const a of links) {
      const id = threadIdFromHref(a.getAttribute("href") || "");
      if (!id || seen.has(id)) continue;
      seen.add(id);

      const img = a.querySelector("img");
      const avatar_url = img?.src || "";

      // Pick the strongest human-readable name line.
      const lines = (a.innerText || "")
        .split("\n")
        .map(cleanText)
        .filter((l) => l && l.length < 80 && !/^(\d+\s*(m|h|d|w|y)|Active now|Unread)$/i.test(l));
      const name = lines[0] || img?.alt || "";
      if (!name) continue;

      const unread = /unread/i.test(a.getAttribute("aria-label") || a.innerText || "") ? 1 : 0;
      const preview = lines[1] || "";

      out.push({
        id,
        name,
        avatar_url,
        unread,
        updated_at: Math.floor(Date.now() / 1000),
        messages: preview ? [{ from_me: /^you:/i.test(preview), text: preview.replace(/^you:\s*/i, ""), ts: Math.floor(Date.now() / 1000) }] : [],
      });
      if (out.length >= 10) break;
    }
    return out;
  }

  function extractActiveMessages() {
    const rows = document.querySelectorAll('div[role="row"], div[data-testid="message-container"]');
    const msgs = [];
    for (const row of rows) {
      const bubble = row.querySelector('div[dir="auto"]');
      if (!bubble) continue;
      const text = cleanText(bubble.innerText);
      if (!text || text.length > 1000) continue;

      // Determine sender side by horizontal alignment inside the chat pane or aria label.
      const rowRect = row.getBoundingClientRect();
      const bRect = bubble.getBoundingClientRect();
      const aria = (row.getAttribute("aria-label") || "").toLowerCase();
      const from_me =
        aria.startsWith("you sent") ||
        (rowRect.width > 0 && bRect.left - rowRect.left > rowRect.width * 0.35);

      msgs.push({ from_me, text, ts: Math.floor(Date.now() / 1000) });
    }
    return msgs.slice(-30);
  }

  function syncNow() {
    const threads = extractThreadList();
    const curId = activeThreadId();
    if (curId) {
      const activeMsgs = extractActiveMessages();
      const hit = threads.find((t) => t.id === curId);
      if (hit && activeMsgs.length) {
        hit.messages = activeMsgs;
      } else if (!hit && activeMsgs.length) {
        const header = document.querySelector('h1, h2, [role="main"] span[dir="auto"]');
        threads.unshift({
          id: curId,
          name: cleanText(header?.textContent || "") || "Messenger",
          avatar_url: "",
          unread: 0,
          updated_at: Math.floor(Date.now() / 1000),
          messages: activeMsgs,
        });
      }
      // Track message fingerprints to avoid redundant churn.
      knownMessages.set(curId, new Set(activeMsgs.map((m) => `${m.from_me}:${m.text}`)));
    }
    if (!threads.length) return;
    const snap = JSON.stringify(threads);
    if (snap === lastSnapshot) return;
    lastSnapshot = snap;
    chrome.runtime.sendMessage({ type: "SYNC_THREADS", threads }).catch(() => {});
  }

  function scheduleSync(delay = 220) {
    clearTimeout(syncTimer);
    syncTimer = setTimeout(syncNow, delay);
  }

  async function waitForComposer(timeoutMs = 3000) {
    const start = Date.now();
    while (Date.now() - start < timeoutMs) {
      const box =
        document.querySelector('[role="textbox"][contenteditable="true"][aria-label*="Message" i]') ||
        document.querySelector('[role="main"] [role="textbox"][contenteditable="true"]') ||
        document.querySelector('[role="textbox"][contenteditable="true"]');
      if (box) return box;
      await sleep(80);
    }
    return null;
  }

  async function openThread(threadId, threadName) {
    if (activeThreadId() === threadId) return true;
    const link = document.querySelector(
      `a[href*="/messages/t/${threadId}"], a[href*="/messages/e2ee/t/${threadId}"]`
    );
    if (link) {
      link.click();
      await sleep(300);
      return true;
    }
    if (threadName) {
      const links = document.querySelectorAll('a[href*="/messages/"]');
      for (const a of links) {
        if ((a.innerText || "").toLowerCase().includes(threadName.toLowerCase())) {
          a.click();
          await sleep(300);
          return true;
        }
      }
    }
    // Fallback direct navigation if on facebook.com outside the thread list.
    location.href = `https://www.facebook.com/messages/t/${encodeURIComponent(threadId)}`;
    return false;
  }

  async function sendReply(reply) {
    const ready = await openThread(reply.thread_id, reply.thread_name);
    if (!ready) return { ok: false, error: "Opening thread — try sending again in a second" };
    const box = await waitForComposer(3000);
    if (!box) return { ok: false, error: "Messenger composer not found" };

    box.focus();
    await sleep(30);
    // Use execCommand('insertText') so React / Lexical state updates natively.
    const inserted = document.execCommand("insertText", false, reply.text);
    if (!inserted) {
      box.textContent = reply.text;
      box.dispatchEvent(new InputEvent("input", { bubbles: true, inputType: "insertText", data: reply.text }));
    }
    await sleep(60);

    // Prefer pressing the visible Send button if present, otherwise dispatch Enter.
    const sendBtn = document.querySelector(
      '[aria-label="Press enter to send" i], [aria-label="Send" i][role="button"]'
    );
    if (sendBtn) {
      sendBtn.click();
    } else {
      const evInit = { key: "Enter", code: "Enter", keyCode: 13, which: 13, bubbles: true, cancelable: true };
      box.dispatchEvent(new KeyboardEvent("keydown", evInit));
      box.dispatchEvent(new KeyboardEvent("keypress", evInit));
      box.dispatchEvent(new KeyboardEvent("keyup", evInit));
    }
    scheduleSync(450);
    return { ok: true };
  }

  chrome.runtime.onMessage.addListener((msg, _sender, sendResponse) => {
    if (msg?.type === "SEND_REPLY" && msg.reply) {
      sendReply(msg.reply)
        .then(sendResponse)
        .catch((err) => sendResponse({ ok: false, error: String(err?.message || err) }));
      return true; // keep channel open for async response
    }
    return false;
  });

  const obs = new MutationObserver(() => scheduleSync(250));
  obs.observe(document.body, { childList: true, subtree: true, characterData: true });
  setInterval(syncNow, 3000);
  syncNow();
})();
