# Roads

![Drawing roads](screenshots/roads.jpg)

* **Road** lays a road or a railway of the chosen type. Clicks set the points (**Points**), the road
  follows the pointer (**Live**), or it is laid one part at a time (**Piece by piece**: Space lays the
  part, Z and X choose another, S curves to the other side).
* Every vanilla road type of Chernarus, Livonia, Sakhal and Takistan is available, and crossroads
  (`kr_*`): a road begun or ended at a free arm of a crossroad starts from that arm.
* **Roundabout** places a round roundabout of the given diameter.
* **Route across terrain** finds a path over the hills, avoiding the **forbidden areas** (shapes).
* **Grade the terrain under the road** with width, shoulder, embankments and cuttings, ditches and
  the greatest climb. Roads keep their bridges, and where a road crosses a railway the track gets a
  level crossing.
* **Objects** places objects along a line (fences, walls), **Line** draws a plain line, and **Edit
  routes** moves the points of existing roads.

## Generated roads (experimental)

With **Edit > Settings > General > Show experimental features** on, the top of the Roads panel has
two choices: **Classic roads** (everything above) and **Generated roads**. Both can be used on the
same map.

Generated roads are not made of the game's fixed parts. The editor makes its own road models, so a
road follows any curve and roads meet at any angle.

* **New road** works as for classic roads: click the points of the road, Enter finishes it,
  Backspace takes the last point back, Esc cancels, and the angle snap key keeps whole angle steps.
  The road bends smoothly through the points. A point put on another road or on one of its points
  joins the road there; where three or more roads meet, a junction is made with rounded corners.
* Two ways to draw it, as for classic roads. **Live** shows the road as it will be while you draw
  it. **By points** lays it when you press Enter, and puts bridges where the line meets a gorge or
  water. With **Route across terrain** on, the road is found through the clicked points instead:
  within the steepest grade, round water and forbidden areas, with the same **Route settings** as
  classic roads. It joins the roads it crosses. The road found gets points of its own and is edited
  like any other.
* **Edit routes** works as for classic routes: click a road to select it, drag its points, the +
  in its middle adds a point, Ctrl+click beyond an end goes on from it, Delete or Backspace removes
  the marked point (or the road when no point is marked). The selected road's type can be changed.
  Click a junction's point to set its **Corner radius** (for all its corners, or for each one on its
  own) and the lines where its roads enter. At any other point, **Bend** sets how wide the road bends.
* **Several points at once**: Shift+click marks more points, and so does a box drawn from an empty
  place. A double click on a road (or **Select the whole road**) selects it from junction to
  junction. Moving, raising and deleting then work on all of it.
* **Raising a road**: drag the green arrows over a marked point up or down in the 3D view, or set
  **Raised by**. The terrain under the road goes with it and comes down to the next points. Use it
  for a gentler way onto a bridge or into a tunnel.
* The road type (asf1, asf2, grav...) gives the width, the texture, the sound and grip of the
  surface and how the in-game map shows the road, all taken from the game's own road parts.
* A junction is built as a single seamless surface with one composite texture (colour, normal and
  specular maps) made from the game's own road textures, instead of many stacked layers. The widest
  through road leads (with paved roads taking priority over gravel and dirt); when a road of its
  type goes on straight across (turning up to 45 degrees), it runs through the junction as one road
  with its centre line. Same-type side roads and Y junctions blend smoothly into seamless,
  stripe-free asphalt paving. Side roads of another paved type (`asf3` into `asf1`, `city` into
  `asf2`) carry their own paving up to the main carriageway edge and meet it along a worn asphalt
  seam, while gravel and dirt roads spill organically onto the asphalt edge with wheel tracks. One
  continuous outer shoulder runs round every rounded corner, matching the roads on both sides.
  The junction looks the same in the game as in the editor.
* For each junction, choose the line painted where each road enters: none, a stop line (P-12),
  a give-way line of triangles (P-13) or of blocks (P-14). It covers the incoming lane (the right
  half, as traffic keeps right) from the middle line to the edge of the paving where it lies, also
  where the rounded corner makes the road wider, and lies along the edge of the road it enters,
  also when the roads meet at an angle. **Distance from the edge** moves it back from that edge, **Angle** turns it,
  **Sideways** moves it along itself, **Length** makes it longer or shorter (0 is the whole incoming
  lane) and **Thickness** makes it thicker or thinner. Triangles and blocks keep their size: a longer
  give-way line gets more of them.
* **Signs where the roads come in**: click any node of the roads and add signs to each road that
  comes to it: give way (A-7), stop (B-20), priority road (D-1) and its end (D-2), crossroads with a
  minor road (A-6a) and more, all the game's own models, or the model chosen in the Content
  Browser. A sign stands on the right of the coming driver (or on the left), beside the road and
  off the junction's paving, facing the driver. **Before the line** moves it back along the road
  (it follows the road's bends), **Beside the road** further out, **Turn** turns it. Signs move with
  the roads and go into the map at Build as objects of their models.
* **Markings on the road**: select a road and add markings anywhere along it: arrows (straight on,
  left, right, straight on or left, straight on or right), a pedestrian crossing (P-10), a solid
  (P-2) or dashed (P-1) line, or a picture of one's own (a PAA, PNG, JPG, TGA or BMP file).
  **Along the road** and **From the middle** place it (to the right is positive, as the road was
  drawn), **Angle** turns it, **Width** and **Length** size it (a width of 0 is the road's paved
  width). Markings bend with the road. A crossing that is made wider and a dashed line that is made
  longer get more stripes and dashes, not stretched ones. The paint of lines, arrows and crossings is
  old and worn, as on the game's own roads; pictures of one's own stay as they are.
* A picture of one's own is taken into the project (the `pictures` folder beside `project.dzwe`),
  wherever the file was: it goes with the project, its backups and [team work](team-work.md), and
  Build packs it into the map. The same picture taken twice is kept once.
* **Terrain under the road**: as under classic roads. Switch it on for new roads, or for the
  selected road up to the junctions at its ends, and set the width, the embankments and cuttings,
  the ditches, the height smoothing, the steepest climb and how much the road is raised. Roads meet
  at one height at their junctions. The ground follows the roads and your sculpting by itself. The
  ground under bridges and over tunnels stays as it is. Nothing is burned into your sculpted terrain:
  each road is listed among the **Terrain modifiers** in the Outliner, where it can be switched off
  or taken away.
* **Generators** (fences, roadsides, tree alleys, wrecks...) work on these roads as on classic ones:
  drop one on a road, or choose the road in the generator's **Works on**. They leave out bridges
  and tunnels.
* Baking objects into the satellite takes these roads too with **Road parts too** ticked, and painting
  the surface under objects with **Under road parts** ticked.
* **Bridges**: select a road and set **The road runs** to **On a bridge**. The deck runs level or in
  an even slope from one end to the other while the ground falls away under it, so put the road's
  points on the banks. Kinds: beams, arches, steel girders, steel truss and wooden, all made with
  the game's own textures. Set the **Material**, the **Railing** (or none), the distance **Between
  piers**, the **Rise** of its middle (for a road over another road), **Walkways** on both sides,
  how low it must be to be **Solid below**, and whether it has a **Surface of its own** (planks,
  stone or concrete) instead of the road's.
* **Tunnels**: set **The road runs** to **Through a tunnel** and put the ends of the road at the
  foot of the hill, on both sides. Kinds: vaulted, rectangular and round. Set the **Walls**, the
  **Entrance** (wall, stepped wall or frame) and its material, the **Height**, **Walkways**, the
  **Dip** of its middle and **Lamps every** so many metres. With **Dug into the slope** the road
  goes into the hill between walls, and the tunnel begins where there is enough earth over it. The
  terrain holes are made by themselves, and the ground round the entrance is put back and painted
  like the surfaces there. No grass grows on that part. They follow the road and the terrain, and
  holes painted by hand stay as they are.
* Roads joined end to end make one bridge or tunnel and are set together. Markings, signs and
  walkways work on them too.
* Lamps glow but do not light the road. With **Underground trigger** ticked on a tunnel, the editor
  adds underground darkness and transition triggers for it to the project's mission
  (`cfgundergroundtriggers.json`) automatically, keeping manual triggers untouched. If the project
  has no mission yet, the Output Log reminds you to add one.
* After a change the editor makes the models again in the background, so editing goes on
  without waiting: the views show the new ones as soon as they are ready. Only what changed is
  painted again; moving a line or a sign paints nothing.
* **Build (F7)** writes the models and the textures made for their junctions and markings
  (corners, paving, fading road ends, paint and pictures, each with a material that makes the light
  fall on them as on the roads) into `P:\<map>\generated_roads`,
  `generated_bridges` and `generated_tunnels`, and puts the models into the map, like the game's
  road parts: they lie on the terrain. Each of these folders becomes a PBO of its own. The game
  cannot use a PBO over 2 GB, so a folder that would get near that goes on in another one
  (`generated_roads_2`...).
* **Where the textures come from.** Roads between junctions, signs, bridges and the walls of tunnels
  use the game's own files, named by their path; nothing is copied. The textures of junctions and
  markings, and of the ground round tunnels, are made from the game's textures and materials
  (Bohemia Interactive's, under the DayZ Public License): they are changed (cut, scaled, mirrored,
  evened out, given edges that fade out) and packed into your map. Build writes `NOTICE.txt` beside
  them, with the textures they come from, what was changed and the licence, and packs it into the
  map too. The licence allows this for DayZ only and not for commercial purposes, and asks that the
  changed textures stay under it: when you publish the map, say so in its description too (for
  example, "Road junction textures are made from DayZ textures by Bohemia Interactive, changed,
  under the DayZ Public License"), do not sell the map or access to it, and do not put terms on
  these textures that the licence does not allow.

Not there yet: end pieces and Terrain Builder export of these roads.

[Back to the guide](guide.md)
