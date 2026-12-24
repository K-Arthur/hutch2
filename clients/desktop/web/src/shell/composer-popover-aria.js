// Keeps hutch-composer's menu buttons' aria-expanded synced with the popover
// lifecycle, including a popover opened by typing in the textarea.
export function syncComposerPopoverAria(composer, activePopover) {
  if (!composer) return;
  if (activePopover) composer.setAttribute("popover-open", "");
  else composer.removeAttribute("popover-open");
  composer.setAttribute("data-popover-kind", activePopover || "");
  composer.shadowRoot?.querySelectorAll("[data-composer-action][aria-haspopup]").forEach((button) => {
    button.setAttribute(
      "aria-expanded",
      String(Boolean(activePopover) && activePopover === button.dataset.composerAction),
    );
  });
}
