[...document.querySelectorAll('input, textarea')].some(
  field => field.value !== field.defaultValue || field.checked !== field.defaultChecked,
)
