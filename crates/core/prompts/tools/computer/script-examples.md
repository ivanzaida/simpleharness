Examples:
const win = computer.open("Notepad").window(); show(win.look());
const win = computer.open("Contacts").window(); win.set(3, "Ada"); win.press(8); win.waitFor({ text: "Saved" });
