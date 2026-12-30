const api = globalThis.browser ?? chrome;
let busy = false;

// Runs in an isolated world, only in the top-level document.
function loginForm(origin, nonce, login) {
  if (top !== self || location.origin !== origin || location.protocol !== "https:" ||
      document.visibilityState !== "visible") return false;
  const inputs = [...document.querySelectorAll("input")];
  const visible = el => !el.matches(":disabled, [readonly]") && !el.closest("[inert]") &&
    el.getClientRects().length && getComputedStyle(el).visibility === "visible" &&
    getComputedStyle(el).opacity !== "0";
  const passwords = inputs.filter(el => el.type === "password");
  const field = passwords[0];
  if (passwords.length !== 1 || !visible(field) ||
      /new-password|one-time-code/.test(field.autocomplete)) return false;
  const form = field.form;
  if (form) {
    const action = form.getAttribute("action");
    if (action && new URL(action, document.baseURI).origin !== origin) return false;
    for (const button of document.querySelectorAll("[formaction]")) {
      if (button.form === form && new URL(button.getAttribute("formaction"), document.baseURI).origin !== origin)
        return false;
    }
  }
  const names = inputs.slice(0, inputs.indexOf(field)).filter(el =>
    el.form === form && visible(el) && ["text", "email", "tel"].includes(el.type) &&
    !/one-time-code|cc-/.test(el.autocomplete));
  const user = names.find(el => el.autocomplete.endsWith("username")) ??
    (names.length === 1 ? names[0] : null);
  if (!login) {
    globalThis.wyrmRequest = { nonce, field, form, user };
    return true;
  }
  const before = globalThis.wyrmRequest;
  delete globalThis.wyrmRequest;
  if (before?.nonce !== nonce || field !== before.field || form !== before.form ||
      user !== before.user || login.origin !== origin) return false;
  // Set both before dispatching any page callbacks. Never submit the form.
  field.value = login.password;
  if (user) user.value = login.user;
  for (const el of [user, field]) {
    if (!el) continue;
    for (const name of ["input", "change"]) el.dispatchEvent(new Event(name, { bubbles: true }));
  }
  return true;
}

async function start(id) {
  const active = async () => (await api.tabs.query({active:true, lastFocusedWindow:true}))[0];
  const tab = await active();
  if (tab?.id !== id) return "!";
  const {origin, protocol} = new URL(tab.url);
  if (protocol !== "https:") return "!";
  const nonce = crypto.randomUUID();
  const inject = async login => (await api.scripting.executeScript({
    target: {tabId:id}, func:loginForm, args:[origin,nonce,login]
  }))[0]?.result === true;
  if (!await inject(null)) return "?";
  const login = await api.runtime.sendNativeMessage("dev.patimweb.wyrmvault", {origin});
  if (!login) return "";
  const now = await active();
  if (now?.id !== id || now.url !== tab.url || login.origin !== origin ||
      typeof login.user !== "string" || typeof login.password !== "string") return "!";
  return await inject(login) ? "✓" : "?";
}

// Passkeys nur auf Wunsch: Dafür muss die Erweiterung auf jeder Seite mitlaufen.
const PASSKEYS = [
  { id: "passkey-page", js: ["passkey-page.js"], world: "MAIN" },
  { id: "passkey-link", js: ["passkey-link.js"], world: "ISOLATED" },
].map(s => ({ ...s, matches: ["https://*/*"], runAt: "document_start", persistAcrossSessions: true }));
const EVERYWHERE = { origins: ["https://*/*"] };
async function passkeys(on) {
  const ids = PASSKEYS.map(p => p.id);
  const there = await api.scripting.getRegisteredContentScripts({ ids });
  if (there.length) await api.scripting.unregisterContentScripts({ ids: there.map(p => p.id) });
  if (on && await api.permissions.contains(EVERYWHERE)) await api.scripting.registerContentScripts(PASSKEYS);
}
// Mit Server fragt ein eigenes Fenster der Erweiterung.
let pending;
async function confirmed(origin, wish) {
  const answer = new Promise(yes => { pending = { origin, wish, yes }; });
  const w = await api.windows.create({ url: "popup.html#ask", type: "popup", width: 440, height: 600 });
  api.windows.onRemoved.addListener(function gone(id) {
    if (id !== w.id) return;
    api.windows.onRemoved.removeListener(gone);
    pending?.yes(null);
  });
  try { return await answer; }
  finally { pending = undefined; api.windows.remove(w.id).catch(() => {}); }
}
api.runtime.onConnect.addListener(port => {
  if (port.name !== "ask" || !port.sender.url?.startsWith(api.runtime.getURL("popup.html")) || !pending) return port.disconnect();
  const { origin, wish, yes } = pending;
  port.onMessage.addListener(m => { if ("answer" in m) yes(m.answer); });
  port.postMessage({ origin, wish });
});
// Bildschirm gesperrt: Tresor zu. Sonst schließt er nach einer Viertelstunde von selbst.
api.idle?.onStateChanged.addListener(s => { if (s === "locked") api.offscreen?.closeDocument().catch(() => {}); });
api.runtime.onInstalled.addListener(async ({ reason }) => {
  if (reason === "install" && api.offscreen) api.tabs.create({ url: "popup.html#start" });
  // Nach einem Update gelten sonst noch die alten Skripte.
  const there = await api.scripting.getRegisteredContentScripts({ ids: PASSKEYS.map(p => p.id) });
  if (there.length) await passkeys(true);
});
async function passkey(ask, sender) {
  const { origin, protocol } = new URL(sender.url);
  if (sender.frameId !== 0 || protocol !== "https:" || !sender.tab?.active) return null;
  const { me } = await api.storage.local.get("me");
  const answer = me ? await confirmed(origin, ask)
    : await api.runtime.sendNativeMessage("dev.patimweb.wyrmvault", { origin, passkey: ask });
  const now = await api.tabs.get(sender.tab.id);
  return new URL(now.url).origin === origin ? answer : null;
}

api.runtime.onMessage.addListener((msg, sender, respond) => {
  if (msg?.passkey && sender.id === api.runtime.id) {
    if (busy) { respond(null); return; }
    busy = true;
    passkey(msg.passkey, sender).catch(() => null).then(respond).finally(() => { busy = false; });
    return true;
  }
  if (sender.url?.startsWith(api.runtime.getURL("popup.html")) && typeof msg?.passkeys === "boolean") {
    passkeys(msg.passkeys).then(() => respond(true), () => respond(false));
    return true;
  }
  if (sender.url !== api.runtime.getURL("popup.html") || !Number.isInteger(msg?.id)) return;
  if (busy) { respond(false); return; }
  busy = true;
  const badge = text => api.action.setBadgeText({tabId:msg.id, text});
  badge("…").catch(() => {});
  start(msg.id).catch(() => "!").then(badge).catch(() => {}).finally(() => { busy = false; });
  respond(true);
});
