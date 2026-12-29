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

api.runtime.onMessage.addListener((msg, sender, respond) => {
  if (sender.url !== api.runtime.getURL("popup.html") || !Number.isInteger(msg?.id)) return;
  if (busy) { respond(false); return; }
  busy = true;
  const badge = text => api.action.setBadgeText({tabId:msg.id, text});
  badge("…").catch(() => {});
  start(msg.id).catch(() => "!").then(badge).catch(() => {}).finally(() => { busy = false; });
  respond(true);
});
