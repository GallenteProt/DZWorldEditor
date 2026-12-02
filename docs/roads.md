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
* **Edit routes** works as for classic routes: click a road to select it, drag its points, the +
  in its middle adds a point, Ctrl+click beyond an end goes on from it, Delete or Backspace removes
  the marked point (or the road when no point is marked). The selected road's type can be changed.
  Click a junction's point to set its **Corner radius** and the lines where its roads enter.
* The road type (asf1, asf2, grav...) gives the width, the texture, the sound and grip of the
  surface and how the in-game map shows the road, all taken from the game's own road parts.
* A junction is made of the roads that meet there, laid over one another with the game's own
  road textures, as sharp as the roads themselves. Under them the whole junction is paved with
  plain asphalt of the main road, so no gap can open anywhere. The widest road leads; when a road
  of its type goes on straight across (turning up to 45 degrees), it runs through the junction as
  one road, with its centre line, and its worn edge fades out where side roads come in. Every other
  road comes in over the main road's edge and fades out on it. A road of another kind (gravel into
  asphalt, or another asphalt) comes in whole with its shoulders and thins out onto the main
  road's asphalt; gravel and dirt are gone before the asphalt's edge. With no road going straight
  across (a Y), every road fades out before the middle. The rounded corners are paved like the
  main road and have its shoulder and edge (and edge line) along the arc, going on from the roads
  on both sides.
* For each junction, choose the line painted where each road enters: none, a stop line (P-12),
  a give-way line of triangles (P-13) or of blocks (P-14). It covers the incoming lane (the right
  half, as traffic keeps right) and lies along the edge of the road it enters, also when the
  roads meet at an angle. **Distance from the edge** moves it back from that edge, **Angle** turns it.
* **Build (F7)** writes the models and the textures made for their junctions (corners, paving,
  fading road ends and paint, each with its normal and specular map and material, so the light
  falls on them as on the roads) into `P:\<map>\data\generated_roads` and puts the models into the
  map, like the game's road parts: they lie on the terrain.

Not there yet: bridges, end pieces, Terrain Builder export of these roads, and terrain grading under
them.

[Back to the guide](guide.md)
