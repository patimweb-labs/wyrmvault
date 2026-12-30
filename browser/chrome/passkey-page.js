// Läuft in der Seite und steht vor den Passkeys des Browsers. Lehnt WyrmVault
// ab oder fehlt, fragt der Browser selbst wie immer.
(() => {
  if (top !== self || !navigator.credentials || !globalThis.PublicKeyCredential) return;
  const own = {
    create: navigator.credentials.create.bind(navigator.credentials),
    get: navigator.credentials.get.bind(navigator.credentials),
  };
  const waiting = new Map();
  let count = 0;
  addEventListener("wyrmvault-answer", e => {
    const { n, answer } = JSON.parse(e.detail);
    waiting.get(n)?.(answer);
    waiting.delete(n);
  });
  const ask = (passkey, signal) => new Promise((yes, no) => {
    const n = ++count;
    waiting.set(n, yes);
    signal?.addEventListener("abort", () => { waiting.delete(n); no(signal.reason); }, { once: true });
    dispatchEvent(new CustomEvent("wyrmvault-ask", { detail: JSON.stringify({ n, passkey }) }));
  });
  const raw = b => ArrayBuffer.isView(b) ? new Uint8Array(b.buffer, b.byteOffset, b.byteLength) : new Uint8Array(b);
  const text = b => btoa(Array.from(raw(b), c => String.fromCharCode(c)).join("")).replaceAll("+", "-").replaceAll("/", "_").replaceAll("=", "");
  const data = s => Uint8Array.from(atob(s.replaceAll("-", "+").replaceAll("_", "/")), c => c.charCodeAt(0)).buffer;
  const like = (kind, values) => Object.defineProperties(Object.create(kind.prototype),
    Object.fromEntries(Object.entries(values).map(([k, value]) => [k, { value, enumerable: true }])));
  const credential = (a, response, json, extra = {}) => like(PublicKeyCredential, {
    id: a.id, rawId: data(a.id), type: "public-key", authenticatorAttachment: "platform", response,
    getClientExtensionResults: () => ({ ...extra }),
    toJSON: () => ({ id: a.id, rawId: a.id, type: "public-key", authenticatorAttachment: "platform",
      clientExtensionResults: { ...extra }, response: { clientDataJSON: a.clientData, authenticatorData: a.authData, ...json } }),
  });
  /// Nur nach einem Klick, sonst könnte jede Seite Fenster öffnen.
  const ours = o => o?.publicKey && !["conditional", "silent"].includes(o.mediation) && navigator.userActivation?.isActive && !o.signal?.aborted;
  async function create(o) {
    const k = o?.publicKey;
    if (!ours(o) || k.authenticatorSelection?.authenticatorAttachment === "cross-platform" ||
        k.pubKeyCredParams?.length && !k.pubKeyCredParams.some(p => p.alg === -7)) return own.create(o);
    const a = await ask({ site: k.rp?.id, challenge: text(k.challenge), user: { id: text(k.user.id), name: String(k.user.name) },
      ids: (k.excludeCredentials ?? []).map(c => text(c.id)) }, o.signal);
    if (!a) return own.create(o);
    return credential(a, like(AuthenticatorAttestationResponse, {
      clientDataJSON: data(a.clientData), attestationObject: data(a.attestation),
      getAuthenticatorData: () => data(a.authData), getPublicKey: () => data(a.publicKey),
      getPublicKeyAlgorithm: () => -7, getTransports: () => ["hybrid", "internal"],
    }), { attestationObject: a.attestation, publicKey: a.publicKey, publicKeyAlgorithm: -7, transports: ["hybrid", "internal"] },
    k.extensions?.credProps ? { credProps: { rk: true } } : {});
  }
  async function get(o) {
    const k = o?.publicKey;
    if (!ours(o)) return own.get(o);
    const a = await ask({ site: k.rpId, challenge: text(k.challenge), ids: (k.allowCredentials ?? []).map(c => text(c.id)) }, o.signal);
    if (!a) return own.get(o);
    return credential(a, like(AuthenticatorAssertionResponse, {
      clientDataJSON: data(a.clientData), authenticatorData: data(a.authData), signature: data(a.signature), userHandle: data(a.userHandle),
    }), { signature: a.signature, userHandle: a.userHandle });
  }
  Object.defineProperties(navigator.credentials, {
    create: { value: create, configurable: true, writable: true },
    get: { value: get, configurable: true, writable: true },
  });
})();
