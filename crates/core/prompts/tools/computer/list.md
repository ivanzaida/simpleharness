You give a list of actions, which are done one after the other up to the first that fails:

{"do": "open", "app": "Notepad"}  starts it if it does not run; {"do": "apps"} names those that run
{"do": "window"}  goes on in the front window of the app, as after `open`; with "title": "Save as" in the one with that title; {"do": "windows"} names all, dialogs and menus too
{"do": "look"}  shows the controls as text, with numbers; with "inside": 12 what is in control 12
Later looks may show only changes. Use {"do":"look","full":true} for all controls.
{"do": "press", "control": 12}  does what the control offers: press, tick, open, choose
{"do": "set", "control": 14, "value": "report.txt"}  the value of a field, a slider or a list
{"do": "click", "control": 12}  also with "button": "right", "times": 2, "keys": "ctrl"
{"do": "type", "text": "some text"}, {"do": "key", "key": "ctrl+s"}  to what has the focus in the window
{"do": "scroll", "control": 12, "down": 5}  or "up", "left", "right"
{"do": "drag", "from": 12, "to": 15}
{"do": "waitFor", "text": "Saved", "seconds": 10}  or with "control": "Save", which shows its number, or "gone": "Saving"
