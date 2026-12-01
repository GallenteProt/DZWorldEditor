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

* Click on the map to lay a road point by point. The road bends smoothly through the points.
* Click a point (node) or a road to join it. Where three or more roads meet, a junction is made
  with rounded corners. **Corner radius** of the selected node sets how round they are.
* Drag a node to move it. Delete removes the selected node. Esc or a right click ends the road.
* The road type (asf1, asf2, grav...) gives the width, the texture, the sound and grip of the
  surface and how the in-game map shows the road, all taken from the game's own road parts.
* **Build (F7)** writes the models into `P:\<map>\data\generated_roads` and puts them into the map,
  like the game's road parts: they lie on the terrain.

Not there yet: bridges, end pieces, Terrain Builder export of these roads, and terrain grading under
them.

[Back to the guide](guide.md)
