// Whatever a script bends later, all of this goes on as it is: it calls nothing by way of a prototype, and neither spreads a list nor
// goes through one with `of`.
(isOver, isList, MOST) => {
  "use strict";

  const { Array, Error, JSON, Number, Object, Proxy, RangeError, Reflect, String, Symbol, TypeError } = globalThis;
  const { apply, construct, defineProperty, get, getPrototypeOf } = Reflect;
  const { isArray, prototype: lists } = Array;
  const { map } = lists;
  const { toString, valueOf } = Object.prototype;
  const { isRawJSON } = JSON;
  const { isConcatSpreadable, iterator } = Symbol;
  const { trunc } = Math;
  const MOST_NAMES = 1000;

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
  // It hands out the engine's own functions, also those that are replaced below. What is set as the limit is never freed.
  delete Error.prepareStackTrace;
  delete Error.stackTraceLimit;

  // The engine looks for a stop only every 10,000 steps, and each of those can be as long as one through a whole list. Once the
  // command is over this loop goes on until it looks.
  const looks = () => {
    while (isOver());
  };

  const hasRoom = (places) => {
    if (places > MOST) throw new RangeError(`A list has ${MOST} places at most here`);
  };

  // The functions below go through all places of a list in one step, in which the engine never looks whether it has to stop. With
  // a length of 2 ** 53 - 1 that is for ever. The engine reads the length itself, so only a real list is given to it as it is: of
  // any other the length can be another one each time.
  const measured = (value) => {
    looks();
    if (value === undefined || value === null) return value;
    let { length } = value;
    if (Object(length) === length) length = Number(length);
    hasRoom(length);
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
    "copyWithin", "fill", "join", "reverse", "shift", "slice", "sort", "splice", "toLocaleString", "toReversed", "toSorted",
    "toSpliced", "unshift", "with",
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

  // These are never longer than what they are given, but the engine does not look within them either.
  const looksBefore = (of, names) => {
    for (let at = 0; at < names.length; at += 1) {
      const name = names[at];
      replace(of, name, (own) => ({
        [name](...given) {
          looks();
          return apply(own, this, given);
        },
      }));
    }
  };
  looksBefore(lists, ["includes", "indexOf", "lastIndexOf"]);
  // Each place has a name, and all of them are collected first, also where only the first one is looked at.
  looksBefore(Object, [
    "create", "defineProperties", "entries", "freeze", "getOwnPropertyDescriptors", "getOwnPropertyNames", "getOwnPropertySymbols",
    "isFrozen", "isSealed", "keys", "seal", "values",
  ]);
  looksBefore(Reflect, ["ownKeys"]);
  const { ArrayBuffer, Int8Array, Set, Uint8Array } = globalThis;
  // Both begin with a copy.
  looksBefore(Set.prototype, ["symmetricDifference", "union"]);
  looksBefore(getPrototypeOf(Int8Array), ["from"]);
  looksBefore(getPrototypeOf(Int8Array.prototype), [
    "copyWithin", "fill", "includes", "indexOf", "join", "lastIndexOf", "reverse", "set", "slice", "sort", "toReversed", "toSorted",
    "with",
  ]);
  looksBefore(ArrayBuffer.prototype, [
    "resize", "slice", "sliceToImmutable", "transfer", "transferToFixedLength", "transferToImmutable",
  ]);
  looksBefore(Uint8Array, ["fromBase64", "fromHex"]);
  looksBefore(Uint8Array.prototype, ["setFromBase64", "setFromHex", "toBase64", "toHex"]);
  const ofNumbers = [
    "ArrayBuffer", "BigInt64Array", "BigUint64Array", "Float16Array", "Float32Array", "Float64Array", "Int16Array", "Int32Array",
    "Int8Array", "Uint16Array", "Uint32Array", "Uint8Array", "Uint8ClampedArray",
  ];
  for (let at = 0; at < ofNumbers.length; at += 1) {
    const name = ofNumbers[at];
    const kind = new Proxy(globalThis[name], {
      __proto__: null,
      construct(own, given, wanted) {
        looks();
        return construct(own, given, wanted);
      },
    });
    defineProperty(kind.prototype, "constructor", { value: kind });
    globalThis[name] = kind;
  }

  const spreads = (value) => {
    if (Object(value) !== value) return false;
    const wanted = value[isConcatSpreadable];
    return wanted === undefined ? isArray(value) : wanted;
  };
  const { slice } = lists;
  // Only its own list goes through the engine in one step, as a copy. Many together can be far longer than each of them, and what
  // one of them runs can make another one longer.
  replace(lists, "concat", () => ({
    concat(...given) {
      const self = apply(valueOf, this, []);
      const isCopied = isArray(self) && spreads(self);
      const made = isArray(self) ? apply(slice, self, isCopied ? [] : [0, 0]) : [];
      let places = made.length;
      for (let at = isCopied ? 0 : -1; at < given.length; at += 1) {
        const value = at < 0 ? self : given[at];
        const from = spreads(value) ? value : [value];
        const length = trunc(from.length);
        hasRoom(places + length);
        for (let next = 0; next < length; next += 1) if (next in from) made[places + next] = from[next];
        if (length > 0) places += length;
      }
      made.length = places;
      return made;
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
  // One object without a word to write can stand in a list a million times. With a function for each value the engine comes to its
  // next look for a stop there as well. The names are picked in it too: the engine looks for each name in all before it, and
  // hands its own list of them to a script that has bent all lists, where it can grow.
  const same = (_, value) => value;
  const kind = (value) => apply(toString, value, []);
  const isName = (value) => kind(value) === "[object Number]" || kind(value) === "[object String]";
  const isOneValue = (value) =>
    isName(value) || kind(value) === "[object Boolean]" || kind(value) === "[object BigInt]" || isRawJSON(value);
  const picks = (chosen) => {
    const names = [];
    const length = trunc(chosen.length);
    for (let at = 0; at < length; at += 1) {
      const name = chosen[at];
      if (isName(name)) names[names.length] = name;
    }
    return (_, value) => {
      if (Object(value) !== value || typeof value === "function" || isArray(value) || isOneValue(value)) return value;
      const picked = { __proto__: null };
      for (let at = 0; at < names.length; at += 1) picked[names[at]] = value[names[at]];
      return picked;
    };
  };
  replace(JSON, "stringify", (own) => ({
    stringify(value, chosen, space) {
      const each = typeof chosen === "function" ? chosen : isArray(chosen) ? picks(chosen) : same;
      return apply(own, JSON, [value, each, space]);
    },
  }));

  // The engine looks for each of these names in all that stand before it as well.
  const few = (names) => {
    const length = trunc(names.length);
    if (length > MOST_NAMES) throw new RangeError(`An object that is made up has ${MOST_NAMES} names at most here`);
    const made = [];
    // Set in the usual way, a place could hand `made` to a script that has bent all lists.
    for (let at = 0; at < length; at += 1) defineProperty(made, at, { __proto__: null, value: names[at] });
    return made;
  };
  const guarded = (handler) => {
    if (Object(handler) !== handler) return handler;
    return new Proxy({}, {
      __proto__: null,
      get(_, name) {
        const trap = handler[name];
        if (typeof trap !== "function") return trap;
        return (...given) => {
          const made = apply(trap, handler, given);
          return name === "ownKeys" && Object(made) === made ? few(made) : made;
        };
      },
    });
  };
  replace(Proxy, "revocable", (own) => ({
    revocable: (target, handler) => apply(own, Proxy, [target, guarded(handler)]),
  }));
  globalThis.Proxy = new Proxy(Proxy, {
    __proto__: null,
    construct: (own, given) => new own(given[0], guarded(given[1])),
  });

  replace(Object, "assign", (own) => ({
    assign(into, ...given) {
      const made = own(into);
      for (let at = 0; at < given.length; at += 1) {
        looks();
        own(made, given[at]);
      }
      return made;
    },
  }));

  // What takes in all that an iterator gives never looks for a stop, unless `next` is a function of JavaScript. A list with that
  // length gives `undefined` for ever, and `Iterator.concat` goes through the same long text 60,000 times.
  const iterators = [[][iterator](), ""[iterator](), new Map()[iterator](), new Set()[iterator]()];
  for (let at = 0; at < iterators.length; at += 1) {
    replace(getPrototypeOf(iterators[at]), "next", (own) => ({
      next() {
        return apply(own, this, []);
      },
    }));
  }
};
