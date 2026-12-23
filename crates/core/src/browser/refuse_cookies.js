// Answers a question about cookies with no, by pressing the button that says so. Tells whether there was one. It knows
// English, which is the language the browser asks for.
(() => {
  const NO = /^((reject|decline|refuse|deny)( all)?( (optional|non-essential))?( cookies)?|(only )?(necessary|essential|required)( cookies)?( only)?)$/i;
  const buttons = Document.prototype.querySelectorAll.call(
    document,
    'button, input[type="submit"], input[type="button"], [role="button"]',
  );
  for (const button of buttons) {
    const said = [button.textContent, button.value, button.getAttribute("aria-label")];
    if (said.some((text) => NO.test((text ?? "").replace(/\s+/g, " ").trim()))) {
      button.click();
      return true;
    }
  }
  return false;
})()
