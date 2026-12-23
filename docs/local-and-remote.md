# Local and remote: where a project lives, runs and is seen

Operator, 2026-12-23: "Think deeply about the management of a) desktop cove
which connects to remote and b) local cove which builds games using local
hardware which dont necessarily have to be run through a browser c) ability to
keep storage of the project as if it is local or remote and toggle the medium
in which its viewed from d) xenogenesis and recording the build of it".

## The idea

Cove asks one question at launch, "this computer or my cell?", and the answer
decides everything until it is restarted (`account::choose`, one `Backend` per
window). It is really three questions, and each has its own best answer per
project:

| Question | Choices | What decides |
|---|---|---|
| **Files**: where is the real copy? | this computer, ndexr | where the person works most; how large it is |
| **Runs on**: whose processor and graphics card? | this computer, the cell or server | a game wants this computer's card; a public site wants the server |
| **Seen in**: which window? | the App panel, its own window, its own program | 3D wants the card; a dashboard is fine in the panel |

Xenogenesis today: files on ndexr, runs on ndexr, seen in the App panel. For
building it, the best answer is files here, runs here, own window, with ndexr
holding every version and serving the public site. One switch cannot say that.

## Measured first (2026-12-23)

Xenogenesis at 1600x900 on the RTX 3080 Ti host, from a scratch copy with its
own save:

| Drawn by | Frames a second |
|---|---|
| the graphics card, in the system's Chrome | 109 |
| Mesa's software renderer (what the App panel has here) | none finished in 15 s |

- The desktop App panel is the stack's WebKitGTK on the stack's Mesa 24.1.3,
  which is published with software drivers only.
- **Intel and AMD:** the stack's recipe gained the GPU drivers in ndexr 0.0.228
  (#1197, today). When it is published, `desktop/gl.rs` uses them with no change.
- **NVIDIA:** its own driver cannot load on the Prefix's loader. The App panel
  stays in software there, so 3D needs a window outside the stack.

## a) Desktop Cove connected to remote

**What it is now.** One backend for the window's whole life. Changing it
relaunches Cove. A cell that cannot be reached leaves the window on this
computer, on different files, with a note.

**What it should be.** Each project tab carries its own place. `Place` is a
small value beside the tab: `files`, `runs`, `seen`. `Ide` asks
`backend_for(tab)` in place of `self.backend`.

- The top bar says it in words on the project itself, "ndexr" or "this
  computer". Never by colour.
- Two tabs can be in two places at once: the game here, the site on ndexr.
- **Never swap places silently.** When the cell drops, its tabs say
  "Reconnecting" and keep what was typed. They do not show this computer's copy.
- Work that is not a project (Messages, Builds, the account) already goes to
  the platform (`Query::platform_only`) and stays as it is.

**The cost.** `Backend` is cloned into every surface, and the consoles and the
agent assume one machine per window. The change is mostly in `ui/ide.rs` and
`ui/app.rs`, the two largest files, so it is a project of its own.

## b) Games on this computer

A game does not have to be a web page. Three kinds, one contract:

| Kind | Example | Up means | Seen in |
|---|---|---|---|
| Web game | Xenogenesis (Rust server, three.js page) | `APP_HEALTH` answers | App panel, or **its own window** (built today) |
| Native program | a Rust + wgpu or SDL game | the process is running | its own window |
| Both | one Rust core, built twice | either | either |

- **Contract:** `APP_KIND=window` in `.cove/app.env`, beside `port` and
  `module`. No port and no health address: up.sh starts it, the pid is the
  state, and closing the window is Stop. Cove finds the window by pid, the way
  `xwin::by_class` finds one now.
- **Drivers:** a native game built on the stack links the stack's loader and
  meets the same NVIDIA wall. It must be linked against the system's loader
  and Vulkan or GL, as Cove's own plain binary is. That is a stack toolchain
  question, and the first thing to prove before a starter is offered.
- **Rust crates:** wgpu and winit are already built for Cove itself. They need
  to join the stack's Rust set before a game project can use them offline.

**For Xenogenesis: stay on three.js for now.** At 109 frames a second the card
is not the limit, the window was. Its land and physics are already Rust
compiled for both sides (`src/lib.rs`), so a native client later replaces the
1,300 lines that draw and keeps the game. It is worth doing when a wanted
effect cannot be had in WebGL 2, not before.

## c) Files here or there, as if there were one copy

**One home, one working copy, versions between them.** Not live sync.

- **Why not sync the folder:** build output (`target/` is gigabytes), SQLite
  saves open in a running app (`world.db`), and two agents editing both ends.
  Each one corrupts or loses work under a file sync, quietly.
- **Why versions:** every project already has them. The autosave keeps each on
  ndexr's private S3 archive every 30 minutes.

| State | Says | Does |
|---|---|---|
| Home on ndexr | "ndexr" | as today |
| Working here | "this computer" | the project is checked out here. ndexr's copy says "Being worked on at <computer>", and its agent does not edit it |
| Hand back | one button | saves a version, sends it, ndexr lays it down and restarts the site |

- **One writer at a time** is what makes it feel like one copy. A handover is
  two clicks, and no conflict window ever appears.
- **If both did change** (offline, or someone forced it): both versions are
  kept, and the diff view that exists picks. Nothing is overwritten.
- **What moves:** the repository, always. `supporting_docs/` only when asked,
  with its size shown (Xenogenesis: 24 MB of assets and its live save). Never
  `target/`, `dist/` or `.cove/run/`.
- **The save game does not travel by itself.** The public valley's `world.db`
  belongs to the running site. A working copy starts its own.

**What is missing.** `DomainRestore` already clones a project to the machine
Cove runs on, but with this host's git and AWS keys. On a person's laptop it
has neither and fails. It needs two routes on Cove's own server, using the
sign-in the desktop already has:

1. `GET /project/<host>.bundle`: a `git bundle` of the project, owner only.
2. `POST /project/<host>.bundle`: the versions made elsewhere. Accepted only
   when they follow what is there, else kept as a branch.

A bundle is one file, git checks it itself, and no key reaches the laptop.

## d) Recording the building of Xenogenesis

Three recordings, different purposes:

1. **Play and talk over it.** Built today: Own window, then Record › Record the
   app's window. Only the game is in the picture, at up to 60 a second.
2. **The same view, version after version.** The best one for seeing the
   graphics improve, and almost free: the game has `xeno.still([x, y, z, yaw,
   pitch, clock, weather, lamp])`, which holds the camera, the hour and the
   weather. After each build, take the same six views into
   `supporting_docs/timeline/<time>-<commit>/`. A page can then drag between
   any two versions, and FFmpeg makes the film. Referred to Xenogenesis.
3. **The making of it.** Cove knows when an agent turn began, what it changed
   and when the build passed (docs/broadcast.md, chapters). Recording in short
   pieces around those moments, not all day, gives a film with chapters and no
   editing. After 1 and 2.

Films go in `supporting_docs/`, never git.

## Order

| Step | What a person gets | Size |
|---|---|---|
| 1. Own window, and recording it | a 3D app at the card's full speed, and a clean video of it | **built 2026-12-23**, Linux desktop |
| 2. The timeline | how the game looked at every version | small, in Xenogenesis |
| 3. Bundles | "Work on it here" and "Hand back" on any computer | medium: two routes, one state, one bar control |
| 4. A place per project | two tabs in two places, no relaunch | large: `ide.rs`, `app.rs` |
| 5. `APP_KIND=window` | native games started, stopped and recorded like sites | medium, after the driver question is proved |

3 comes before 4 because it is useful with the one-place window that exists,
and 4 without 3 has nothing to switch between.

## Built: Own window (`desktop/play.rs`)

- App bar › **Own window**. It opens the project's app in the person's own
  Chrome, Chromium, Edge or Brave with no tabs or address bar, under a profile
  in `~/.local/share/cove/app-window`. A site behind a sign-in asks once there.
- The browser gets none of Cove's environment except the names in `KEEP`: the
  stack's libraries and drivers would load in place of its own.
- It still draws when Cove covers it. Chrome stops by default, which recorded a
  still picture. On GNOME a page drew 36 frames a second covered, 35 not.
- Record finds it by its window class. Closing it ends the recording and keeps
  the file. Credentials and `.env` cover a recording of Cove, never of the app:
  nothing of Cove's is in that picture.
- **The card's encoder can pass Cove's test and still fail** at full size, when
  its memory is full. The recorder then moves to the processor. Before, there
  was no file at all.
- **The processor's encoder** is held to 30 a second and uses threads that
  share one picture: 0.51 to 0.79 of real time at load 70, against 0.22.
- Not measured: the operator's laptop, and smoothness on an idle machine. This
  host was at load 60 to 100 throughout, and a covered page came out at 14
  different pictures a second there.
- Not built: macOS (its panel already uses the card) and Windows (no panel, so
  Open is already the browser).
