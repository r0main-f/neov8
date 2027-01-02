# Panel artwork

Renders the pictures of the front panel. `layout.json` holds every position in millimetres and is the only source for
them: the print, the 3D scene and the plugin's table of controls all come from it, so picture and clicks cannot drift
apart.

    sh tools/panel/build.sh <work folder> [samples]             # everything, into the plugin; about 6 minutes on an M1
    sh tools/panel/build.sh <work folder> 48 5                  # only look: <work folder>/all.png at 5 pixels per mm

* `artwork.py`, `lettering.py`: the print on the panel, the digits on the keys and everything that lights up, as SVG.
* `render.py`: builds the scene in Blender (5.3) and renders it, seen straight on. The panel twice: once with every
  button up and without name and maker's mark, once with everything pressed and both printed. Then a knob in 76
  positions, with its shadow, on nothing.
* `pack.py`: cuts pressed buttons, name and mark out of the second picture, puts knobs and light together, writes two
  sizes as WebP to `engine/crates/v8-plugin/assets/panel/` and the table to `engine/crates/v8-plugin/src/layout.rs`.

`ONLY="up down"` in front of `build.sh` renders only these and takes the rest from the work folder.

The name and the mark are separate pictures (`name` and `logo` in the table). A build under another name replaces or
leaves out these two; nothing else shows them.

Needs Blender, `uv`, `rsvg-convert` and `cwebp`. The fonts in `fonts/` are Jost, Arimo and Michroma, each under the SIL
Open Font License next to it; name, subtitle and mark are drawn by hand in `lettering.py`. Positions and colours were
measured on photos of real units. No photo is part of the result.
