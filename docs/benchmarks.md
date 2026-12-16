# trek vs PCManFM

Measured on 2026-12-09 with [`scripts/agent/latency.sh`](../scripts/agent/latency.sh).
Raw rows are in [`benchmark-results/2026-12-09`](benchmark-results/2026-12-09):
`rows.tsv` and `memory.tsv` hold the three-way run, and `paired/` holds four
trek-only runs that alternate between GTK's Vulkan and GL renderers.

|            | Version                                                                      |
| ---------- | ---------------------------------------------------------------------------- |
| trek 1.2.3 | `4808d5b`, release build, GTK 4.22.5, GTK's default renderer (Vulkan)        |
| trek, GL   | PR #1 (`01b39a7`): the same code, drawing with GTK's GL renderer             |
| PCManFM    | 1.4.0 (Fedora package `1.4.0^20251022git09087446`), libfm 1.4.1, GTK 3.24.52 |

The machine was an i9-13900KF with an RTX 4090 (driver 615.78.08), running
Fedora 44 (kernel 7.2.15). Every run was pinned to the P-cores
(`taskset -c 0-15`). Each application ran in a headless cage 0.3.1 session at
3840×2160 at scale 1.5, like a 4K monitor at 150%, with its stock settings and a
private configuration folder.

PCManFM was measured twice. **PCManFM** is its stock icon view.
**PCManFM (list)** is its detailed list view, which is the closer relative of
trek's lines.

## How it measures

Each application runs with `WAYLAND_DEBUG=1`, and
[`latency.awk`](../scripts/agent/latency.awk) reads its own protocol log. Every
key press or wheel step opens an event. Its frames are the commits of the main
window that carry a new buffer, until the next event. The tables give:

- **first:** time from the event to the first frame, as median (p95).
- **last:** time from the event to the last frame before the next event.

Start-up is timed from just before `exec`. Keys come from a virtual keyboard,
spaced 150 ms apart for single steps and 40 ms apart for a held key.

Folders: **small** is `~/.cache/trek-fixture/names` (8 entries), **mid** is
`/usr/bin` (2,744 entries), **big** is `~/.cache/trek-fixture/big`
(50,000 empty `.txt` files). Folders are only read.

## Summary

- **Inside a folder trek is mostly faster.** A step or a held key frames in
  4–9 ms. PCManFM's icon view takes 21–46 ms. Its list view takes 6–8 ms for
  a step and 20–30 ms for a held key. In the 50,000-file folder a held `j`
  frames in 6.4 ms against 46 ms (icon view) and 20 ms (list view). The
  wheel takes 7 ms against 47 and 30. Invert selection takes 39 ms.
  PCManFM's list view takes 109 ms, and its icon view froze for about 9 s on
  each press.
- **trek finishes a folder sooner.** Started in the 50,000-file folder, trek
  has drawn it in 0.48 s. PCManFM needs 2.2 s, or 4.1 s in list view.
- **Start-up: trek with GL draws first.** Its first frame comes at 127–135 ms,
  against PCManFM's 149–174 ms (icon) and 156–212 ms (list). Under GTK's
  default Vulkan renderer trek took 190 ms, and PCManFM was ahead. See
  [Renderer](#renderer).
- **Entering a folder:** small folders tie at about 15 ms. For `/usr/bin` and
  the 50,000 files, PCManFM shows its first frame sooner (16–21 ms against
  trek's 33–43 ms). trek's first frame is the finished folder. PCManFM goes
  on drawing until 0.7 s for `/usr/bin` and 2 s for the 50,000 files.
- **Memory:** trek uses more, at 64–117 MB PSS (GL) against PCManFM's
  45–89 MB.
- **Idle CPU:** trek with GL and PCManFM both measure 0.00–0.03%. Under
  Vulkan, trek used 0.1–0.3%.

## Start-up

From `exec` to the first frame, and to the last frame once the folder is
drawn. 5 launches each, 10 for trek with GL.

| Folder |          trek, GL |    trek 1.2.3 |       PCManFM | PCManFM (list) | last: GL / 1.2.3 / PCManFM / list |
| ------ | ----------------: | ------------: | ------------: | -------------: | --------------------------------: |
| small  | **134.6** (165.6) | 189.5 (210.0) | 173.7 (220.8) |  212.1 (236.2) |             226 / 285 / 415 / 435 |
| mid    | **133.7** (144.5) | 192.3 (193.6) | 148.8 (167.5) |  158.5 (185.1) |             400 / 449 / 762 / 953 |
| big    | **127.4** (152.6) | 194.6 (201.4) | 172.1 (189.8) |  155.9 (189.9) |           476 / 541 / 2203 / 4098 |

All times are in ms.

## Inside a folder

Time to the first frame after the key, in ms. Keys are `j`, `Ctrl+F`, `G`/Home,
`Ctrl+A` and `Ctrl+R` in trek, and Down, Page Down, End/Home, `Ctrl+A` and
`Ctrl+I` in PCManFM.

| Scenario              |       trek, GL |      trek 1.2.3 |        PCManFM | PCManFM (list) |
| --------------------- | -------------: | --------------: | -------------: | -------------: |
| mid: one down         |  **3.8** (6.3) |       3.8 (5.1) |    32.0 (40.2) |      6.2 (7.0) |
| mid: page down        |    20.5 (30.3) |     18.4 (27.4) | **4.7** (37.3) |    30.5 (31.7) |
| mid: to the bottom    |    15.4 (25.9) | **15.0** (16.4) |    36.3 (47.1) |    23.9 (32.0) |
| mid: to the top       |    19.1 (21.8) |     18.2 (18.4) |    33.0 (50.7) | **3.2** (23.4) |
| mid: held down        |     8.6 (19.6) |  **7.1** (19.8) |    21.5 (39.3) |    30.3 (34.5) |
| big: one down         |  **3.7** (4.1) |       3.8 (4.2) |    39.7 (51.6) |     8.2 (10.8) |
| big: page down        |    21.4 (27.2) | **16.3** (24.2) |    46.8 (50.1) |    29.9 (30.5) |
| big: to the bottom    |    14.4 (24.1) |     22.8 (25.0) |    42.8 (48.1) | **6.1** (24.0) |
| big: to the top       |    14.4 (23.5) |     20.0 (22.9) |    45.8 (47.8) | **6.1** (32.9) |
| big: held down        | **6.4** (20.0) |      6.9 (19.4) |    46.0 (50.5) |    19.8 (33.7) |
| big: wheel step       |     7.1 (15.4) |  **4.1** (14.6) |    46.6 (52.1) |    30.3 (38.1) |
| big: select all       |           51.6 |        **35.0** |           54.3 |           74.8 |
| big: invert selection |    38.5 (49.6) | **38.4** (46.2) | 9,274 / 28,205 |  108.8 (117.2) |

PCManFM's icon view froze for 9.3 s on the first invert. The three presses
queued behind it came out after another 28.2 s. Its list view handles the same
50,000 items in about 0.1 s.

Some PCManFM medians beat trek's. Page down in `/usr/bin` is 4.7 ms in icon
view and done in that one frame, though its p95 is 37 ms. The jumps to either
end take 3–6 ms in list view. There, PCManFM goes on drawing until 215–260 ms
("last"), against trek's 19–24 ms in the 50,000-file folder.

trek's "last" for single steps is about 76 ms. That is the preview column,
which waits for the cursor to rest 70 ms before it shows the file under it.
(Since 2026-12-16 only a held key waits. After a single step the preview
follows the cursor's frame, so "last" is shorter than in these tables.)

## Moving between folders

`l`/`h` in trek, Enter/BackSpace in PCManFM. Each one enters the first folder
and comes back, 4–10 times.

| Scenario    |        trek, GL |     trek 1.2.3 |         PCManFM | PCManFM (list) | last: GL / 1.2.3 / PCManFM / list |
| ----------- | --------------: | -------------: | --------------: | -------------: | --------------------------------: |
| enter small |     14.9 (20.9) |    30.5 (34.8) | **14.3** (22.2) |    29.4 (33.4) |                87 / 90 / 54 / 201 |
| leave small |     10.8 (14.9) | **9.8** (12.4) |     22.7 (23.6) |    22.0 (30.6) |                24 / 32 / 61 / 204 |
| enter mid   |     42.9 (47.2) |    56.5 (59.9) | **16.1** (22.7) |    22.7 (37.4) |             113 / 120 / 671 / 760 |
| leave mid   |     28.8 (30.7) |    23.1 (33.8) | **22.4** (27.6) |    25.6 (32.4) |                60 / 70 / 62 / 210 |
| enter big   |     33.0 (43.3) |    49.4 (49.8) | **21.2** (22.2) |    23.4 (25.8) |            112 / 122 / 2052 / 539 |
| leave big   |     24.9 (36.2) |    37.0 (39.4) | **23.1** (23.7) |    27.8 (28.4) |            2907 / 2909 / 62 / 213 |
| new tab     | **13.1** (17.7) |    19.5 (39.0) |     28.6 (37.7) |    33.6 (41.8) |               18 / 39 / 331 / 323 |

trek shows the folder before you enter it, in the preview column, and hands
that listing to the files column. So its first frame after `l` is already the
whole folder, and the 33–43 ms is the three columns moving one place.
PCManFM's first frame comes sooner, and it goes on drawing for 0.7–2 s.

trek's 2.9 s "last" on leaving the big folder is not work. The folder is drawn
by 70 ms. Two seconds later GTK fades out the parent column's overlay
scrollbar, which it showed when the column scrolled to the folder you came
from. The fade takes 0.8 s at 60 fps. All three applications also keep
drawing for about 2 s after select-all. That wasn't looked into.

## Memory and idle CPU

Each folder was opened three times. After the application went quiet, the
harness read its PSS and RSS. It then counted the process's CPU time over
30 s with nothing happening, from `/proc/PID/stat`, which includes threads
that have exited. One clock tick in 30 s is 0.033%. Values are medians, and
MB means MiB.

| Folder                 |           trek, GL |         trek 1.2.3 |            PCManFM |     PCManFM (list) |
| ---------------------- | -----------------: | -----------------: | -----------------: | -----------------: |
| PSS, small             |            63.5 MB |            70.3 MB |        **46.1 MB** |            46.3 MB |
| PSS, mid               |            70.2 MB |            76.4 MB |            45.6 MB |        **45.4 MB** |
| PSS, big               |           116.7 MB |           123.6 MB |            89.1 MB |        **84.8 MB** |
| RSS, small / mid / big | 150 / 156 / 203 MB | 159 / 165 / 212 MB | 101 / 100 / 144 MB | 102 / 100 / 139 MB |
| Idle CPU               |         **0.000%** |       0.200–0.267% |         **0.000%** |             0.033% |

## Renderer

GTK 4 draws with Vulkan by default. GTK 3, and so PCManFM, draws with Cairo on
the CPU and has no GPU device to set up. trek's built-in baseline
(`TREK_BASELINE=1`) opens an empty GTK 4 window and times its first frame,
which gives the floor for each renderer. Six launches each, medians in ms:

| Renderer               | empty GTK 4 window | trek in `$HOME` |
| ---------------------- | -----------------: | --------------: |
| Vulkan (GTK's default) |                149 |             169 |
| GL                     |                 95 |             122 |
| Cairo                  |                 45 |              72 |

Both GPU renderers ran on the 4090. The ~55 ms gap between Vulkan and GL is
the NVIDIA driver setting up a Vulkan device. trek itself adds 20–30 ms on top
of any of the three. Cairo would start faster still, but it draws a 4K window
on the CPU.

The four paired runs alternate Vulkan (forced with `GSK_RENDERER=vulkan`)
and GL on one build:

- **GL is better:** cold start is 46–53 ms sooner. New tab goes 25 → 13 ms,
  entering a small folder 25 → 15 ms, PSS drops 7 MB, and idle CPU goes to
  zero.
- **GL is worse:** the wheel step goes 3.9 → 7.1 ms in both GL runs. Invert
  selection goes 35 → 39 ms.
- **The rest:** every other scenario is within run-to-run noise.

PR #1 makes GL trek's default, unless `GSK_RENDERER` is set.

## Caveats

- **Headless, not the real desktop.** cage has no fractional-scale protocol.
  GTK 4 draws 5120×2880 here, where Hyprland would ask it for 3840×2160. GTK 3
  draws 5120×2880 in both. A commit is the application handing over its frame,
  not light leaving the monitor.
- **Events are timed from when the application reads them.** A key that
  arrives while the application is busy waits in its socket, and that wait
  isn't counted. This flatters a stalled application. PCManFM's icon view
  took 46 ms per held key (p50), more than the 40 ms between presses, so its
  held-key figures are lower than what you would feel.
- **"last" includes animations,** such as the scrollbar fade above. PCManFM
  (list) keeps drawing for ~200 ms after most keys, which wasn't looked into.
- **One machine, one session.** Paired runs moved by a few ms between
  repetitions. Read differences under ~3 ms as noise.

## Rerunning

```sh
scripts/mkfixture.sh                             # once: the fixture folders
taskset -c 0-15 scripts/agent/latency.sh         # trek, pcmanfm, pcmanfm-list; ~30 min
LATENCY_ONLY=mem scripts/agent/latency.sh        # one group: start, mid, big, nav or mem
GSK_RENDERER=vulkan scripts/agent/latency.sh trek # trek under another renderer
```

Tables are printed. Raw rows land in `target/agent/latency/rows.tsv` and
`memory.tsv`.
