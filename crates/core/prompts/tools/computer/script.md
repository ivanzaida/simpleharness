Each call is a fresh JavaScript function. Get the window again in each call. If you know the app, open it and look in one call. Then group related actions and verify them in the same script. Read win.look() between steps and continue if the result is clear. If unsure, stop and show what you need. All functions are synchronous:

const app = computer.open("Notepad");  // starts it if it does not run; computer.apps() names those that run
const win = app.window();              // the front one; app.windows() gives all with their `title`, dialogs and menus too
win.look();                            // the controls as text, with numbers; { inside: 12 } for what is in control 12
win.press(12);                         // what the control offers: press, tick, open, choose
win.set(14, "report.txt");             // directly on a field, editable cell, slider or list, no click first
win.click(12);                         // or with { button: "right", times: 2, keys: "ctrl" }
win.type("some text"); win.key("ctrl+s"); // to what has the focus in the window
win.scroll(12, { down: 5 });           // or up, left, right
win.drag(12, 15);
win.waitFor({ text: "Saved" }, 10);    // or { gone: "Saving" }; seconds
const n = win.waitFor({control: "Next"}, 2); // fresh number of the first visible exact name match
show(value);                           // puts a text, an object or a look into the answer, as `return` does
// Later looks may show only changes. Use show(win.look({full:true})) for all controls. JS always gets the full text.
memory.name = "kept";                  // `memory` is there again in your next call
