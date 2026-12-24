# Cove in 3D: the Meta Quest workspace

Operator, 2026-12-23: "if I have this huge 3D space, how can I things different
and improve the speed in which I can develop software ... what does it mean to
have a full visual 3D space to work on a project or multiple projects at one
time? And how do we fully utilize the controls of the MetaQuest controllers".

## The idea

A flat screen makes you choose what to look at: the agent or the code, the app
or its log. Space does not, so nothing is behind a tab that need not be.

- **Every window at once,** on an arc round you: files, agent, editor over
  console, app over logs. Take hold of one and put it where you want it; it is
  there next time.
- **Several projects at once.** Up to three, live: one in front, the others
  above it, small. A trigger or a push of the stick swaps them.
- **What you make in 3D is in your hand.** The project's GLB, glTF, STL and OBJ
  files are models to hold, turn and scale, and each changes where it is when
  its file does. Tell the agent "make the base wider" and watch it widen.
- **Your hands stay on the controllers.** Talking is A, sending is B.

| Control | Does |
|---|---|
| Trigger | click, drag, select text |
| Grip | hold a panel or a model and move it |
| Both grips | larger, smaller |
| Stick up, down | scroll; nearer or further while holding |
| Stick left, right | the next project beside you |
| Stick press | a panel to reading distance, and back |
| A, held | talk to the agent |
| B | send, or close a menu |
| X, Y | the menu; the keyboard |
| Bare hands | pinch to click; pinch a panel's bar to move it |

## How it is built

Cove is not written twice. It goes on drawing itself into its one canvas, made
large (3584 x 1792), and each window is a panel showing its part of that
picture, so everything Cove can do works in 3D the day it is written.

- `app/src/ui/space.rs`: the layout for the sheet, where each window is, and
  what a controller asked for. The flat layout is put aside on the way in and
  back on the way out; a save in between writes the flat one.
- `app/web/space/space.js`: the session, panels, hands, menu, keyboard, models.
- `app/web/index.html`: `window.coveSpace`, the bridge, and the shims that let
  the session run Cove's frames: a page's own `requestAnimationFrame`,
  `ResizeObserver` and visibility cannot be relied on in an immersive session.
- `app/web/space/vendor/three.js`: Three.js, MIT, the parts used.
- A second project is a second Cove in a hidden frame (`?project=<host>&space=1`).
  Same site, so its canvas may be read. It keeps nothing in the browser's store.
- `app/src/host/picture.rs`: App shows a picture of the running page, taken
  again on every save, because WebXR cannot draw a live web page into a scene.

**Only a headset's browser gets any of this.** Everywhere else
`window.coveSpace` does not exist, `space.js` is never asked for, and
`space::on()` is false.

## Checking a change

`node --test app/web/space/space.test.mjs` for the geometry; `cargo test space`
for the Rust half. The rest is driven in headless Chrome with a Quest user agent
and Meta's emulator, IWER (npm `iwer`, never shipped). Its frame loop must use
the page's first `requestAnimationFrame`, taken before index.html's. Chrome on
this host's card needs `--use-angle=gl-egl --ignore-gpu-blocklist`; software
rendering is about 1 frame a second.

What the emulator cannot say: comfort, text size and frame rate on a real Quest.
