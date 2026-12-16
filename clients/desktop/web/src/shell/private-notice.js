let pendingNotice = "";

export function setPrivateNotice(text) {
  pendingNotice = String(text || "");
}

export function consumePrivateNotice() {
  const value = pendingNotice;
  pendingNotice = "";
  return value;
}
