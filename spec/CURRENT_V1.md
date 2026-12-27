# Current map contract

All own formats and protocols, including `.memap`, are version 1. Readers accept
exactly 1, with no historical loader or automatic converter. Original files are
preserved; active packages are exported anew from authored source. Build
fingerprints invalidate disposable caches; world hashes separate changed content.
This page lists the domain invariants and links each feature's owner.

| Area | Owner |
| --- | --- |
| Container, sharing, preview | [FORMAT](FORMAT.md) |
| Regional storage | [REGIONAL_SOURCE](REGIONAL_SOURCE.md) |
| Errors | [ERRORS](ERRORS.md) |
| Designed roads, composite worlds | [ROAD_DESIGN](../docs/ROAD_DESIGN.md) |
| Track source, compiler, manual authoring | [TRACK_AUTHORING](../docs/TRACK_AUTHORING.md) |
| Seeded generation, track geometry | [ASSEMBLED_TRACKS](../docs/ASSEMBLED_TRACKS.md) |
| Special structures, air rings, pipes | [SPECIAL_DRIVING](../docs/SPECIAL_DRIVING.md) |
| Water | [WATER](../docs/WATER.md) |
| Lights, weather | [ENVIRONMENT](../docs/ENVIRONMENT.md) |
| Assets, placement yaw | [WORLD_ASSETS](WORLD_ASSETS.md) |
| Distant meshes | [DISTANT_RENDERING](../docs/DISTANT_RENDERING.md) |

## Facility points of interest

- Optional `MapDocument.pois`: at most 20,000 informational facilities. Each has a
  unique `id`, nonempty `name` (≤256 characters), `category` (≤128), local-centimetre
  `[x, y]` `position` inside map bounds and a `source` attribution (source,
  license, notice).
- Heights are unspecified. POIs create no collision, road connection, spawn
  authority or inferred building.
- POIs survive source/package/regional round trips and participate in canonical
  hashing and retained-memory accounting.
- `godot/poi_renderer.gd` draws shared screen-space pins/labels, suppresses
  overlaps and shows at most 128 entries. Precision does not imply surveyed accuracy.

## In-memory authoring snapshots

- `mapkit_package::working::WorkingSnapshot` owns copy-on-write height arrays and a
  bounded `Resources` provider (memory bytes or confined project paths). Godot
  `MapKitWorkingSnapshot` exposes configuration/fork, queries, brush lifecycle,
  sparse delta history, water operations, memory validation and packed cell
  generation. None of these write PNGs or project/recovery files.
- Explicit `materialize` validates and encodes only modified tiles as PNG16;
  unmodified PNGs are never re-encoded. A modified cell whose relief fits
  655.35 m uses `step_cm` 1 (byte-identical). Larger relief uses the smallest
  power-of-two step ≤64, flooring heights onto a lattice through
  `terrain_base_cm`. A sample shared with an unmodified cell or flat terrain keeps
  that cell's stored (decoded) value exactly; a sample shared only by modified
  cells takes their coarsest step. If a kept shared sample is off the required
  lattice, Save is refused (`E_HEIGHTMAP`). Warning `heightmap_step` when a step
  is above 1 cm. Working memory keeps exact heights;
  consumers own atomic publication and saved baselines. Disk-source hashes detect
  external changes; forks isolate concurrent preview/output workers. Source
  descriptors stay stable across publication, so earlier imports remain undoable
  after sculpting and saving. Save As carries referenced source payloads.
- Cell admission prepares an immutable document once per batch of 1–256 unique
  cells and discards each generated chunk. Materialization uses successive batches
  for all modified cells. Later edits need a new preparation.
- Brushes (raise/lower, flatten, smooth) follow existing spacing (new terrain
  200 cm), interpolate paths and update shared seam owners.
- Budget profiles ([ERRORS](ERRORS.md#budget-profiles)): every
  `MapKitWorkingSnapshot` call runs under Authoring. Runtime values (Authoring
  guard): changed samples 1M (8M); working heights, resources, saved payloads
  64 MiB (1 GiB); one resource file 64 MiB (128 MiB); preview work 256 MiB
  (2 GiB); preview payload 16 MiB (128 MiB); preview display 128 MiB (1 GiB).
  `generate_packed`, `estimate` and `validate_cells` take an optional
  `max_triangles` (default 500,000, ≤2,000,000); Save admission uses 2,000,000.
  A generated cell above 500,000 triangles warns `cell_triangles`. A cell
  estimate is an upper bound of the generated output (generation fails closed
  above it): cells without an assembled track (heightmap cells included, tile by
  tile) pre-run their ground arrangement without triangulating and bound
  sidewalks from that ground count
  and the nearby sidewalk segments; trees count unclipped; display bytes for
  road markings cover the roads with faces near the cell and their two-arm
  chain continuations, not the whole document.
- Raw height and road-fitted surface queries are separate; display, flood and
  physics share the fitting operation.
- Water editing floods connected sub-level terrain at a fixed clicked height; flat
  clicks do nothing and open map edges keep level. Terrain changes update
  shorelines/islands, merge/split lakes, and higher overlaps delete lower
  components. Complex lakes split into ordinary v1 bodies (see [WATER](../docs/WATER.md)
  limits) while connected equal-level pieces stay one editor operation. Search and
  union budgets plus cancellation bound the work.

## Generated caches and bounded input

- One MKCELL01 cache layout: fixed header, triangle/object arrays, prism count and
  records, convex count and records, then u32 length + canonical gimmick JSON, then
  u32 length + canonical water-cell JSON. Empty arrays/counts are always present.
- Cache keys include BUILD_FINGERPRINT, generated version, world identity and cell.
  Cargo derives the fingerprint from sorted relative source/schema/dependency paths
  and UTF-8 contents (LF endings, length-delimited). Absolute paths, platform,
  timestamps and build output never enter it. Portable geometry vectors use a fixed
  test key. `MapKitBridge.build_fingerprint()` returns it.
- File-backed `read_with_budget(path, allowance)` bounds compressed input before
  allocation and checks the validation peak before retaining inflated payloads.
  Cost inspection streams JSON through a 64 KiB buffer; string tails beyond 256
  encoded bytes are charged at a reduced per-byte rate in the retained estimate.
  The same scan bounds each JSON file's serde_json `Value` tree from its tokens
  (vector capacities from 4 by doubling, 632-byte map leaves or 640 + 160 per key
  above 11 keys, string bytes, 32-byte root slot); the transient peak charges four
  such trees (parse, typed form, content-hash Value and its canonical copy) plus
  the canonical bytes. Unusual syntax, nesting beyond 128 levels and GLB JSON keep
  34 bytes per byte per tree. `tests/read_peak.rs` checks the plan against a
  counting allocator for adversarial shapes and, given MAPKIT_PEAK_PACKAGES, local
  packages.
- Godot `open_project(path)` opens the user's project directory in memory under
  Authoring (`Package::from_project`, no ZIP round trip): the same document, files,
  manifest and `world_content_hash` as a stored-preview package, with
  `package_sha256` empty and `package_bytes` 0 (no package exists until
  `export_project`, which stays Runtime/v1-hard). Package calls on that bridge run
  under Authoring; `estimate_chunk_authoring` / `generate_chunk_packed_authoring`
  take `max_triangles`. `validate_document_authoring`, `source_preview*` and
  `preview_document*` (optional `max_triangles`), document-editing calls and
  `MapKitRegionReader.audit_authoring(allowance, generation, overview_bytes)` are
  Authoring too; seeded/suggested course and track candidates are always tested
  under Runtime, so they match the game's. `*_authoring` bridge calls require an
  `open_project` bridge. Reader calls (`open_package*`, `audit`, `load_region`, Runtime
  generation at 500,000 triangles) are unchanged.
- Godot `open_package_budgeted(path, allowance)` and `unpack_source(destination)`:
  restore uses the validated immutable package, keeps every original payload and
  requires a new directory. Failed opens clear prior native state.
- The Godot bridge caches cell cost/archive descriptors on the validated source
  (≤1,024 entries, 4.25 MiB shared with the core estimates); with the prepared
  source's 2 MiB junction-plan cache the 6.25 MiB capacity is in both container
  read allowances. Asset hashes/costs are computed once per source; packed display bytes
  are created lazily on the presentation path only. Headless paths create no
  display bytes or GPU resources.
- A reserved `MapKitPackedGeometry` exposes `spawn_options` and `surface_probe`
  for its own cell. Both select generated triangles in source order with the
  core water and special-track exclusions. Point queries reject more than
  4,096 overlapping spawnable triangle bounds. The caller checks cell identity,
  adjacent owners and occupied volumes separately.
- Given a known surface ID, `MapKitBridge.road_section(x_cm, y_cm, id)` returns
  the horizontally nearest centreline segment endpoints and its source width in
  centimetres. A tie selects the narrower segment. A non-road returns null.
  The result describes the road without asserting support or clearance.
- `cargo run -p mapkit-cli --example menu_preview -- INPUT.memap OUTPUT.json` writes
  a roads-and-bounds overview tied to the package SHA-256. It grants no spawn
  authority; consumers validate the package and selected surface before entry. The
  `cache_population` example creates disposable cell archives for cache tests.

## Placement validation

- Authored placement uses the convex hull of the complete transformed collision
  footprint. Placement contact is forbidden.
- Bridge/elevated corridors admit a support only when its whole collision top is
  at least 1 cm below every interpolated deck segment over the footprint, and a
  building only when its roof (including a gable rise) is at least 50 cm below the
  deck wherever a segment's corridor and safety strip cover the footprint.
  A building may also overlap a tunnel in plan when every overlapping planned
  ceiling face is at least 50 cm below its base, including graded segments and
  junction fans. Ground/underpass corridors stay excluded; manual placement
  exceptions remain limited to supports below bridge/elevated decks.
- Surface-area overlap uses exact integer triangle separation: touching edges and
  disjoint concave polygons pass; any positive-area overlap fails. Pieces and
  triangles whose bounds only touch (zero-area contact) cannot overlap and are
  neither tested nor charged.
- These checks charge the existing placement work allowance.

## City ground, barriers, building parts and play area

All four are optional; absent/empty values are omitted from canonical JSON, so
earlier documents keep their bytes, world hashes and generated geometry.

- Optional per-record appearance style IDs and `ground_style_id` follow the
  [regional appearance contract](APPEARANCE.md). They preserve detailed display
  types independently of physical `Surface`; omitted values retain their meaning.
- `MapDocument.ground_surface` (`asphalt|concrete|dirt|gravel|grass`, absent =
  grass; normalization drops an explicit `grass`) labels unpainted terrain faces
  (`terrain`, contact class 1): render material, contact surface and distant
  colour. Roads and `surface_areas` keep precedence; the environment
  `ground_color` tint applies to grass only.
- Terrain under water on real-city OSM maps (an `osm-extract-v1` 1:D notice, no
  assembled track): generated ground inside water sinks into an earth basin whose
  faces are `dirt` (IDs, contact class and spawnability unchanged), falling from
  the shore depth + 8 cm per `clamp(3 · depth, 90, 240)` cm towards the body
  bottom, up to 1200 cm from the shore (terrain below the bottom rises to it). Roads,
  tunnels, barriers, buildings and authored placements keep the terrain under and
  beside them; other maps generate as before. No document field changes
  ([WATER](../docs/WATER.md#real-city-earth-basins)).
- `MapDocument.barriers`: `{id, kind: hedge|fence|wall, line: [[x,y],...],
  height_cm 10..1000, thickness_cm 5..100}`; 2..4096 in-bounds points, consecutive
  points distinct, a repeated first point closes a perimeter. IDs share the object
  namespace; each barrier counts as one object and its points as input vertices.
  - Gates: a road segment cuts a capsule of half width + sidewalk (explicit or
    implicit) + 50 cm, a road end a disc of its full end width + 50 cm, and
    assembled-track paths their lateral half width + 50 cm, each widened by the
    barrier's half thickness. Ground/underpass corridors always cut. Bridge,
    elevated, tunnel and track corridors cut only where their band (surface
    −100 cm to +250 cm, tunnels + clearance; tracks span both banked ribbon edges
    and, inverted, also below) meets the barrier's base-to-top span at the crossing. Kept spans at polyline joints extend half a thickness so
    corners close. Buildings, placements and vegetation ignore barriers.
  - Geometry: each span is cut at cell seams, every 8 m along its source segment
    and, in a heightmap cell, at grid lines and tile diagonals; each piece is a
    convex parallelepiped up to `height_cm` above the source terrain at its
    centreline ends, with a base 25 cm below the lowest terrain under each end's
    corners and lowered below every source grid vertex under the footprint and
    every grid line/diagonal crease its long edges cross. Faces
    are obstacles (hedge `grass`, fence/wall `concrete`, never spawnable), also
    `asset_convexes` and occupancy solids under the barrier ID. The cell holding a
    piece's centre point owns it unclipped (within the 2 m query halo). Godot
    `surface_probe` reports `blocked_by_barrier` from the owner cells within 52 cm.
  - Only corridors near a barrier are built; pieces are visited, never collected,
    and a cell estimate stops counting past its triangle/solid limit. Budgets
    `barrier_pieces` (an upper bound of all cut pieces) and `barrier_work`
    (corridor gating plus structure tests per bounded piece)
    ([ERRORS](ERRORS.md#budget-profiles)). Barriers never disable regional
    pruning; a region keeps the barriers its line bounds reach. Track environment
    export checks test driving space and supports exactly against the composed
    (track-gated) barrier pieces.
  - Display: the faces carry `barrier:<kind>` (hedge leaf, fence wood, wall
    stone colours) as a fallback; a presentation listing barrier detail
    (`barrier_runs`, `barrier_posts`) hides them and draws display-only fences,
    walls and hedges inside the prisms, variants by barrier-ID hash and real
    height ([city barriers](../docs/RICHER_MATERIALS.md#city-barriers)).
- `Building.parts` (≤255): `{footprint, holes?, base_cm?, height_cm?}`; absent values
  inherit the record's and normalization drops values equal to them. The record
  stays one object (ID, material, usage, roof, entrances, object count); the
  footprint is the first solid. Each solid follows the building rules (ring,
  courtyard, gable rectangle, height, base) and its vertices count. Footprint and
  part interiors (outside courtyards) are pairwise disjoint; touching is allowed
  (shared walls and pairs within one solid are neither tested nor charged) and no stacking. Every consumer treats each solid as a building: prisms/roofs/
  `building_prisms`/occupancy, road corridor and deck checks, building/placement/
  vegetation/repetition clearance (indexed per solid), sidewalk exclusion,
  implicit sidewalk widths, regional retention, overview (one entry per solid
  under the record ID), distant faces, shortcut clearance and surface probes.
- `MapDocument.traffic` (optional): `{driving_side: right|left, signal_style:
  horizontal|vertical, centre_line?: yellow|white}`, absent = right/horizontal,
  yellow centre (omitted when yellow); display convention for road
  markings ([ROAD_SAFETY](../docs/ROAD_SAFETY.md)) and street furniture authoring.
  `RoadMarkings.one_way` (-1..1, 0 omitted), `stop_lines` (false omitted) and
  `lane_width_cm` (0 omitted, else 1..1000) are display-only markings fields.
  `lanes` accepts 1..16. Optional `forward_lanes` (zero omitted) gives the lanes
  following the road points on a two-way road, strictly less than `lanes`;
  omission keeps the even split. Optional `median_width_cm` (zero omitted)
  reserves an unpainted central band outside explicit lane space, for two-way
  roads with nonzero `lane_width_cm`. These fields do not change collision.
- City street furniture builtins (game scale, local +x over the road):
  `builtin:signal_h` (solid pole; display-only arm over the road with a horizontal
  head on its end) and `builtin:signal_v` (solid pole, vertical head) with
  renderer-drawn heads whose lamps
  cycle locally (green 6 s, yellow 2 s, red 8 s, odd quarter turns half a cycle
  apart, never synced); solid `builtin:bus_shelter`, `builtin:subway_entrance`,
  `builtin:station_sign`; road signs whose solid 6 cm post is 104 cm tall under a
  display-only plate printed toward local map +y (the third proxy axis; toward the
  approaching traffic):
  `builtin:sign_speed_30`, `_40`, `_50`, `_60`, `_80`, `_100`, `builtin:sign_crossing`,
  `builtin:sign_stop`, `builtin:sign_yield`, `builtin:sign_children`;
  `builtin:guide_sign` (solid 10 cm pole 250 cm tall; display-only cantilever arms
  and a direction board over the road along local +x, from 170 cm up);
  display-only `builtin:bench` and `builtin:shrub` (no
  collision, 80/70 cm square footprints); `builtin:city_tree` (a solid 14 cm
  trunk 140 cm tall under one of three renderer canopies, 0.85–1.15× by identity,
  120 cm square footprint), also allowed as a zone tree with a radius of 120..200 cm.
- Street life is presentation only (no collision, Runtime state, document field
  or generated hash): walk lanes, crossings and an ambience mix derived from the
  generated sidewalk tops and painted crosswalks, and game-scale walkers and
  pigeons drawn by the renderer ([STREET_LIFE](../docs/STREET_LIFE.md)).
- Street planting builtins (local +x along the road):
  - Street trees `builtin:street_tree_ginkgo`, `_zelkova`, `_plane`, `_cherry` and
    `_pine`: the city-tree trunk (solid 14 cm, 140 cm tall) in a tree pit whose
    footprint is a `STREET_TREE_PIT_CM` = 40 cm square turned with the placement
    (quarter turns and yaw offset), so a pit fits on a sidewalk beside the curb.
    The crown is display-only and stays within `STREET_TREES` reach of the trunk
    axis (ginkgo 60, zelkova 125, plane 115, cherry 120, pine 85 cm); beyond 30 cm
    of the axis every crown vertex is at least `STREET_CANOPY_MIN_CM` = 120 cm
    above the foot, so crowns may overhang roads from there up. They are not
    zone-tree assets.
  - Solid flower beds, footprint the hull of their boxes: `builtin:planter`
    (80×30 cm, 14 cm tall; plants under 45 cm), `builtin:planter_square`
    (60×60 cm, 18 cm tall; plants under 60 cm), `builtin:median_bed` (300×80 cm,
    8 cm tall; plants under 25 cm) and `builtin:median_bed_pine` (the median bed
    plus a pine trunk box at local (0, 0) under a pine crown). Plants stay within
    the box + 3 cm.
  - `distant_tree(id)`: `builtin:tree`, `builtin:city_tree` and the street-tree
    species omit their trunk faces from distant generation in their anchor cell
    in favour of a far tree; flower beds, including the median pine, keep their
    proxy faces.
- City streetlights (local +x over the road), `CITY_STREETLIGHTS`:
  `builtin:city_streetlight_75`, `_135`, `_195`, `_255`, `_315`, `_375` (one arm) and
  `builtin:city_streetlight_twin_75`, `_twin_135` (two arms along local ±x). The
  number is the arm reach in cm from the pole axis to the head centre, fixed per
  id. Collision and footprint are one solid pole box,
  `CITY_STREETLIGHT_POLE_CM` = 12 cm square and `CITY_STREETLIGHT_HEIGHT_CM` =
  330 cm tall, turned with the placement. The arm and head are display-only, with
  the lens `CITY_STREETLIGHT_HEAD_CM` = 310 cm above the foot. Every display vertex
  stays inside `CITY_STREETLIGHT_ENVELOPE_CM` = [back 25, tip 20, side 8, top 345]
  cm: local x from −25 (twins −reach − 20) to reach + 20, |local z| ≤ 8, at most
  345 cm up. A ground skirt may reach 8 cm below the foot. Unlike trees, they keep
  their pole faces in distant generation. Repetitions do not accept them
  (only `builtin:fence` and `builtin:streetlight`). Display: the pole faces are
  hidden under display-only lamps whose designs follow street hashes, and a
  per-cell presentation light map (not document data) lights roads and
  sidewalks at night ([city streetlights](../docs/RICHER_MATERIALS.md#city-streetlights)).
- Zone trees stand on unpainted terrain or on painted grass or dirt; other paint,
  roads, water and buildings keep refusing them.
- `MapDocument.play_area` (optional, absent = the whole `bounds` rectangle): up to
  16 simple outer rings `[[x,y],...]` of 3..512 in-bounds vertices (`E_PLAY_AREA`
  otherwise). It is world metadata: it changes no generated cell, and the regional
  index and `open_index` carry it. Consumers stop vehicles whose footprint leaves
  every ring (as at the rectangle) and draw the edge along the rings. The shared
  boundary is a 12m translucent cyan hologram with emissive rims and repeated
  no-entry symbols. Its inner face follows the ring; collision thickness extends
  outward, with zero bounce and sliding contact.

## Courses and completion references

- `MapDocument.courses`: up to 64 course documents with map ID, name,
  driving-content hash, ordered 3D sphere/upward-hemisphere checkpoints (1–1000 m
  radius), circuit/sprint mode, ground/air start and horizontal direction. Circuit
  finish reuses checkpoint zero. Lap count is a hosting choice.
- A course stores 0–64 checkpoints so incomplete maps stay readable. The effective
  list keeps the first non-overlapping gate in source order; sealed courses adopt it,
  and package reads expose a derived effective course without changing source bytes.
  If gates are removed the course ID is recalculated and prior completion evidence
  is omitted. Racing requires at least two effective gates. Authoring rejects new
  overlaps. `CourseBody.effective_indices`, `Course.effective` and the Godot APIs
  share this rule. The Godot checkpoint editor accepts exact integral JSON
  numbers from a surface probe or reloaded draft. A fractional centimetre
  fails input validation before the overlap test.
- Continuous capsule entry geometry is MapKit-owned; consumers own authoritative
  progress and resets. Surface labels are hints, not completion constraints.
- Completion references name bounded opaque records by hash, size and
  `course-validation/<sha256>.mevalidation`. MapKit verifies bytes and references but
  never certifies completion. Courses and records join package integrity but not
  driving-content hashes. Stale references are preserved so consumers can show
  "revalidation required".
- `MapDocument.free_roam` remains a required v1 boolean. New documents set it
  to false. A playable course requires a ground start and an explicit `route`.
  `main` holds directed legs with `road` and `reverse`. Each of up to eight
  `branches` describes a complete alternative in gate order. `jumps` and
  `rails` identify authored actions and lines. The route participates in the
  definition and geometry hashes. Export binds a new draft's zero hash to its
  payload. Saved drafts remain editable independently of play admission.
- `MapKitBridge.course_corridor` validates the package binding and resolves
  directed graph joints or the compiled assembly into paths of
  `[from_xyz_cm,to_xyz_cm,width_cm,surface_id]`. Ground sections follow
  fitted heights. Decks retain authored heights. Road courses share a budget
  of 512 legs, 8192 segments and one million terrain samples.
- Optional `MapDocument.backdrop` names display-only scenery for a standalone track
  map: `rc_arena` (also the meaning of absence) or one of the seven default-world
  themes (`village`, `neon_harbor`, `deep_forest`, `red_canyon`, `snow_mountain`,
  `machine_factory`, `sky_park`). Ordinary maps and terrain overlays reject it. It
  joins package integrity but neither content hash, so sealed courses stay valid.

## Declarative driving structures

- `MapDocument.gimmicks`: at most 128 stable IDs, each with centimetre position,
  millidegree Euler YXZ rotation, per-mille scale, 1–32 convex parts, surface and
  RGBA colour. Motion is `static`, cosine ping-pong `translate`, continuous
  `rotate`, `boost` or `launch` with period/phase, displacement/impulse, axis and
  per-vehicle cooldown. No executable scripts.
- Target speed, jump height, air rings and parametric loop/cylinder/swept-cylinder
  tracks are owned by [SPECIAL_DRIVING](../docs/SPECIAL_DRIVING.md).
- `curved_faces`: at most 2,048 unique `[part, triangle]` pairs on static convex
  structures, not combined with a parametric track. Those triangles become the
  shared `track_mesh.inner`; other faces form the shell. Original parts stay the
  source and occupancy geometry; 128 bytes per selected face are charged. No name
  or material inference grants a curved role.
- Safety bounds must enclose full transformed motion and landing area and stay in
  the map. Cells include every intersecting definition; consumers deduplicate by ID
  and keep a global motion phase across reloads. `driving_window` extends the 3×3
  set to complete safety rectangles touching it.
- Cost: 16 KiB plus 32 KiB per convex part per intersecting object/cell. Occupancy
  includes static/translation bounds and full rotation sweeps.
- `godot/gimmick_geometry.gd` is pure geometry/pose/contact-velocity math. The
  consumer supplies authority time, reset and activation; MapKit never starts a
  simulation clock.

## Assembled tracks

- Optional `assembled_track` selects the modular track generator; a terrain-
  integrated assembly is an overlay ([ROAD_DESIGN](../docs/ROAD_DESIGN.md)).
- Seeded settings, categories, short/medium/long length, catalogue and saved-package
  verification: [ASSEMBLED_TRACKS](../docs/ASSEMBLED_TRACKS.md).
- `Assembly.supports` and `Source.grounded_supports` are required:
  [grounded supports](../docs/TRACK_GEOMETRY.md#grounded-supports).
- Sprint finish plaza (`Assembly.finish_plaza`):
  [TRACK_GEOMETRY](../docs/TRACK_GEOMETRY.md#sprint-finish-plaza).
- Source/compiler API, drafts and checkpoints: [TRACK_AUTHORING](../docs/TRACK_AUTHORING.md).
- Optional assembled Source `jump_shortcuts`:
  [rings, platforms, openings and recovery](../docs/JUMP_SHORTCUTS.md).
- `grind_lines` and RC attachments:
  [line contract](../docs/TRACK_AUTHORING.md#independent-grind-lines-and-rc-attachments)
  (`E_GRIND_SOURCE`, `E_GRIND_CONNECTION`, `E_GRIND_BUDGET`).
- `manual_flight` and static `Source.structures`:
  [manual airborne links](../docs/TRACK_AUTHORING.md#manual-airborne-links-and-static-authored-structures).
- Pipe minimum radius, bores and control points: [SPECIAL_DRIVING](../docs/SPECIAL_DRIVING.md#pipe-dimensions)
  (`E_PIPE_DIMENSIONS`).

## Rendering inputs

- `update_environment(..., immediate)` applies road wetness/snow without blending
  at a race boundary; it consumes resolved state and never advances time.
- Dynamic lights use consumer-supplied generic groups
  ([ENVIRONMENT](../docs/ENVIRONMENT.md#dynamic-lights)); no vehicle data enters maps.
- Road snow retention and contact classes: [ROAD_CONTACT](../docs/ROAD_CONTACT.md).
- The miniature kit and climate ground palette are renderer/source assets; they
  do not change surface identity or physical material behaviour.
