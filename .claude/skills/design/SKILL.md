---
name: design
description: Draw or change a screen of simpleharness in designs/harness.pen and have it reviewed by a fresh agent until nothing that matters is left. Use it for any request about how the app looks - a new screen, a pane, a card, a state, "make it smaller", "redraw", a node ID from Pencil - and before building a part of the window that has no drawing yet.
argument-hint: "[what to draw or change]"
---

# Design, review, repeat

$ARGUMENTS

## Before drawing

- Work in the main checkout, and only if no other session is changing the file: a `.pen` file cannot be merged.
- Read "Window" in `PLAN.md` and look at the screens nearest to yours, at `Foundations` and at `Components`.
- Look at how the Claude Code and Codex desktop apps solve the same thing, in their documentation. That is the look
  wanted here. Memory of them is often out of date.

## What the user has settled

- Dark, neutral and quiet. No strong colours, no invented metaphors, nothing from Orchester.
- Controls are small. An approval is one row, a menu is narrow; when in doubt, the smaller one.
- Real-life content: several accounts per agent, long model lists, long commands and paths, a real task from start to end.
- A part is drawn on the Pencil page it belongs to. Old versions are removed once the new one stands.
- A side pane opens because something was clicked. A screen does not show everything the app can do.

## The pages

| Page | Holds |
|---|---|
| `Foundations` | the variables: colours for both themes, type, spacing, corners, sizes, symbols |
| `Components` | every shared part once, with its variants |
| `Chat`, `Side Pane`, `Settings` | screens, built from references |

- Never draw a second copy of a part. Insert a reference (`type: "ref"`) and change only its text, icon or variant through
  `descendants`. To change a part everywhere, change it on `Components`, then look at the screens that use it.
- Never write a plain colour, font, text size, distance or corner: use the variable. Widths and heights cannot take
  variables in Pencil, so keep to the heights and icon sizes shown on `Foundations`.
- A part becomes a component when a second place needs it. Add it to its group on `Components` with every variant it has.
- A new variable has a dark and a light value, goes onto `Foundations`, and names the role in lurq's theme that it fills.
- Text has a contrast of at least 4.5 on every surface, in both themes.

## Draw

1. Draw the ordinary case first, then only the states that look different: empty, working, failed, waiting for the user,
   too long to fit.
2. In a separate call after drawing, check every screen you touched for clipped content and broken component links. In
   the same call the check gives false alarms.
3. Look at each screen yourself, `TakeScreenshot([id],"detail")`, and fix what you see.

## Review

Start the `design-reviewer` agent with the user's request in their own words and the names of the frames. Leave out your
reasons: the screen has to speak for itself. Several separate screens can be reviewed at the same time.
Start it without `read_only`: that takes the Pencil tools away, and then it cannot see the screens. Its role already
tells it to change nothing.

Fix what it marks **must**. Take or leave the rest, and say which you left. Then send the same agent the names of the
frames you changed. Stop when no **must** is left, or after three rounds: then show the user what is still open.

## Done

- `PLAN.md` says the same as the drawing.
- Show the user the frames by name, what changed and what you chose yourself. The loop ends with their yes, not with the
  reviewer's. Their remarks start it again.
- On their yes, commit the design and the plan together on `master`.
