Examples:
const win = computer.open("Notepad").window(); show(win.look());
const win = computer.open("Contacts").window(); win.set(3, "Ada"); win.set(5, "Lyon"); win.press(win.waitFor({control:"Save"}, 2)); win.waitFor({text:"Saved"});
// After a sort or scroll, get fresh numbers in the script. Act by name only when unambiguous. For repeated names check the row in win.look().
