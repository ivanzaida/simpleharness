((typed = [], numberIn = (digits) => new RegExp([...digits].join("(?:[^\\p{L}\\p{N}%]|%(?:25)*[0-9a-fA-F]{2}|%)*"), "gu")) => ({
  // Without what watches from the start on nobody knows what a field has been.
  isSecret: (field) => field.ownerDocument.defaultView?.secrets?.knows(field) ?? true,
  knows: (all) => (typed = all),
  // What is looked for is looked for in this, or one could ask letter by letter for what the person has typed.
  hides: (text) => {
    for (const { number, text: written } of typed) {
      if (number) {
        text = text.replace(numberIn(number), "***");
        continue;
      }
      const [beginning, value] = written;
      for (let at = text.indexOf(beginning); at >= 0; at = text.indexOf(beginning, at + 3)) {
        let end = at + beginning.length;
        while (end - at < value.length && text[end] === value[end - at]) end += 1;
        text = `${text.slice(0, at)}***${text.slice(end)}`;
      }
    }
    return text;
  },
  adds: (of) => {
    const secretsOf = (element) => element.ownerDocument.defaultView?.secrets;
    const isInSight = (element, isWhole) => {
      if (!of.isVisible(element)) return false;
      if (isWhole) return true;
      const [left, top] = of.offsetOf(element.ownerDocument);
      const rect = of.rectOf(element);
      const [x, y] = [rect.left + left, rect.top + top];
      return x < innerWidth && y < innerHeight && x + rect.width > 0 && y + rect.height > 0;
    };
    // Where the field in a closed shadow stands cannot be told by an element that has no size of its own.
    const isAnywhere = (element) => {
      const { width, height } = of.rectOf(element);
      return of.isRendered(element) && (of.isBoxless(element) || width === 0 || height === 0);
    };
    const nothing = () => ({ texts: new Map(), around: new Set() });
    let masks = null;
    let reads = null;
    const readBy = (work) => {
      reads = [];
      work();
      const all = reads;
      reads = null;
      return all;
    };
    const allTexts = () => {
      const nodes = [];
      const waiting = [of.bodyOf(document) ?? document.documentElement];
      while (waiting.length) {
        const node = waiting.pop();
        if (node.nodeType === Node.TEXT_NODE) nodes.push(node);
        else if (node.nodeType === Node.ELEMENT_NODE && !of.DROPPED.has(of.localName(node))) {
          const within = /^i?frame$/.test(of.localName(node)) ? of.documentIn(node) : null;
          const children = within ? [of.bodyOf(within)].filter(Boolean) : [...of.childrenOf(node)];
          for (const child of children.reverse()) waiting.push(child);
        }
      }
      return nodes;
    };
    // What nobody sees can stand between two groups of a number, so it is looked for in all that is there and in what is read.
    const waysToRead = () => {
      const bodies = of.roots().map((root) => root.nodeType === Node.DOCUMENT_NODE && of.bodyOf(root)).filter(Boolean);
      const looked = readBy(() => of.look(of.bodyOf(document) ?? document.documentElement, true));
      return [
        allTexts(),
        readBy(() => bodies.forEach((body) => of.wordsOf(body, Infinity))),
        // The words of a control are read for its name, and some once more where they stand.
        [...new Set(looked)],
        [...new Set(looked.reverse())].reverse(),
      ];
    };
    const covers = (nodes, numbers, covered) => {
      const ends = [];
      let whole = "";
      for (const node of nodes) ends.push((whole += of.data(node)).length);
      const found = numbers.flatMap((number) => [...whole.matchAll(number)].map(({ 0: { length }, index }) => [index, index + length]));
      let first = 0;
      for (const [start, end] of found.sort(([one], [other]) => one - other)) {
        while (ends[first] <= start) first += 1;
        for (let at = first; at < nodes.length && (ends[at - 1] ?? 0) < end; at += 1) {
          const from = ends[at - 1] ?? 0;
          const part = { start: Math.max(start - from, 0), end: Math.min(end, ends[at]) - from, begins: start >= from };
          covered.set(nodes[at], [...(covered.get(nodes[at]) ?? []), part]);
        }
      }
    };
    // A page can show each group of a number in an element of its own, and one alone is not known for a part of it.
    const masked = () => {
      if (masks) return masks;
      masks = nothing();
      // The page can change as soon as we let go.
      queueMicrotask(() => (masks = null));
      const numbers = typed.flatMap(({ number }) => (number ? [numberIn(number)] : []));
      if (!numbers.length) return masks;
      const covered = new Map();
      for (const nodes of waysToRead()) covers(nodes, numbers, covered);
      for (const [node, parts] of covered) {
        const text = of.data(node);
        let [shown, at, hasBegun] = ["", 0, false];
        for (const { start, end, begins } of parts.sort((one, other) => one.start - other.start)) {
          if (start >= at) {
            shown += text.slice(at, start);
            hasBegun = false;
          }
          if (begins && !hasBegun) shown += "***";
          hasBegun ||= begins;
          at = Math.max(at, end);
        }
        masks.texts.set(node, shown + text.slice(at));
        for (const element of of.upFrom(node)) masks.around.add(element);
      }
      return masks;
    };
    const dataOf = (node) => {
      reads?.push(node);
      return masked().texts.get(node) ?? of.data(node);
    };
    const textOf = (node) => {
      if (node.nodeType === Node.TEXT_NODE) return dataOf(node);
      if (!masked().around.has(node)) return of.textContent(node);
      const texts = document.createTreeWalker(node, NodeFilter.SHOW_TEXT);
      let all = "";
      while (texts.nextNode()) all += dataOf(texts.currentNode);
      return all;
    };
    const heard = (element) => {
      const init = { bubbles: true };
      element.dispatchEvent(new Event("input", { ...init, composed: true }));
      element.dispatchEvent(new Event("change", init));
    };
    const gone = of.fault("The field went away before anything was done.", "", true);
    // Of what stands in a frame of another site or in a closed shadow nobody can tell, so it counts as a field.
    const takesLetters = (element) => {
      const name = of.localName(element);
      const isClosed = of.isClosedFrame(element) || secretsOf(element)?.closed().includes(element);
      if (isClosed || (name.includes("-") && !element.shadowRoot) || name === "canvas") return true;
      if (of.edits(element) || element.ownerDocument.designMode === "on") return true;
      return of.isField(of.kindOf(element) ?? "");
    };
    let leftAt = null;
    return {
      dataOf,
      textOf,
      isUsedByKeys() {
        const front = of.whatHasFocus();
        return front !== null && (takesLetters(front) || of.matches(front, ":focus-visible"));
      },
      remembersTheFocus() {
        const front = of.whatHasFocus();
        // A body has the focus also where nothing has it, but in many an editor it is what one writes in.
        const isAPlace = front && (front !== of.bodyOf(front.ownerDocument) || takesLetters(front));
        leftAt = isAPlace ? new WeakRef(front) : null;
        return { done: true };
      },
      leadsTheFocusBack() {
        const front = leftAt?.deref();
        leftAt = null;
        if (front && of.isVisible(front)) front.focus({ focusVisible: true });
        return { done: true };
      },
      ratio: () => devicePixelRatio,
      // The eye of the browser itself makes a field readable without a sign of it in the document. So one with something in it
      // counts as read, however it looks.
      wouldShow(values, isWhole) {
        const numbers = typed.flatMap(({ number }) => (number ? [numberIn(number)] : []));
        const hasNumber = (text) => numbers.some((number) => text.search(number) >= 0);
        for (const root of of.roots()) {
          const closed = root.defaultView?.secrets?.closed() ?? [];
          if (closed.some((element) => isAnywhere(element) || isInSight(element, isWhole))) return true;
          for (const field of of.allIn(root, "input")) {
            if (field.value && of.isSecret(field) && !secretsOf(field)?.isGiven(field) && isInSight(field, isWhole)) return true;
          }
          for (const field of of.allIn(root, "input, textarea")) {
            const held = field.value ?? "";
            if ((hasNumber(held) || values.some((value) => held.includes(value))) && isInSight(field, isWhole)) return true;
          }
          for (const frame of of.allIn(root, "iframe, frame")) {
            if (!of.documentIn(frame) && secretsOf(frame)?.hadFocus(frame) && isInSight(frame, isWhole)) return true;
          }
        }
        if (!values.length) return false;
        masks = nothing();
        const { out } = of.look(of.bodyOf(document) ?? document.documentElement, true);
        masks = null;
        const words = out.map((piece) => (typeof piece === "string" ? piece : ` ${piece.name} `)).join("");
        return hasNumber(words) || values.some((value) => words.includes(of.flat(value)));
      },
      gives(number, value) {
        const field = of.elementOf(number);
        if (field && of.localName(field) === "input") secretsOf(field)?.gives(field, value);
        return { done: true };
      },
      // Both at once, so that the person never finds a field in between.
      puts(number, value) {
        const field = of.elementOf(number);
        if (!field) return gone;
        const probe = field.ownerDocument.createElement("input");
        probe.type = field.type;
        of.setValue(probe, value);
        if (value !== "" && !probe.value) {
          const like = { date: "2026-12-24", "datetime-local": "2026-12-24T18:30", time: "18:30", month: "2026-12", week: "2026-W52" };
          return of.fault(`The field takes a value like \`${like[field.type]}\`.`);
        }
        field.focus();
        of.setValue(field, value);
        heard(field);
        return { done: true };
      },
      chooses(number, wanted) {
        const list = of.elementOf(number);
        if (!list) return gone;
        const isOff = of.faultOfDisabledList(list);
        if (isOff) return isOff;
        const fits = (option) => [option.value, option.label || option.text].some((said) => of.seen(said) === of.flat(wanted));
        const option = [...list.options].find(fits);
        if (!option) return of.fault("The list has no such option.", of.optionsOf(list), true);
        if (of.matches(option, ":disabled")) return of.fault("That option is disabled.", of.optionsOf(list), true);
        list.focus();
        if (list.multiple) for (const other of list.options) other.selected = other === option;
        else list.selectedIndex = [...list.options].indexOf(option);
        heard(list);
        return option.selected ? { done: true } : of.fault("The page took another choice than that.", of.describe(of.about(list)));
      },
    };
  },
}))()
