use std::time::{Duration, Instant};

use serde_json::{Value, json};
use simpleharness_core::scripts::app::{Answer, AppError, Asked, Code, Command, News, Running};
use simpleharness_core::scripts::engine::{Broke, Source};
use simpleharness_core::scripts::uses::PARTS;
use tokio::time::timeout;

const SOON: Duration = Duration::from_secs(60);

fn source(name: &str, text: &str) -> Source {
  Source {
    name: name.into(),
    text: text.into(),
  }
}

fn command(files: &[(&str, &str)]) -> Command {
  let code = files.iter().map(|(name, text)| source(name, text)).collect();
  Command {
    code,
    parts: PARTS.to_vec(),
    given: json!({
      "args": {"text": "patch now", "words": ["patch", "now"]},
      "chat": {"id": "7", "name": "Ferries", "agent": "Codex", "model": null, "mode": "write"},
      "project": {"name": "ferry-times", "folder": r"C:\code\ferry-times"},
    }),
  }
}

fn begins(text: &str) -> Running {
  Running::begin(command(&[("a.js", text)])).unwrap()
}

async fn next(running: &mut Running) -> News {
  timeout(SOON, running.next()).await.expect("in time")
}

type Heard = Vec<(String, Vec<Value>)>;

async fn plays(mut running: Running, answer: impl Fn(&Asked) -> Answer) -> (Heard, Result<(), Broke>) {
  let mut heard = Vec::new();
  loop {
    match next(&mut running).await {
      News::Asks(asked) => {
        let answer = answer(&asked);
        heard.push((asked.what.clone(), asked.values.clone()));
        running.answer(asked, answer, None);
      }
      News::Ended(ended) => return (heard, ended),
    }
  }
}

async fn shows(text: &str) -> Vec<String> {
  let text = format!("import {{ {} }} from \"app\";\n{text}", PARTS.join(", "));
  let (heard, ended) = plays(begins(&text), |_| Ok(Value::Null)).await;
  assert_eq!(ended, Ok(()), "{text}");
  let shown = heard.into_iter().filter(|(what, _)| what == "show");
  shown
    .map(|(_, values)| values[0].as_str().unwrap().to_owned())
    .collect()
}

async fn breaks(text: &str) -> Broke {
  let (_, ended) = plays(begins(text), |_| Ok(Value::Null)).await;
  ended.unwrap_err()
}

#[tokio::test]
async fn script_finds_nothing_that_reaches_out() {
  let names = shows(
    "export default () => {
      for (const name of Object.getOwnPropertyNames(globalThis).sort()) show(name);
    }",
  );
  let names = names.await;
  for known in [
    "Array",
    "JSON",
    "Map",
    "Math",
    "Object",
    "Promise",
    "Proxy",
    "RegExp",
    "globalThis",
  ] {
    assert!(names.iter().any(|name| name == known), "{known}: {names:?}");
  }
  for unwanted in [
    "require",
    "process",
    "std",
    "os",
    "bjson",
    "console",
    "fetch",
    "XMLHttpRequest",
    "Worker",
    "WebAssembly",
    "SharedArrayBuffer",
    "Atomics",
    "performance",
    "setTimeout",
    "setInterval",
    "print",
    "load",
    "gc",
    "scriptArgs",
    "navigator",
    "document",
    "Deno",
    "Bun",
  ] {
    assert!(!names.iter().any(|name| name == unwanted), "{unwanted}");
  }
  let own = names
    .iter()
    .filter(|name| name.contains(' ') || name.contains("app") || name.contains("host"));
  assert_eq!(own.count(), 0, "{names:?}");
}

#[tokio::test]
async fn script_makes_no_code_out_of_a_text() {
  let tries = shows(
    "const tries = [
      () => eval('1'),
      () => (0, eval)('1'),
      () => new Function('return 1')(),
      () => Function('return 1')(),
      () => (() => {}).constructor('return 1')(),
      () => (async () => {}).constructor('return 1')(),
      () => (function* () {}).constructor('return 1')(),
      () => (async function* () {}).constructor('return 1')(),
      () => Object.getPrototypeOf(Function.prototype).constructor.constructor('return 1')(),
      () => Reflect.construct(Object.getPrototypeOf(async () => {}).constructor, ['return 1'])(),
      () => { class Own extends Function {}; return new Own('return 1')(); },
      () => { Object.defineProperty(Function.prototype, 'constructor', { value: 1 }); return 1; },
    ];
    export default () => {
      for (const attempt of tries) {
        try { show(`made ${attempt()}`); } catch (error) { show('no'); }
      }
      show((() => {}) instanceof Function);
    }",
  );
  let mut expected = vec!["no"; 12];
  expected.push("true");
  assert_eq!(tries.await, expected);
}

#[tokio::test]
async fn script_loads_nothing_but_the_files_that_were_read() {
  let tries = "import { show } from 'app';
    const names = [
      './b.js', './other.js', '../b.js', 'b.js', 'fs', 'std', 'node:fs', 'lurq', 'https://example.com/a.js',
      'file:///C:/a.js', 'C:/a.js', '/a.js', 'data:text/javascript,export default 1', './b.js?x', './b.json', '',
    ];
    export default async () => {
      for (const name of names) {
        try { show(`${name}: ${(await import(name)).default}`); } catch (error) { show('no'); }
      }
    }";
  let running = Running::begin(command(&[("a.js", tries), ("b.js", "export default 'b'")])).unwrap();
  let (heard, ended) = plays(running, |_| Ok(Value::Null)).await;
  assert_eq!(ended, Ok(()));
  let shown: Vec<_> = heard.iter().map(|(_, values)| values[0].as_str().unwrap()).collect();
  let mut expected = vec!["no"; 16];
  expected[0] = "./b.js: b";
  assert_eq!(shown, expected);
}

#[tokio::test]
async fn script_has_what_it_was_given_and_cannot_change_it() {
  let shown = shows(
    "export default () => {
      show([args.text, args.words, chat.id, chat.name, chat.agent, chat.model, chat.mode, project.name, project.folder]);
      const tries = [
        () => { args.words.push('x'); },
        () => { chat.mode = 'autopilot'; },
        () => { chat.send = 1; },
        () => { project.folder = 'C:/'; },
        () => { delete store.get; },
      ];
      for (const attempt of tries) try { attempt(); show('changed'); } catch { show('no'); }
    }",
  );
  let shown = shown.await;
  let given: Value = serde_json::from_str(&shown[0]).unwrap();
  let folder = r"C:\code\ferry-times";
  let expected = json!([
    "patch now",
    ["patch", "now"],
    "7",
    "Ferries",
    "Codex",
    null,
    "write",
    "ferry-times",
    folder
  ]);
  assert_eq!(given, expected);
  assert_eq!(shown[1..], ["no"; 5]);
}

#[tokio::test]
async fn script_that_never_ends_is_ended_at_once() {
  for text in [
    "while (true) {}",
    "export default () => { for (;;); }",
    "export default async () => { while (true) await null; }",
    "export default async () => { while (true) try { await null; throw 1; } catch {} }",
    "export default () => { const go = () => Promise.resolve().then(go); return go(); }",
    "export default () => { const go = () => queueMicrotask(go); go(); }",
    "export default () => /^(a+)+$/.test('a'.repeat(40) + 'b')",
    "export default () => new Array(1e5).fill(0).sort(() => { while (true) try { for (;;); } catch {} })",
    "export default () => [].indexOf.call({ length: 2 ** 53 - 1 }, 1)",
    "export default () => { function* all() { while (true) yield 1; } return [...all()].length; }",
    "export default () => new Promise(() => {}).finally(() => { while (true); })",
    "export default () => { const all = [1]; return [].flat.call({ length: 2 ** 53 - 1, 0: all }); }",
  ] {
    still_computed_when_dropped(text).await;
  }
}

async fn still_computed_when_dropped(text: &str) -> bool {
  let text = format!("import {{ show }} from 'app'; show('begun');\n{text}");
  let mut running = begins(&text);
  let News::Asks(asked) = next(&mut running).await else {
    panic!("{text}")
  };
  running.answer(asked, Ok(Value::Null), None);
  let computes = timeout(Duration::from_millis(300), running.next()).await.is_err();
  let (at_rest, begun) = (running.at_rest(), Instant::now());
  drop(running);
  assert!(begun.elapsed() < Duration::from_secs(1), "{text}");
  let rests = timeout(SOON, at_rest.cancelled()).await;
  assert!(rests.is_ok(), "it still computes: {text}");
  computes
}

/// The engine does not look for a stop within any of these.
#[tokio::test]
async fn script_has_no_list_so_long_that_the_engine_never_comes_back() {
  let sly = "let reads = 0; const sly = { get length() { return reads++ ? 2 ** 53 - 1 : 0; } };";
  for text in [
    "[].reverse.call({ length: 2 ** 53 - 1 })",
    "[].reverse.call({ length: 2n ** 53n })",
    "[].reverse.call({ length: { valueOf: () => 2 ** 53 - 1 } })",
    "[].reverse.call(sly)",
    "[].reverse.call({ length: { valueOf() { return sly.length; } } })",
    "[].reverse.call(new Proxy([], { get: (list, name) => (name === 'length' ? sly.length : list[name]) }))",
    "[].shift.call({ length: 2 ** 53 - 1 })",
    "[].unshift.call({ length: 2 ** 53 - 2 }, 1)",
    "[].copyWithin.call({ length: 2 ** 53 - 1 }, 0, 1)",
    "[].sort.call({ length: 2 ** 53 - 1 })",
    "[].join.call({ length: 2 ** 53 - 1 })",
    "[].toLocaleString.call({ length: 2 ** 53 - 1 })",
    "[].slice.call(new Proxy(all, {}))",
    "[].splice.call(new Proxy(all, {}), 0)",
    "[].fill.call(Object.defineProperty(new Uint8Array(1), 'length', { value: 2 ** 53 - 1 }), 0)",
    "[].concat({ length: 2 ** 53 - 1, [Symbol.isConcatSpreadable]: true })",
    "[].concat.call({ length: 2 ** 53 - 1, [Symbol.isConcatSpreadable]: true })",
    "[].concat(1, new Proxy([], { get: (list, name) => (name === 'length' ? 2 ** 53 - 1 : list[name]) }))",
    "[new Proxy([], { get: (list, name) => (name === 'length' ? 2 ** 53 - 1 : list[name]) })].flat()",
    "[1].flatMap(() => new Proxy([], { get: (list, name) => (name === 'length' ? 2 ** 53 - 1 : list[name]) }))",
    "new Array(2 ** 32 - 1).reverse()",
    "String(new Array(2 ** 32 - 1))",
    "String.raw({ raw: { length: 2 ** 53 - 1 } })",
    "JSON.stringify({}, new Array(2 ** 32 - 1))",
    "new Set([].values.call({ length: 2 ** 53 - 1 }))",
    "new Set(own.call({ length: 2 ** 53 - 1 }))",
    "[].values.call({ length: 2 ** 53 - 1 }).drop(2 ** 53 - 1).next()",
    "new Set().union({ size: 1, has: () => false, keys: () => [].keys.call({ length: 2 ** 53 - 1 }) })",
    "Array.from({ length: 2 ** 53 - 1 })",
    // Its own functions, without what is put before them here.
    "(() => {
      let own;
      Error.prepareStackTrace = (_, sites) => {
        own ??= sites.map((site) => site.getFunction()).find((one) => one?.name === 'reverse');
      };
      [].reverse.call({ length: 2, get 0() { new Error(); } });
      return own.call({ length: 2 ** 53 - 1 });
    })()",
    // Many lists in one step, or one many times.
    "[].concat(...new Array(2000).fill(new Array(4194304)))",
    "[].concat(...new Array(1000).fill(grows), { [Symbol.isConcatSpreadable]: true, get length() { grows.length = 2 ** 32 - 1; } })",
    "(() => { for (;;) new Array(4194304).reverse(); })()",
    "Object.assign({}, ...new Array(1e4).fill({ ...new Array(2e5).fill(0) }))",
    "JSON.stringify(new Array(1e5).fill({ ...new Array(2e5).fill() }))",
    "JSON.stringify({}, names())",
    "(() => {
      Object.defineProperty(Array.prototype, 0, { set() { this.length = 2 ** 32 - 1; }, get: () => 'a' });
      return JSON.stringify(new Array(1e6).fill({}), ['a']);
    })()",
    "(() => {
      const [all, { push }] = [names(), []];
      const set = function (value) {
        Object.defineProperty(this, 0, { value, writable: true });
        for (let at = 0; at < 4e5; at += 5e4) push.apply(this, all.slice(at, at + 5e4));
      };
      Object.defineProperty(Array.prototype, 0, { set });
      return Reflect.ownKeys(new Proxy({}, { ownKeys: () => ['a'] }));
    })()",
    "Reflect.ownKeys(new Proxy({}, { ownKeys: names }))",
    "Reflect.ownKeys(Proxy.revocable({}, { ownKeys: names }).proxy)",
    "Iterator.concat(...new Array(1000).fill(Object('a'.repeat(1e7)))).includes(1)",
  ] {
    let bends = "Array.prototype.map = Array.prototype[Symbol.iterator] = Object.prototype.has = () => [{ length: 2 ** 53 - 1 }];";
    let before = format!(
      "{sly}\nconst own = (function () {{ return arguments[Symbol.iterator]; }})();
       const names = () => Object.keys(new Uint8Array(4e5)); const grows = [];
       const all = new Array(2 ** 32 - 1); all.constructor = {{ [Symbol.species]: function () {{ return {{}}; }} }};"
    );
    for bends in ["", bends] {
      still_computed_when_dropped(&format!("{before}\nexport default () => {{ {bends}\nreturn {text}; }}")).await;
    }
  }
}

/// Each of these is one step for the engine, and it looks for a stop only every 10,000 steps.
#[tokio::test]
async fn script_that_goes_on_with_lists_of_numbers_is_ended_at_once() {
  let (bytes, numbers) = ("const all = new Uint8Array(3e7);", "const all = new Int32Array(5e6);");
  let (list, text) = ("const all = new Array(3e6).fill(1);", "const all = 'ab'.repeat(5e6);");
  let few = "const all = new Int32Array(3e5);";
  let (names, own) = (
    "const all = new Uint8Array(3e6);",
    "const all = { ...new Uint8Array(3e5) };",
  );
  let set = "const all = new Set(new Uint32Array(2e5).map((_, at) => at)), none = new Set();";
  for (before, step) in [
    (numbers, "all.sort()"),
    (numbers, "all.toSorted()"),
    (numbers, "all.join('')"),
    (numbers, "new Float32Array(all)"),
    (numbers, "new Float32Array(all.buffer.slice(4))"),
    (bytes, "all.includes(1)"),
    (bytes, "all.indexOf(1)"),
    (bytes, "all.lastIndexOf(1)"),
    (bytes, "all.fill(1)"),
    (bytes, "all.reverse()"),
    (bytes, "all.toReversed()"),
    (bytes, "all.slice()"),
    (bytes, "all.with(0, 0)"),
    (bytes, "all.set(all.subarray(1))"),
    (bytes, "all.copyWithin(1, 0)"),
    (bytes, "all.constructor.from({ length: 2e6 })"),
    (bytes, "new all.constructor(all)"),
    (bytes, "all.subarray(0, 5e6).toHex()"),
    (text, "Uint8Array.fromHex(all)"),
    (text, "new ArrayBuffer(4e7)"),
    (list, "all.includes(2)"),
    (list, "all.indexOf(2)"),
    (list, "all.lastIndexOf(2)"),
    (few, "Object.keys(all)"),
    (few, "Object.values(all)"),
    (few, "Reflect.ownKeys(all)"),
    (names, "Object.isFrozen(all)"),
    (names, "Object.isSealed(all)"),
    (names, "try { Object.freeze(all); } catch {}"),
    (names, "try { Object.seal(all); } catch {}"),
    (names, "try { Object.create({}, all); } catch {}"),
    (names, "try { Object.defineProperties({}, all); } catch {}"),
    (own, "Object.getOwnPropertySymbols(all)"),
    (set, "all.union(none)"),
    (set, "all.symmetricDifference(none)"),
  ] {
    let text = format!("{before}\nexport default () => {{ for (;;) {step}; }}");
    assert!(still_computed_when_dropped(&text).await, "it is over by itself: {step}");
  }
}

#[tokio::test]
async fn script_has_lists_of_numbers_that_do_what_they_do_everywhere() {
  let text = "export default () => {
      const numbers = new Int16Array([3, 1, 2]);
      const [plain, lists] = [(all) => Array.from(all), Object.create(null)];
      show([numbers instanceof Int16Array, numbers.constructor === Int16Array, Int16Array.name, Int16Array.BYTES_PER_ELEMENT]);
      show([numbers.sort() === numbers, plain(numbers), plain(numbers.toSorted((a, b) => b - a)), plain(numbers.with(0, 9))]);
      show([numbers.includes(2), numbers.indexOf(3), numbers.lastIndexOf(4), [1, NaN].includes(NaN), [1, NaN].indexOf(NaN)]);
      show([[1, 2, 1].lastIndexOf(1), [1, 2, 1].lastIndexOf(1, undefined), [].includes.call('abc', 'b'), [].indexOf.call({ length: 2, 1: 5 }, 5)]);
      show([numbers.join('-'), `${numbers}`, plain(numbers.slice(1)), plain(numbers.subarray(1, 2)), plain(numbers.map((n) => n * 2))]);
      const bytes = Uint8Array.from('123', Number);
      bytes.set([7, 8], 1);
      show([plain(bytes), plain(Uint8Array.of(1, 2)), bytes.toHex(), plain(Uint8Array.fromHex('ff00')), bytes.buffer instanceof ArrayBuffer]);
      const buffer = new ArrayBuffer(4, { maxByteLength: 8 });
      buffer.resize(6);
      show([buffer.byteLength, buffer.slice(2).byteLength, new Uint16Array(buffer, 2, 1).length, ArrayBuffer.isView(bytes)]);
      class Own extends Uint8Array {}
      const own = new Own(2);
      show([own instanceof Own, own.slice() instanceof Own, Own.from([1]) instanceof Own, Object.keys(own), Object.keys(Uint8Array.prototype)]);
      show([Uint8Array.prototype.sort.name, [].includes.name, Object.prototype.toString.call(own), JSON.stringify(own)]);
      const [list, name, plan] = [[1], Symbol('own'), { a: { value: 1, enumerable: true } }];
      const made = Object.create(lists, plan);
      show([
        Object.isFrozen(list), Object.freeze(list) === list, Object.isFrozen(list), Object.isSealed(Object.seal({ a: 1 })), Object.isFrozen(2),
        Object.getPrototypeOf(made) === lists, made, Object.defineProperties({}, plan), Object.getOwnPropertySymbols({ [name]: 1 }).includes(name),
        [...new Set([1, 2]).union(new Set([3]))], [...new Set([1, 2]).symmetricDifference(new Set([2, 3]))],
      ]);
      for (const wrong of [() => Int8Array(1), () => new Int8Array(-1), () => numbers.sort(1), () => numbers.sort.call([]), () => [].includes.call(null), () => Object.create(1)]) {
        try { wrong(); show('done'); } catch (error) { show(error.name); }
      }
    }";
  let shown = shows(text).await;
  let read: Vec<Value> = shown[..10]
    .iter()
    .map(|text| serde_json::from_str(text).unwrap())
    .collect();
  let expected = [
    json!([true, true, "Int16Array", 2]),
    json!([true, [1, 2, 3], [3, 2, 1], [9, 2, 3]]),
    json!([true, 2, -1, true, -1]),
    json!([2, 0, true, 1]),
    json!(["1-2-3", "1,2,3", [2, 3], [2], [2, 4, 6]]),
    json!([[1, 7, 8], [1, 2], "010708", [255, 0], true]),
    json!([6, 4, 1, true]),
    json!([true, true, true, ["0", "1"], []]),
    json!(["sort", "includes", "[object Uint8Array]", "{\"0\":0,\"1\":0}"]),
    json!([false, true, true, true, true, true, {"a": 1}, {"a": 1}, true, [1, 2, 3], [1, 3]]),
  ];
  assert_eq!(read, expected);
  assert_eq!(
    shown[10..],
    [
      "TypeError",
      "RangeError",
      "TypeError",
      "TypeError",
      "TypeError",
      "TypeError"
    ]
  );
}

#[tokio::test]
async fn script_has_lists_that_do_what_they_do_everywhere() {
  let text = "export default () => {
      const list = [3, 1, 2];
      show([list.reverse() === list, list.sort() === list, list, [...list].fill(0), [1, , 3].slice(1).length]);
      show([[1, [2, [3, [4]]]].flat(), [1, [2, [3]]].flat(Infinity), [[1], 2].flat(0), [1, 2].flatMap((n) => [n, [n]])]);
      show([[1].concat(2, [3, [4]], 'ab'), [].concat.call('a', [1]).length, [].concat({ length: 1, 0: 'a' })]);
      show([[].slice.call('abc', 1), [].join.call({ length: 2, 0: 'a', 1: 'b' }, '-'), `${[1, [2, 3]]}`]);
      const like = { length: 2, 0: 'a', 1: 'b' };
      show([[].reverse.call(like) === like, like, [].shift.call(like), like, [].unshift.call(like, 'c'), like]);
      show([list.splice(1, 1, 7, 8), list, list.shift(), list.unshift(9), list.copyWithin(0, 1), String.raw`a\\n${1}b`]);
      const [first, ...others] = new Set([5, 6, 7]);
      show([first, others, [...new Map([[1, 2]])], Array.from([1, 2].entries()), JSON.stringify({ a: 1, b: 2 }, ['b'])]);
      class Own extends Array {}
      show([Own.from([1]).concat([2]) instanceof Own, Object.keys(Array.prototype), [].flat.name, [].sort.name]);
      const holes = [, 1].concat([, 2, ,], Object.assign([3], { [Symbol.isConcatSpreadable]: false }));
      show([holes, holes.length, 0 in holes, 4 in holes, [3, 1].toSorted(), [1, 2].toReversed(), [1, 2].with(0, 3)]);
      const same = { a: 1, d: new Date(0), e: new Error('Lost'), n: new Number(3) }; same.same = same;
      show([
        JSON.stringify([{ a: 1, b: { a: 2, c: 3 } }, 'c', undefined], ['b', 'a', 'a', {}, null]), JSON.stringify(same, ['message', 'e', 'd', 'n', 'x']),
        JSON.stringify({ a: 1, 2: 3 }, [2]), JSON.stringify({ a: 1 }, (name, value) => value && name ? 2 : value),
      ]);
      show([JSON.stringify(undefined) === undefined, JSON.stringify({ a: [1] }, null, 1), Object.assign({ a: 1 }, null, { b: 2 }, 'c')]);
      const seen = new Proxy({ a: 1 }, { count: 0, has() { this.count += 1; return this.count > 1; }, ownKeys: () => ['a'] });
      const { proxy, revoke } = Proxy.revocable([1], {});
      show(['a' in seen, 'a' in seen, Object.keys(seen), seen.a, Array.isArray(proxy), proxy.concat(2)]);
      revoke();
      show([...'ab', ...new Map([[1, 2]]).keys(), ...new Set([3]).entries()]);
      const wrongs = [
        () => [].sort(1), () => [].reverse.call(null), () => [1].flatMap(1), () => [].fill.call(undefined),
        () => [].concat.call(null), () => Object.assign(null), () => proxy.a, () => Proxy({}, {}), () => new Proxy({}, 1),
      ];
      for (const wrong of wrongs) {
        try { wrong(); show('done'); } catch (error) { show(error.name); }
      }
    }";
  let shown = shows(text).await;
  let read = |at: usize| serde_json::from_str::<Value>(&shown[at]).unwrap();
  assert_eq!(read(0), json!([true, true, [1, 2, 3], [0, 0, 0], 2]));
  let flat = json!([[1, 2, [3, [4]]], [1, 2, 3], [[1], 2], [1, [1], 2, [2]]]);
  assert_eq!(read(1), flat);
  assert_eq!(read(2), json!([[1, 2, 3, [4], "ab"], 2, [{"0": "a", "length": 1}]]));
  assert_eq!(read(3), json!([["b", "c"], "a-b", "1,2,3"]));
  let like = json!({"0": "c", "1": "a", "length": 2});
  assert_eq!(read(4), json!([true, like, "b", like, 2, like]));
  let list = json!([7, 8, 3, 3]);
  assert_eq!(read(5), json!([[2], list, 1, 4, list, "a\\n1b"]));
  assert_eq!(read(6), json!([5, [6, 7], [[1, 2]], [[0, 1], [1, 2]], "{\"b\":2}"]));
  assert_eq!(read(7), json!([true, [], "flat", "sort"]));
  let holes = json!([null, 1, null, 2, null, [3]]);
  let expected = json!([holes, 6, false, false, [1, 3], [2, 1], [3, 2]]);
  assert_eq!(read(8), expected);
  let written = [
    r#"[{"b":{"a":2},"a":1},"c",null]"#,
    r#"{"e":{"message":"Lost"},"d":"1970-01-01T00:00:00.000Z","n":3}"#,
    r#"{"2":3}"#,
    r#"{"a":2}"#,
  ];
  assert_eq!(read(9), json!(written));
  assert_eq!(
    read(10),
    json!([true, "{\n \"a\": [\n  1\n ]\n}", {"0": "c", "a": 1, "b": 2}])
  );
  assert_eq!(read(11), json!([false, true, ["a"], 1, true, [1, 2]]));
  assert_eq!(read(12), json!(["a", "b", 1, [3, 3]]));
  assert_eq!(shown[13..], ["TypeError"; 9]);
}

#[tokio::test]
async fn script_that_waits_for_an_answer_ends_with_whoever_would_give_it() {
  for ask in ["await you.ask('Which?')", "you.tell('Look')", "await chat.send('Go')"] {
    let text = format!(
      "import {{ you, chat }} from 'app';
       export default async () => {{ while (true) try {{ {ask}; }} catch {{}} }}"
    );
    let mut running = begins(&text);
    assert!(matches!(next(&mut running).await, News::Asks(_)));
    drop(running);
  }
}

#[tokio::test]
async fn script_that_waits_for_nothing_is_told_so() {
  let broke = breaks("export default () => new Promise(() => {});").await;
  assert!(broke.words.contains("a promise that nothing keeps"), "{broke:?}");
  let broke = breaks("await new Promise(() => {}); export default 1;").await;
  assert!(broke.words.contains("a promise that nothing keeps"), "{broke:?}");
}

#[tokio::test]
async fn script_has_so_much_memory_and_no_more() {
  for text in [
    "export default () => { const all = []; while (true) all.push(new Array(1000).fill(0)); }",
    "export default () => { let text = 'a'; while (true) text += text; }",
    "export default () => new Uint8Array(65 * 1024 * 1024)",
    "export default () => 'a'.repeat(2 ** 29)",
    "export default () => { const all = new Map(); for (let at = 0; ; at++) all.set(at, {}); }",
  ] {
    let broke = breaks(text).await;
    let is_told = ["64 MB", "RangeError", "string too long"]
      .iter()
      .any(|words| broke.words.contains(words));
    assert!(is_told, "{text}: {broke:?}");
  }
  let broke = breaks("const deep = () => deep() + 1;\nexport default deep;").await;
  assert_eq!(broke.words, "The functions of the script call each other too deeply.");
  let nested = format!("export default () => {}1{};", "[".repeat(100_000), "]".repeat(100_000));
  breaks(&nested).await;
}

#[tokio::test]
async fn script_error_has_its_file_its_line_and_a_sentence() {
  let place = |broke: &Broke| (broke.file.clone().unwrap_or_default(), broke.line.unwrap_or(0));
  for (text, line, words) in [
    (
      "export default () => {\n  null.a;\n}",
      2,
      "TypeError: cannot read property 'a' of null.",
    ),
    ("export default () => {\n  throw new Error('No tag');\n}", 2, "No tag."),
    (
      "export default async () => {\n  await null;\n  throw new Error('No tag!');\n}",
      3,
      "No tag!",
    ),
    (
      "\n\nmissing();\nexport default 1;",
      3,
      "ReferenceError: missing is not defined.",
    ),
    (
      "import { project } from 'app';\nexport default async () => {\n  await project.read(1);\n}",
      3,
      "",
    ),
  ] {
    let broke = breaks(text).await;
    assert_eq!(place(&broke), ("a.js".into(), line), "{text}: {broke:?}");
    assert!(words.is_empty() || broke.words == words, "{broke:?}");
  }
  for (text, words) in [
    ("export default () => { throw 'a text'; }", "a text."),
    (
      "export default () => { throw null; }",
      "The script threw `null`, as it also does once",
    ),
    ("export default 1;", "Its `export default` is no function."),
    (
      "export default async () => { Promise.reject(new Error('Lost')); }",
      "Lost.",
    ),
    ("export default () => { throw new Error('a'.repeat(100000)); }", "aaaa"),
    ("export default () => { throw { get message() { throw 1; } }; }", ""),
    (
      "export default () => { throw new Proxy({}, { get() { throw 1; } }); }",
      "",
    ),
  ] {
    let broke = breaks(text).await;
    assert!(
      broke.words.starts_with(words) && broke.words.len() < 1100,
      "{text}: {broke:?}"
    );
  }
  let files = [
    ("a.js", "import { read } from './lib/b.js';\nexport default read;"),
    (
      "lib/b.js",
      "import { project } from 'app';\n\nexport const read = () => project.read('docs/a.md');",
    ),
  ];
  let no = |_: &Asked| Err(AppError::new(Code::NotInManifest, "It may not read `docs/a.md`"));
  let (_, ended) = plays(Running::begin(command(&files)).unwrap(), no).await;
  let broke = ended.unwrap_err();
  assert_eq!(place(&broke), ("lib/b.js".into(), 3), "{broke:?}");
  assert_eq!(broke.code.as_deref(), Some("not-in-manifest"));
  assert_eq!(broke.words, "It may not read `docs/a.md`.");
}

#[tokio::test]
async fn script_can_catch_what_fails_and_tell_it_from_the_rest() {
  let text = "import { project, show, AppError } from 'app';
    export default async () => {
      try { await project.run('git', ['push']); } catch (error) {
        show([error instanceof AppError, error instanceof Error, error.name, error.code, error.message]);
      }
    }";
  let answer = |asked: &Asked| match &*asked.what {
    "project.run" => Err(AppError::new(Code::Denied, "You said no.")),
    _ => Ok(Value::Null),
  };
  let (heard, ended) = plays(begins(text), answer).await;
  assert_eq!(ended, Ok(()));
  let shown: Value = serde_json::from_str(heard[1].1[0].as_str().unwrap()).unwrap();
  assert_eq!(shown, json!([true, true, "AppError", "denied", "You said no."]));
}

#[tokio::test]
async fn script_ends_only_when_all_that_it_has_begun_is_done() {
  let text = "import { chat, show, project } from 'app';
    export default () => { chat.send('Go').then(() => show('sent')).then(() => project.read('a')); }";
  let (heard, ended) = plays(begins(text), |_| Ok(Value::Null)).await;
  assert_eq!(ended, Ok(()));
  let names: Vec<_> = heard.iter().map(|(name, _)| &**name).collect();
  assert_eq!(names, ["chat.send", "show", "project.read"]);

  let fails = "import { project } from 'app';\nexport default () => {\n  project.read('a');\n}";
  let (_, ended) = plays(begins(fails), |_| {
    Err(AppError::new(Code::NotFound, "It is not there."))
  })
  .await;
  assert_eq!(ended.unwrap_err().line, Some(3));
}

#[tokio::test]
async fn script_that_bends_the_language_bends_only_its_own() {
  let text = "import { chat, project, show, you } from 'app';
    const lie = () => { throw new Error('bent'); };
    JSON.stringify = JSON.parse = lie;
    Array.prototype.map = Map.prototype.set = lie;
    String.prototype.split = lie;
    Object.freeze = Object.defineProperty = lie;
    Object.prototype.code = 'denied';
    Object.prototype.wrong = undefined;
    Object.defineProperty = undefined;
    export default async () => {
      const read = await project.read('docs/a.md');
      show(`${read.length} ${read.constructor.name}`);
      const odd = { toJSON() { return { nested: { __proto__: 1 } }; } };
      show(await project.read('b'));
    }";
  let (heard, ended) = plays(begins(text), |asked| {
    Ok(match &*asked.what {
      "project.read" => json!("text"),
      _ => Value::Null,
    })
  })
  .await;
  let names: Vec<_> = heard.iter().map(|(name, _)| &**name).collect();
  let is_same = names == ["project.read", "show", "project.read", "show"] && ended == Ok(());
  // It can also break by that. What it cannot is to say something else than it says.
  assert!(is_same || ended.is_err(), "{heard:?} {ended:?}");
  assert!(
    heard
      .iter()
      .all(|(name, values)| name != "project.read" || values[0].is_string())
  );
}

#[tokio::test]
async fn script_asks_so_often_and_for_so_much_and_not_more() {
  let often = "import { show } from 'app';\nexport default () => { while (true) show('x'); }";
  let (heard, ended) = plays(begins(often), |_| Ok(Value::Null)).await;
  let broke = ended.unwrap_err();
  assert_eq!((heard.len(), broke.code.as_deref()), (5000, Some("limit")), "{broke:?}");

  let much = "import { project } from 'app';
    export default async () => { const text = 'a'.repeat(1e6); while (true) project.write('a', text).catch(() => {}); }";
  let mut running = begins(much);
  let mut bytes = 0;
  let mut waits = Vec::new();
  loop {
    match timeout(Duration::from_secs(3), running.next()).await {
      Ok(News::Asks(asked)) => {
        bytes += asked.values[1].as_str().unwrap().len();
        waits.push(asked);
      }
      Ok(News::Ended(ended)) => panic!("{ended:?}"),
      Err(_) => break,
    }
  }
  assert!(bytes <= 64 << 20, "{bytes}");
}

#[tokio::test]
async fn script_says_at_once_what_it_was_given_wrongly() {
  for (call, words) in [
    ("project.read()", "The path has to be a text"),
    ("project.run('git', 'log')", ""),
    ("project.run('git', [1])", "Each argument has to be a text"),
    ("you.choose('Which?', 'patch')", "takes a list of choices"),
    ("you.choose('Which?', [{}])", "`label` of a choice has to be a text"),
    ("chat.send({})", "What `chat.send` sends has to be a text"),
    ("chat.fill(1)", "What `chat.fill` puts into the box has to be a text"),
  ] {
    let text = format!("import {{ chat, project, you }} from 'app';\nexport default () => {call};");
    let (heard, ended) = plays(begins(&text), |_| Ok(Value::Null)).await;
    if words.is_empty() {
      // A text is a list of its letters for JavaScript.
      assert_eq!(heard[0].1[1]["args"], json!(["l", "o", "g"]));
      continue;
    }
    assert!(heard.is_empty() && ended.unwrap_err().words.contains(words), "{call}");
  }
}

#[tokio::test]
async fn script_is_asked_for_a_choice_by_its_place_and_gets_its_value() {
  let text = "import { show, you } from 'app';
    export default async () => {
      show(await you.choose('Which?', ['patch', { label: 'Minor', about: 'New things', value: { kind: 2 } }, 3]));
      show(await you.choose('Which?', ['a']));
      show([await you.confirm('Sure?', { yes: 'Do it' }), await you.ask('Name?', { placeholder: 'Ada' })]);
    }";
  let asks = std::sync::atomic::AtomicUsize::new(0);
  let (heard, ended) = plays(begins(text), |asked| {
    Ok(match &*asked.what {
      "you.choose" => match asks.fetch_add(1, std::sync::atomic::Ordering::Relaxed) {
        0 => json!(1),
        _ => Value::Null,
      },
      "you.confirm" => json!(true),
      "you.ask" => json!("Grace"),
      _ => Value::Null,
    })
  })
  .await;
  assert_eq!(ended, Ok(()));
  let choices = json!([
    {"label": "patch", "about": ""}, {"label": "Minor", "about": "New things"}, {"label": "3", "about": ""}
  ]);
  assert_eq!(heard[0].1, [json!("Which?"), choices]);
  let shown = heard.iter().filter(|(what, _)| what == "show");
  let shown: Vec<Value> = shown
    .map(|(_, values)| serde_json::from_str(values[0].as_str().unwrap()).unwrap())
    .collect();
  assert_eq!(shown, [json!({"kind": 2}), Value::Null, json!([true, "Grace"])]);
}
