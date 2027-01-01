// Windows Soul Chat Heads — Facebook Web content script
// Uses resilient semantic selectors (aria/role/href) and filters out Facebook UI action links.
(() => {
  let syncTimer = null;
  let lastSnapshot = "";
  let lastSyncOkAt = 0;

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

  function stripStatusNoise(s) {
    return cleanText(
      (s || "")
        .replace(/^(active now|active \d+\s*[a-z]+\s*ago|online|unread message:?|unread)\s*/i, "")
        .replace(/\s*(unread message:?|unread|active now|active \d+\s*[a-z]+\s*ago)$/i, "")
    );
  }

  function extractDirAutoLines(root) {
    if (!root) return [];
    const els = root.querySelectorAll('[dir="auto"]');
    const out = [];
    for (const el of els) {
      // Only take leaf dir="auto" elements so parent wrappers never concatenate children.
      if (el.querySelector('[dir="auto"]')) continue;
      const t = cleanText(el.textContent);
      if (t) out.push(t);
    }
    return out;
  }

  function extractLines(root) {
    if (!root) return [];
    const dirLines = extractDirAutoLines(root);
    if (dirLines.length >= 2) return dirLines;
    const lines = [];
    const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT, {
      acceptNode(node) {
        const parent = node.parentElement;
        if (!parent) return NodeFilter.FILTER_REJECT;
        const tag = parent.tagName;
        if (tag === "SCRIPT" || tag === "STYLE" || tag === "NOSCRIPT" || parent.closest("svg")) {
          return NodeFilter.FILTER_REJECT;
        }
        return cleanText(node.nodeValue) ? NodeFilter.FILTER_ACCEPT : NodeFilter.FILTER_SKIP;
      },
    });
    let node;
    while ((node = walker.nextNode())) {
      const t = cleanText(node.nodeValue);
      if (t) lines.push(t);
    }
    if (lines.length) return lines;
    if (dirLines.length) return dirLines;
    return (root.innerText || "").split("\n").map(cleanText).filter(Boolean);
  }

  function splitGluedNameAndPreview(rawName) {
    let s = stripStatusNoise(rawName);
    let preview = "";
    // e.g. "Taylor TeagueYou: Yeah maybe"
    let m = s.match(/^(.+?)(You:\s*.+)$/i);
    if (m) {
      return { name: stripStatusNoise(m[1]), preview: cleanText(m[2]) };
    }
    // e.g. "Dakota SuttonUnread message: Hey" or "Dakota SuttonUnread"
    m = s.match(/^(.+?)Unread(?:\s+message:?)?\s*(.*)$/i);
    if (m) {
      return { name: stripStatusNoise(m[1]), preview: cleanText(m[2]) };
    }
    return { name: s, preview };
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
      l.length > 160 ||
      IGNORED_NAMES.test(l) ||
      /^(\d+\s*(s|m|h|d|w|y)|just now|active now|active \d+.*|online|offline|unread|unread message:?|sent \d+.*|typing\.*|·|•|\d{1,2}:\d{2}\s*(am|pm)?|(mon|tue|wed|thu|fri|sat|sun))$/i.test(l) ||
      /^messages and calls are secured/i.test(l)
    );
  }

  function extractPreview(lines, name) {
    const rest = lines.slice(1).filter((l) => l !== name && l.length > 0 && !isNoiseLine(l));
    if (!rest.length) return "";
    // Facebook often splits "You:" and the message text into sibling spans.
    if (/^you:$/i.test(rest[0]) && rest[1]) {
      return `You: ${rest[1]}`;
    }
    return rest[0];
  }

  function detectUnread(a, rawLines, preview) {
    const row = a.closest('[role="row"], [role="listitem"], [role="gridcell"]') || a;
    const textCheck = [
      a.getAttribute("aria-label") || "",
      row.getAttribute?.("aria-label") || "",
      rawLines.join(" "),
    ].join(" ");
    if (/unread/i.test(textCheck)) return 1;
    if (row.querySelector?.('[aria-label*="mark as read" i], [aria-label*="unread" i]')) return 1;
    // Facebook bolds the message preview line for unread incoming messages.
    if (preview && !/^you:/i.test(preview)) {
      const leafEls = a.querySelectorAll('[dir="auto"]');
      for (const el of leafEls) {
        if (el.querySelector('[dir="auto"]')) continue;
        const txt = cleanText(el.textContent);
        if (txt && txt === preview) {
          const fw = parseInt(getComputedStyle(el).fontWeight, 10);
          if (fw >= 600) return 1;
        }
      }
    }
    return 0;
  }

  function extractThreadList() {
    const out = [];
    const seen = new Set();
    const links = document.querySelectorAll('a[href*="/messages/t/"], a[href*="/messages/e2ee/t/"]');
    for (const a of links) {
      const id = threadIdFromHref(a.getAttribute("href") || "");
      if (!id || seen.has(id)) continue;

      const rawLines = extractLines(a);
      const lines = rawLines.filter((l) => !isNoiseLine(l));

      let rawName = lines[0] || "";
      if (!rawName) {
        const aria = cleanText(a.getAttribute("aria-label") || "");
        if (aria && !IGNORED_NAMES.test(aria)) rawName = aria;
      }
      const split = splitGluedNameAndPreview(rawName);
      let name = split.name;
      if (!name || IGNORED_NAMES.test(name)) continue;

      seen.add(id);
      const avatar_url = extractAvatarUrl(a);
      const preview = extractPreview(lines, name) || split.preview;
      const unread = detectUnread(a, rawLines, preview);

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
    const root = document.querySelector('[role="main"]') || document;
    const rows = root.querySelectorAll('div[role="row"], div[data-testid="message-container"]');
    const msgs = [];
    for (const row of rows) {
      const bubble = row.querySelector('div[dir="auto"]') || row.querySelector('span[dir="auto"]');
      if (!bubble) continue;
      const text = cleanText(bubble.innerText);
      if (!text || text.length > 1000 || isNoiseLine(text)) continue;
      const rowRect = row.getBoundingClientRect();
      const bRect = bubble.getBoundingClientRect();
      const aria = (row.getAttribute("aria-label") || "").toLowerCase();
      const from_me =
        aria.startsWith("you sent") ||
        aria.startsWith("you:") ||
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
      const hLines = extractLines(heading).filter((l) => !isNoiseLine(l));
      const lLines = extractLines(headerLink).filter((l) => !isNoiseLine(l));
      const name = stripStatusNoise(hLines[0] || lLines[0] || "");
      if (!name || IGNORED_NAMES.test(name)) continue;

      const rows = dlg.querySelectorAll('div[role="row"], div[data-testid="message-container"]');
      const candidates = rows.length ? rows : dlg.querySelectorAll('div[dir="auto"]');
      const msgs = [];
      const seenEl = new Set();
      for (const el of candidates) {
        const bubble = el.matches('div[dir="auto"]')
          ? el
          : el.querySelector('div[dir="auto"]') || el.querySelector('span[dir="auto"]');
        if (!bubble || seenEl.has(bubble)) continue;
        seenEl.add(bubble);
        const text = cleanText(bubble.innerText);
        if (!text || text === name || isNoiseLine(text) || text.length > 800) continue;
        const dr = dlg.getBoundingClientRect();
        const br = bubble.getBoundingClientRect();
        const aria = (el.getAttribute?.("aria-label") || "").toLowerCase();
        const from_me =
          aria.startsWith("you sent") ||
          aria.startsWith("you:") ||
          (dr.width > 0 && br.left - dr.left > dr.width * 0.32);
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
    const now = Date.now();
    // Re-sync on change, or every 15s so restarting Windows Soul repopulates chat heads automatically.
    if (snap === lastSnapshot && now - lastSyncOkAt < 15000) return;
    chrome.runtime
      .sendMessage({ type: "SYNC_THREADS", threads })
      .then((res) => {
        if (res?.ok) {
          lastSnapshot = snap;
          lastSyncOkAt = Date.now();
        }
      })
      .catch(() => {});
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
      const hEl = dlg.querySelector("h2, h3, h4, [role='heading']");
      const hLines = extractLines(hEl).filter((l) => !isNoiseLine(l));
      const heading = stripStatusNoise(hLines[0] || "");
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
