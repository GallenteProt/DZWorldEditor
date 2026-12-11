# Editor guide

This guide walks through the window of DZ World Editor, the views, the tabs and the menus. Each
tab has a page of its own:

* [Objects](objects.md): Select, Place and Forest, snapping objects to each other, rows of walls and fences
* [Terrain](terrain.md): Sculpt
* [Surfaces](surfaces.md): Paint, surfaces from the satellite, map surfaces
* [Roads](roads.md)
* [Shapes and key points](shapes.md)
* [Satellite image](satellite.md)
* [Generators and the Content Browser](generators.md)
* [Maps of real places](real-places.md)
* [Server mission](mission-editor.md) and [team work](team-work.md)

![The editor with a town in the 3D view](screenshots/town.jpg)

## The window

* **Title bar**: the editor draws its own, with the menus in it: File, Edit,
  View, Build, Team, Language and Help, the name of the project in the middle (a yellow dot while it
  has unsaved changes), *Check for updates* and the buttons of the window. Drag it to move the window,
  double click it to fill the screen. `Edit > Settings > Display > Own title bar` brings back the
  usual Windows title bar.
* **Toolbar**: Save, Undo and Redo, the ten tabs (keys 1-9 and 0), the gizmo (Move, Rotate, Scale, Copy in
  a row, and World or Local axes), snapping (the grid: when on, moving along an arrow or over the
  ground goes by its step, 1 m at first, as Ctrl does while held; the angle step that Ctrl turns
  by; **Ground**, objects that stick to the ground; **Surface**, placing objects on top of other
  objects, `Shift+End`; and **Snap**, objects pulled against the objects next to them, `K`), the views (3D, 2D, 3D | 2D) and **Build** and **Play**.
* **Tools** (left): the settings of the current tab. The panel is named after the tab.
* **Viewport**: the map in 3D, in 2D, or both side by side, with a thin yellow frame.
* **Outliner** (right): terrain, mask and satellite modifiers, generators, roads and object
  layers. Click one to select it; the **Details** below it shows and changes what is selected.
* **Content Browser**, **Output Log** and **Build** under the view.
* **Status bar**: the position, height, slope and surface under the pointer, the map and the number
  of objects, and what the renderer draws.

Every panel is a tab. Drag a tab by its title onto another panel to put
them together, onto the edge of a panel to split it, or out of the window to let it float. Right
click a tab to close it or float it. **View > Window layout** opens closed panels again and has
**Default layout**, which puts everything back. The layout is kept for the next start.

Numbers in the panels are dark fields that fill with blue up to their value: drag across a field to
change it, or click it to type a value and press Enter (Esc leaves it as it was). The tools of a tab
are tiles with their picture over their name; the line under them tells what the chosen one does,
in full under the pointer.

## Views and camera

| | |
| --- | --- |
| 3D view (Ctrl+1) | Hold the right mouse button and fly with WASD, Q and E. Shift is faster, the wheel changes the speed while the right button is held. F frames the selection, B lets the camera below the terrain. |
| 2D view (Ctrl+2) | A view from the top. The wheel zooms, the middle or right button pans. Close up, it draws the models themselves, as a drone sees them. |
| 3D \| 2D (Ctrl+3) | Both views side by side. The top view can follow the 3D camera, and the two can be swapped or stacked. |

![The split view](screenshots/split.jpg)

**View > Measure** (ruler) measures on the map: each click adds a point, and the view shows the
length on the map and along the ground, the climb from the first point to the last and, from three
points, the area they close. Backspace takes the last point back, Esc or a right click ends.
**View > Saved views** keeps places of the 3D camera in the project to go back to with a click.
**View > Go to** (Ctrl+G) flies the camera to a place. Type the name of a key point, a square of the
game's map grid (`045 123`: the east number first, squares of 100 m from the south west corner) or
metres east and north with a comma (`4500, 12300`), and press Enter. Right click a key point, modifier,
generator, road, shape, shape layer or model in the Outliner and choose **Move the camera here** to
fly to it.

The bar at the top of each view chooses the shading (Lit, Satellite, Mask, Hillshade, Height,
Slope — coloured by DayZ vehicle and foot thresholds, Object density, Water flow), wireframe, the speed of the camera, **Lighting** (sun, shadows, atmosphere), **Show** and **Camera**.
Each visual group (**Terrain look**, **Grass range**, **Sea and waves** in **Camera**, and
**Atmosphere and sky** in **Lighting**) can use either the editor's own sliders or the map's
**Map config** (`CfgWorlds`, falling back to the base world's defaults), with quick **Editor / Map config**
switches and direct **Edit in Map config...** links:
* **Terrain look (Map config)**: applies `fullDetailDist`, `noDetailDist`, `heightBlendingMode`,
  `bicubicMode`, `midDetailTexture`, `terrainNormalTexture` (with its blend distances and power)
  and **Outside terrain** (`OutsideTerrain` beyond the map edges, also toggleable under **Show**).
* **Grass range (Map config)**: uses `clutterDist` and `clutterGrid`.
* **Sea and waves (Map config)**: respects `hasOcean`, `MaxWave`, `waveAmplitude`, `waveFrequency`,
  `waveOctaves`, `wavePersistence` and the ocean `.emat` material (`oceanNiceMaterial` / `oceanStormMaterial` / `oceanMaterial`). The tide slider and cycle always use the map's `MaxTide`.
* **Lighting and Atmosphere (Map config)**: **Lighting** has a **Map config** preset button that
  sets the sun from `startTime`, `startDate` and `latitude`, and **Atmosphere and sky** applies
  `hazeDistCoef`, `hazeFogCoef`, `volFogOffset`, night `starsIntensity`, `atmosphereTexture` and `envTexture`.
* **Top view**: can draw the zoom-adaptive **Map config grid (Zoom 1–3)** from `grid_steps` and jump
  to the map's `centerPosition`.
**Show** and the View menu turn parts of the map on and off: grass (G), objects (H), shapes
(Shift+H), water, outside terrain, the land grid and texture tiles. **Road terrain markers** hides
the circles at the terrain modifiers of roads; Shift+H hides them too, with the shapes and road lines.
**3D view distance** under Shapes (also in the Shapes tool) sets how far from the camera the 3D view
draws shapes, road lines and the circles of terrain modifiers. Selected ones always show, and at the
largest value everything is drawn.

`View > Full screen` (F11) gives the whole screen to the view; move the pointer to an edge for the
panels. `View > View in a separate window` moves the view to a window of its own, for example on
another screen. The minimap in the corner of the 3D view can be dragged bigger or smaller and turned
off in the settings.

## Tabs

### 1 Select

Select, move, turn, scale, copy and delete objects; rows of walls and fences; terrain under objects. See [Objects](objects.md). The surface under objects is in [Surfaces](surfaces.md).

### 2 Sculpt

Brushes, terrain holes, procedural terrain, erosion, terraces, terrain stamps and terrain modifiers. See [Terrain](terrain.md).

### 3 Paint

Paints the surface mask, reads it from the satellite, stamps surfaces under objects, and sets up the map's surfaces and layer materials. See [Surfaces](surfaces.md).

### 4 Place

Places models and object presets with a click or a brush. See [Objects](objects.md#place).

### 5 Forest

Paints forests from forest presets with a brush, with the forest generator's slope, size and edge
options, and lists the forest generators of the map. See [Objects](objects.md#forest).

### 6 Roads

Roads and railways fitted from the game's own parts, with bridges, crossroads and roundabouts, and (experimental) generated roads with junctions at any angle. See [Roads](roads.md).

### 7 Shapes

Polygons, polylines and points, from files or drawn, for generators and masks. See [Shapes and key points](shapes.md).

### 8 Key points

Named places of the map. See [Shapes and key points](shapes.md#key-points).

### 9 Satellite

Bakes objects, decals and realistic water (ocean, rivers and ponds) into the satellite image, clone and colour brushes, colour correction and a satellite from the mask. See [Satellite image](satellite.md).

### 0 Mission

The server mission of the map: event and player spawns, territories, effect areas and the rest. It is
an experimental feature; see [mission-editor.md](mission-editor.md).

## Generators and the Content Browser

Generators for forests, water, fields, settlements, fences and more, and the Content Browser with the models, presets and library. See [Generators and the Content Browser](generators.md).

## Menus

### File

* **New project**, **Open project**, **Recent projects**, **Save** and **Save as**.
* **New project from a real place**: a map of a real square of the Earth, with its satellite
  picture, heights, OpenStreetMap shapes, a surface mask, buildings, roads and generators. See
  [Maps of real places](real-places.md).
* **Import**: a Terrain Builder or built map folder, a WRP world, and to an open project a heightmap
  (ASC), satellite image, mask image, `layers.cfg`, Terrain Builder layers (TV4L) and objects (TXT),
  DayZ Editor (`.dze`) and Object Spawner JSON (`cfggameplay.json`),
  DayZForests and Road Studio projects, roads from TV4P and shapes (SHP, TV4S).
* **Export**: all files at once or one at a time (heightmap, satellite image, mask, `layers.cfg`,
  objects, DayZ Editor `.dze` and Object Spawner JSON, a 2D player map PNG up to full map resolution
  with contours, roads, buildings, tree/bush canopy, grid and key points in a chosen font and size,
  shapes, server mission).
* **Project settings**: name, size, tile surface limit (**Surfaces per tile**, with **Check tiles**,
  excess-pixel highlighting and configurable **Fix options**) and the other settings of the map.
  **Land cells per tile** sets how much ground one satellite and mask tile covers. **Auto** picks
  tiles about as big as those of the vanilla maps; a map imported with a fine land grid gets
  bigger tiles, as a WRP can name at most 65534 terrain materials.
* **Linked mods**, in **Project settings > General**: the mod folders and single PBO files whose
  models the map uses. A mod folder may be the `@Mod` folder or its `Addons`; each PBO in it is
  unpacked once into a local cache with DayZ Tools `BankRev` and its models, textures and materials
  are found from then on. The list is saved in the project, so it comes back when the map is
  opened. **Play** also loads the enclosing mods for these sources when they have an `Addons`
  directory. The work drive keeps priority, so a linked mod cannot replace a vanilla model. See
  [Asset runtime](ASSET_RUNTIME.md#linked-mod-assets).
* **Map config**: the `CfgWorlds` entry written to `config.cpp`: the name the game shows, the world
  the map is built on, the sea and waves, atmosphere and sky, ambient sound map, navmesh settings,
  terrain blending and clutter, the map centre, latitude and longitude, the grid of the in-game map,
  and the main menu scenes, which can be taken from where the 3D camera stands.

### Edit

Undo and Redo name what they undo. **Settings** (Ctrl+,) has the paths of DayZ and DayZ Tools, the
display and graphics, backups, experimental features and **Shortcuts**. **Keyboard shortcuts** (Shift+F1)
opens the shortcuts window directly; both let you search, spot conflicts, change every key and set
which modifier keys the brushes use.

**All commands** (F1, also in the Help menu) is a list you search by typing. It has the commands of
the menus and the keyboard, with their keys. It also finds recent projects, key points and
positions, and the models on the map. The arrow keys choose, Enter runs, Esc closes. With nothing
typed, the commands you used last are on top; those that cannot run now are grey.

**Find objects** (Ctrl+Shift+F) selects many objects at once; see [Objects](objects.md#find-objects).

The colours of the editor are in **Settings > Display**. **Theme** is *Dark* (the default),
*Light*, *Midnight*, *Olive*, *Like Windows* (light or dark as Windows is set) or *Own colours*,
where you choose the **Background** and the **Text colour** and the rest is made from them.
**Accent colour** (what is chosen or active) is the theme's, the one of Windows, or your own.
A text or accent colour that could not be seen on the background is made lighter or darker. What
is drawn on the map (gizmos, outlines, labels) keeps its colours in every theme.

### Build

* **Export files for the PBO**, or **with Terrain Builder sources** as well.
* **Build PBO** and **Build and play** in the **Build** dialog (F7). See *Building a map* in the [README](../README.md).
* **Play** (F5) starts a separate DayZDiag test with loose terrain files. Object placement changes reach the running test after a short pause. Terrain changes prepare an updated world and restart the test.
* **Generate navmesh** starts the data server and NavMeshGenerator.
* **Check the map** lists what would break the build or the game (errors: models or surface
  textures missing from the work drive, no satellite image, a wrong map id, a terrain grid the
  DayZ client cannot show) and what is most
  likely a mistake (warnings: objects hanging over the ground or wholly under it, trees and
  buildings in the sea, objects outside the map, the same object twice in one place, houses
  standing in one another, trees and bushes inside buildings and on roads, very dense areas with 800 or more objects in a 100 m square, roads without parts, a player start in the sea, errors of the mission).
  A click goes to the place and selects the objects; doubled objects, those outside the map and
  plants in the way can be deleted from the list. Two buttons at the top put the whole map right at
  once, and Undo takes it back: **Drop hanging objects** lets them down onto the ground with what
  stands in them, and **Remove plants in the way** deletes trees and bushes inside buildings and on
  roads. Ivy, fallen trees and plants in ruins stay. Locked layers are left alone. A generator that
  is run again may put its plants back. Building checks the map first and waits on errors until they are
  fixed or you choose **Build anyway**. You can turn off the check in the Build dialog.

The **Build** dialog shows the build actions and settings. **Open terminal** shows the build output.

* **Also built into the mod**: other folders of the work drive (your own buildings, for example).
  Their files go into the map's PBO under their own paths; models already binarised are packed as
  they are, the rest through AddonBuilder.
* **One PBO per map**: `world`, `data`, `navmesh`, the map's own models and generated roads all
  end up inside `@<id>/Addons/<id>.pbo`, so the map is a single addon. The mods it uses stay
  separate PBOs of their own.
* **Signing**: a `.biprivatekey` made with DSUtils signs the built PBOs; the public key is copied into
  `Keys` of the mod.
* **Playing**: whether **Play** starts the game client too, and other mods to load with the map.

### Language

English, Polish, German and Russian, and any language added as a JSON file in the language folder. The
editor starts in the language of Windows when it has it, and in English otherwise.
