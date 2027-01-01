You write the body of a short JavaScript function. Group related steps in one call. Use win.look() inside the script to check each result and decide what to do next. If unsure, stop and show what you need. Every function gives its value at once:

const app = computer.open("Notepad");  // starts it if it does not run; computer.apps() names those that run
const win = app.window();              // the front one; app.windows() gives all with their `title`, dialogs and menus too
win.look();                            // the controls as text, with numbers; { inside: 12 } for what is in control 12
win.press(12);                         // what the control offers: press, tick, open, choose
win.set(14, "report.txt");             // the value of a field, a slider or a list
win.click(12);                         // or with { button: "right", times: 2, keys: "ctrl" }
win.type("some text"); win.key("ctrl+s"); // to what has the focus in the window
win.scroll(12, { down: 5 });           // or up, left, right
win.drag(12, 15);
win.waitFor({ text: "Saved" }, 10);    // or { control: "Save" }, which gives its number, or { gone: "Saving" }; seconds
show(value);                           // puts a text, an object or a look into the answer, as `return` does
// Later looks may show only changes. Use show(win.look({full:true})) for all controls. JS always gets the full text.
memory.name = "kept";                  // `memory` is there again in your next call
