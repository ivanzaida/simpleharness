((host, given) => {
  "use strict";

  const { parse, stringify } = JSON;
  const { freeze, defineProperty } = Object;
  const { isArray } = Array;
  const open = new Map();
  let last = 0;

  class AppError extends Error {
    constructor(code, message) {
      super(message);
      this.name = "AppError";
      this.code = code;
    }
  }

  // Made while the script calls, for later its place is no longer known.
  const say = (error, { code, words }) => {
    error.code = code;
    error.message = words;
    return error;
  };

  const ask = (name, ...values) => {
    const error = new AppError("", "");
    return new Promise((keep, fail) => {
      last += 1;
      const refused = host.asks(last, name, stringify(values));
      if (refused) fail(say(error, parse(refused)));
      else open.set(last, { keep, fail, error });
    });
  };

  const now = (name, ...values) => {
    const error = new AppError("", "");
    const { value, wrong } = parse(host.now(name, stringify(values)));
    if (wrong) throw say(error, wrong);
    return value;
  };

  const settle = (id, answer) => {
    const { keep, fail, error } = open.get(id);
    open.delete(id);
    const { value, wrong } = parse(answer);
    if (wrong) fail(say(error, wrong));
    else keep(value);
  };

  const text = (value, what) => {
    if (typeof value !== "string") throw new TypeError(`${what} has to be a text`);
    return value;
  };
  const maybe = (value, what) => (value === undefined || value === null ? undefined : text(value, what));
  const written = (value) => {
    if (typeof value === "string") return value;
    if (value instanceof Error) return `${value.name}: ${value.message}`;
    return stringify(value, null, 2) ?? String(value);
  };

  const chat = {
    send: (words, options = {}) =>
      ask("chat.send", text(words, "What `chat.send` sends"), {
        agent: maybe(options.agent, "`agent`"),
        model: maybe(options.model, "`model`"),
        skill: maybe(options.skill, "`skill`"),
        plan: options.plan === true,
        files: [...(options.files ?? [])].map((file) => text(file, "Each of `files`")),
      }),
    fill: (words) => now("chat.fill", text(words, "What `chat.fill` puts into the box")),
    last: () => ask("chat.last"),
    changes: () => ask("chat.changes"),
  };
  for (const name of ["id", "name", "agent", "model", "mode"]) {
    defineProperty(chat, name, { enumerable: true, get: () => (given.chat ? given.chat[name] : now("chat.about")) });
  }

  const you = {
    ask: (question, options = {}) =>
      ask("you.ask", text(question, "The question"), maybe(options.placeholder, "`placeholder`") ?? ""),
    choose: (question, choices) => {
      if (!isArray(choices)) throw new TypeError("`you.choose` takes a list of choices");
      const all = choices.map((choice) => {
        if (choice === null || typeof choice !== "object") return { label: String(choice), about: "", value: choice };
        const { label, about, value } = choice;
        return { label: text(label, "`label` of a choice"), about: maybe(about, "`about`") ?? "", value };
      });
      const asked = ask("you.choose", text(question, "The question"), all.map(({ label, about }) => ({ label, about })));
      return asked.then((chosen) => (chosen === null ? null : all[chosen].value));
    },
    confirm: (question, options = {}) =>
      ask("you.confirm", text(question, "The question"), maybe(options.yes, "`yes`"), maybe(options.no, "`no`")),
    tell: (words) => now("you.tell", text(words, "What `you.tell` says")),
    notify: (title, words) => now("you.notify", text(title, "The title"), maybe(words, "The text of a notice") ?? ""),
  };

  const project = {
    ...given.project,
    read: (path) => ask("project.read", text(path, "The path")),
    write: (path, words) => ask("project.write", text(path, "The path"), text(words, "What is written")),
    edit: (path, from, to) =>
      ask("project.edit", text(path, "The path"), text(from, "What is replaced"), text(to, "What takes its place")),
    find: (pattern) => ask("project.find", text(pattern, "The pattern")),
    search: (pattern, options = {}) =>
      ask("project.search", text(pattern, "The pattern"), maybe(options.in, "`in`")),
    run: (program, words = [], options = {}) =>
      ask("project.run", text(program, "The program"), {
        args: [...words].map((word) => text(word, "Each argument")),
        folder: maybe(options.folder, "`folder`"),
        seconds: options.seconds,
        background: options.background === true,
        secrets: [...(options.secrets ?? [])].map((name) => text(name, "Each of `secrets`")),
      }),
  };

  const store = {
    get: (key) => ask("store.get", text(key, "The key")),
    set: (key, value) => ask("store.set", text(key, "The key"), value),
    delete: (key) => ask("store.delete", text(key, "The key")),
  };

  const isPicture = (value) => typeof value?.image === "string";
  const isMarkdown = (value) => typeof value?.markdown === "string";
  const show = (value) => {
    if (isPicture(value) && isMarkdown(value)) {
      throw new TypeError("`show` takes either `image` or `markdown`, not both");
    }
    if (isPicture(value)) {
      now("picture", value.image);
    } else if (isMarkdown(value)) {
      now("markdown", value.markdown);
    } else {
      now("show", written(value));
    }
  };
  const returned = (value) => {
    if (given.forAgent ? value !== undefined : isPicture(value) || isMarkdown(value)) show(value);
  };
  const exports = {
    args: freeze({ text: given.args.text, words: freeze(given.args.words) }),
    chat: freeze(chat),
    chats: freeze({ open: (words) => ask("chats.open", maybe(words, "The text") ?? "") }),
    you: freeze(you),
    project: freeze(project),
    store: freeze(store),
    show,
    AppError,
  };
  return { exports, settle, returned };
})
