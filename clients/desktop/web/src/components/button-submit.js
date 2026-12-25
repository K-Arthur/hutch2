// <hutch-button> renders its real <button> inside a shadow root. A button there is
// not associated with a form in the light DOM, so `type="submit"` on the host would
// silently do nothing. The host forwards the click to the surrounding form instead.
export function forwardFormAction(host, event) {
  const type = host.getAttribute("type");
  if (type !== "submit" && type !== "reset") return false;
  if (event.defaultPrevented || host.hasAttribute("disabled") || host.hasAttribute("loading")) return false;
  const form = host.closest("form");
  if (!form) return false;
  if (type === "submit") form.requestSubmit();
  else form.reset();
  return true;
}
