// Zwischen Seite und Erweiterung. Welche Seite fragt, sagt der Browser selbst.
if (top === self) addEventListener("wyrmvault-ask", async e => {
  const api = globalThis.browser ?? chrome;
  let n, answer = null;
  try {
    const ask = JSON.parse(e.detail);
    n = ask.n;
    answer = await api.runtime.sendMessage({ passkey: ask.passkey });
  } catch { /* Dann eben der Browser. */ }
  dispatchEvent(new CustomEvent("wyrmvault-answer", { detail: JSON.stringify({ n, answer: answer || null }) }));
});
