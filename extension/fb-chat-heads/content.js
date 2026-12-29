// Windows Soul Chat Heads — Facebook Web content script
// Uses resilient semantic selectors (aria/role/href) and filters out Facebook UI action links.
(() => {
  let syncTimer = null;
  let lastSnapshot = "";

  const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
  const IGNORED_NAMES = /^(open in messenger|see all in messenger|messenger|chats|new message|mark as read|view profile|open chat|close chat|loading\.*)$/i;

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

  function extractAvatarUrl(el) {
    const img = el.querySelector("img[src]");
    if (img?.src && /^https?:/.test(img.src)) return img.src;
    const svgImg = el.querySelector("svg image");
    if (svgImg) {
      const href = svgImg.getAttribute("href") || svgImg.getAttribute("xlink:href") || "";
      if (/^https?:/.test(href)) return href;
    }
    return "";
  }

  function isNoiseLine(l) {
    return (
      !l ||
      l.length > 100 ||
      IGNORED_NAMES.test(l) ||
      /^(\d+\s*(s|m|h|d|w|y)|just now|active now|active \d+.*|unread|unread message:?|sent \d+.*|\·)$/i.test(l)
    );
  }

  function extractThreadList() {
    const out = [];
    const seen = new Set();
    const links = document.querySelectorAll('a[href*="/messages/t/"], a[href*="/messages/e2ee/t/"]');
    for (const a of links) {
      const id = threadIdFromHref(a.getAttribute("href") || "");
      if (!id || seen.has(id)) continue;

      const lines = (a.innerText || "")
        .split("\n")
        .map(cleanText)
        .filter((l) => !isNoiseLine(l));

      let name = lines[0] || "";
      if (!name) {
        const aria = cleanText(a.getAttribute("aria-label") || "");
        if (aria && !IGNORED_NAMES.test(aria)) name = aria;
      }
      if (!name || IGNORED_NAMES.test(name)) continue;

      seen.add(id);
      const avatar_url = extractAvatarUrl(a);
      const unread = /unread/i.test(a.getAttribute("aria-label") || a.innerText || "") ? 1 : 0;
      const preview = lines.slice(1).find((l) => l !== name && l.length > 0) || "";

      out.push({
        id,
        name,
        avatar_url,
        unread,
        updated_at: Math.floor(Date.now() / 1000),
        messages: preview
          ? [{ from_me: /^you:/i.test(preview), text: preview.replace(/^you:\s*/i, ""), ts: Math.floor(Date.now() / 1000) }]
          : [],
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

  function extractDialogThreads() {
    const out = [];
    // Support Facebook's mini floating chat popups at the bottom-right of facebook.com!
    const dialogs = document.querySelectorAll('[role="dialog"]');
    for (const dlg of dialogs) {
      const box = dlg.querySelector('[role="textbox"][contenteditable="true"]');
      if (!box) continue;
      const headerLink = dlg.querySelector('a[href*="/messages/t/"], a[href*="/messages/e2ee/t/"]');
      const id = threadIdFromHref(headerLink?.getAttribute("href") || "");
      const heading = dlg.querySelector("h2, h3, h4, [role='heading']");
      const name = cleanText(heading?.textContent || "") || cleanText(headerLink?.textContent || "");
      if (!name || IGNORED_NAMES.test(name)) continue;

      const rows = dlg.querySelectorAll('div[role="row"], div[dir="auto"]');
      const msgs = [];
      const seenTxt = new Set();
      for (const el of rows) {
        const bubble = el.matches('div[dir="auto"]') ? el : el.querySelector('div[dir="auto"]');
        if (!bubble) continue;
        const text = cleanText(bubble.innerText);
        if (!text || text === name || IGNORED_NAMES.test(text) || seenTxt.has(text)) continue;
        if (text.length > 800) continue;
        seenTxt.add(text);
        const dr = dlg.getBoundingClientRect();
        const br = bubble.getBoundingClientRect();
        const from_me = dr.width > 0 && br.left - dr.left > dr.width * 0.32;
        msgs.push({ from_me, text, ts: Math.floor(Date.now() / 1000) });
      }
      const key = id || `dlg_${name.toLowerCase().replace(/[^a-z0-9]+/g, "_")}`;
      out.push({
        id: key,
        name,
        avatar_url: extractAvatarUrl(dlg),
        unread: 0,
        updated_at: Math.floor(Date.now() / 1000),
        messages: msgs.slice(-30),
      });
    }
    return out;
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
        const header = document.querySelector('[role="main"] h1, [role="main"] h2, [role="main"] span[dir="auto"]');
        const hName = cleanText(header?.textContent || "");
        if (hName && !IGNORED_NAMES.test(hName)) {
          threads.unshift({
            id: curId,
            name: hName,
            avatar_url: "",
            unread: 0,
            updated_at: Math.floor(Date.now() / 1000),
            messages: activeMsgs,
          });
        }
      }
    }
    for (const d of extractDialogThreads()) {
      const hit = threads.find((t) => t.id === d.id || t.name.toLowerCase() === d.name.toLowerCase());
      if (hit) {
        if (d.messages.length) hit.messages = d.messages;
        if (!hit.avatar_url && d.avatar_url) hit.avatar_url = d.avatar_url;
      } else {
        threads.unshift(d);
      }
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

  async function waitForComposer(scope, timeoutMs = 3000) {
    const start = Date.now();
    while (Date.now() - start < timeoutMs) {
      const root = scope || document;
      const box =
        root.querySelector('[role="textbox"][contenteditable="true"][aria-label*="Message" i]') ||
        root.querySelector('[role="main"] [role="textbox"][contenteditable="true"]') ||
        root.querySelector('[role="textbox"][contenteditable="true"]');
      if (box) return box;
      await sleep(80);
    }
    return null;
  }

  async function openThread(threadId, threadName) {
    if (threadId && !threadId.startsWith("dlg_") && activeThreadId() === threadId) {
      return { scope: document, ready: true };
    }
    // Check if an open mini chat dialog already matches this person.
    for (const dlg of document.querySelectorAll('[role="dialog"]')) {
      const heading = cleanText(dlg.querySelector("h2, h3, h4, [role='heading']")?.textContent || "");
      if (threadName && heading.toLowerCase() === threadName.toLowerCase()) {
        return { scope: dlg, ready: true };
      }
    }
    const link = document.querySelector(
      `a[href*="/messages/t/${threadId}"], a[href*="/messages/e2ee/t/${threadId}"]`
    );
    if (link) {
      link.click();
      await sleep(300);
      return { scope: document, ready: true };
    }
    if (threadName) {
      const links = document.querySelectorAll('a[href*="/messages/"]');
      for (const a of links) {
        if ((a.innerText || "").toLowerCase().includes(threadName.toLowerCase())) {
          a.click();
          await sleep(300);
          return { scope: document, ready: true };
        }
      }
    }
    if (threadId && !threadId.startsWith("dlg_")) {
      location.href = `https://www.facebook.com/messages/t/${encodeURIComponent(threadId)}`;
    }
    return { scope: document, ready: false };
  }

  async function sendReply(reply) {
    const { scope, ready } = await openThread(reply.thread_id, reply.thread_name);
    if (!ready) return { ok: false, error: "Opening thread — try sending again in a second" };
    const box = await waitForComposer(scope, 3000);
    if (!box) return { ok: false, error: "Messenger composer not found" };

    box.focus();
    await sleep(30);
    const inserted = document.execCommand("insertText", false, reply.text);
    if (!inserted) {
      box.textContent = reply.text;
      box.dispatchEvent(new InputEvent("input", { bubbles: true, inputType: "insertText", data: reply.text }));
    }
    await sleep(60);

    const sendBtn = (scope || document).querySelector(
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
      return true;
    }
    return false;
  });

  const obs = new MutationObserver(() => scheduleSync(250));
  obs.observe(document.body, { childList: true, subtree: true, characterData: true });
  setInterval(syncNow, 3000);
  syncNow();
})();
