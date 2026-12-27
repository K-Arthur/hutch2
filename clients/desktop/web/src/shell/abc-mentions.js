// The @mention list in a group's composer (Figma S04, W01): typing @ opens
// the members as a listbox; arrows move, Enter or Tab picks, Escape closes.
export function mentionQuery(text, caret) {
  const before = text.slice(0, caret);
  const match = /(^|\s)@([A-Za-z0-9_.-]*)$/.exec(before);
  return match ? { start: caret - match[2].length - 1, query: match[2].toLowerCase() } : null;
}

export function insertMention(text, start, caret, id) {
  const inserted = `@${id} `;
  return { text: `${text.slice(0, start)}${inserted}${text.slice(caret)}`, caret: start + inserted.length };
}

export function bindMentions(form, area) {
  const list = form.querySelector(".abc-mentions");
  if (!list || !area) return;
  const options = [...list.querySelectorAll("[data-mention-option]")];
  let active = -1;
  let found = null;
  const close = () => {
    list.hidden = true;
    area.removeAttribute("aria-activedescendant");
    active = -1;
  };
  const shown = () => options.filter((option) => !option.hidden);
  const highlight = (index) => {
    const visible = shown();
    visible.forEach((option, i) => option.setAttribute("aria-selected", String(i === index)));
    active = index;
    if (visible[index]) {
      visible[index].id = `abc-mention-${index}`;
      area.setAttribute("aria-activedescendant", visible[index].id);
    }
  };
  const pick = (option) => {
    if (!option || !found) return;
    const next = insertMention(area.value, found.start, area.selectionStart, option.dataset.mentionOption);
    area.value = next.text;
    area.setSelectionRange(next.caret, next.caret);
    close();
    area.focus();
  };
  area.addEventListener("input", () => {
    found = mentionQuery(area.value, area.selectionStart);
    if (!found) return close();
    options.forEach((option) => { option.hidden = !option.textContent.toLowerCase().includes(found.query); });
    if (!shown().length) return close();
    list.hidden = false;
    highlight(0);
  });
  area.addEventListener("keydown", (event) => {
    if (list.hidden) return;
    const visible = shown();
    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      const step = event.key === "ArrowDown" ? 1 : -1;
      highlight((active + step + visible.length) % visible.length);
    } else if (event.key === "Enter" || event.key === "Tab") {
      event.preventDefault();
      pick(visible[active]);
    } else if (event.key === "Escape") {
      event.preventDefault();
      close();
    }
  });
  options.forEach((option) => option.addEventListener("mousedown", (event) => {
    event.preventDefault();
    pick(option);
  }));
}
