(() => {
  const before = globalThis[Symbol.for('simpleharness.initial-values')];
  const is_written_in = field => {
    if (field.type === 'checkbox' || field.type === 'radio') return field.checked !== field.defaultChecked;
    const start = before?.get(field);
    return start ? field.value !== start.value : field.value !== field.defaultValue || field.checked !== field.defaultChecked;
  };
  const is_chosen_from = list => {
    const options = [...list.options];
    if (list.multiple || list.size > 1) return options.some(option => option.selected !== option.defaultSelected);
    // Where the page names none, the browser chooses the first.
    const before = options.findLast(option => option.defaultSelected) ?? options.find(option => !option.disabled);
    return list.selectedIndex !== (before?.index ?? -1);
  };
  return (
    [...document.querySelectorAll('input, textarea')].some(is_written_in) ||
    [...document.querySelectorAll('select')].some(is_chosen_from)
  );
})()
