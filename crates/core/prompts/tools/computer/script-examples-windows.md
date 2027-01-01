const dialog = computer.open("Notepad").windows().find(w => w.title.includes("Save as")); dialog.set(7, "a.txt"); dialog.press(9);
// For a segmented date or time, Tab from the preceding field and verify focus. Type digits in displayed order with win.key("right") between parts. Check the result.
