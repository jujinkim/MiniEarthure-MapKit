extends RefCounted
## Low scenery on the arena floor, well below the racing surface. A single
## mesh is repeated along clear verges. A path over the survey budget skips
## the entire batch so an unexamined ribbon can never be treated as empty.
const SHADER := preload("./infield.gdshader")
const MAX_SPANS := 768
const MAX_PROBES := 144
const MAX_COPIES := 64
const CLEARANCE := 4.65
const PLATE := [Vector2(1,.73),Vector2(.79,1),Vector2(-.79,1),Vector2(-1,.73),
	Vector2(-1,-.73),Vector2(-.79,-1),Vector2(.79,-1),Vector2(1,-.73)]
var _begins:=PackedVector2Array()
var _ends:=PackedVector2Array()
var _positions:=PackedVector3Array()
var _normals:=PackedVector3Array()
var _inks:=PackedColorArray()

static func _flat(sample: Dictionary) -> Vector2:
	return Vector2(sample.position_cm[0],-sample.position_cm[2])*.01

func _survey(assembly: Dictionary, floor_y: float) -> bool:
	for piece: Dictionary in assembly.pieces:
		for name in ["path","alternate_path"]:
			var path: Array=piece.get(name,[])
			if path.size()+_begins.size()>MAX_SPANS+1: return false
			for i in path.size():
				var sample: Dictionary=path[i]
				if sample.position_cm[1]*.01-floor_y<1.6 or sample.lateral_cm>135: return false
				if i==0 or _flat(sample).is_equal_approx(_flat(path[i-1])): continue
				_begins.append(_flat(path[i-1]))
				_ends.append(_flat(sample))
	return not _begins.is_empty()

func _clear(at: Vector2) -> bool:
	for i in _begins.size():
		var closest:=Geometry2D.get_closest_point_to_segment(at,_begins[i],_ends[i])
		if at.distance_squared_to(closest)<CLEARANCE*CLEARANCE: return false
	return true

func _scatter(seed: int, floor_y: float, bounds: Rect2, pits: Rect2, stands: Rect2, tech: bool) -> Array[Transform3D]:
	var placements: Array[Transform3D]=[]
	var rng:=RandomNumberGenerator.new()
	rng.seed=seed
	var remaining:=1.8
	var probes:=0
	for i in _begins.size():
		var axis:=_ends[i]-_begins[i]
		var distance:=axis.length()
		var along:=axis.normalized()
		while remaining<distance:
			if probes>=MAX_PROBES or placements.size()>=MAX_COPIES: return placements
			var side:=1.0 if probes%2==0 else -1.0
			var at:=_begins[i]+along*remaining+along.orthogonal()*side*rng.randf_range(4.85,5.85)
			remaining+=rng.randf_range(2.6,4.1)
			probes+=1
			if not bounds.has_point(at) or pits.has_point(at) or stands.has_point(at) or not _clear(at): continue
			var available:=true
			var origin:=Vector3(at.x,floor_y,at.y)
			for placed in placements:
				if placed.origin.distance_squared_to(origin)<8.4:
					available=false
					break
			if not available: continue
			var yaw: float=-along.angle() if tech else rng.randf_range(0.0,TAU)
			var scale:=rng.randf_range(.74,1.0)
			var depth:=scale if tech else rng.randf_range(.62,1.0)
			var basis:=Basis(Vector3.UP,yaw).scaled_local(Vector3(scale,rng.randf_range(.70,1.16),depth))
			placements.append(Transform3D(basis,origin))
		remaining-=distance
	return placements

func _triangle(a: Vector3, b: Vector3, c: Vector3, paint: Color) -> void:
	var n:=(c-a).cross(b-a).normalized()
	var linear:=paint.srgb_to_linear()
	_positions.append_array(PackedVector3Array([a,b,c]))
	for i in 3:
		_normals.append(n)
		_inks.append(linear)

## A stack of elliptical or bevelled rings, with a separate colour per tier.
func _stack(base: Vector3, span: Vector2, rings: Array, palette: Array, sides:=7, plate:=false) -> void:
	var prior:=PackedVector3Array()
	for tier in rings.size():
		var row: Vector2=rings[tier]
		var outline:=PackedVector3Array()
		for i in sides:
			var direction: Vector2=PLATE[i] if plate else Vector2.from_angle(TAU*i/sides+tier*.16)
			var offset:=direction*span*row.x
			outline.append(base+Vector3(offset.x,row.y,offset.y))
		if tier>0:
			for i in sides:
				_triangle(prior[i-1],prior[i],outline[i],palette[tier-1])
				_triangle(prior[i-1],outline[i],outline[i-1],palette[tier-1])
		prior=outline
	for i in range(2,sides):
		_triangle(prior[0],prior[i-1],prior[i],palette[-1])

func _beacons() -> void:
	var ink:=Color("12202c")
	var rim:=Color("285261")
	_stack(Vector3.ZERO,Vector2(1.17,.54),[Vector2(1,0),Vector2(.96,.11),Vector2(.9,.17)],[ink,rim,ink],8,true)
	for i in 3:
		var glow:=Color("8cffef") if i!=1 else Color("ffd69b")
		glow.a=0.0 # vertex alpha is the inverse lamp mask
		var base:=Vector3((i-1)*.64,.16,0)
		_stack(base,Vector2(.235,.37),[Vector2(1,0),Vector2(.96,.23),Vector2(.77,.32)],[rim,ink,glow],8,true)

func _garden() -> void:
	var turf:=Color("374f39")
	_stack(Vector3.ZERO,Vector2(1.24,.79),[Vector2(1,0),Vector2(.92,.07)],[turf,turf],9)
	for i in 3:
		var base:=Vector3((i-1)*.63,.04,.16 if i==1 else -.11)
		var height: float=[.64,1.06,.48][i]
		_stack(base,Vector2(.53,.49),[Vector2(.79,0),Vector2(1,height*.47),Vector2(.58,height*.90),Vector2(.24,height)],
			[Color("254a3a"),Color("396946"),Color("6a934d"),Color("99af5b")],7)
	for i in 4:
		_stack(Vector3(-.46+i*.31,.07,.52),Vector2(.115,.11),
			[Vector2(.78,0),Vector2(1,.24)],[turf,Color("f0b249") if i%2 else Color("fff1bd")],4)

func _rockery() -> void:
	_stack(Vector3.ZERO,Vector2(1.27,.76),[Vector2(1,0),Vector2(.92,.07)],[Color("78412d"),Color("824935")],8)
	for i in 3:
		var base:=Vector3((i-1)*.64,.04,.13 if i==1 else -.17)
		var h: float=[.35,.89,.56][i]
		_stack(base,Vector2(.52,.57),[Vector2(1,0),Vector2(.89,h*.38),Vector2(.9,h*.50),Vector2(.76,h*.82),Vector2(.55,h)],
			[Color("894027"),Color("b86437"),Color("97412a"),Color("c97542"),Color("eeac68")],6)
	for i in 9:
		var base:=Vector3(-.51,.07,.44)
		var ray:=Vector3(cos(i*2.4),0,sin(i*2.4))
		var arm:=ray.cross(Vector3.UP)*.12
		var tip:=base+ray*(.23+.13*(i%2))+Vector3.UP*(.56-.10*(i%3))
		_triangle(base-arm,base+arm,tip,Color("9f9a4a") if i%2 else Color("676c42"))

func _add_spill(mesh: ArrayMesh) -> void:
	# Both emitter and spill use the same transforms, without live light slots.
	var arrays:=[]
	arrays.resize(Mesh.ARRAY_MAX)
	var a:=Vector3(-2.1,.008,-1.58)
	var b:=Vector3(2.1,.008,-1.58)
	var c:=Vector3(2.1,.008,1.58)
	var d:=Vector3(-2.1,.008,1.58)
	arrays[Mesh.ARRAY_VERTEX]=PackedVector3Array([a,b,c,a,c,d])
	mesh.add_surface_from_arrays(Mesh.PRIMITIVE_TRIANGLES,arrays)
	var material:=ShaderMaterial.new()
	material.shader=preload("./infield_spill.gdshader")
	mesh.surface_set_material(1,material)

func build(root: Node3D, assembly: Dictionary, floor_y: float, center: Vector3, extent: Vector3, lo: Vector3, hi: Vector3) -> void:
	if not _survey(assembly,floor_y): return
	var seed:=int(assembly.settings.seed)
	var theme:=preload("./rc_venue.gd").theme(seed)
	var half:=Vector2(extent.x,extent.z)*.5
	var bounds:=Rect2(Vector2(center.x,center.z)-half,half*2).grow(-3.6)
	# Include the service lane and the widest seating and landscaping bank.
	var pits:=Rect2(lo.x-9.5,center.z-10,5.9,20).grow(1.4)
	var stands:=Rect2(hi.x+5,center.z-15,9,30).grow(1.4)
	var poses:=_scatter(seed,floor_y,bounds,pits,stands,theme==0)
	if poses.is_empty(): return
	match theme:
		0: _beacons()
		1: _garden()
		2: _rockery()
	var arrays:=[]
	arrays.resize(Mesh.ARRAY_MAX)
	arrays[Mesh.ARRAY_VERTEX]=_positions
	arrays[Mesh.ARRAY_NORMAL]=_normals
	arrays[Mesh.ARRAY_COLOR]=_inks
	var mesh:=ArrayMesh.new()
	mesh.add_surface_from_arrays(Mesh.PRIMITIVE_TRIANGLES,arrays)
	var instances:=MultiMesh.new()
	instances.transform_format=MultiMesh.TRANSFORM_3D
	instances.mesh=mesh
	instances.instance_count=poses.size()
	for i in poses.size(): instances.set_instance_transform(i,poses[i])
	var batch:=MultiMeshInstance3D.new()
	batch.name="Infield"
	batch.multimesh=instances
	var material:=ShaderMaterial.new()
	material.shader=SHADER
	mesh.surface_set_material(0,material)
	if theme==0: _add_spill(mesh)
	root.add_child(batch)
