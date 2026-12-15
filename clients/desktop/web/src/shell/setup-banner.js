export function setupBanner(state) {
  if (state.route.name === "onboarding") return "";
  const onboarding = state.info?.onboarding;
  if (!onboarding || onboarding.completed) return "";
  const skipped = onboarding.skipped;
  return `<div class="setup-banner" data-setup-banner role="status">
    <div><strong>${skipped ? "Setup was skipped." : "Setup is not finished."}</strong> ${
      onboarding.connected
        ? "A provider is connected, but the first-run path is not complete."
        : "No provider is connected, so runs cannot start."
    }</div>
    <a class="row-action" href="#/onboarding">Finish setup</a>
  </div>`;
}
