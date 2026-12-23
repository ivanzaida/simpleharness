// What a page shows, as plain HTML: no scripts, no styles, nothing hidden, whole addresses, and only elements that mean
// something in Markdown. It runs in a world of its own: it sees the page's elements, and the page's scripts cannot change
// what it calls. A form can give its fields the names of properties, so these are read through their prototypes.
(() => {
  const MOST_LETTERS = 3_000_000;
  const MOST_NODES = 400_000;
  const LONGEST = 5_000; // milliseconds
  const DEEPEST = 50; // elements that are written inside each other
  const LONGEST_ADDRESS = 2_000;
  const LONGEST_ALT = 1_000;

  const read = (type, name) => {
    const { get } = Object.getOwnPropertyDescriptor(type.prototype, name);
    return (node) => get.call(node);
  };
  const nodeType = read(Node, "nodeType");
  const firstChild = read(Node, "firstChild");
  const nextSibling = read(Node, "nextSibling");
  const parentNode = read(Node, "parentNode");
  const textContent = read(Node, "textContent");
  const baseURI = read(Node, "baseURI");
  const data = read(CharacterData, "data");
  const localName = read(Element, "localName");
  const shadowRoot = read(Element, "shadowRoot");
  const [URL_HERE, title] = [read(Document, "URL")(document), read(Document, "title")(document)];
  const attribute = (element, name) => Element.prototype.getAttribute.call(element, name);
  const inside = (element, selector) => Element.prototype.querySelectorAll.call(element, selector);
  const everywhere = (selector) => Document.prototype.querySelectorAll.call(document, selector);

  const DROPPED = new Set([
    "script", "style", "noscript", "template", "svg", "math", "canvas", "video", "audio", "object", "embed", "iframe",
    "frame", "head", "input", "textarea", "select", "datalist", "progress", "meter", "map",
  ]);
  const KEPT = new Set([
    "h1", "h2", "h3", "h4", "h5", "h6", "p", "ul", "ol", "li", "blockquote", "strong", "b", "em", "i", "del", "s", "main",
    "article", "nav", "header", "footer", "aside",
  ]);
  const TABLE = new Set(["table", "thead", "tbody", "tfoot", "tr", "th", "td", "caption"]);
  const RENAMED = { summary: "p", figcaption: "p", dd: "p", kbd: "code", samp: "code", tt: "code", code: "code" };
  const ROLES = new Set([
    "main", "navigation", "banner", "contentinfo", "complementary", "search", "dialog", "alertdialog",
  ]);

  const began = performance.now();
  const out = [];
  const frames = [];
  let letters = 0;
  let nodes = 0;
  let cut = false;

  // A page can put all it has into one text or one address, so each is cut to what is left.
  const left = () => Math.max(0, MOST_LETTERS - letters);
  const write = (text) => {
    if (text.length > left()) {
      cut = true;
      // Not in the middle of a tag or of a letter that has a name.
      text = text.slice(0, left()).replace(/[<&][^<&>;]*$/, "");
    }
    letters += text.length;
    out.push(text);
  };
  const escaped = (text) =>
    text.replace(/[&<>"]/g, (letter) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[letter]);
  // `null` also for one that is longer than any that leads to something.
  const web = (address) => {
    try {
      if (address.length > LONGEST_ADDRESS) return null;
      const url = new URL(address, baseURI(document));
      return /^https?:$/.test(url.protocol) && url.href.length <= LONGEST_ADDRESS ? url : null;
    } catch {
      return null;
    }
  };
  // The language of a code block is only ever told by a class, on it or around it.
  const language = (pre) => {
    const near = [...inside(pre, "code")].slice(0, 1).concat(pre, parentNode(pre), parentNode(parentNode(pre) ?? pre));
    for (const element of near) {
      const found = element instanceof Element && /(?:language|lang|highlight-source)-([\w+#-]{1,30})/.exec(attribute(element, "class"));
      if (found) return ` class="language-${found[1]}"`;
    }
    return "";
  };

  // Each has what is left of its children, and how it ends.
  const open = [];
  const enter = (node, around, end = "") => {
    let list = null;
    if (nodeType(node) === Node.ELEMENT_NODE) {
      if (shadowRoot(node)) node = shadowRoot(node);
      else if (node instanceof HTMLSlotElement && node.assignedNodes().length) list = node.assignedNodes();
    }
    open.push({ ...around, end, list, at: 0, next: list ? null : firstChild(node) });
  };

  const text = (node, around) => {
    if (around.hidden) return;
    const whole = data(node);
    const begin = whole.slice(0, left());
    if (begin.length < whole.length) cut = true;
    write(escaped(around.pre ? begin : begin.replace(/\s+/g, " ")));
  };

  // Opens the element, if it shows something. `depth` is that of what is written.
  const element = (node, around) => {
    const tag = localName(node);
    if (tag === "iframe" || tag === "frame") {
      const address = web(attribute(node, "src") ?? "about:blank");
      if (address && frames.length < 20 && address.href.length <= left()) {
        letters += address.href.length;
        frames.push(address.href);
      }
    }
    if (DROPPED.has(tag) || (tag === "button" && !around.heading)) return;
    const style = getComputedStyle(node);
    if (style.display === "none") return;
    around = { ...around, hidden: style.visibility !== "visible" };
    // Marks beside a heading, and other pictures made of letters.
    if (attribute(node, "aria-hidden") === "true" && textContent(node).length < 40) return;
    const block = !/^(inline|contents|ruby|none)/.test(style.display);

    if (around.pre) {
      // The numbers of lines are there to be seen and not to be copied.
      if (style.userSelect === "none") return;
      const line = tag === "br" || block;
      enter(node, around, line ? "\n" : "");
      return;
    }
    if (tag === "br" || tag === "hr") return write(`<${tag}>`);
    if (tag === "img") {
      const address = web(attribute(node, "src") ?? "");
      const alt = (attribute(node, "alt") ?? "").slice(0, LONGEST_ALT).replace(/\s+/g, " ").trim();
      const { width, height } = node.getBoundingClientRect();
      const shown = alt || (attribute(node, "alt") === null && width >= 100 && height >= 100);
      if (shown && address) write(`<img src="${escaped(address.href)}" alt="${escaped(alt)}">`);
      else if (alt) write(escaped(alt));
      return;
    }
    if (around.depth >= DEEPEST) {
      write(" ");
      return enter(node, around);
    }
    const wrap = (name, more = {}, attributes = "") => {
      write(`<${name}${attributes}>`);
      enter(node, { ...around, depth: around.depth + 1, ...more }, `</${name}>`);
    };
    if (tag === "pre") {
      write(`<pre><code${language(node)}>`);
      return enter(node, { ...around, pre: true, depth: around.depth + 2 }, "</code></pre>");
    }
    if (tag === "a") {
      const address = web(attribute(node, "href") ?? "about:blank");
      if (address && !(address.hash && address.href.split("#")[0] === URL_HERE.split("#")[0])) {
        return wrap("a", {}, ` href="${escaped(address.href)}"`);
      }
      // A mark that leads to its own heading.
      if (address && textContent(node).trim().length <= 2) return;
      return enter(node, around);
    }
    if (tag === "table") {
      // Without a head there is no table in Markdown. One that only puts things into places is none.
      const own = [...inside(node, "tr")].map((row) => inside(row, "td, th").length);
      const layout = inside(node, "table").length > 0 || Math.max(0, ...own.slice(0, 50)) < 2;
      const bare = !layout && inside(node, "th").length === 0;
      if (layout) return enter(node, { ...around, layout: true }, " ");
      wrap("table", { layout: false });
      if (bare) write(`<thead><tr>${"<th></th>".repeat(Math.min(own[0], 50))}</tr></thead>`);
      return;
    }
    if (TABLE.has(tag) && around.layout === false) return wrap(tag);
    if (tag === "dt") {
      write("<p><strong>");
      return enter(node, { ...around, depth: around.depth + 2 }, "</strong></p>");
    }

    let role = attribute(node, "role")?.trim().toLowerCase();
    if (tag === "dialog" || attribute(node, "aria-modal") === "true") role = "dialog";
    const kept = KEPT.has(tag) ? tag : RENAMED[tag];
    const start = tag === "ol" ? attribute(node, "start") : null;
    let attributes = ROLES.has(role) ? ` role="${role}"` : "";
    if (/^\d{1,9}$/.test(start)) attributes += ` start="${start}"`;
    if (kept) return wrap(kept, /^h\d$/.test(tag) ? { heading: true } : {}, attributes);
    if (block || attributes) return wrap("div", {}, attributes);
    // Side by side, with room between them that only the style gives.
    if (style.display !== "inline" && style.display !== "contents") write(" ");
    enter(node, around);
  };

  for (const folded of everywhere("details:not([open])")) folded.open = true;
  const root = everywhere("body")[0] ?? everywhere("frameset")[0] ?? everywhere("*")[0];
  if (root) enter(root, { depth: 0, pre: false, heading: false, hidden: false, layout: undefined });
  while (open.length) {
    const top = open[open.length - 1];
    const node = top.list ? top.list[top.at++] : top.next;
    if (!node) {
      open.pop();
      if (top.end !== "\n" || !out[out.length - 1]?.endsWith("\n")) write(top.end);
      continue;
    }
    if (!top.list) top.next = nextSibling(node);
    nodes += 1;
    if (cut || nodes > MOST_NODES || (nodes % 256 === 0 && performance.now() - began > LONGEST)) {
      cut = true;
      break;
    }
    const around = {
      depth: top.depth, pre: top.pre, heading: top.heading, hidden: top.hidden, layout: top.layout,
    };
    if (nodeType(node) === Node.TEXT_NODE) text(node, around);
    else if (nodeType(node) === Node.ELEMENT_NODE) element(node, around);
  }

  return {
    address: URL_HERE,
    title: title.slice(0, 300),
    html: out.join(""),
    cut,
    frames,
    // A check that wants to know whether a person is there.
    robot_check: everywhere(
      'iframe[src*="captcha" i], form[action*="captcha" i], [id*="captcha" i], iframe[src*="challenge" i], form[id*="challenge" i]',
    ).length > 0,
  };
})()
