/// Inline bridge injected into every served HTML document.
///
/// It posts a ready message for the parent toolbar history/path display,
/// intercepts anchor clicks (same-origin local links navigate in-frame;
/// external http(s) links are posted for the Rust opener; other schemes and
/// downloads are blocked), and accepts parent navigation commands. It never
/// grants access to Tauri APIs or the parent DOM; the iframe sandbox and the
/// distinct loopback origin carry the security boundary.
pub(super) const BRIDGE_SCRIPT: &str = r#"<script data-hutch-preview="1">
(function () {
  var MARK = 1;
  function post(message) {
    message.__hutchPreview = MARK;
    try { parent.postMessage(message, "*"); } catch (error) {}
  }
  function ready() {
    post({ type: "ready", url: location.href, title: document.title || "" });
  }
  function closestLink(node) {
    while (node && node !== document) {
      if (node.tagName === "A") return node;
      node = node.parentElement;
    }
    return null;
  }
  document.addEventListener("click", function (event) {
    var link = closestLink(event.target);
    if (!link || !link.getAttribute("href")) return;
    if (link.hasAttribute("download")) {
      event.preventDefault();
      post({ type: "blocked-link", url: link.getAttribute("href") });
      return;
    }
    var url;
    try { url = new URL(link.href, location.href); } catch (error) { event.preventDefault(); return; }
    if (url.origin === location.origin) {
      if (link.target && link.target !== "_self") {
        event.preventDefault();
        location.href = url.href;
      }
      return;
    }
    event.preventDefault();
    if (url.protocol === "http:" || url.protocol === "https:") {
      post({ type: "external-link", url: url.href });
    } else {
      post({ type: "blocked-link", url: link.getAttribute("href") });
    }
  });
  window.addEventListener("load", ready);
  window.addEventListener("hashchange", ready);
  window.addEventListener("message", function (event) {
    var data = event.data;
    if (!data) return;
    var command = data.__hutchPreviewCmd;
    if (command === "reload") location.reload();
    else if (command === "back") history.back();
    else if (command === "forward") history.forward();
    else if (command === "go" && typeof data.url === "string") {
      try { location.href = new URL(data.url, location.href).href; } catch (error) {}
    }
  });
})();
</script>"#;

/// Insert the preview bridge before `</head>` (preferred), then `</body>`,
/// or append it to the document when neither closing tag is present. Byte
/// comparison is ASCII case-insensitive and preserves non-UTF-8 bytes.
pub(super) fn inject_bridge(bytes: &[u8]) -> Vec<u8> {
    let script = BRIDGE_SCRIPT.as_bytes();
    let index = find_ignore_ascii_case(bytes, b"</head>")
        .or_else(|| find_ignore_ascii_case(bytes, b"</body>"))
        .unwrap_or(bytes.len());
    let mut output = Vec::with_capacity(bytes.len() + script.len());
    output.extend_from_slice(&bytes[..index]);
    output.extend_from_slice(script);
    output.extend_from_slice(&bytes[index..]);
    output
}

fn find_ignore_ascii_case(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || haystack.len() < needle.len() {
        return None;
    }
    haystack
        .windows(needle.len())
        .position(|window| window.eq_ignore_ascii_case(needle))
}
