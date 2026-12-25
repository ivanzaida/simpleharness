// The way out is one function, which the script of the agent cannot find. Whatever comes through it is checked on the
// other side.
((LONGEST_SHOWN, FILE, LINES_BEFORE) => {
  const LONGEST_CALL = 5_000_000;
  const send = globalThis.harness;
  delete globalThis.harness;
  const say = (what) => over || send(JSON.stringify(what));
  let over = false;

  const waiting = new Map();
  const callOf = new WeakMap();
  let calls = 0;
  let places = 0;

  // Only counted: to wait for a promise in here would hide from the script that nobody there catches its error.
  let open = 0;
  let closed = () => {};
  const close = () => {
    open -= 1;
    closed();
  };
  const turn = () =>
    new Promise((done) => {
      const { port1, port2 } = new MessageChannel();
      port1.onmessage = done;
      port2.postMessage(null);
    });
  // The browser tells of an error that nobody catches a turn after the one in which it came up.
  const turns = async () => {
    await turn();
    await turn();
  };
  const settled = async () => {
    do {
      while (open) await new Promise((done) => (closed = done));
      await turns();
    } while (open);
  };

  const lineOf = (stack) => {
    const line = new RegExp(`${FILE}:(\\d+):`).exec(String(stack))?.[1];
    return line ? Number(line) - LINES_BEFORE : null;
  };
  const call = (page, name, args = [], line = lineOf(new Error().stack)) => {
    const id = ++calls;
    // Before anybody waits, for it throws on what cannot be sent.
    const said = JSON.stringify({ call: id, page, name, args, line });
    if (said.length > LONGEST_CALL) throw new RangeError(`What \`${name}\` was given is too long: over 5 MB.`);
    const answered = new Promise((good, bad) => waiting.set(id, { good, bad, line }));
    if (!over) send(said);
    open += 1;
    return answered;
  };

  const written = (value) => {
    if (typeof value === "string") return value;
    if (value instanceof Error) return `${value.name}: ${value.message}`;
    try {
      return JSON.stringify(value, null, 2) ?? String(value);
    } catch {
      return String(value);
    }
  };
  const put = (place, value) => {
    const text = written(value);
    say({ show: place, text: text.slice(0, LONGEST_SHOWN), cut: text.length > LONGEST_SHOWN });
  };
  const show = (...values) => {
    const later = [];
    for (const value of values) {
      const place = ++places;
      if (typeof value?.then !== "function") {
        put(place, value);
        continue;
      }
      open += 1;
      const known = Promise.resolve(value);
      known.then(close, close);
      later.push(known.then((value) => put(place, value)));
    }
    return Promise.all(later);
  };

  // A model that has guessed a name learns here which there are.
  const known = (what, functions, instead) =>
    new Proxy(Object.freeze(functions), {
      get(target, name) {
        if (typeof name === "symbol" || name in target || name === "then" || name === "toJSON") return target[name];
        const names = Object.keys(functions).map((name) => `\`${name}\``);
        const better = instead[name] ? ` ${instead[name]}` : "";
        throw new TypeError(`There is no \`${what}.${name}\` here.${better} \`${what}\` has ${names.join(", ")}.`);
      },
      set(target, name) {
        throw new TypeError(`\`${what}.${String(name)}\` cannot be set.`);
      },
    });

  const DIRECT = "A number from `page.look()` or a selector goes straight into the function, as in `page.click(\"text=Save\")`.";
  const LOOK = "`page.look()` says what the page shows, and `page.evaluate(() => ...)` anything else.";
  const PRESS = "Take `page.click`.";
  const STATE = "`page.look()` says of each control how it stands.";
  const INSTEAD_OF_PAGE = {
    locator: DIRECT, getByRole: DIRECT, getByText: DIRECT, getByLabel: DIRECT, getByPlaceholder: DIRECT,
    getByTestId: DIRECT, getByTitle: DIRECT, getByAltText: DIRECT, frameLocator: DIRECT, $: DIRECT, $$: DIRECT,
    type: "Take `page.fill`.", keyboard: "Take `page.press` for a key and `page.fill` for a text.",
    check: PRESS, uncheck: PRESS, setChecked: PRESS, tap: PRESS, dblclick: "Take `page.click` twice.",
    title: LOOK, url: "The answer to the call names it, and `page.evaluate(() => location.href)` gives it.",
    content: LOOK, textContent: LOOK, innerText: LOOK, innerHTML: LOOK, getAttribute: LOOK, inputValue: LOOK,
    isVisible: STATE, isEnabled: STATE, isChecked: STATE, isDisabled: STATE, isHidden: STATE,
    reload: "Take `page.goto` with the same address.", goBack: "Take `page.goto`.", goForward: "Take `page.goto`.",
    waitForLoadState: "`page.goto` and `page.click` wait for that already.",
    waitForNavigation: "`page.click` waits for it already, and `page.waitForURL` for a certain address.",
    waitForFunction: "Take `page.waitForSelector`.",
    waitForResponse: "Take `page.waitForSelector` with what the page then shows.",
    waitForRequest: "Take `page.waitForSelector` with what the page then shows.",
    on: "`page.problems()` has the errors, and what a dialog said is told by itself.",
    once: "`page.problems()` has the errors, and what a dialog said is told by itself.",
    setContent: "Write the page into a file, start a server for it and take `page.goto`.",
  };
  const LOOK_BESIDE = "`look()` says what the page shows.";
  const SHOW_AGAIN = "Take `browser.show` with the address, and `close()` for the page that nobody needs any more.";
  const DIRECT_BESIDE = "A number from its `look()` goes straight into the function, or `text=` with words that stand there, as in `shown.click(\"text=Save\")`.";
  const INSTEAD_OF_SHOWN = {
    ...Object.fromEntries(Object.entries(INSTEAD_OF_PAGE).map(([name, better]) => {
      if (better === DIRECT) return [name, DIRECT_BESIDE];
      return [name, better === LOOK || better === STATE ? LOOK_BESIDE : better.replaceAll("`page.", "`shown.")];
    })),
    evaluate: "No script of yours runs in a page that the user sees. Open the same address with `page.goto`, and take `page.evaluate`.",
    setInputFiles: "Only the user gives a file there: say so with `ask`. In a hidden page `page.setInputFiles` does it.",
    hover: "That is only for `page`.", setViewportSize: "It is as wide as the user has it. `page.setViewportSize` is for a hidden page.",
    waitForTimeout: "Take `shown.waitForSelector`, or `page.waitForTimeout`.",
    waitForLoadState: "`browser.show` and `shown.click` wait for that already.",
    goto: SHOW_AGAIN, reload: SHOW_AGAIN, goBack: SHOW_AGAIN, goForward: SHOW_AGAIN,
    url: "`show(await browser.shown())` has the addresses.",
    on: "`await shown.problems()` has the errors, and what a dialog said is told by itself.",
    once: "`await shown.problems()` has the errors, and what a dialog said is told by itself.",
    setContent: "Write the page into a file, start a server for it and take `browser.show`.",
  };
  const INSTEAD_OF_BROWSER = {
    newContext: "Take `browser.newPage()`: each page has cookies of its own.",
    contexts: "Take `browser.pages()`.",
    close: "Take `page.close()`.",
  };

  const problems = new Map();
  const pages = new Map();
  const source = (what) => (typeof what === "function" ? { function: String(what) } : { expression: what });
  const pattern = (wanted, of) => {
    if (wanted instanceof RegExp) return (address) => new RegExp(wanted.source, wanted.flags.replace(/[gy]/g, "")).test(address);
    if (typeof wanted === "function") return (address) => wanted(new URL(address));
    if (typeof wanted !== "string") {
      throw new TypeError(`\`${of}.waitForURL\` takes an address, one with \`*\` or \`**\` for a part of it, or a regular expression.`);
    }
    const parts = wanted.split(/(\*\*|\*)/).map((part) => {
      if (part === "**") return ".*";
      if (part === "*") return "[^/]*";
      return part.replace(/[.+?^${}()|[\]\\]/g, "\\$&");
    });
    const whole = new RegExp(`^${parts.join("")}$`);
    // As one writes the address of a page: `http://localhost:3000` is `http://localhost:3000/`.
    return (address) => whole.test(address) || whole.test(address.replace(/\/$/, ""));
  };

  const waitForURL = (id, of) => (wanted, options = {}) => {
    const line = lineOf(new Error().stack);
    const fits = pattern(wanted, of);
    const next = async () => {
      let at = null;
      do at = await call(id, "waitForURL", [String(wanted), options, at], line);
      while (!fits(at.address));
      await call(id, "waitForURL", [String(wanted), options, { ...at, fits: true }], line);
    };
    return next();
  };

  const besideOf = ({ id, address, title }) => {
    const functions = {};
    for (const name of [
      "look", "click", "fill", "press", "selectOption", "waitForSelector", "problems", "ask", "close",
    ]) {
      functions[name] = (...args) => call(id, name, args);
    }
    Object.assign(functions, {
      waitForURL: waitForURL(id, "shown"),
      screenshot: (...args) => call(id, "screenshot", [++places, ...args]),
      mouse: known("shown.mouse", { wheel: (...args) => call(id, "wheel", args) }, {
        click: "Take `shown.click`.", move: "That is only for `page`.", down: "Take `shown.click`.", up: "Take `shown.click`.",
      }),
    });
    // So that `show(await browser.shown())` says which they are.
    Object.defineProperty(functions, "toJSON", { value: () => ({ address, title }) });
    return known("shown", functions, INSTEAD_OF_SHOWN);
  };

  const pageOf = (id) => {
    const ask = (name) => (...args) => call(id, name, args);
    const functions = {};
    for (const name of [
      "goto", "look", "click", "fill", "press", "selectOption", "hover", "setInputFiles", "waitForSelector",
      "waitForTimeout", "setViewportSize",
    ]) {
      functions[name] = ask(name);
    }
    Object.assign(functions, {
      waitForURL: waitForURL(id, "page"),
      screenshot: (...args) => call(id, "screenshot", [++places, ...args]),
      evaluate: (what, ...args) => call(id, "evaluate", [source(what), ...args]),
      problems: () => {
        const new_ = problems.get(id) ?? [];
        problems.delete(id);
        if (new_.length) say({ took: id, upto: new_[new_.length - 1].number });
        return new_.map((problem) => problem.text);
      },
      close: async () => {
        await call(id, "close");
        pages.delete(id);
      },
      mouse: known("page.mouse", { wheel: (...args) => call(id, "wheel", args) }, {
        click: "Take `page.click`.", move: "Take `page.hover`.", down: PRESS, up: PRESS,
      }),
    });
    const page = known("page", functions, INSTEAD_OF_PAGE);
    pages.set(id, page);
    return page;
  };
  const browser = known(
    "browser",
    {
      newPage: async () => pageOf(await call(null, "newPage")),
      pages: () => [...pages.values()],
      show: async (...args) => besideOf(await call(null, "show", args)),
      shown: async (...args) => (await call(null, "shown", args)).map(besideOf),
    },
    INSTEAD_OF_BROWSER,
  );

  const end = (what) => {
    say(what);
    over = true;
  };
  const fail = (error) => {
    const from = callOf.get(error);
    const said = error instanceof Error ? `${error.name}: ${error.message}` : `it threw ${written(error)}`;
    end({
      failed: from?.call ?? null,
      text: said.slice(0, LONGEST_SHOWN),
      line: from?.line ?? lineOf(error?.stack),
    });
  };
  // Of a call that nobody waits for.
  addEventListener("unhandledrejection", (event) => {
    event.preventDefault();
    fail(event.reason);
  });

  // Whoever knows Node writes there, and would never learn that nobody reads it.
  for (const name of ["log", "info", "debug", "warn", "error"]) console[name] = show;

  const { constructor: AsyncFunction } = async () => {};
  return {
    // Pasted into an expression, a code that closes the function itself would run already here.
    make: (code) => new AsyncFunction("page", "browser", "show", `${code}\n//# sourceURL=${FILE}`),
    async start(script, ids) {
      const [page] = ids.map(pageOf);
      try {
        await script(page, browser, show);
        await settled();
        end({ done: true });
      } catch (error) {
        fail(error);
      }
    },
    // Waits until the script has gone on with it, so that nothing behind a call that failed is done.
    async answer(id, fault, value, new_) {
      for (const problem of new_) {
        if (!problems.has(problem.page)) problems.set(problem.page, []);
        problems.get(problem.page).push(problem);
      }
      const { good, bad, line } = waiting.get(id);
      waiting.delete(id);
      close();
      if (fault === null) return good(value);
      const error = new Error(fault);
      callOf.set(error, { call: id, line });
      bad(error);
      await turns();
    },
  };
})
