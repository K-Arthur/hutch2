export function renderGallery(theme) {
  return `<div class="gallery-view">
    <iframe class="gallery-frame" title="Hutch design system gallery" src="index.html?view=all&mode=${encodeURIComponent(
      theme,
    )}"></iframe>
  </div>`;
}
