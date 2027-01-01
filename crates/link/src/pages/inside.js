// A form or a document can have fields with the names of properties, so these are read through their prototypes, and
// elements of a frame are of other classes than ours, so they are known by their names.
((besideTheChat = null) => {
  const MOST_LETTERS = 2_000_000;
  const MOST_NODES = 300_000;
  const MOST_MILLISECONDS = 4_000;
  const DEEPEST = 1_000;
  const LONGEST_NAME = 100;
  const LONGEST_VALUE = 200;
  const LONGEST_ADDRESS = 120;
  const MOST_OPTIONS = 12;
  const FEW = 5;

  const read = (type, name) => {
    const { get } = Object.getOwnPropertyDescriptor(type.prototype, name);
    return (node) => get.call(node);
  };
  const does = (type, name) => {
    const does = type.prototype[name];
    return (node, ...args) => does.apply(node, args);
  };
  const nodeType = read(Node, "nodeType");
  const firstChild = read(Node, "firstChild");
  const nextSibling = read(Node, "nextSibling");
  const parentNode = read(Node, "parentNode");
  const isConnected = read(Node, "isConnected");
  const ownerDocument = read(Node, "ownerDocument");
  const textContent = read(Node, "textContent");
  const rootOf = does(Node, "getRootNode");
  const data = read(CharacterData, "data");
  const dataOf = (node) => (added ? added.dataOf(node) : data(node));
  const textOf = (node) => (added ? added.textOf(node) : textContent(node));
  const localName = read(Element, "localName");
  const id = read(Element, "id");
  const shadowRoot = read(Element, "shadowRoot");
  const slot = read(Element, "assignedSlot");
  const attribute = does(Element, "getAttribute");
  const has = does(Element, "hasAttribute");
  const matches = does(Element, "matches");
  const closest = does(Element, "closest");
  const inside = does(Element, "querySelectorAll");
  const ownRect = does(Element, "getBoundingClientRect");
  const ownRects = does(Element, "getClientRects");
  const hasShownBox = does(Element, "checkVisibility");
  const rangeAround = does(Range, "selectNodeContents");
  const rangeRects = does(Range, "getClientRects");
  const scrollTo = does(Element, "scrollIntoView");
  const scrollBy = does(Element, "scrollBy");
  const windowOf = read(Document, "defaultView");
  const focused = read(Document, "activeElement");
  const elementFrom = does(Document, "elementFromPoint");
  const bodyOf = read(Document, "body");
  const topOf = read(Document, "documentElement");
  const everywhere = does(Document, "querySelectorAll");

  const isElement = (node) => nodeType(node) === Node.ELEMENT_NODE;
  const flat = (text) => text.replace(/[\u{E000}-\u{F8FF}\u200B-\u200D\uFEFF]/gu, "").replace(/\s+/g, " ").trim();
  const cut = (text, most) => (text.length > most ? `${text.slice(0, most).replace(/[\uD800-\uDBFF]$/, "")}...` : text);
  const quoted = (text, most) => JSON.stringify(cut(flat(text), most));

  const seen = (text) => flat(besideTheChat ? besideTheChat.hides(flat(text)) : text);

  const FRAMES = new Set(["iframe", "frame"]);
  // `null` for one of another site.
  const documentIn = (frame) => {
    try {
      return frame.contentDocument ?? null;
    } catch {
      return null;
    }
  };
  const parentOf = (node) => {
    const parent = (isElement(node) && slot(node)) || parentNode(node);
    if (!parent) return null;
    if (nodeType(parent) === Node.DOCUMENT_NODE) return windowOf(parent)?.frameElement ?? null;
    return nodeType(parent) === Node.DOCUMENT_FRAGMENT_NODE ? (parent.host ?? null) : parent;
  };
  const holds = (outer, inner) => {
    for (let node = inner; node; node = parentOf(node)) if (node === outer) return true;
    return false;
  };
  const upFrom = function* (element) {
    for (let node = element; node; node = parentOf(node)) yield node;
  };

  // A frame that has gone elsewhere leaves its old document behind, in which all is still connected.
  const isInPage = (element) => {
    for (let at = element; at; ) {
      const around = isConnected(at) ? windowOf(ownerDocument(at)) : null;
      if (around === window) return true;
      at = around?.frameElement;
    }
    return false;
  };
  // With `display: contents` an element has no box, and what is in it stands on the page all the same.
  const isBoxless = (element) => getComputedStyle(element).display === "contents";
  // On an element of these kinds `content-visibility` does nothing.
  const NEVER_SKIPS = /^(inline|inline-table|ruby.*|table(?!-cell).*)$/;
  const skipsContent = ({ display, contentVisibility }) => contentVisibility === "hidden" && !NEVER_SKIPS.test(display);
  const isRendered = (element, options) => {
    if (hasShownBox(element, options)) return true;
    if (!isBoxless(element)) return false;
    if (options?.visibilityProperty && getComputedStyle(element).visibility !== "visible") return false;
    for (let [node, around] = [element, parentOf(element)]; around; [node, around] = [around, parentOf(around)]) {
      if (localName(around) === "details" && around.open !== true && localName(node) !== "summary") return false;
      const style = getComputedStyle(around);
      if (style.display !== "contents") return hasShownBox(around) && !skipsContent(style);
    }
    return false;
  };
  const hasSize = ({ width, height }) => width > 0 && height > 0;
  const rectsOf = (element) => {
    if (!isBoxless(element)) return [...ownRects(element)];
    const found = [];
    const walk = (node, isShown, depth) => {
      if (depth > DEEPEST) return;
      if (nodeType(node) === Node.TEXT_NODE && isShown && flat(data(node))) {
        const range = new Range();
        rangeAround(range, node);
        found.push(...rangeRects(range));
      }
      if (!isElement(node)) return;
      const style = getComputedStyle(node);
      const isSeen = style.visibility === "visible";
      if (style.display !== "contents") {
        if (!hasShownBox(node)) return;
        const own = isSeen ? [...ownRects(node)].filter(hasSize) : [];
        found.push(...own);
        // What is in a hidden box can be visible, and what is in one without a size can stand out of it.
        if (own.length || skipsContent(style) || (isSeen && style.overflow !== "visible")) return;
      }
      for (const child of childrenOf(node)) walk(child, isSeen, depth + 1);
    };
    walk(element, false, 0);
    return found;
  };
  const rectOf = (element) => {
    if (!isBoxless(element)) return ownRect(element);
    const rects = rectsOf(element).filter(hasSize);
    if (!rects.length) return new DOMRect();
    const most = (pick, side) => rects.reduce((most, rect) => pick(most, rect[side]), rects[0][side]);
    const [left, top] = [most(Math.min, "left"), most(Math.min, "top")];
    return new DOMRect(left, top, most(Math.max, "right") - left, most(Math.max, "bottom") - top);
  };
  const isVisible = (element) => {
    if (!isInPage(element)) return false;
    for (let at = element; at; at = windowOf(ownerDocument(at)).frameElement) {
      if (!isRendered(at, { visibilityProperty: true })) return false;
      if (at !== element && skipsContent(getComputedStyle(at))) return false;
    }
    return rectsOf(element).some(hasSize);
  };
  // For readers of the screen only: put out of the page, or into one dot of it.
  const isPutAway = (element, style) => {
    if (style.display === "contents" || (style.position !== "absolute" && style.position !== "fixed")) return false;
    const { width, height, right, bottom } = rectOf(element);
    const { scrollX, scrollY } = windowOf(ownerDocument(element));
    if (width <= 1 && height <= 1) return style.overflow !== "visible" || style.clip !== "auto";
    return right + scrollX <= 0 || bottom + scrollY <= 0;
  };

  const INPUTS = {
    button: "button", submit: "button", reset: "button", image: "button", checkbox: "checkbox", radio: "radio button",
    file: "file field", range: "slider", password: "password field", date: "date field", time: "time field",
    "datetime-local": "date and time field", month: "month field", week: "week field", color: "colour field",
    number: "number field", search: "search field",
  };
  const ROLES = {
    button: "button", link: "link", checkbox: "checkbox", radio: "radio button", switch: "switch", tab: "tab",
    menuitem: "menu item", menuitemcheckbox: "menu item", menuitemradio: "menu item", option: "option",
    treeitem: "tree item", combobox: "combobox", listbox: "listbox", textbox: "text field", searchbox: "search field",
    slider: "slider", spinbutton: "number field",
  };
  const CONTROLS = `a[href], button, input, select, textarea, summary, [contenteditable], [onclick], [tabindex], ${
    Object.keys(ROLES).map((role) => `[role=${role}]`).join(", ")}`;
  const roleOf = (element) => attribute(element, "role")?.trim().split(/\s+/)[0].toLowerCase();

  const kindOf = (element) => {
    const tag = localName(element);
    const role = ROLES[roleOf(element)];
    if (tag === "input") {
      const type = element.type;
      if (type === "hidden") return null;
      return (INPUTS[type] === "button" || type === "checkbox") && role ? role : (INPUTS[type] ?? role ?? "text field");
    }
    if (tag === "select") return element.multiple || element.size > 1 ? "list" : "select";
    if (tag === "textarea") return "text field";
    if (tag === "button") return role ?? "button";
    if ((tag === "a" || tag === "area") && has(element, "href")) return role ?? "link";
    if (tag === "summary") return "button";
    if (role) return role;
    const parent = parentNode(element);
    const edits = (node) => node && isElement(node) && node.isContentEditable === true;
    if (edits(element) && !edits(parent)) return "text field";
    if (tag === "body" || tag === "html") return null;
    if (has(element, "onclick") || Number(attribute(element, "tabindex") ?? -1) >= 0) return "clickable";
    return null;
  };
  // Most scripts say only by the hand over it that something can be pressed.
  const looksClickable = (element, style) => {
    if (style.cursor !== "pointer") return false;
    const parent = parentOf(element);
    return !parent || getComputedStyle(parent).cursor !== "pointer";
  };
  const isField = (kind) => /field$|^(select|list|combobox|slider)$/.test(kind);

  const DROPPED = new Set([
    "script", "style", "noscript", "template", "head", "meta", "link", "datalist", "param", "source", "track", "title",
  ]);

  const wordsOf = (element, most = 2_000) => {
    let words = "";
    const walk = (node, isShown, depth) => {
      if (words.length > most || depth > DEEPEST) return;
      if (nodeType(node) === Node.TEXT_NODE) {
        if (isShown) words += dataOf(node).slice(0, most);
        return;
      }
      if (!isElement(node)) return;
      const tag = localName(node);
      if (DROPPED.has(tag) || tag === "select" || tag === "textarea") return;
      if (!isRendered(node)) return;
      const style = getComputedStyle(node);
      if (skipsContent(style)) return;
      const isSeen = style.visibility === "visible";
      if (tag === "img" && isSeen) words += ` ${attribute(node, "alt") ?? ""} `;
      if (tag === "svg") {
        if (isSeen) words += ` ${attribute(node, "aria-label") ?? textContent(node.querySelector(":scope > title") ?? new Text()) } `;
        return;
      }
      const block = tag === "br" || !/^(inline|contents)/.test(style.display);
      if (block) words += " ";
      for (const child of childrenOf(node)) walk(child, isSeen, depth + 1);
      if (block) words += " ";
    };
    walk(element, false, 0);
    return flat(words);
  };
  const childrenOf = function* (node) {
    if (isElement(node)) {
      if (shadowRoot(node)) node = shadowRoot(node);
      else if (localName(node) === "slot" && node.assignedNodes?.().length) return yield* node.assignedNodes();
    }
    for (let child = firstChild(node); child; child = nextSibling(child)) yield child;
  };

  const nameOf = (element, kind) => {
    const root = rootOf(element);
    const named = (attribute(element, "aria-labelledby") ?? "").split(/\s+/).filter(Boolean);
    const labels = named.map((id) => root.querySelector?.(`#${CSS.escape(id)}`)).filter(Boolean);
    const told = flat(labels.map((label) => wordsOf(label) || flat(textOf(label))).join(" "));
    if (told) return told;
    const label = flat(attribute(element, "aria-label") ?? "");
    if (label) return label;
    const tag = localName(element);
    if (tag === "input" && INPUTS[element.type] === "button") {
      const usual = { submit: "Submit", reset: "Reset" }[element.type] ?? "";
      return flat(element.type === "image" ? (attribute(element, "alt") ?? "") : element.value || usual);
    }
    if (isField(kind) || tag === "input") {
      const labels = [...(element.labels ?? [])].map((label) => wordsOf(label)).join(" ");
      return flat(labels) || flat(attribute(element, "placeholder") ?? "") || flat(attribute(element, "title") ?? "");
    }
    return wordsOf(element) || flat(attribute(element, "title") ?? "");
  };

  const secrets = new WeakSet();
  const isForASecret = (autocomplete) => /password|one-time-code|cc-number|cc-csc/i.test(autocomplete);
  const isSecret = (element) => {
    if (localName(element) !== "input") return false;
    const known = element.type === "password" || besideTheChat?.isSecret(element) || isForASecret(attribute(element, "autocomplete") ?? "");
    if (known) secrets.add(element);
    return known || secrets.has(element);
  };
  // A page can turn a password field into an ordinary one at any moment, so that one sees what one types.
  const changesOfKind = new MutationObserver((changes) => {
    for (const { target, attributeName, oldValue } of changes) {
      const was = oldValue ?? "";
      const wasSecret = attributeName === "type" ? was.toLowerCase() === "password" : isForASecret(was);
      if (localName(target) === "input" && wasSecret) secrets.add(target);
    }
  });
  const watched = new WeakSet();
  const keepSecrets = () => {
    for (const root of roots()) {
      for (const field of allIn(root, "input")) isSecret(field);
      if (watched.has(root)) continue;
      watched.add(root);
      changesOfKind.observe(root, { subtree: true, attributeFilter: ["type", "autocomplete"], attributeOldValue: true });
    }
  };
  const whatHasFocus = () => {
    let front = focused(document);
    while (front) {
      const within = FRAMES.has(localName(front)) ? documentIn(front) : null;
      const deeper = within ? focused(within) : shadowRoot(front)?.activeElement;
      if (!deeper) break;
      front = deeper;
    }
    return front;
  };
  const isDisabled = (element) =>
    matches(element, ":disabled") || closest(element, "[aria-disabled=true], [inert]") !== null;
  const edits = (element) => element.isContentEditable === true;

  const stateOf = (element, kind) => {
    const state = [];
    const tag = localName(element);
    const says = (name) => attribute(element, `aria-${name}`);
    if (tag === "input" && ["checkbox", "radio"].includes(element.type)) {
      state.push(element.indeterminate ? "half checked" : element.checked ? "checked" : "not checked");
    } else if (says("checked")) {
      state.push({ true: "checked", mixed: "half checked" }[says("checked")] ?? "not checked");
    } else if (isSecret(element)) {
      state.push(element.value ? "filled" : "empty");
    } else if (tag === "select") {
      const options = [...element.options];
      const label = (option) => quoted(option.label || option.text, LONGEST_NAME);
      const chosen = options.filter((option) => option.selected);
      const more = options.length > MOST_OPTIONS ? ` and ${options.length - MOST_OPTIONS} more` : "";
      state.push(chosen.length ? `= ${chosen.slice(0, MOST_OPTIONS).map(label).join(" and ")}` : "nothing chosen");
      state.push(`of ${options.slice(0, MOST_OPTIONS).map(label).join(", ")}${more}`);
    } else if (tag === "input" && element.type === "file") {
      const files = [...element.files].map((file) => quoted(file.name, LONGEST_NAME));
      state.push(files.length ? `= ${files.slice(0, FEW).join(" and ")}` : "empty");
    } else if (isField(kind)) {
      const value = edits(element) ? wordsOf(element) : (element.value ?? says("valuetext") ?? says("valuenow"));
      if (typeof value === "string") state.push(value ? `= ${quoted(value, LONGEST_VALUE)}` : "empty");
      if (tag === "input" && element.type === "range") state.push(`from ${element.min || 0} to ${element.max || 100}`);
    }
    const isOpen = tag === "summary" ? String(parentNode(element)?.open === true) : says("expanded");
    if (isOpen) state.push(isOpen === "true" ? "open" : "closed");
    if (says("selected") === "true") state.push("selected");
    if (says("pressed") === "true") state.push("pressed");
    if (says("current") && says("current") !== "false") state.push("current");
    if (element.readOnly === true) state.push("cannot be changed");
    if (isDisabled(element)) state.push("disabled");
    if (says("invalid") === "true") state.push("invalid");
    if (focused(ownerDocument(element)) === element && element !== bodyOf(ownerDocument(element))) state.push("focused");
    return state;
  };
  const placeOf = (element) => {
    if (localName(element) !== "a") return "";
    const { origin, href } = element;
    if (!/^https?:/.test(href)) return "";
    const here = windowOf(ownerDocument(element)).location;
    const [page, within] = href.split("#");
    if (page === here.href.split("#")[0]) return within ? ` to #${cut(within, LONGEST_ADDRESS)}` : "";
    return ` to ${cut(origin === here.origin ? href.slice(origin.length) : href, LONGEST_ADDRESS)}`;
  };

  const numbers = new WeakMap();
  const byNumber = new Map();
  let next = 1;
  const signature = (kind, name) => `${kind}\n${name}`;
  const isGone = ({ element }) => !element.deref() || !isInPage(element.deref());
  const number = (element, kind, name) => {
    let given = numbers.get(element);
    if (given === undefined) {
      given = next++;
      numbers.set(element, given);
    }
    byNumber.set(given, { element: new WeakRef(element), kind, name });
    return given;
  };
  // A page that builds itself anew has other elements for the same controls. One that nothing else is like keeps its number.
  const rename = (controls) => {
    const alike = (all, of) => {
      const groups = new Map();
      for (const one of all) {
        const key = signature(...of(one));
        groups.set(key, [...(groups.get(key) ?? []), one]);
      }
      return groups;
    };
    const lost = [...byNumber].filter(([, control]) => isGone(control));
    if (!lost.length) return;
    const now = alike(controls, ({ kind, name }) => [kind, name]);
    for (const [key, group] of alike(lost, ([, { kind, name }]) => [kind, name])) {
      const [given] = group[0];
      const same = now.get(key) ?? [];
      if (group.length > 1 || same.length !== 1 || numbers.has(same[0].element)) continue;
      numbers.set(same[0].element, given);
    }
  };

  const look = (root, isOnlyRead = false) => {
    const began = performance.now();
    const out = [];
    const controls = [];
    let letters = 0;
    let nodes = 0;
    let isCut = false;
    let atLineStart = true;
    let gap = false;
    let lineMark = "";

    const put = (piece, length = piece.length) => {
      if (atLineStart && lineMark) {
        out.push(lineMark);
        lineMark = "";
      } else if (gap && !atLineStart) {
        out.push(" ");
      }
      out.push(piece);
      letters += length;
      atLineStart = gap = false;
    };
    const line = (around) => {
      if (around?.cell) {
        gap = true;
      } else if (!atLineStart) {
        out.push("\n");
        atLineStart = true;
        gap = false;
      }
    };
    const text = (whole) => {
      const words = flat(whole);
      if (/^\s/.test(whole)) gap = true;
      if (!words) return;
      put(words);
      gap = /\s$/.test(whole);
    };

    const control = (element, kind, around) => {
      const name = nameOf(element, kind);
      const holdsMore = !isField(kind) && inside(element, CONTROLS).length > 0;
      // Of a whole card that can be pressed the words stand behind it, in their own order.
      const opens = holdsMore || (name.length > LONGEST_NAME && !has(element, "aria-label"));
      const one = { element, kind, name, opens, number: 0 };
      controls.push(one);
      gap = gap || !atLineStart;
      put(one, 40 + Math.min(name.length, LONGEST_NAME));
      gap = true;
      return opens && !isField(kind) ? { ...around, pressed: true } : null;
    };

    const walk = (node, around, depth) => {
      if (letters > MOST_LETTERS || nodes > MOST_NODES || depth > DEEPEST || performance.now() - began > MOST_MILLISECONDS) {
        isCut = true;
        return;
      }
      nodes += 1;
      if (nodeType(node) === Node.TEXT_NODE) {
        if (around.hidden) return;
        if (!around.pre) return text(dataOf(node));
        for (const [at, part] of dataOf(node).split("\n").entries()) {
          if (at) line(around);
          if (part.trim()) put(part.trimEnd());
        }
        return;
      }
      if (!isElement(node)) return;
      const tag = localName(node);
      if (DROPPED.has(tag)) return;
      const style = getComputedStyle(node);
      if (style.display === "none" || !isRendered(node)) return;
      const hidden = style.visibility !== "visible";
      const isEmpty = style.display === "contents" && !hidden && kindOf(node) !== null && !rectsOf(node).some(hasSize);
      const kind = hidden || isEmpty ? null : (kindOf(node) ?? (!around.pressed && looksClickable(node, style) ? "clickable" : null));
      if (isPutAway(node, style) && !kind) return;
      // Pages lay their own picture of a box over the real one, which stays there and is pressed.
      const isFaint = Number(style.opacity) === 0 && style.display !== "contents";
      if (isFaint && !(kind && isField(kind)) && tag !== "input") return;

      const block = !/^(inline|contents|ruby|none)/.test(style.display);
      around = { ...around, hidden };
      // What is folded away is there and rendered, but has no place on the page.
      const isFolded = tag === "details" && node.open !== true;
      const skips = skipsContent(style);
      const into = (more = {}) => {
        if (skips) return;
        for (const child of childrenOf(node)) {
          if (isFolded && !(isElement(child) && localName(child) === "summary")) continue;
          walk(child, { ...around, ...more }, depth + 1);
        }
      };
      if (tag === "br") return line(around);
      if (tag === "hr") return line(around);
      if (kind) {
        if (kind === "clickable" && isPutAway(node, style)) return;
        if (block) line(around);
        const more = control(node, kind, around);
        if (more) into(more);
        if (block) line(around);
        return;
      }
      if (hidden) return into();
      if (FRAMES.has(tag)) {
        const { width, height } = rectOf(node);
        if (skips || width < 2 || height < 2) return;
        const document = documentIn(node);
        const named = attribute(node, "title") || attribute(node, "name");
        const called = named ? ` ${quoted(named, LONGEST_NAME)}` : "";
        line(around);
        if (document && bodyOf(document)) {
          put(`(frame${called})`);
          line(around);
          walk(bodyOf(document), { ...around, pressed: false }, depth + 1);
          line(around);
          put(`(end of the frame${called})`);
        } else {
          let host = "";
          try {
            host = new URL(node.src).host;
          } catch {}
          put(`(frame${called} of another site${host ? `, ${host}` : ""}, which cannot be looked into)`);
        }
        return line(around);
      }
      if (["img", "canvas", "video", "audio", "svg", "object", "embed"].includes(tag)) {
        if (skips) return;
        const { width, height } = rectOf(node);
        const words = flat(attribute(node, "alt") ?? attribute(node, "aria-label") ?? "");
        const what = { img: "picture", svg: "picture", canvas: "drawing" }[tag] ?? tag;
        if (words) put(`(${what} ${quoted(words, LONGEST_NAME)})`);
        else if (width >= 40 && height >= 40 && attribute(node, "aria-hidden") !== "true") put(`(${what})`);
        return;
      }
      if (tag === "pre" || style.whiteSpace === "pre") {
        line(around);
        into({ pre: true });
        return line(around);
      }
      const role = roleOf(node);
      const level = /^h([1-6])$/.exec(tag)?.[1] ?? (role === "heading" ? (attribute(node, "aria-level") ?? 2) : null);
      if (level) {
        line(around);
        if (!around.cell) lineMark = `${"#".repeat(Number(level) || 2)} `;
        into({ cell: true });
        gap = false;
        line(around);
        lineMark = "";
        return;
      }
      if (tag === "li") {
        line(around);
        if (!around.cell) lineMark = "- ";
        into();
        line(around);
        lineMark = "";
        return;
      }
      if (tag === "tr") {
        line(around);
        into({ row: { cells: 0 } });
        return line(around);
      }
      if ((tag === "td" || tag === "th") && around.row) {
        if (around.row.cells++) {
          gap = true;
          put("|");
        }
        gap = true;
        into({ cell: true });
        gap = true;
        return;
      }
      if (tag === "dialog" || role === "dialog" || role === "alertdialog") {
        const name = nameOf(node, "dialog");
        const label = has(node, "aria-label") || has(node, "aria-labelledby") ? ` ${quoted(name, LONGEST_NAME)}` : "";
        line(around);
        put(`(dialog${label})`);
        line(around);
        into();
        line(around);
        put(`(end of the dialog${label})`);
        return line(around);
      }
      if (block) line(around);
      else if (style.display !== "inline" && style.display !== "contents") gap = true;
      into();
      if (block) line(around);
      else if (style.display !== "inline" && style.display !== "contents") gap = true;
    };

    if (root) walk(root, { cell: false, pre: false, hidden: false, pressed: false, row: null }, 0);
    if (isOnlyRead) return { out, controls, isCut };
    rename(controls);
    for (const one of controls) one.number = number(one.element, one.kind, one.name);
    return { out, controls, isCut };
  };

  let told = [];
  const tell = (element, kind, name) => {
    const given = number(element, kind, name);
    told.push([given, kind, cut(name, LONGEST_NAME)]);
    return given;
  };
  const describe = ({ element, kind, name, opens }) => {
    const words = name && !opens ? ` ${quoted(name, LONGEST_NAME)}` : "";
    const other = id(element) || attribute(element, "name") || attribute(element, "data-testid") || "";
    const called = !words && !opens && other ? ` called ${quoted(other, LONGEST_NAME)}` : "";
    const state = stateOf(element, kind);
    if (isCovered(element)) state.push("covered");
    const stands = state.length ? ` ${state.join(", ")}` : "";
    return `[${tell(element, kind, name)} ${kind}${words}${called}${placeOf(element)}${stands}]`;
  };
  const whole = () => look(bodyOf(document) ?? topOf(document));

  const offsetOf = (document) => {
    let [x, y] = [0, 0];
    for (let frame = windowOf(document)?.frameElement; frame; frame = windowOf(ownerDocument(frame))?.frameElement) {
      const { left, top } = rectOf(frame);
      x += left + frame.clientLeft;
      y += top + frame.clientTop;
    }
    return [x, y];
  };
  const inFront = (x, y) => {
    let front = elementFrom(document, x, y);
    for (let depth = 0; front && depth < 50; depth += 1) {
      const document = FRAMES.has(localName(front)) ? documentIn(front) : null;
      let deeper = null;
      if (document) {
        const [left, top] = offsetOf(document);
        deeper = elementFrom(document, x - left, y - top);
      } else if (shadowRoot(front)) {
        const [left, top] = offsetOf(ownerDocument(front));
        deeper = shadowRoot(front).elementFromPoint(x - left, y - top);
      }
      if (!deeper || deeper === front) break;
      front = deeper;
    }
    return front;
  };
  const bringIntoView = (element, place) => {
    if (!isBoxless(element)) return scrollTo(element, { block: place, inline: place, behavior: "instant" });
    // `scrollIntoView` does nothing without a box, so all around it is scrolled one by one.
    const moves = (from, to, low, high) => (place === "nearest" && from >= low && to <= high ? 0 : (from + to - low - high) / 2);
    let fixedIn = null;
    for (const node of upFrom(element)) {
      const { display, position } = getComputedStyle(node);
      const around = ownerDocument(node);
      const isPage = node === topOf(around);
      // Without a doctype the body scrolls the page as well.
      if (display === "contents" || (isPage ? fixedIn === around : node === around.scrollingElement)) continue;
      if (position === "fixed") fixedIn = around;
      const [left, top] = offsetOf(ownerDocument(element));
      const [x, y] = offsetOf(around);
      const own = rectOf(element);
      const view = windowOf(around);
      const box = isPage ? new DOMRect(0, 0, view.innerWidth, view.innerHeight) : ownRect(node);
      const by = {
        left: moves(own.left + left, own.right + left, box.left + x, box.right + x),
        top: moves(own.top + top, own.bottom + top, box.top + y, box.bottom + y),
        behavior: "instant",
      };
      if (isPage) view.scrollBy(by);
      else scrollBy(node, by);
    }
  };
  const labelOf = (element) => {
    for (const node of upFrom(element)) if (localName(node) === "label") return node;
    return null;
  };
  const takes = (element, front) => {
    if (!front) return false;
    if (holds(element, front)) return true;
    // A press on its label is one on the field.
    if (labelOf(front)?.control === element) return true;
    return holds(front, element) && getComputedStyle(element).pointerEvents === "none";
  };
  const points = (element) => {
    const [left, top] = offsetOf(ownerDocument(element));
    const found = [];
    for (const rect of rectsOf(element)) {
      const x = [Math.max(0, rect.left + left), Math.min(innerWidth, rect.right + left)];
      const y = [Math.max(0, rect.top + top), Math.min(innerHeight, rect.bottom + top)];
      const [width, height] = [x[1] - x[0], y[1] - y[0]];
      if (width <= 0 || height <= 0) continue;
      for (const [across, down] of [[0.5, 0.5], [0.25, 0.5], [0.75, 0.5], [0.5, 0.25], [0.5, 0.75]]) {
        found.push({ x: x[0] + width * across, y: y[0] + height * down, size: width * height });
      }
    }
    // Into the middle of the largest part first.
    return found.map((point, turn) => ({ ...point, turn: turn % 5 })).sort((a, b) => a.turn - b.turn || b.size - a.size);
  };
  const isCovered = (element) => {
    const [point] = points(element);
    return point !== undefined && !takes(element, inFront(point.x, point.y));
  };

  const fault = (ours, theirs = "", again = false) => ({ fault: { ours, theirs, again }, names: told, next });
  const named = (elements) => {
    const lines = elements.slice(0, FEW).map((element) => {
      const kind = kindOf(element);
      if (kind) return describe({ element, kind, name: nameOf(element, kind), opens: false });
      const name = wordsOf(element);
      return `[${tell(element, localName(element), name)} ${localName(element)} ${quoted(name, LONGEST_NAME)}]`;
    });
    const more = elements.length - lines.length;
    return lines.join("\n") + (more > 0 ? `\nand ${more} more` : "");
  };

  const allIn = (root, selector) =>
    nodeType(root) === Node.DOCUMENT_NODE ? everywhere(root, selector) : root.querySelectorAll(selector);
  const roots = () => {
    const found = [document];
    for (let at = 0; at < found.length; at += 1) {
      for (const element of allIn(found[at], "*")) {
        if (shadowRoot(element)) found.push(shadowRoot(element));
        else if (FRAMES.has(localName(element)) && documentIn(element)) found.push(documentIn(element));
      }
    }
    return found;
  };
  const findAll = (selector) => {
    const words = /^\s*text\s*=\s*(.*)$/s.exec(selector)?.[1];
    if (words === undefined) {
      const css = selector.replace(/^\s*css\s*=/, "");
      try {
        new DocumentFragment().querySelector(css);
      } catch {
        return null;
      }
      return roots().flatMap((root) => [...allIn(root, css)]);
    }
    const exact = /^(["'])(.*)\1$/s.exec(words.trim())?.[2];
    const wanted = flat(exact ?? words);
    const low = wanted.toLowerCase();
    const fits = (text) => (exact === undefined ? seen(text).toLowerCase().includes(low) : seen(text) === wanted);
    const isDropped = (node) => isElement(node) && DROPPED.has(localName(node));
    const textIn = (element) => {
      const isButton = localName(element) === "input" && INPUTS[element.type] === "button";
      return isButton ? nameOf(element, "button") : textOf(element);
    };
    const said = (node) => {
      if (isDropped(node)) return "";
      if (!isElement(node) || !firstChild(node)) return isElement(node) ? textIn(node) : (textOf(node) ?? "");
      let all = "";
      for (let child = firstChild(node); child; child = nextSibling(child)) all += said(child);
      return all;
    };
    const found = [];
    for (const root of roots()) {
      for (const element of allIn(root, nodeType(root) === Node.DOCUMENT_NODE ? "body, body *" : "*")) {
        if (DROPPED.has(localName(element)) || !fits(textIn(element))) continue;
        // The innermost: all around it have these words too.
        let deeper = false;
        for (let child = firstChild(element); child && !deeper; child = nextSibling(child)) {
          deeper = isElement(child) && !isDropped(child) && fits(textOf(child));
        }
        if (!deeper && fits(said(element))) found.push(element);
      }
    }
    return found;
  };

  const partsOf = (text) =>
    text.replace(/([a-z\d])([A-Z])/g, "$1 $2").toLowerCase().split(/[^\p{L}\p{N}]+/u).filter((part) => part.length > 1);
  const nearest = (selector) => {
    const wanted = partsOf(selector.replace(/^\s*text\s*=/, ""));
    const { controls } = whole();
    const scored = controls.map((one, place) => {
      const { element, kind, name } = one;
      const about = ["id", "class", "name", "placeholder", "data-testid", "title", "type", "href"];
      const parts = partsOf(seen([kind, name, localName(element), ...about.map((of) => attribute(element, of) ?? "")].join(" ")));
      const like = (part) => parts.some((other) => other === part) * 2 || parts.some((other) => other.includes(part) || part.includes(other)) * 1;
      return { one, place, score: wanted.reduce((all, part) => all + like(part), 0) };
    });
    const best = scored.filter(({ score }) => score).sort((a, b) => b.score - a.score || a.place - b.place);
    const some = best.length ? best : scored;
    if (!some.length) return "The page has no controls at all.";
    const lines = some.slice(0, FEW).map(({ one }) => describe(one));
    const how = best.length ? "What comes nearest" : "None is like it. The page begins with";
    return `${how}:\n${lines.join("\n")}`;
  };

  const call = (name) => `\`${besideTheChat ? "" : "page."}${name}\``;
  const SELECTORS =
    "Take the number from `page.look()`, a selector of CSS such as `#save`, or words that stand there, as in `text=Save`.";
  const resolve = (target, was) => {
    if (typeof target === "number") {
      let one = byNumber.get(target);
      if (one && isGone(one)) {
        whole();
        one = byNumber.get(target);
      }
      if (one && !isGone(one)) return { element: one.element.deref() };
      const then = one ?? was;
      if (!then) {
        return fault(`No control had the number ${target} the last time you looked. Call ${call("look()")} and take one from there.`);
      }
      const isFromAnother = `The number ${target} is from another page than the one that is open now.`;
      const how = "Take a number from below, or look again.";
      // The agent may not know what stands at another site, not even what a control there was called.
      if (!one && was.site && was.site !== location.origin) return fault(`${isFromAnother} ${how}`, nearest(""));
      const like = whole().controls.filter((now) => signature(now.kind, now.name) === signature(then.kind, then.name));
      const what = `${target} was ${then.kind}${then.name ? ` ${quoted(then.name, LONGEST_NAME)}` : ""}.`;
      const now = like.length ? `Like it now:\n${like.slice(0, FEW).map(describe).join("\n")}` : nearest(`${then.kind} ${then.name}`);
      const why = one
        ? `What had the number ${target} is no longer in the page, which has built itself anew.`
        : isFromAnother;
      return fault(`${why} ${how}`, `${what} ${now}`, one !== undefined);
    }
    const found = findAll(target);
    if (!found) return fault(`\`${target}\` is no selector that is known here. ${SELECTORS}`);
    const visible = found.filter(isVisible);
    // Of "Home" and "Send home" the first is meant.
    const exactly = visible.filter((element) => `text=${flat(wordsOf(element))}`.toLowerCase() === flat(target).toLowerCase());
    const shown = exactly.length === 1 ? exactly : visible;
    if (shown.length === 1) return { element: shown[0] };
    if (shown.length) {
      const how = "Take the number of the one you mean, or a selector that fits only that";
      return fault(`${shown.length} elements fit \`${target}\`. ${how}.`, named(shown), true);
    }
    if (found.length) return { element: found[0] };
    // In an answer beside the chat `***` would stand for the words if they are what the person has typed, and so say that they
    // are right.
    return fault(besideTheChat ? "Nothing in the page fits these words." : `Nothing in the page fits \`${target}\`.`, nearest(target), true);
  };

  const frame = () =>
    new Promise((done) => {
      // A page that is not shown gets no frames.
      const late = setTimeout(done, 100);
      requestAnimationFrame(() => {
        clearTimeout(late);
        done();
      });
    });
  const about = (element) => {
    const kind = kindOf(element) ?? localName(element);
    return { element, kind, name: nameOf(element, kind), opens: false };
  };
  const isHidden = (element) => {
    const list = localName(element) === "option" ? closest(element, "select") : null;
    if (list) return fault(`It is an option of a list, and is chosen with ${call("selectOption")}.`, describe(about(list)));
    return fault("It is there but hidden, so nobody can press it. Do first what makes it appear.", describe(about(element)), true);
  };

  const reach = async (element, isPress) => {
    if (!isVisible(element)) return isHidden(element);
    if (isPress && isDisabled(element)) {
      return fault("It is disabled, so pressing it does nothing. The page may want something else first.", describe(about(element)), true);
    }
    const hit = () => points(element).find(({ x, y }) => takes(element, inFront(x, y)));
    if (!hit()) bringIntoView(element, "center");
    const before = rectOf(element);
    await frame();
    await frame();
    if (!isInPage(element)) return fault("It went away before it could be pressed.", "", true);
    const after = rectOf(element);
    if (["left", "top", "width", "height"].some((side) => Math.abs(before[side] - after[side]) > 0.5)) {
      return fault("It does not stop moving, so it cannot be pressed.", describe(about(element)), true);
    }
    const point = hit();
    if (point) return { x: point.x, y: point.y };
    const [middle] = points(element);
    if (!middle) return fault("It lies outside of what can be scrolled to.", describe(about(element)), true);
    return covers(element, inFront(middle.x, middle.y));
  };
  const covers = (element, front) => {
    // The outermost that does not hold the element too, for a part of a dialog says little.
    let over = front;
    for (const node of front ? upFrom(front) : []) {
      if (holds(node, element)) break;
      over = node;
    }
    if (!over) return fault("Something lies over it that takes the press.", describe(about(element)), true);
    const words = cut(wordsOf(over), LONGEST_VALUE);
    const { controls } = look(over);
    const its = controls.length ? ` Its controls:\n${controls.slice(0, FEW).map(describe).join("\n")}` : "";
    return fault(
      "Something else lies over it and would take the press. Close that first, or wait until it is gone.",
      `${describe(about(element))} lies under <${localName(over)}>${words ? ` ${JSON.stringify(words)}` : ""}.${its}`,
      true,
    );
  };

  const fieldOf = (element, isOne) => {
    if (isOne(element)) return element;
    const label = labelOf(element);
    if (label?.control && isOne(label.control)) return label.control;
    const within = [...inside(element, "input, select, textarea, [contenteditable]")].filter(isOne);
    return within.length === 1 ? within[0] : null;
  };
  const DATES = { date: 1, "datetime-local": 4, time: 1, month: 0, week: 0 };
  const wayOf = (element) => {
    const tag = localName(element);
    if (tag === "textarea") return "lines";
    if (tag !== "input") return edits(element) ? "lines" : null;
    if (element.type in DATES) return "date";
    if (element.type === "range") return "slider";
    return ["text", "search", "email", "url", "tel", "password", "number"].includes(element.type) ? "text" : null;
  };
  const faultOfLoneLabel = (element, what) => {
    const label = labelOf(element);
    if (!label || label.control) return null;
    const how = `If it does not come, take the number of the ${what} from ${call("look()")}.`;
    return fault(`No ${what} belongs to this label yet. ${how}`, describe(about(label)), true);
  };
  const noField = (found) => {
    const isAlone = faultOfLoneLabel(found, "field");
    if (isAlone) return isAlone;
    const element = labelOf(found)?.control ?? found;
    const tag = localName(element);
    const kinds = {
      checkbox: `It is ticked with ${call("click")}.`, radio: `It is chosen with ${call("click")}.`,
      file: besideTheChat
        ? "In a page beside the chat only the user gives a file: ask them with `ask`."
        : "Files go into it with `page.setInputFiles`.",
      color: besideTheChat
        ? "In a page beside the chat only the user sets it: ask them with `ask`."
        : "Set it with `page.evaluate`: give its `value`, and dispatch an `input` and a `change` event.",
    };
    const how = tag === "select" ? `An option is chosen with ${call("selectOption")}.` : (tag === "input" && kinds[element.type]) || "";
    return fault(`That is no field to write into. ${how}`.trim(), describe(about(element)));
  };

  const setValue = (element, value) => {
    const type = localName(element) === "textarea" ? HTMLTextAreaElement : HTMLInputElement;
    Object.getOwnPropertyDescriptor(type.prototype, "value").set.call(element, value);
  };
  const beside = (type, value) => {
    const last = /\d+(?=\D*$)/.exec(value)[0];
    const by = { date: 3, "datetime-local": 5, time: 2, month: 2, week: 2 }[type];
    // Of a time it is the minute, although seconds may follow.
    const numbers = [...value.matchAll(/\d+/g)];
    const part = numbers[by - 1] ?? numbers[numbers.length - 1] ?? last;
    const now = Number(part[0]);
    const lowest = type === "time" || type === "datetime-local" ? 0 : 1;
    const other = String(now > lowest ? now - 1 : now + 1).padStart(part[0].length, "0");
    const neighbour = value.slice(0, part.index) + other + value.slice(part.index + part[0].length);
    return [neighbour, now > lowest ? "ArrowUp" : "ArrowDown"];
  };

  // Puts a field one step beside the value, so that one key brings it there, and the page hears of it as from a person.
  const steer = (element, value) => {
    const { type } = element;
    element.focus();
    if (type === "range") {
      const { min, max, step } = element;
      const by = step === "any" ? (Number(max || 100) - Number(min || 0)) / 100 : Number(step) || 1;
      const wanted = Number(value);
      const low = wanted - by >= Number(min || 0);
      if (String(element.value) === String(wanted)) return { keys: [] };
      setValue(element, String(low ? wanted - by : wanted + by));
      return { keys: [low ? "ArrowUp" : "ArrowDown"] };
    }
    if (value === "") {
      const parts = { date: 3, "datetime-local": 6, time: 3, month: 2, week: 2 }[type];
      return { keys: element.value ? Array(parts).fill(["Delete", "ArrowRight"]).flat() : [] };
    }
    const probe = ownerDocument(element).createElement("input");
    probe.type = type;
    setValue(probe, value);
    if (!probe.value) {
      const like = { date: "2026-12-24", "datetime-local": "2026-12-24T18:30", time: "18:30", month: "2026-12", week: "2026-W52" };
      return fault(`The field takes a value like \`${like[type]}\`, and not \`${cut(value, LONGEST_NAME)}\`.`);
    }
    if (element.value === probe.value) return { keys: [] };
    const [neighbour, key] = beside(type, probe.value);
    setValue(element, neighbour);
    return { keys: [...Array(DATES[type]).fill("ArrowRight"), key] };
  };

  const optionsOf = (element) =>
    `It has:\n${[...element.options].slice(0, 30).map((option) => {
      const label = quoted(option.label || option.text, LONGEST_NAME);
      const value = option.value !== option.text ? ` with the value ${quoted(option.value, LONGEST_NAME)}` : "";
      return `${label}${value}${option.disabled ? ", disabled" : ""}`;
    }).join("\n")}${element.options.length > 30 ? `\nand ${element.options.length - 30} more` : ""}`;

  const EVENTS = ["pointerdown", "mousedown", "pointerup", "mouseup", "click", "auxclick", "dblclick"];
  let guard = null;
  const watch = (event) => {
    if (!guard || !event.isTrusted) return;
    if (guard.front === null) {
      guard.front = event.composedPath()[0];
      guard.missed = !takes(guard.element, guard.front) && !holds(guard.front, guard.element);
    }
    if (guard.missed) {
      event.preventDefault();
      event.stopImmediatePropagation();
    }
  };
  const windows = () => roots().filter((root) => nodeType(root) === Node.DOCUMENT_NODE).map(windowOf);
  // The events of a press go to the document in there, and none comes to a window that can be listened in.
  const isClosedFrame = (element) =>
    ["iframe", "frame", "fencedframe", "object", "embed"].includes(localName(element)) &&
    !(FRAMES.has(localName(element)) && documentIn(element));

  const meant = (target, was) => resolve(target, was);
  const faultOfDisabledList = (element) =>
    isDisabled(element) ? fault("The list is disabled.", describe(about(element)), true) : null;
  const listOf = (target, was) => {
    const found = meant(target, was);
    if (found.fault) return found;
    const element = fieldOf(found.element, (element) => localName(element) === "select");
    if (!element) {
      if (!isVisible(found.element)) return isHidden(found.element);
      const isAlone = faultOfLoneLabel(found.element, "list");
      if (isAlone) return isAlone;
      return fault("That is no list to choose from. If it only looks like one, press it, look, and press the option.", describe(about(found.element)));
    }
    if (!isVisible(element)) return isHidden(element);
    return faultOfDisabledList(element) ?? { element };
  };
  const elementOf = (number) => {
    const element = byNumber.get(number)?.element.deref();
    return element && isInPage(element) ? element : null;
  };
  const added = besideTheChat?.adds({
    about, allIn, bodyOf, childrenOf, data, describe, documentIn, DROPPED, edits, elementOf, fault, faultOfDisabledList, fieldOf, flat, isBoxless, isClosedFrame,
    isField, isRendered, isSecret, isVisible, kindOf, localName, look, matches, offsetOf, optionsOf, rectOf, roots, seen, setValue, textContent,
    upFrom, whatHasFocus, wordsOf,
  });
  return {
    ...added,
    begin(first, typed) {
      besideTheChat?.knows(typed);
      keepSecrets();
      next = Math.max(next, first);
      told = [];
      return next;
    },
    look(target, was) {
      let root = bodyOf(document) ?? topOf(document);
      if (target !== null) {
        const found = meant(target, was);
        if (found.fault) return found;
        root = found.element;
      }
      const { out, controls, isCut } = look(root);
      const text = out.map((piece) => (typeof piece === "string" ? piece : describe(piece))).join("");
      const names = controls.map(({ number, kind, name }) => [number, kind, cut(name, LONGEST_NAME)]);
      return { text: text.trim(), names: names.slice(0, 5_000), next, isCut };
    },
    async ready(target, was, isPress) {
      const found = meant(target, was);
      if (found.fault) return found;
      const ready = await reach(found.element, isPress);
      return ready.fault ? ready : { ...ready, number: number(found.element, kindOf(found.element) ?? localName(found.element), about(found.element).name), next };
    },
    async field(target, was) {
      const found = meant(target, was);
      if (found.fault) return found;
      const element = fieldOf(found.element, (element) => wayOf(element) !== null);
      if (!element) return noField(found.element);
      if (element.readOnly === true) return fault("The field cannot be changed.", describe(about(element)), true);
      const ready = await reach(element, true);
      const { kind, name } = about(element);
      return ready.fault ? ready : { ...ready, way: wayOf(element), number: number(element, kind, name), next };
    },
    async list(target, was) {
      const found = listOf(target, was);
      if (found.fault) return found;
      const ready = await reach(found.element, false);
      const { kind, name } = about(found.element);
      return ready.fault ? ready : { ...ready, number: number(found.element, kind, name), next };
    },
    async focus(target, was) {
      const found = meant(target, was);
      if (found.fault) return found;
      if (!isVisible(found.element)) return isHidden(found.element);
      found.element.focus();
      return { done: true };
    },
    // The page can do something about the mouse over it: take it away, or lay something over it.
    arm(number, x, y) {
      const element = byNumber.get(number)?.element.deref();
      if (!element || !isInPage(element)) return fault("It went away as it was pressed.", "", true);
      const front = inFront(x, y);
      if (!takes(element, front)) return covers(element, front);
      guard = { element, front: null, missed: false, isIntoFrame: isClosedFrame(front), windows: windows() };
      for (const at of guard.windows) for (const type of EVENTS) at.addEventListener(type, watch, { capture: true, passive: false });
      return { done: true };
    },
    disarm() {
      const held = guard;
      guard = null;
      if (!held) return {};
      for (const at of held.windows) for (const type of EVENTS) at.removeEventListener(type, watch, { capture: true });
      if (held.missed) return isInPage(held.element) ? covers(held.element, held.front) : fault("It went away as it was pressed.", "", true);
      if (held.front || held.isIntoFrame) return { isIntoFrame: !held.front };
      // It was let go all the same, so it is not pressed once more.
      return fault("Whether the press came to it cannot be told. Look at the page before you press again.", describe(about(held.element)));
    },
    selectAll(number) {
      const element = byNumber.get(number)?.element.deref();
      if (!element || !isInPage(element)) return fault("The field went away as it was pressed.", "", true);
      const front = whatHasFocus();
      if (front !== element && !holds(element, front)) element.focus();
      if (edits(element)) windowOf(ownerDocument(element)).getSelection().selectAllChildren(element);
      else element.select();
      return { isEmpty: edits(element) ? !flat(textContent(element)) : !element.value };
    },
    steer(number, value) {
      const element = byNumber.get(number)?.element.deref();
      return element ? steer(element, value) : fault("The field went away as it was pressed.", "", true);
    },
    showsInstead(number, wanted) {
      const element = byNumber.get(number)?.element.deref();
      if (!element || !isInPage(element)) return null;
      const value = edits(element) ? element.innerText.replace(/\n$/, "") : element.value;
      const same = (text) => text.replace(/\s+/g, " ").trim();
      if (same(value) === same(wanted) || (element.type === "range" && Number(value) === Number(wanted))) return null;
      return { value: isSecret(element) ? null : cut(value, LONGEST_VALUE) };
    },
    async options(target, was, wanted) {
      const found = listOf(target, was);
      if (found.fault) return found;
      const { element } = found;
      const options = [...element.options];
      const chosen = [];
      for (const want of wanted) {
        const fits = (option) => {
          if (typeof want === "string") return option.value === want || flat(option.label || option.text) === flat(want);
          if (want.index !== undefined && options.indexOf(option) !== want.index) return false;
          if (want.value !== undefined && option.value !== want.value) return false;
          return want.label === undefined || flat(option.label || option.text) === flat(want.label);
        };
        const option = options.find(fits);
        if (!option) return fault(`The list has no option \`${typeof want === "string" ? cut(want, LONGEST_NAME) : JSON.stringify(want)}\`.`, optionsOf(element), true);
        if (matches(option, ":disabled")) return fault("That option is disabled.", optionsOf(element), true);
        chosen.push(option);
      }
      const given = number(element, about(element).kind, about(element).name);
      if (element.multiple || element.size > 1) {
        const press = (option) => number(option, "option", flat(option.label || option.text));
        const drop = chosen.length ? [] : options.filter((option) => option.selected);
        return { number: given, next: next + chosen.length + drop.length, press: [...chosen, ...drop].map(press), drops: !chosen.length };
      }
      const [option] = chosen;
      element.focus();
      if (options[element.selectedIndex] === option) return { number: given, next, keys: [] };
      const free = options.filter((option) => !matches(option, ":disabled"));
      const place = free.indexOf(option);
      const beside = free[place - 1] ?? free[place + 1];
      element.selectedIndex = beside ? options.indexOf(beside) : -1;
      return { number: given, next, keys: [free[place - 1] || !beside ? "ArrowDown" : "ArrowUp"] };
    },
    chosen(number, wanted) {
      const element = byNumber.get(number)?.element.deref();
      if (!element || !isInPage(element)) return null;
      const now = [...element.options].filter((option) => option.selected);
      const fits = (want) => now.some((option) => typeof want === "string"
        ? option.value === want || flat(option.label || option.text) === flat(want)
        : (want.index === undefined || element.options[want.index] === option) &&
          (want.value === undefined || option.value === want.value) &&
          (want.label === undefined || flat(option.label || option.text) === flat(want.label)));
      if (wanted.every(fits) && now.length === wanted.length) return null;
      return fault("The page took another choice than that.", describe(about(element)));
    },
    files(target, was, many) {
      const found = meant(target, was);
      if (found.fault) return found;
      const isOne = (element) => localName(element) === "input" && element.type === "file";
      const element = fieldOf(found.element, isOne);
      if (!element) {
        const all = roots().flatMap((root) => [...allIn(root, "input[type=file]")]);
        const others = all.length ? `The file fields here:\n${named(all)}` : "The page has no field for files.";
        return fault("That is no field for files.", `${describe(about(found.element))}\n${others}`);
      }
      if (isDisabled(element)) return fault("The field is disabled.", describe(about(element)), true);
      if (many && !element.multiple) return fault("The field takes only one file.", describe(about(element)));
      return { number: number(element, about(element).kind, about(element).name), next };
    },
    element: (number) => byNumber.get(number)?.element.deref(),
    async there(selector, isThere, most) {
      const began = performance.now();
      for (;;) {
        const found = findAll(selector);
        if (!found) return fault(`\`${selector}\` is no selector that is known here. ${SELECTORS}`);
        const shown = found.filter(isVisible);
        if (shown.length > 0 === isThere) return { done: true };
        if (performance.now() - began > most) {
          if (!isThere) return { ...fault(`\`${selector}\` is still there.`, named(shown), true), next };
          if (found.length) return { ...fault(`\`${selector}\` is in the page, but hidden.`, named(found), true), next };
          return { ...fault(`Nothing in the page fits \`${selector}\`.`, nearest(selector), true), next };
        }
        await new Promise((done) => setTimeout(done, 50));
      }
    },
    async placeOnPage(target, was) {
      const found = meant(target, was);
      if (found.fault) return found;
      if (!isVisible(found.element)) return isHidden(found.element);
      bringIntoView(found.element, "nearest");
      await frame();
      const [left, top] = offsetOf(ownerDocument(found.element));
      const { x, y, width, height } = rectOf(found.element);
      return { x: x + left + scrollX, y: y + top + scrollY, width, height, next };
    },
    size: () => {
      const { scrollWidth, scrollHeight } = topOf(document) ?? {};
      return { width: Math.max(scrollWidth ?? 0, innerWidth), height: Math.max(scrollHeight ?? 0, innerHeight) };
    },
    middle: () => ({ x: innerWidth / 2, y: innerHeight / 2 }),
    calm: (quiet, most) =>
      new Promise((done) => {
        const began = performance.now();
        let last = began;
        const stirs = () => (last = performance.now());
        const watch = new MutationObserver(stirs);
        watch.observe(document, { childList: true, subtree: true, characterData: true, attributes: true });
        addEventListener("scroll", stirs, { capture: true, passive: true });
        const look = setInterval(() => {
          const now = performance.now();
          if (now - last < quiet && now - began < most) return;
          clearInterval(look);
          watch.disconnect();
          removeEventListener("scroll", stirs, { capture: true });
          done(true);
        }, 20);
      }),
    now: () => ({ title: read(Document, "title")(document), address: location.href }),
  };
})
