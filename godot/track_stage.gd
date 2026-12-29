extends Node3D
## Bounded display-only RC venue. No collision, occupancy or spawn metadata.
const VENUE := preload("./rc_venue.gd")
const BACKDROP := preload("./backdrop_stage.gd")

static func point(v: Array) -> Vector3:
	return Vector3(v[0],v[1],-v[2])*0.01

static func paint(color: Color) -> StandardMaterial3D:
	var material := StandardMaterial3D.new()
	material.albedo_color = color
	material.roughness = 0.75
	return material

static func box(parent: Node3D, at: Vector3, size: Vector3, material: Material) -> MeshInstance3D:
	var node := MeshInstance3D.new()
	var shape := BoxMesh.new()
	shape.size = size
	node.mesh = shape
	node.material_override = material
	node.position = at
	parent.add_child(node)
	return node

static func label(parent: Node3D, title: String, at: Vector3, size: float, color: Color) -> Label3D:
	var node := Label3D.new()
	node.text = title
	node.font_size = 96
	node.pixel_size = size/96.0
	node.modulate = color
	node.outline_size = 5
	node.position = at
	parent.add_child(node)
	return node

## `backdrop` is the map's optional display preset; empty or `rc_arena` keeps the RC venue.
static func create(_bounds: PackedInt64Array, assembly: Dictionary, backdrop := "") -> Node3D:
	var root := Node3D.new()
	root.name = "ToyTrackStage"
	var seed := int(assembly.settings.seed)
	var theme := VENUE.theme(seed)
	root.set_meta("rc_venue_theme",theme)
	root.add_to_group(&"mapkit_rc_venue")
	var colors := VENUE.palette(seed)
	var white := paint(Color("f6edd6"))
	var black := paint(Color("18272f"))
	var accent := paint(colors.accent)
	var red := paint(colors.barrier)
	var lo := Vector3(INF,INF,INF)
	var hi := Vector3(-INF,-INF,-INF)
	for piece: Dictionary in assembly.pieces:
		for sample: Dictionary in piece.path:
			var p := point(sample.position_cm)
			lo = lo.min(p)
			hi = hi.max(p)
	var floor_y := float(assembly.floor.min_cm[1])*0.01
	var floor_a := point(assembly.floor.min_cm)
	var floor_b := point(assembly.floor.max_cm)
	var center := (floor_a+floor_b)*0.5
	var extent := (floor_b-floor_a).abs()
	var themed := BACKDROP.supported(backdrop)
	if themed: BACKDROP.build(root,assembly,backdrop,floor_y,center,extent)
	else:
		box(root,Vector3(center.x,floor_y-0.25,center.z),Vector3(extent.x,0.5,extent.z),VENUE.material("rc:floor",seed))
		for side in [-1,1]:
			box(root,Vector3(center.x,floor_y+0.65,center.z+side*(extent.z/2-1)),Vector3(extent.x-2,1.3,0.25),black)
			box(root,Vector3(center.x+side*(extent.x/2-1),floor_y+0.65,center.z),Vector3(0.25,1.3,extent.z-2),black)
		if theme==0:
			box(root,Vector3(center.x,floor_y+4.5,lo.z-15),Vector3(extent.x,9,0.4),paint(Color("2c414e")))
			for side in [-1,1]:
				box(root,Vector3(center.x+side*(extent.x/2),floor_y+4.5,center.z),Vector3(0.4,9,extent.z),paint(Color("2c414e")))
				for i in 5: box(root,Vector3(center.x+side*(extent.x/2-0.2),floor_y+4.5,lo.z-12+i*extent.z/5),Vector3(0.4,9,0.5),black)
		for i in 6:
			var x := center.x-extent.x*0.35+extent.x*0.7*float(i)/5.0
			box(root,Vector3(x,floor_y+2.0,lo.z-11),Vector3(6.65,1.9,0.18),black if i%2==0 else accent)
			label(root,["RC CUP", "≫≫≫", "MINIEARTHURE"][i%3],Vector3(x,floor_y+2.05,lo.z-10.85),0.52,colors.accent if i%2==0 else Color("17222d"))
	var gate: Node3D
	var width := 0.0
	var sample := _timing_sample(assembly)
	if not sample.is_empty():
		width = float(sample.lateral_cm)*.02
		gate = _timing_gate(root,sample,width,accent,black,white)
	if not themed:
		for i in 4:
			var pit := Vector3(lo.x-7,floor_y,center.z-7.5+i*5)
			box(root,pit+Vector3(0,0.75,0),Vector3(3,0.12,2),white)
			for side in [-1,1]: box(root,pit+Vector3(side*1.2,0.35,0),Vector3(0.12,0.7,1.6),black)
			box(root,pit+Vector3(0,2.15,0),Vector3(3.8,0.18,3.2),red if i%2==0 else accent)
			for side in [-1,1]: box(root,pit+Vector3(side*1.65,1.1,-1.3),Vector3(0.08,2.2,0.08),black)
			label(root,"PIT %02d" % (i+1),pit+Vector3(0,1.75,1.55),0.4,Color.WHITE)
		for i in 6:
			var p := Vector3(hi.x+7,floor_y,center.z-12.5+i*5)
			if theme==0:
				for tier in 3: box(root,p+Vector3(tier*0.8,0.3+tier*0.3,0),Vector3(0.85,0.6+tier*0.6,4),black if tier%2==0 else red)
			elif theme==1:
				box(root,p+Vector3(0,0.12,0),Vector3(4,0.24,4),paint(Color("556c50")))
				box(root,p+Vector3(0,1.3,0),Vector3(0.12,2.6,0.12),black)
				box(root,p+Vector3(0.55,2.25,0),Vector3(1.1,0.7,0.08),accent if i%2==0 else red)
			else:
				box(root,p+Vector3(0,0.9,0),Vector3(2.6,1.8,2.6),black if i%2==0 else red)
				label(root,str(i+1),p+Vector3(0,1,1.32),1.2,Color.WHITE)
		label(root,VENUE.NAMES[theme],Vector3(center.x,floor_y+4,lo.z-12),1.2,colors.accent)
		_arena_detail(root,center,extent,lo,hi,floor_y,colors,theme)
		preload("./circuit_infield.gd").new().build(root,assembly,floor_y,center,extent,lo,hi)
	preload("./circuit_finish.gd").build(root,assembly,colors,floor_y,not themed)
	preload("./circuit_paint.gd").new().build(root,assembly,colors.accent,gate,width)
	root.set_meta("rc_display_only",true)
	return root

## Runtime exposes the retained gate indices. An Editor document instead owns
## named instances, whose first authored gate is also the first effective gate.
static func _timing_sample(assembly: Dictionary) -> Dictionary:
	var gates: Array = assembly.get("progress_checkpoints",[])
	var piece := -1
	var index := -1
	if not gates.is_empty():
		piece = int(gates[0].piece_index)
		index = int(gates[0].sample_index)
	else:
		var source: Variant = assembly.get("authoring")
		if not source is Dictionary: source = assembly.get("seed_source")
		if source is Dictionary and not source.checkpoints.is_empty():
			var first: Dictionary = source.checkpoints[0]
			for i in source.instances.size():
				if source.instances[i].id == first.piece:
					piece = i
					index = int(first.sample)
					break
		elif source == null and assembly.pieces.size()>2:
			# The native automatic selector starts halfway along runway piece 2.
			piece = 2
			index = assembly.pieces[piece].path.size()/2
	if piece<0 or piece>=assembly.pieces.size(): return {}
	var path: Array = assembly.pieces[piece].path
	return path[index] if index>=0 and index<path.size() else {}

static func _timing_gate(root: Node3D, sample: Dictionary, width: float,
		accent: Material, black: Material, white: Material) -> Node3D:
	var gate := Node3D.new()
	gate.name = "TimingGate"
	root.add_child(gate)
	gate.position = point(sample.position_cm)
	gate.basis = Basis.looking_at(point(sample.forward).normalized(),point(sample.normal).normalized())
	# The split gantry leaves the crossing visible from overhead. Its stripe
	# and both uprights share the same transform, including on banked starts.
	for side in [-1,1]:
		var x: float = (width*.5+.23)*side
		box(gate,Vector3(x,.09,0),Vector3(.38,.18,.64),black)
		box(gate,Vector3(x,.61,0),Vector3(.19,1.1,.28),accent)
		box(gate,Vector3(x,.89,0),Vector3(.23,.17,.32),black)
		box(gate,Vector3(x+side*.26,1.16,0),Vector3(.92,.21,.33),black)
		for i in 3:
			box(gate,Vector3(x+side*i*.22,1.28,0),Vector3(.13,.04,.22),white if i!=0 else accent)
	return gate

## One instanced batch for the perimeter, pit apron and grandstands. All
## offsets are outside the sampled course. Count is independent of track length.
static func _arena_detail(root: Node3D, center: Vector3, extent: Vector3, lo: Vector3,
		hi: Vector3, floor_y: float, colors: Dictionary, theme: int) -> void:
	var ink := Color("152634")
	var chalk := Color("f3e7cb")
	var accent: Color = colors.accent
	var trim: Color = colors.barrier
	var poses: Array[Transform3D] = []
	var tints := PackedColorArray()
	var block := func(at: Vector3, size: Vector3, tint: Color, yaw := 0.0) -> void:
		poses.append(Transform3D(Basis(Vector3.UP,yaw).scaled_local(size),at))
		tints.append(tint.srgb_to_linear())
	for side in [-1,1]:
		var x: float = center.x+side*(extent.x*.5-1.0)
		var z: float = center.z+side*(extent.z*.5-1.0)
		block.call(Vector3(x,floor_y+1.3,center.z), Vector3(.28,.09,extent.z-2), accent)
		block.call(Vector3(center.x,floor_y+1.3,z), Vector3(extent.x-2,.09,.28), accent)
		for station in 12:
			var p := Vector3(x-side*.4,floor_y,center.z+extent.z*(station-5.5)/13.0)
			var height := 5.8 if theme==0 else 3.4
			block.call(p+Vector3.UP*(height*.5), Vector3(.18,height,.18), ink)
			block.call(p+Vector3.UP*height, Vector3(.25,.18,2.7), chalk)
			if theme==0:
				block.call(p+Vector3.UP*3.6,Vector3(.09,2.8,2.5), Color("557381"))
				block.call(p+Vector3.UP*7.2,Vector3(.18,.16,extent.z/12.0),accent)
			else:
				block.call(p+Vector3.UP*2.5,Vector3(.12,1.35,1.7), accent if station%2 else trim)
	# Grid and service-lane paint, roofs with ribs, a separate canopy over
	# each seating bank. These details remain static even in a timed race.
	for i in 4:
		var pit := Vector3(lo.x-7,floor_y,center.z-7.5+i*5)
		block.call(pit+Vector3(0,.016,0),Vector3(5,.025,4.8),ink)
		for side in [-1,1]:
			block.call(pit+Vector3(side*2.45,.04,0),Vector3(.08,.018,4.7),accent)
			block.call(pit+Vector3(side*1.65,1.11,1.3),Vector3(.08,2.22,.08),ink)
		for rib in 6:
			block.call(pit+Vector3((rib-2.5)*.58,2.255,0),Vector3(.065,.04,3.12),chalk)
		for dash in 5:
			block.call(pit+Vector3(3.1,.02,dash-2),Vector3(.18,.025,.6),chalk)
	for i in 6:
		var stand := Vector3(hi.x+7,floor_y,center.z-12.5+i*5)
		if theme==0:
			for tier in 3:
				for seat in 7:
					var at := stand+Vector3(tier*.8,.69+tier*.6,(seat-3)*.54)
					block.call(at,Vector3(.55,.16,.42),chalk if (seat+tier+i)%4 else accent)
					block.call(at+Vector3(.24,.18,0),Vector3(.09,.42,.42),trim)
			for side in [-1,1]:
				block.call(stand+Vector3(2,1.7,1.9*side),Vector3(.1,3.4,.1),ink)
			block.call(stand+Vector3(.85,3.4,0),Vector3(2.6,.14,4.1),ink)
			block.call(stand+Vector3(-.45,3.4,0),Vector3(.1,.14,4.1),accent)
		elif theme==1:
			for tree in 3:
				var trunk := stand+Vector3(3.6+(tree%2)*1.95,0,(tree-1)*1.6)
				block.call(trunk+Vector3.UP*.85,Vector3(.25,1.7,.25),ink)
				block.call(trunk+Vector3.UP*2,Vector3(1.7,1.8,1.7),Color("395d4b"),i*.5)
				block.call(trunk+Vector3.UP*3,Vector3(1.3,1.2,1.3),Color("6d8e62"),i*.5)
		else:
			for rib in 7:
				block.call(stand+Vector3((rib-3)*.36,1.82,0),Vector3(.09,.07,2.45),accent)
			block.call(stand+Vector3(3,1.5,.75),Vector3(2.5,3,3.5),trim if i%2 else ink)
	var batch := MultiMesh.new()
	batch.transform_format = MultiMesh.TRANSFORM_3D
	batch.use_colors = true
	var cube := BoxMesh.new()
	cube.size = Vector3.ONE
	batch.mesh = cube
	batch.instance_count = poses.size()
	for i in poses.size():
		batch.set_instance_transform(i,poses[i])
		batch.set_instance_color(i,tints[i])
	var node := MultiMeshInstance3D.new()
	node.name = "Paddock"
	node.multimesh = batch
	var surface := paint(Color.WHITE)
	surface.vertex_color_use_as_albedo = true
	node.material_override = surface
	root.add_child(node)
