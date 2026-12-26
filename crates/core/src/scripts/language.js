// Whatever a script bends later, all of this goes on as it is: it calls nothing by way of a prototype, and neither spreads a list nor
// goes through one with `of`.
(isList, MOST) => {
  "use strict";

  const { Array, JSON, Number, Object, Proxy, RangeError, Reflect, String, Symbol, TypeError } = globalThis;
  const { apply, defineProperty, get, getPrototypeOf } = Reflect;
  const { isArray, prototype: lists } = Array;
  const { isConcatSpreadable, iterator } = Symbol;
  const { trunc } = Math;

  // What runs is what was read. A text that came from elsewhere would be code that nobody has seen.
  const no = function Function() {
    throw new TypeError("A text cannot be made into code here: what runs stands in the files of the command");
  };
  defineProperty(no, "prototype", { value: getPrototypeOf(no), writable: false });
  const makers = [function () {}, function* () {}, async function () {}, async function* () {}];
  for (let at = 0; at < makers.length; at += 1) {
    defineProperty(getPrototypeOf(makers[at]), "constructor", { value: no, writable: false, configurable: false });
  }
  globalThis.Function = no;
  globalThis.eval = no;
  // For a thread that waits for another one.
  delete globalThis.Atomics;
  delete globalThis.SharedArrayBuffer;

  // The functions below go through all places of a list in one step, in which the engine never looks whether it has to stop. With
  // a length of 2 ** 53 - 1 that is for ever. The engine reads the length itself, so only a real list is given to it as it is: of
  // any other the length can be another one each time.
  const measured = (value) => {
    if (value === undefined || value === null) return value;
    let { length } = value;
    if (Object(length) === length) length = Number(length);
    if (length > MOST) throw new RangeError(`A list has ${MOST} places at most here`);
    if (isList(value)) return value;
    return new Proxy(Object(value), {
      __proto__: null,
      get: (list, name) => (name === "length" ? length : get(list, name)),
    });
  };

  const replace = (of, name, make) => {
    const value = make(of[name])[name];
    defineProperty(of, name, { value, writable: true, enumerable: false, configurable: true });
  };

  const through = [
    "copyWithin", "fill", "join", "reverse", "shift", "slice", "sort", "splice", "toLocaleString", "unshift",
  ];
  for (let at = 0; at < through.length; at += 1) {
    const name = through[at];
    replace(lists, name, (own) => ({
      [name](...given) {
        const list = measured(this);
        const made = apply(own, list, given);
        return made === list ? Object(this) : made;
      },
    }));
  }

  const spreadable = (value) => {
    if (isList(value)) return measured(value);
    if (Object(value) !== value) return value;
    const spreads = value[isConcatSpreadable];
    return (spreads === undefined ? isArray(value) : spreads) ? measured(value) : [value];
  };
  replace(lists, "concat", (own) => ({
    concat(...given) {
      for (let at = 0; at < given.length; at += 1) given[at] = spreadable(given[at]);
      return isList(this) ? apply(own, measured(this), given) : apply(own, apply(own, [], [spreadable(Object(this))]), given);
    },
  }));

  const flatten = (into, from, depth) => {
    for (let at = 0; at < from.length; at += 1) {
      if (!(at in from)) continue;
      const value = from[at];
      if (depth > 0 && isArray(value)) flatten(into, value, depth - 1);
      else into[into.length] = value;
    }
    return into;
  };
  const { map } = lists;
  replace(lists, "flat", () => ({
    flat(depth) {
      return flatten([], Object(this), depth === undefined ? 1 : trunc(depth));
    },
  }));
  replace(lists, "flatMap", () => ({
    flatMap(make, self) {
      return flatten([], apply(map, this, [make, self]), 1);
    },
  }));

  replace(String, "raw", (own) => ({
    raw(...given) {
      const text = given[0];
      if (Object(text) === text) given[0] = { raw: measured(text.raw) };
      return apply(own, String, given);
    },
  }));
  replace(JSON, "stringify", (own) => ({
    stringify(...given) {
      if (isArray(given[1])) given[1] = measured(given[1]);
      return apply(own, JSON, given);
    },
  }));

  // What takes in all that an iterator gives calls this one without a look as well, unless it is a function of JavaScript. Of
  // something with that length it gives `undefined` for ever, and a set has room for that.
  replace(getPrototypeOf(lists[iterator]()), "next", (own) => ({
    next() {
      return apply(own, this, []);
    },
  }));
};
