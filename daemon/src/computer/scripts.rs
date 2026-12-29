//! The fixed page scripts Hutch runs through agent-browser: the secret-field
//! list read after every snapshot, and the approval-preview overlay, check and
//! cleanup. They are Hutch's own scripts, never ones a model wrote. Every one
//! reads through native DOM methods and getters and fails closed when the
//! page replaced them or contains a frame it cannot inspect.

pub const PROTECTED_SELECTOR: &str = r#"input[type=password i],input[autocomplete~="cc-number" i],input[autocomplete~="cc-csc" i],input[autocomplete~="cc-exp" i],input[autocomplete="one-time-code" i],input[autocomplete="current-password" i],input[autocomplete="new-password" i],input[autocomplete~="cc-exp-month" i],input[autocomplete~="cc-exp-year" i]"#;

pub const PROTECTED_FIELDS: &str = r#"(() => {
  const native = (fn) => typeof fn === 'function' && Function.prototype.toString.call(fn).includes('[native code]');
  const getter = (proto, name) => {
    const d = proto && Object.getOwnPropertyDescriptor(proto, name);
    return !!(d && typeof d.get === 'function' && native(d.get));
  };
  if (!native(Document.prototype.querySelectorAll)
      || !native(DocumentFragment.prototype.querySelectorAll)
      || !native(Array.from)
      || !native(Element.prototype.getAttribute)
      || !native(Object.getOwnPropertyDescriptor)
      || !native(Object.prototype.hasOwnProperty)
      || !getter(HTMLInputElement.prototype, 'labels')
      || !getter(HTMLElement.prototype, 'innerText')
      || !getter(Element.prototype, 'tagName')
      || !getter(Element.prototype, 'shadowRoot')
      || !getter(HTMLIFrameElement.prototype, 'contentDocument')) {
    throw new Error('the page changed how Hutch reads its fields');
  }
  const selector = 'input[type=password i],input[autocomplete~="cc-number" i],input[autocomplete~="cc-csc" i],input[autocomplete~="cc-exp" i],input[autocomplete="one-time-code" i],input[autocomplete="current-password" i],input[autocomplete="new-password" i],input[autocomplete~="cc-exp-month" i],input[autocomplete~="cc-exp-year" i]';
  const docQuery = Document.prototype.querySelectorAll;
  const fragQuery = DocumentFragment.prototype.querySelectorAll;
  const getAttr = Element.prototype.getAttribute;
  const getLabels = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'labels').get;
  const getInnerText = Object.getOwnPropertyDescriptor(HTMLElement.prototype, 'innerText').get;
  const getTag = Object.getOwnPropertyDescriptor(Element.prototype, 'tagName').get;
  const getShadow = Object.getOwnPropertyDescriptor(Element.prototype, 'shadowRoot').get;
  const getFrameDoc = Object.getOwnPropertyDescriptor(HTMLIFrameElement.prototype, 'contentDocument').get;
  const own = Object.prototype.hasOwnProperty;
  const out = [];
  let hidden = false;
  let visited = 0;
  const labelOf = (e) => {
    if (own.call(e, 'labels') || own.call(e, 'getAttribute')) {
      throw new Error('the page changed how Hutch reads its fields');
    }
    const labels = getLabels.call(e);
    const label = labels && labels[0] ? labels[0] : null;
    if (label && (own.call(label, 'innerText') || own.call(label, 'textContent'))) {
      throw new Error('the page changed how Hutch reads its fields');
    }
    return (label ? getInnerText.call(label) : '')
      || getAttr.call(e, 'aria-label')
      || getAttr.call(e, 'placeholder')
      || getAttr.call(e, 'name')
      || '';
  };
  const visitElements = (elements) => {
    for (const e of elements) {
      if (++visited > 20000) throw new Error('the page is too large to check safely');
      const tag = getTag.call(e);
      const shadow = getShadow.call(e);
      if (shadow) visitRoot(shadow);
      if (tag === 'IFRAME') {
        let child = null;
        try { child = getFrameDoc.call(e); } catch (_) { child = null; }
        if (child && child.documentElement) visitFrame(child);
        else hidden = true;
      } else if (tag === 'FRAME') {
        hidden = true;
      }
    }
  };
  const visitFrame = (doc) => {
    for (const e of docQuery.call(doc, selector)) out.push(labelOf(e));
    visitElements(docQuery.call(doc, '*'));
  };
  const visitRoot = (root) => {
    for (const e of fragQuery.call(root, selector)) out.push(labelOf(e));
    visitElements(fragQuery.call(root, '*'));
  };
  visitFrame(document);
  if (hidden) out.push('');
  return out;
})()"#;

const OVERLAY_TEMPLATE: &str = r#"(() => {
  const native = (fn) => typeof fn === 'function' && Function.prototype.toString.call(fn).includes('[native code]');
  const getter = (proto, name) => {
    const d = proto && Object.getOwnPropertyDescriptor(proto, name);
    return !!(d && typeof d.get === 'function' && native(d.get));
  };
  if (!native(Document.prototype.querySelectorAll)
      || !native(DocumentFragment.prototype.querySelectorAll)
      || !native(Array.from)
      || !native(Element.prototype.getAttribute)
      || !native(Element.prototype.setAttribute)
      || !native(Element.prototype.getBoundingClientRect)
      || !native(Document.prototype.createElement)
      || !native(Document.prototype.createTextNode)
      || !native(Node.prototype.appendChild)
      || !native(Object.getOwnPropertyDescriptor)
      || !native(Object.prototype.hasOwnProperty)
      || !getter(HTMLInputElement.prototype, 'labels')
      || !getter(HTMLElement.prototype, 'innerText')
      || !getter(Element.prototype, 'tagName')
      || !getter(Element.prototype, 'shadowRoot')
      || !getter(Element.prototype, 'clientLeft')
      || !getter(Element.prototype, 'clientTop')
      || !getter(HTMLIFrameElement.prototype, 'contentDocument')) {
    throw new Error('the page changed how Hutch reads its fields');
  }
  const protectedSel = __PROTECTED__;
  const role = __ROLE__;
  const wanted = __NAME__;
  const clean = (text) => String(text || '').replace(/\s+/g, ' ').trim();
  const docQuery = Document.prototype.querySelectorAll;
  const fragQuery = DocumentFragment.prototype.querySelectorAll;
  const getAttr = Element.prototype.getAttribute;
  const setAttr = Element.prototype.setAttribute;
  const getRect = Element.prototype.getBoundingClientRect;
  const makeDiv = Document.prototype.createElement;
  const makeText = Document.prototype.createTextNode;
  const append = Node.prototype.appendChild;
  const getLabels = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'labels').get;
  const getInnerText = Object.getOwnPropertyDescriptor(HTMLElement.prototype, 'innerText').get;
  const getTag = Object.getOwnPropertyDescriptor(Element.prototype, 'tagName').get;
  const getShadow = Object.getOwnPropertyDescriptor(Element.prototype, 'shadowRoot').get;
  const getClientLeft = Object.getOwnPropertyDescriptor(Element.prototype, 'clientLeft').get;
  const getClientTop = Object.getOwnPropertyDescriptor(Element.prototype, 'clientTop').get;
  const getFrameDoc = Object.getOwnPropertyDescriptor(HTMLIFrameElement.prototype, 'contentDocument').get;
  const own = Object.prototype.hasOwnProperty;
  let redacted = 0;
  let outlined = 0;
  let visited = 0;
  const labelOf = (e) => {
    if (own.call(e, 'labels') || own.call(e, 'getAttribute')) {
      throw new Error('the page changed how Hutch reads its fields');
    }
    const labels = getLabels.call(e);
    const label = labels && labels[0] ? labels[0] : null;
    if (label && own.call(label, 'innerText')) {
      throw new Error('the page changed how Hutch reads its fields');
    }
    return (label ? getInnerText.call(label) : '')
      || getAttr.call(e, 'aria-label')
      || getAttr.call(e, 'placeholder')
      || getAttr.call(e, 'title')
      || getAttr.call(e, 'name')
      || '';
  };
  const addBox = (rect, kind, label) => {
    if (!rect || rect.width <= 0 || rect.height <= 0) return;
    const node = makeDiv.call(document, 'div');
    setAttr.call(node, 'data-hutch-preview', kind);
    const base = 'position:fixed!important;box-sizing:border-box!important;pointer-events:none!important;'
      + 'display:block!important;visibility:visible!important;opacity:1!important;margin:0!important;padding:0!important;'
      + 'transform:none!important;filter:none!important;clip-path:none!important;overflow:visible!important;'
      + 'background:transparent!important;left:' + rect.x + 'px!important;top:' + rect.y + 'px!important;'
      + 'width:' + rect.width + 'px!important;height:' + rect.height + 'px!important;';
    if (kind === 'redact') {
      setAttr.call(node, 'style', base
        + 'display:flex!important;align-items:center!important;justify-content:center!important;'
        + 'background:#000!important;border:1px solid #d4d4d8!important;color:#fff!important;'
        + 'font:12px sans-serif!important;text-align:center!important;white-space:nowrap!important;'
        + 'text-shadow:none!important;z-index:2147483647!important;');
      append.call(node, makeText.call(document, label));
      redacted += 1;
    } else {
      setAttr.call(node, 'style', base
        + 'border:2px solid #38bdf8!important;border-radius:3px!important;'
        + 'box-shadow:none!important;z-index:2147483646!important;');
      outlined += 1;
    }
    append.call(document.documentElement, node);
  };
  const selectors = {
    button: 'button,[role=button],input[type=button],input[type=submit],input[type=reset]',
    link: 'a[href],[role=link]',
    textbox: 'input:not([type=hidden]),textarea,[role=textbox],[contenteditable="true"]',
    checkbox: 'input[type=checkbox],[role=checkbox]',
    combobox: 'select,[role=combobox]'
  };
  const matchTarget = clean(wanted);
  let box = null;
  const visit = (root, isDoc, offX, offY) => {
    const query = isDoc ? docQuery : fragQuery;
    for (const e of query.call(root, protectedSel)) { const r = getRect.call(e); addBox({ x: offX + r.x, y: offY + r.y, width: r.width, height: r.height }, 'redact', 'Password hidden'); }
    const nodes = query.call(root, '*');
    for (const e of nodes) {
      if (++visited > 20000) throw new Error('the page is too large to check safely');
      const tag = getTag.call(e);
      const shadow = getShadow.call(e);
      if (shadow) visit(shadow, false, offX, offY);
      if (tag === 'IFRAME') {
        let child = null;
        try { child = getFrameDoc.call(e); } catch (_) { child = null; }
        if (!child || !child.documentElement) {
          throw new Error('a frame cannot be inspected for secret fields');
        }
        const r = getRect.call(e);
        visit(child, true, offX + r.x + Number(getClientLeft.call(e) || 0), offY + r.y + Number(getClientTop.call(e) || 0));
      } else if (tag === 'FRAME') {
        throw new Error('a frame cannot be inspected for secret fields');
      }
    }
  };
  visit(document, true, 0, 0);
  const selector = selectors[role];
  if (selector && wanted && !box) {
    const findTarget = (root, isDoc, offX, offY) => {
      const query = isDoc ? docQuery : fragQuery;
      const found = Array.from(query.call(root, selector)).find((item) => {
        const label = clean(
          getAttr.call(item, 'aria-label')
          || (getLabelsProxy(item))
          || getAttr.call(item, 'placeholder')
          || getAttr.call(item, 'title')
          || ''
        );
        return label === matchTarget;
      });
      if (found) {
        const r = getRect.call(found);
        const rect = { x: offX + r.x, y: offY + r.y, width: r.width, height: r.height };
        if (rect.width > 0 && rect.height > 0) {
          addBox(rect, 'outline', '');
          box = rect;
        }
        return true;
      }
      return false;
    };
    findTarget(document, true, 0, 0);
  }
  function getLabelsProxy(el) {
    const tag = getTag.call(el);
    if (tag === 'INPUT' && own.call(el, 'labels')) throw new Error('the page changed how Hutch reads its fields');
    if (tag === 'INPUT') {
      const labels = getLabels.call(el);
      const label = labels && labels[0] ? labels[0] : null;
      return label ? getInnerText.call(label) : '';
    }
    try { return getInnerText.call(el); } catch (_) { return ''; }
  }
  return { box: box, redacted: redacted, outlined: outlined };
})()"#;

/// Counts the overlay boxes still present, attached to the document and
/// looking as expected. A page that removes or restyles them fails the check
/// and the picture is discarded.
pub const VERIFY_OVERLAY: &str = r#"(() => {
  const native = (fn) => typeof fn === 'function' && Function.prototype.toString.call(fn).includes('[native code]');
  if (!native(Document.prototype.querySelectorAll) || !native(Array.from)
      || !native(Element.prototype.getAttribute) || !native(Node.prototype.getRootNode)
      || !native(window.getComputedStyle) || !native(Object.getOwnPropertyDescriptor)) {
    throw new Error('the page changed how Hutch checks its fields');
  }
  const query = Document.prototype.querySelectorAll;
  const getAttr = Element.prototype.getAttribute;
  const getRoot = Node.prototype.getRootNode;
  const style = window.getComputedStyle;
  const nodes = Array.from(query.call(document, '[data-hutch-preview]'));
  let redacted = 0;
  let outlined = 0;
  for (const node of nodes) {
    if (getRoot.call(node) !== document) continue;
    const kind = getAttr.call(node, 'data-hutch-preview');
    const css = style.call(window, node);
    if (kind === 'redact') {
      if (css.position === 'fixed' && css.backgroundColor === 'rgb(0, 0, 0)') redacted += 1;
    } else if (kind === 'outline') {
      if (css.position === 'fixed' && css.borderTopStyle === 'solid'
          && css.borderTopColor === 'rgb(56, 189, 248)') outlined += 1;
    }
  }
  return { redacted: redacted, outlined: outlined };
})()"#;

/// Removes every preview box through native DOM methods, even when the page
/// replaced `document.querySelectorAll`.
pub const CLEANUP_OVERLAY: &str = r#"(() => {
  const native = (fn) => typeof fn === 'function' && Function.prototype.toString.call(fn).includes('[native code]');
  if (!native(Document.prototype.querySelectorAll) || !native(Array.from)
      || !native(Node.prototype.removeChild) || !native(Element.prototype.getAttribute)) {
    throw new Error('the page changed how Hutch removes its overlay');
  }
  const nodes = Array.from(Document.prototype.querySelectorAll.call(document, '[data-hutch-preview]'));
  for (const node of nodes) {
    const parent = node.parentNode;
    if (parent) Node.prototype.removeChild.call(parent, node);
  }
  return { removed: nodes.length };
})()"#;

fn js_string(value: &str) -> String {
    let mut text = crate::json::Json::string(value).to_string();
    for (raw, escaped) in [('\u{2028}', "\\u2028"), ('\u{2029}', "\\u2029")] {
        if text.contains(raw) {
            text = text.replace(raw, escaped);
        }
    }
    text
}

/// The script run through agent-browser's eval before the screenshot: it
/// blacks out secret fields (including open shadow roots and same-origin
/// frames) with a "Password hidden" label and outlines the target element.
/// It returns `{box, redacted, outlined}` and throws when the page cannot be
/// inspected safely.
pub fn overlay_script(role: &str, name: &str) -> String {
    OVERLAY_TEMPLATE
        .replace("__PROTECTED__", &js_string(PROTECTED_SELECTOR))
        .replace("__ROLE__", &js_string(role))
        .replace("__NAME__", &js_string(name))
}
