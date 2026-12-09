# Native document pane validation

The optional pane probe reuses the measured triangle and calibrated checkerboard
fixture from `../photo-textures/smoke.py`:

```sh
python3 ../photo-textures/smoke.py /absolute/path/open-pointcloud-studio \
  --output /absolute/path/proof --panes-probe --windows-probe
```

Run it in an isolated compositor (see `../../packaging/managed-wayland-smoke.sh`) and
with the Python dependencies of the photographic texture probe. It verifies
independent rendered cameras by comparing the two pane interiors, opens a real
native satellite, selects the correct window for screenshots, and docks it
without changing its photo camera. `window.log`, PNGs and `result.json` retain
the evidence. The normal native tests also cover inactive decode completion,
stale decode tickets, section sharing, failed mutation atomicity and handling a
native satellite close request.

To exercise tab dragging with actual pointer events, add
`--pointer-probe /absolute/path/virtual-pointer`. This additionally requires
`wlrctl` on PATH and a single maximized labwc output at scale 1. The probe reads
its output dimensions and accounts for the compositor's server decorations.
It first merges the photo into the model pane, then drags the inactive photo tab
to the right edge and verifies that the photo, rather than the selected model,
was moved.

`virtual-pointer.c` is a small test client. Generate `pointer.h` and
`pointer-protocol.c` using `wayland-scanner` and the
[`wlr-virtual-pointer-unstable-v1.xml` protocol](https://git.sr.ht/~brocellous/wlrctl/tree/master/item/protocol/wlr-virtual-pointer-unstable-v1.xml),
then compile it against `libwayland-client`. The client requires an explicit
`WAYLAND_DISPLAY` and `XDG_RUNTIME_DIR`; point those only at the disposable test
compositor, never at a user's desktop. It sends no input outside that compositor.

Pane layouts now save automatically through a bounded atomic writer and on a
graceful application exit. Sources reopen by reference; per-document cameras,
photo index/pinning/zoom/blend, source transforms/visibility, drawing layer
switches and the shared section are kept. Original scan bytes and unsaved point
edits are not stored in this file. Invalid or unsupported layout files are kept
and never overwritten by a fallback session.

Run `restart.py BINARY --output DIRECTORY` in a graphical desktop session to
verify two independent processes using one temporary profile. It checks source reopening,
layout and camera restoration, photo blend, and zero changed interior pixels.
Add `--station-source /absolute/path/section.e57` to repeat with a real calibrated
station panorama. Use `--photo-source /absolute/path/scan.e57 --recover-photo-window`
to check the model camera after reopening a scan with an embedded spherical panorama.
The script requires Pillow and NumPy. On Windows it requests
a graceful close of the original main window with `WM_CLOSE`. On Linux and
macOS it uses the managed SIGTERM handler.

On a clean exit, Linux/X11 saves the detached window relative to its RandR
monitor. Windows saves the normal window bounds, maximized state and monitor
device interface. On startup, an available monitor gets its window back. If
the monitor is missing or the layout has no screen information, the panes
reopen in the main window.

Run the two-pane probe with `--recover-photo-window --linked` to exercise a
missing screen. On an interactive Windows desktop, run the following command
from `native/` to check the saved position against a new native window.

```sh
cargo test --locked -p open-pointcloud-studio-native saved_screen_reopens_a_new_window_on_the_same_display -- --ignored
```

Testing on two physical screens and monitor placement on Wayland and macOS
remain open in #16.

To check a covered photo window on Linux, start Studio under labwc with
two virtual outputs and Mesa lavapipe selected via `VK_DRIVER_FILES`.
Maximise the model window on the first output and move the detached photo
to the second. Disable the second output with `wlr-randr`. Check that the
photo is visible on the first output with its camera and blend intact.
Close the photo to dock it, detach it again, then bring the maximised model
in front of it and close the model. Both windows and the process should
exit without bringing the photo back to the front.

The recorded 2026-11-06 run passed 785 native tests (9 explicitly ignored),
workspace/all-target Clippy with warnings denied and a full workspace build.
The real station check used the 471-point BLK2GO section fixture, SHA-256
`21b15d28bd44d66a337da20adea0e86f8858cb09dbe90acc4fc9aab00027c8a5`,
from the public [Scanner2GO BLK2GO example](https://support.scanner2go.de/hc/de/articles/18239199476369-Download-Beispiele-BLK2GO-f%C3%BCr-Import-CAD).
Its photos decoded in an inactive visible pane, both cameras restored and the
source hash stayed unchanged. Only the JSON report is checked in for that scan;
`panes.png` contains the synthetic checkerboard fixture.

The persistence follow-up passed 791 native tests (9 explicitly ignored), a
workspace build and all-target Clippy. Separate fresh-process runs restored a
synthetic route panorama and the real BLK2GO station. Both runs reported zero
changed model/photo interior pixels, retained the source SHA-256 and reopened
the saved pane tree. The route case also retained its 37% photo blend.

The four-pane follow-up can be reproduced with `restart.py BINARY --output
DIRECTORY --drawings`. It creates a model/route-photo/plan/elevation grid,
hides the plan frame while retaining the elevation frame, adds a text annotation
to each drawing while the model is active, and restarts the process. The recorded
run restored both drawing cameras and distinct layer switches, annotations,
photo camera/blend and the full pane tree. Every compared pane interior had zero
changed pixels; adding the annotations changed 1,673 plan pixels and 657 elevation
pixels. `four-panes.png` contains only the synthetic fixture.

The CAD follow-up also keeps first-fit drawing cameras when input returns to the
root tool and refuses to capture a previous document's camera during an
asynchronous drawing open. Without that identity check, reopening a drawing after
a photo could overwrite the photo's restored walk camera.

The initial shared document strip now starts the same document drag on a press,
without a prior split-button or API action. The pointer probe checks this first,
then merges the photo into the model pane and drags that inactive photo back to
an edge. A widget hover update settles the tooltip/scrollable layout before the
press; a single-document strip disables the split button.

Sheets use a separate paper renderer/camera rather than the last drawing canvas.
Run `restart.py BINARY --output DIRECTORY --sheets` to include two different
paper sizes with placed drawings and paper annotations. The lower comparison
regions named `plan` and `elevation` contain A4 portrait and A3 landscape sheets
in this run. Both paper cameras, the placed drawings and annotations survive a
fresh-process restart with zero changed interior pixels; the model and photo
remain unchanged too. `sheet-panes.png` uses only the synthetic fixture.

The sheet follow-up passed 795 native tests (9 explicitly ignored), all-target
workspace Clippy with warnings denied and a full workspace build. Focused tests
also verify that restoring a paper camera preserves shared sheet definitions,
revision counters and pending drawing jobs. Paper images remain shared, and
inactive panes do not display the active tool's selection highlight.

The cross-window pointer follow-up passes on one headless output and on two
1280 × 720 outputs in a horizontal 2560 × 720 layout. Add
`--cross-window-probe --pointer-layout-width 2560` to the photo-texture probe
with `--pointer-probe`, `--panes-probe` and `--windows-probe`. Start labwc with
`WLR_HEADLESS_OUTPUTS=2` and put the isolated pointer on the first output before
launching the app. The probe moves the native satellite onto the second output
and drags its photo tab back to the model pane on the first output. It checks
single ownership, collapse of the empty satellite, and the unchanged photo
camera. `--desktop-capture /absolute/path/grim` optionally records the test
compositor; the two checked-in desktop images contain only the synthetic fixture.

The pointer helper's `drop x y width height` emits release and the stationary
position in one protocol frame, keeping the compositor's focus transition
observable before destroying the test device. Production handles the target's
motion both before and after the source's release message: it uses the most
recent window and freezes the first deferred target position. Drag tickets
prevent late completions from ending a newer drag. This follows
[Wayland's pointer-grab model](https://wayland.freedesktop.org/docs/html/ch04.html),
which delivers the release to the original surface. Pointer tracking is pruned
when a window closes, including late events from already closed windows.

The cross-window follow-up passed 799 native tests (9 explicitly ignored), a
full workspace build and workspace/all-target Clippy with warnings denied.
The one-output and two-output GUI probes both passed without diagnostic code;
both also passed the real BLK2GO inactive-station check afterward.

API revision 17 adds `set_pane_linked`. The ↔ controls and the API link individual
panes. Linked scene panes retain their own camera and show the measured camera
positions/directions of visible linked photo panes. Selecting a route photo or
station marker updates an existing photo in a different linked pane while
retaining the active scene. Same-pane selection still opens the photo normally.
Splitting inherits the target pane's link membership; tearing off retains the
source pane's membership.

Run `restart.py BINARY --output DIRECTORY --linked` to verify following and
restoration. Adding `--pointer-probe /absolute/path/virtual-pointer` clicks both
native link controls, with `wlrctl` available in the isolated compositor. The
synthetic run changed 445 model pixels when enabling the camera indicator and
98,111 photo pixels when selecting the other panorama, while preserving the
scene camera and active document. Both pane interiors were identical after a
fresh-process restart. The real BLK2GO run also restored links/cameras and kept
its source hash; its camera is outside this small section's comparison region,
so that run verifies ownership rather than visible indicator pixels. Only the
synthetic view appears in `linked-panes.png`.

The linked-pane follow-up passed 803 native tests (9 explicitly ignored), all
41 MCP tests, the translation checks, the workspace build and workspace/all-target
Clippy with warnings denied. Invalid link requests do not activate a layout;
linking a single pane does not hide a photo selected within it.
