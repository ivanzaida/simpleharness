const dialog = computer.open("Notepad").windows().find(w => w.title.includes("Save as")); dialog.set(7, "a.txt"); dialog.press(9);
// For a control marked date, use win.set(12, "2030-08-21") directly, then check the YYYY-MM-DD value in win.look(). If the order is unclear, stop and ask the user.
