# Broadcast: recording and live streaming built into Cove

Cove records and streams itself: no OBS beside it, no screen-capture
portal, nothing the person sets up (operator, 2026-12-15: "cove really needs
basically to take the best function from obs and built it and genuinely
integrate it into cove"; earlier the same day: record what happens in Cove
when it is full screen, and not when it is not; optional, set by an admin;
Cove asks the person first; "when streaming certain domains can be
automatically filtered").

This is a design, measured against OBS Studio 33.0.3's source and the stack
on the operator's laptop (2026-12-15). **Ideas only, never code:** OBS is
GPL-2.0 and Cove is MIT (`docs/ideas-and-licences.md`). OBS file references
below are for reading behaviour, not for copying.

## Why Cove can do this better than OBS

OBS sees pixels. Cove knows what each pixel is: which project (a domain) is
open, which URL the App panel and the Viewer show, where every pane is this
frame, which surface holds a secret, and what just happened (an agent turn,
a commit, a build, a deploy). So Cove can:

- capture **only its own window**, with no portal or compositor (OBS needs
  xdg-desktop-portal + PipeWire on Wayland, and prompts);
- **encode only when something changed**: egui repaints on change, so an idle
  Cove costs almost nothing to record; OBS renders and encodes 30 fps of a
  still screen (measured: ~90% CPU, ~21 W, x264 on an i7-1360P);
- **filter by domain and hide secrets while the frame is put together**,
  not by guessing from an image afterwards;
- **mark chapters from what happened**, so a three-hour session is
  navigable: "agent: convert to Shiny", "commit 4f2a1c", "deploy
  ggsdfgg.ndexr.io".

## What we take from OBS

| OBS mechanism | Where in OBS 33.0.3 | In Cove |
|---|---|---|
| Fixed-tick capture clock; missed ticks repeat the last frame, counted as *lagged* | `libobs/obs-video.c` 808-866 `video_sleep` | Adopt: a capture clock separate from egui's repaint; changed frames are encoded, unchanged ticks repeat the previous frame (a keyframe at least every 2 s) |
| Readback ring: read frame N-1 while N renders | `obs-video.c` 871-917 | Adopt (native): 2-3 pixel-pack buffers, so a readback never stalls a frame |
| Three counters: render-lagged, encoder-skipped, network-dropped | `video-io.c` 451-540; outputs | Adopt: the broadcast HUD shows all three |
| VAAPI texture encode, probe, fall back dmabuf → upload → software | `plugins/obs-ffmpeg/obs-ffmpeg-vaapi.c` 398-460, 562-574 | Adopt (native): probe once at start; fall back to x264. Unlike OBS, check the VA render node is the GPU that renders |
| x264 CBR/veryfast, keyframe interval in seconds, bitrate changeable live | `plugins/obs-x264/obs-x264.c` 105-116, 400-480, 596 | Adopt: 2 s keyframes (YouTube, Twitch), CRF for recording, CBR for streaming |
| Encoder failure stops every output using it and keeps the error text | `libobs/obs-encoder.c` 1372-1399 | Adopt: one teardown, one human-readable error in the HUD |
| **Encode once, send to many**; a new output joins at a keyframe | `obs-encoder.c` 1326-1357, 1441 | Adopt; the core of recording + streaming at once |
| Interleave by dts; drop audio before the first video keyframe | `libobs/obs-output.c` 2204-2300 | Adopt |
| Reconnect: backoff ×1.5 + jitter, capped, only on "disconnected" | `obs-output.c` 2949-3008 | Adopt |
| Stream delay that grows across a reconnect so nothing is skipped | `libobs/obs-output-delay.c` 96-130 | Adopt as **privacy**: a few seconds' delay lets the panic key cut to a card before frames leave |
| Congestion = how long the send queue holds; drop B, then P, never audio or keyframes; dynamic bitrate | `plugins/obs-outputs/rtmp-stream.c` 588-613, 1564-1906 | Adopt on the one uplink (to the relay) |
| WHIP: SDP offer POSTed, 201 + Location, ICE servers from Link headers, DELETE to stop | `plugins/obs-webrtc/whip-output.cpp` 280-590 | Adopt: the ingest for both desktop and browser |
| Hybrid MP4: fragmented while writing (survives a crash), a normal MP4 on a clean stop | `plugins/obs-outputs/mp4-mux.c` 138, 2895-3050 | Adopt (native). Browser: MediaRecorder WebM |
| Muxer in a child process that finalises on pipe EOF | `plugins/obs-ffmpeg/obs-ffmpeg-mux.c` 282-310 | Adopt: ffmpeg is that child (below) |
| Split files on a keyframe, by size or time | `plugins/obs-outputs/mp4-output.c` 334-456 | Adopt |
| Chapters inserted at the matching frame | `mp4-output.c` 173-191 | Adopt, from Cove's own events |
| Replay buffer: a packet ring cut at keyframes, "save the last N s" | `obs-ffmpeg-mux.c` 917-1045 | Adopt (cheap): "save the last 60 s" |
| Noise suppression (RNNoise), noise gate | `plugins/obs-filters` | Later, native, optional (the operator already runs DeepFilterNet system-wide) |
| Scenes and sources | the whole frontend | Skip. Three layers only: Cove's frame, the webview inset, a card (BRB, private). An optional webcam later |
| PipeWire portal capture, restore tokens | `plugins/linux-pipewire/screencast-portal.c` 345-450 | Not needed: Cove owns its pixels. Revisit only to capture other windows |
| Twitch Enhanced Broadcasting, Restream integration | frontend | Skip: the relay does fan-out |

## The shape

```
 desktop (native)                          browser (wasm)
 egui frame ──screenshot/readback─┐        getDisplayMedia(preferCurrentTab)
 webview snapshot (WebKitGTK) ────┤        ── drawn on an OffscreenCanvas
 masks + cards (filters) ─────────┤        masks painted from Cove's rects
                                  ▼                 ▼
                     host/broadcast: clock,   canvas.captureStream()
                     composite, counters        │
                                  │             ├─ MediaRecorder → WebM download
                     ffmpeg child (stack) ──┐   └─ RTCPeerConnection → WHIP
                     h264_vaapi | libx264   │
                     tee: file (fMP4/MKV)   │
                          + stream ─────────┼──→ stream.ndexr.io (MediaMTX)
                                            │      WHIP/RTMP in, one copy
                                            │      ├─→ YouTube  (RTMPS)
                                            │      ├─→ Twitch   (RTMPS)
                                            │      └─→ LinkedIn (later)
```

**Desktop.** The frame comes from Cove itself. The Linux desktop renders
through glow (OpenGL; llvmpipe from the stack, `main.rs renderer()`), so the
first version asks egui for the frame (`ViewportCommand::Screenshot`,
answered as `Event::Screenshot` with the RGBA image) on each capture tick
where something was painted. A later step reads back through a ring of
pixel-pack buffers in a paint callback, the way OBS avoids stalls. The App
panel's webview is a separate native surface (`desktop/webview.rs`), not in
Cove's framebuffer: its picture comes from WebKitGTK's snapshot call at a
lower rate (2-5 fps) and is drawn into its rectangle, or a card is drawn
there when its domain is filtered.

The composite is piped as raw frames with timestamps to one **ffmpeg child
from the stack** (`FFmpeg/8.0.3`), which encodes once and writes through
`tee`: the recording (fragmented MP4 or MKV, which survives a crash; ffmpeg
finalises on EOF, OBS's muxer-child idea) and, when streaming, the stream.
That keeps every codec and muxer in the stack, under its provenance, and
none in Cove's binary.

**Browser.** A page cannot read a cross-origin iframe's pixels, and
`canvas.captureStream()` sees only egui's canvas. So the web version asks
the browser to share the tab (`getDisplayMedia` with `preferCurrentTab`;
Chrome's Region Capture `CropTarget` crops it to Cove), draws that video on
an `OffscreenCanvas`, paints the masks Cove knows for that frame over it,
and records or streams the canvas. The browser's share prompt is the
operating-system-level consent; it does the encoding with the GPU.

**Relay.** `stream.ndexr.io`: MediaMTX takes one WHIP (or RTMP) stream per
person and pushes it to each destination they connected, so a laptop
uploads one copy, not three (the uplink is the scarce thing). Stream keys
live in the person's vault (`host/secrets.rs`), never in a file Cove
writes in the clear. A new domain: a referral to route.ndexr.io when it is
built.

## Domain filters and secrets

Rules, combined (any match filters):

1. the server's, set by an admin: `/etc/cove/broadcast/filters.json`,
   root's file like `/etc/cove/rtk/projects.json` (`server/rtk.rs`), its own
   folder so cells can bind-mount it;
2. the person's own list (Settings → Broadcast);
3. a domain that marks itself private in `.cove/site/` (`broadcast:
   private`).

Patterns are host names with a leading `*.` wildcard (`*.internal`,
`mail.google.com`, `client-x.ndexr.io`).

What a match does:

- **App panel / Viewer** showing a filtered domain: that rectangle becomes a
  card ("hidden: private domain"); the rest of Cove streams.
- **The open project** is filtered: the whole stream shows a card until the
  person leaves it.
- **Secrets are always hidden**, whatever the rules: the secrets vault, the
  Account tab's keys, `.env*` and `*.pem` files in the editor, a terminal
  line matching a token pattern.

**Fail closed.** The desktop webview reports every navigation, so its URL is
always known. A browser iframe that navigates itself cannot be read, so on
the web the panel is masked unless its current domain is known and
allowed. When the layout changes, masks widen for a few frames so a pane
moving under its mask never shows. The **stream delay** (default 4 s) gives
the panic key (hide everything, and stop) time to act before frames leave.

Filters always apply to streams. For local recordings they are the
person's choice (Settings → Broadcast → "filter recordings too", on by
default).

## Who decides

- **The admin** turns broadcasting on for a server (cove.ndexr.io, a
  company's own server): `/etc/cove/broadcast/policy.json` `{"record":
  true, "stream": false}`; no file, off. Set through
  `Query::BroadcastPolicy { set: Option<..> }`, checked as `ProjectRtk` is
  in `server/multiuser.rs` (`is_admin || ndexr_admin_cached`), audited.
- **The person** is asked once, in Cove, when the policy first allows it:
  what is captured (Cove's own window, never the rest of the screen), when
  (full screen, or "Record" pressed), where it goes (a folder on this
  computer; a stream only when they press Go live). Their answer is kept on
  their computer and can be changed in Settings. No answer, no capture.
- **While capturing**, the header shows a red dot and the time; streaming
  shows the delay and the three counters. Nothing records silently.

Trigger: on the desktop, entering full screen starts recording and leaving
stops it (the operator's first ask), when both the policy and the person
allow it. Record and Go live are also explicit controls in the header
(`ui/kit/bar.rs`, `ctl::RECORD`, `ctl::LIVE`).

## Where the code goes (app/ARCHITECTURE.md)

| Path | What |
|---|---|
| `api.rs` | `Query::BroadcastPolicy`, `Query::BroadcastFilters`; `BroadcastPolicy`, `FilterRule` |
| `server/broadcast.rs` | the admin's policy and filter files (like `server/rtk.rs`) |
| `host/broadcast.rs` + `host/broadcast/` | native: `clock` (ticks, counters), `encode` (the ffmpeg child, VAAPI probe, fallback), `whip` (signalling), `chapters`, `consent` (the person's answer) |
| `project/broadcast.rs` | the filter matcher (both sides: the browser masks too) |
| `ui/broadcast.rs` | the consent dialog, the header dot, Settings → Broadcast, the HUD, the masks and cards |
| `web/index.html` | `window.coveBroadcast`: getDisplayMedia, the masking canvas, MediaRecorder, WHIP |
| `desktop/webview.rs` | the webview's snapshot for the composite |

## Stack dependencies

- **#1186** (filed 2026-12-15, cove.ndexr.io → ndexr.ndexr.io): FFmpeg 8.0.3
  has no TLS, so no `https`, `rtmps` or `whip`. Until then the desktop
  streams plain RTMP to the relay over its own network path, or WHIP waits.
- **#1187**: no Intel VA-API driver (iHD) in the stack, so `h264_vaapi`
  fails and encoding is x264 on the CPU (~5-8 W more on an Iris Xe laptop).
- Measured: the stack's OBS-Studio 33.0.3 `-wayland` is there and its
  websocket control works; Cove does not use it. A cold CVMFS start of a
  large program takes 1-2 minutes, so the ffmpeg child is started (and its
  files warmed) when the policy allows broadcasting, not at the moment of
  full screen.

- **2026-12-24, the app window**: the stack's Electron module carries
  `app-window`, which opens one web address in a window of its own with the
  switches Chrome's app mode takes. `desktop/play.rs` uses it when the stack
  has it and its drivers reach the card (NVIDIA linked by `ndexr stack inject
  nvidia`, Intel and AMD through the stack's Mesa), else the person's own
  browser. Its class is still `cove-app`, so `x11grab` finds it the same way:
  recorded at 1600x900 on a private display. Marcescence's module streams
  from inside the game instead (`marcescence.com/desktop/DESKTOP.md`).

## Phases

1. **Desktop recording**: the admin policy, the person's consent, full-screen
   trigger, own-frame capture on change, the ffmpeg child (x264, VAAPI when
   #1187 lands), fragmented MP4, the red dot. Secrets masked.
2. **Filters**: the matcher, the three rule sources, webview snapshot with
   cards, fail-closed masking.
3. **Chapters and replay buffer** from Cove's events.
4. **Browser recording**: tab capture, the masking canvas, MediaRecorder.
5. **Streaming**: WHIP from both, the relay at stream.ndexr.io, destinations
   in the vault, delay, panic key, reconnect, congestion meter.
6. **Audio**: microphone with noise gate and optional suppression.

Each phase ships with a line in `app/WHATSNEW.md`.

**Built 2026-12-17, a slice of phase 1** (`app/src/host/broadcast.rs`, the
Record control in `app/src/ui/app.rs` `record_control`). It records Cove's own
X11 window with the stack's FFmpeg 8.0.3 (`x11grab -window_id`, libx264,
fragmented MP4) into `~/Videos/Cove`, and Stop sends `q`. Pressing Record is
the consent, and the bar reads "■ Recording 0:42". It was measured on a
private Xtigervnc display at load ~110: 1280x820, about 10 fps, two
recordings that played back.
**Sound, 2026-12-18** (operator: "make sure we are managing sound and getting
sound"). The Record control opens a menu: Start recording, then Microphone
and Computer sound, each a switch saved in `Saved.record_sound`. The script in
`host/broadcast.rs` finds the default microphone and the default output's
monitor with `pactl`. It leaves out what is missing, and a "microphone" that is
itself a monitor counts as missing. It mixes two sources with `amix`
(normalize=0) into AAC 160k, and its first line says what it records, which
the bar shows. It needs FFmpeg's `pulse` input. The stack's FFmpeg 8.0.3 had
none until the recipe gained `--enable-libpulse --enable-alsa` the same day,
so until that rebuild reaches CernVM-FS, recordings are picture only and say
so. It was measured on this box with a null sink, leaving the default output
alone, and a 440 Hz tone:
- the computer source recorded at -21 dB peak, the tone's own level;
- the two-source mix produced H.264 plus AAC 48 kHz;
- the unchanged stack FFmpeg recorded picture only, with the reason.
"Computer sound" is everything the default output plays, not Cove's alone:
PulseAudio has no per-window capture to ask for.

Not built yet:
- the admin policy file;
- masking secrets, which means anything shown on screen is recorded;
- the capture that only writes frames when the window changes;
- VAAPI, which waits on #1187;
- macOS and Windows; the control is hidden wherever there is no X11 window.

The fragments are written only when the recording stops. The test file
stayed at 28 B for minutes while the recording ran and grew when Stop was
pressed, so the crash safety that fragmented MP4 is meant to give was not
seen in the test.

**Built 2026-12-22, live streaming** (operator: "focus on building into cove
streaming and recording for youtube/twitch"). This replaces the 12-17 script
and the relay for YouTube and Twitch; where it differs from the design above,
this is what runs. Linux desktop only.

| File | What |
|---|---|
| `host/broadcast.rs` | `Cast`: one encoder, its sinks, hide, mute, refit, stop |
| `host/broadcast/encode.rs` | the FFmpeg that grabs Cove's X11 window and the sound: NVENC where a test encode works, else x264 |
| `host/broadcast/fan.rs` | the MPEG-TS cut into pictures (`Splitter`), held 4 s (`Held`), sent to each `Sink` |
| `host/broadcast/keys.rs` | stream keys (AWS Secrets Manager if signed in, else a 0600 file) and the RTMPS addresses |
| `ui/golive.rs` | the Go live window and bar control; `Tend` covers and re-grabs |

- **One encode, many places.** Each place is an FFmpeg that only copies, so one
  that fails or reconnects never touches the others. A stream that was live is
  retried with backoff for as long as it runs; one never accepted fails after 4.
- **#1186 landed**: the stack's FFmpeg speaks RTMPS, so Cove sends straight to
  YouTube and Twitch, one copy of the upload each. A relay would save upload
  with several places at once.
- **The key is in no process's arguments**: FFmpeg reads it from a 0600 file
  (`-fpre`) that is deleted once read.
- **Hide** is a command to the running encoder (`drawbox`, `volume`), and
  drops what is held. Only whole pictures leave: a cut in the middle of one
  gave a decode error at 1080p.
- **Sound is tied to the picture's clock** with `-isync 0`. Without it, sound
  ran 0.3 to 1.3 s ahead, because each input started at its own zero.
- **A resize** ends the grab and starts another at the same picture size and
  the next moment of the stream, so viewers see no break.

Measured on a private display with local RTMP servers: file and stream decode
with no error after three hides; Credentials and `.env` covered for as long as
they showed; the stream back by itself after its server was killed. The test is
`a_cast_end_to_end` (ignored; how to run it is in its comment). Not measured:
YouTube's and Twitch's own servers, which need a person's stream key.

Still not built: the admin policy file, domain filters, a secret printed in a
console (Hide screen is the answer), a webcam, chat, VAAPI (#1187), macOS,
Windows and the browser.

## Open questions

- Default delay (4 s proposed) and whether recordings carry it.
- Whether the relay keeps a copy (an archive at media.ndexr.io) or only
  forwards.
- macOS (the feed's 0.1.8 build) captures the same way; not tested.
