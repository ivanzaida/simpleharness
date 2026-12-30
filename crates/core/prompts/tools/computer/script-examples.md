Examples:
const win = computer.open("Notepad").window(); show(win.look());
const win = computer.open("Contacts").window(); win.set(3, "Ada"); win.press(8); win.waitFor({ text: "Saved" });
const dialog = computer.open("Notepad").windows().find(w => w.title.includes("Save as")); dialog.set(7, "a.txt"); dialog.press(9);
