const dialog = computer.open("Notepad").windows().find(w => w.title.includes("Save as")); dialog.set(7, "a.txt"); dialog.press(9);
