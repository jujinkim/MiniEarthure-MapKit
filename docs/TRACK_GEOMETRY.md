# Track catalogue and surface geometry

[Seeded generation](ASSEMBLED_TRACKS.md) and [authoring](TRACK_AUTHORING.md)
use these shared MapKit meshes, ports and clearance rules.

## Catalogue and dimensions

- New ordinary widths: 400/600/800/1200 cm, plus five 1800 cm presets (manual default 400 cm) with eased entry/exit widths. Loops,
  halfpipes and the compact overpass use 400 cm. The public catalogue reports
  category, supported dimensions and minimum/maximum port widths. Ordinary roads
  and transitions accept 400–1800 cm ports; dedicated loop/pipe/overpass ports
  retain their existing limits.
- Extra-wide presets (fixed 1200 cm body, default 1200 cm ports, ports editable
  400–1800 cm): `straight_extra_wide` (8 m), `gentle90_extra_wide`/`_left` (90°,
  radius 48 m), `right90_extra_wide`/`_left` (90°, radius 8 m). A generated 12 m
  draw of one of those five shapes publishes the extra-wide ID with no extra RNG
  draw. Saved IDs are not rewritten.
- Ultra-wide presets (fixed 1800 cm body and default ports, editable 400–1800 cm
  ports): `straight_ultra_wide` (8 m), `gentle90_ultra_wide`/`_left` (radius 72 m),
  `right90_ultra_wide`/`_left` (radius 11 m). An 18 m draw publishes these IDs
  without another RNG draw; manual and generated geometry share the same rules.
- Bend radius for width w (m): gentle 45°/90° max(16, 4w); right-angle 90°
  max(4, w/2+2); sharp 135°/180° max(3, w/2+1). Transitions use the widest section.
- Helices: 90°/180°/360°, either direction, up/down, radius max(8, w/2+7) m, rises
  2/4/8 m, eased grades.
- Newly compiled vertical loops have radius 5.25 m and height 10.5 m, with a
  4 m ribbon. Helices retain their dimensions. Loop upper arc advance follows radius `r*(1.1 + 0.6*cos(t) + 0.3*cos(2*t))`
  (minimum 0.65r, crown 0.8r); height is 2r. Quintic feet match position, slope and
  curvature to flat road. The acceleration panel sits on the final straight.
- The overpass lower road uses analytic quarter-circle tangents; empty-control
  `free_curve`/`flight_curve` keep a straight exit tangent. The 4 m upper ribbon
  uses smooth lateral curvature at both ports while retaining its span and height.

## Surface geometry

- Curves sample the analytic centre and ribbon, quantizing only final centimetre
  vertices. Ordinary roads bound horizontal error to 8 cm, yaw to 12° and spacing
  to 4 m; pitch/normal changes remain ≤4° (3.5° for spirals), with vertical error
  ≤0.75 cm (0.6 cm for spirals). Special tracks retain ≤4° tangent/frame change,
  ≤1 cm surface error and ≤1.5 m spacing.
- Spirals are validated against a 23% grade on inside/centre/outside edges. Ramps
  ease over their first/last eighth. Loops and pipes use adaptive sampling without
  the ordinary grade cap.
- Snapped pieces rebuild end ribbons from the final integer frame; saved endpoint
  ribbons are canonicalized on load without rewriting.
- Faces are published with the same winding as ordinary roads and terrain; the
  Godot adapter produces outward clockwise faces. `track_winding` checks
  orientation, join vertices and closed walls.
- Regenerate or recompile to receive geometry corrections; loading or sharing a
  saved `.memap` keeps its stored geometry.
- The opt-in catalogue audit:
  `cargo test -p mapkit-core --test track_winding catalogue_geometry_audit_includes_tapers_editor_curves_and_special_surfaces -- --ignored`.
  Arbitrary user control points are outside it.

## Walls and clearance

- Ordinary boundaries are closed 50 cm outward volumes emitted as deterministic
  tetrahedra; shared caps cancel across seams. Rendering, collision and occupancy
  share the quantized parts. Wall tops support vehicles but never spawn/recovery.
- Connected-road clipping uses actual road triangles (2 cm inset, 5 cm height
  tolerance); outside and grade-separated walls stay. Cost estimation traces the
  same clipping plan and reserves its workspace.
- Clearance: nonlocal road separation and ribbon self-intersection are checked.
  Level constant-width straight ribbons without a shared port use their finite
  footprint plus 50 cm wall and 30 cm vehicle margin; boundary contact counts as
  overlap. Other pairs use sampled volumes. Failures are draft issues
  (`E_TRACK_DRAFT` on export).
- RC ramps are 320 cm wide, retaining their heights and lengths; rail tops are 40 cm with an explicit grind line. Venue
  decoration has no driving collision.
- Automatic attachments are skipped unless their swept footprint and a continuous
  220 cm bypass fit the actual ribbon. Manual placement reports the piece and
  station in `E_TRACK_CLEARANCE`. Quarterpipes use their actual asymmetric collision
  footprint: automatic left/right wall placement selects the matching rising side,
  with the low entrance facing the road and the high end within 10 cm of the wall's
  inner boundary. The complete footprint must fit the curved/tapered ribbon while
  leaving a connected 220 cm strip at the opposite wall; otherwise the site is
  skipped. Manual attachments keep their explicit handedness and wall side. Source
  recompilation shares the same placement calculation; saved geometry is unchanged.
  Grind rails and air-ring dimensions are unchanged.

## Venue and backdrops

`godot/track_stage.gd` draws the display-only venue around a standalone track for
the Client, network worlds and Editor previews (no collision, occupancy or spawn
role); the collision floor `assembled-venue-floor` stays hidden. The map's optional
`backdrop` picks the scenery: absent or `rc_arena` keeps the seeded RC venue (floor,
walls, banners, pits and stands). A single MultiMesh fills the paddock with
static pit markings, canopy ribs, lights and venue-specific stands, trees or
containers. One more MultiMesh repeats up to 64 low lamp clusters, planted
beds or rock gardens at least 4.65 m from the surveyed centre lines, clear
of the pits and stands. Indoor lamps have a second surface for light spill.
The infield survey includes alternate paths and skips decoration on low,
wide or oversized tracks (768 spans and 144 placement probes). The seven
default-world themes use
`backdrop_stage.gd`: a themed ground plane, then seeded scatter (4–16 m), buildings
(20–48 m) and landmarks (58 m) outside the venue floor, at most 96 + 32 + 3 models
from `godot/backdrops/<theme>/`, copies of the authored default-world models.
The split gantry and timing stripe align with the first effective checkpoint.
Editor previews use the corresponding source instance and sample. The unlit
`circuit_paint.gd` batch fits contrasting outer lines, inside curb blocks and
paired arrows to individual road cross sections. Each eligible path begins
with an arrow pair and spaces subsequent pairs by at least 8 m of travel.
Paint stops at 1,536 quads. `circuit_finish.gd` follows adjacent drive and
drift samples on the main ribbon. Bank transitions subdivide across the
width for the tyre marks. A service apron lies on the RC venue floor. Each
layer has a 768-quad limit. These shadowless layers have no collision or spawn
role. `track_json` reports the backdrop. The
`rc_venue_validator` and `backdrop_stage_validator` check alignment, display
bounds and scenery.

Bounded (non-standalone) maps get `godot/edge_stage.gd` instead: translucent
unshaded panels standing on the document rectangle (`map_bounds()`, 12 m, alpha
fading to the top, two-sided, no shadows) and four ground slabs in the map's
ground colour outside the rectangle, 2,048 m wide, just below `terrain_base_cm`.
With a `play_area` the stage draws a virtual fence along its rings instead: one
unshaded quad per ring segment, sunk 2 m below each vertex floor and 12 m tall,
whose shader paints a constant-alpha (0.35) red and white no-entry panel (3 m
diagonal stripes) up to 2.4 m, dark posts every 4 m, a lit top rail and a faint
curtain (alpha 0.12 fading out) up to 12 m, so the fence adds no geometry.
`set_floors` rebuilds the quads on per-vertex ground heights a consumer samples
once the cells beneath load; `floor_requests` groups the vertices by the cell
under them and `fit_floors` samples them with one downward ray each through the
Runtime fence colliders (meta `play_area_fence`). The stage is display-only and deterministic. On a
rectangle the Runtime footprint guard holds vehicles at the edge; on rings the
Runtime also attaches a collision fence built from the same shared geometry,
`godot/play_area_fence.gd` (ring segments clipped per cell, inner face on the
ring, 0.3 m depth outward, lengthened past convex vertices and shortened at
concave vertices sharper than 90 degrees so no box reaches into the play area,
2 m sink, 12 m above the ground; it has no Client dependency). Consumers lease `RESERVATION_BYTES` (256 KiB, which includes a ring
fence of up to 768 segments with its CPU, GPU and rebuild copies;
`reservation_bytes(play_area)` sizes larger play areas) and set the sky ground
tint to the same colour; `edge_stage_validator` covers the stage and the shared
fence geometry.

## Grounded supports

- Seed assemblies ground the venue at the minimum of the actual slab, finish plaza,
  branches and special-track inner/shell mesh. Clearance envelopes, flight paths and
  decorations do not lower it. Ribbons/plazas expose a 10 cm underside and sides.
- `Assembly.supports` records one 20×20 cm vertical convex column per piece with an
  airborne underside; its flat cap uses the minimum clipped underside over the
  square. Candidates are deterministic, centre-first, longitudinal and lateral.
  Pure flight has no support.
- Columns may cross lower roads only if a continuous 220 cm lane remains with
  nearby columns and obstacle sweeps. Start runways, bores, flight, launch and
  landing space are protected. No valid placement yields `E_TRACK_SUPPORT`; the
  generator rejects that candidate.
- Columns (`assembled-support-<piece_index>`) and shells
  (`assembled-shell-<piece_index>`) are non-spawnable structures. Costs, convex
  capacity and mesh workspace are charged; grounding keeps at most one
  300,000-face piece mesh.
- `Source.grounded_supports` is false for independent manual sources and true when
  converted from a seed. External imports are unchanged.

## Sprint finish plaza

Sprint assemblies end in one `finish_plaza`: 8 m entrance, 16 m circular floor and
1.2 m wall open only at the entrance. `Assembly.finish_plaza` gives consumers the
checkpoint, centre, recovery direction and bounds. Only the first 4 m of the
entrance counts toward race distance. The finish candidate is a path sample in the
terminal entry; if it overlaps an earlier gate, first-wins removal makes that gate
the finish. Circuits have no terminal piece.
