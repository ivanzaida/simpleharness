show(win.look({ picture: true }));     // text AND overview up to 768 px in one look. No separate win.look() needed
show(win.look({ picture: [20, 10, 120, 80] })); // next call: detail [x, y, width, height] in this window's last picture
win.click([40, 30]);                   // later call: from the top left of the last picture, even a detail. Also scroll and drag
