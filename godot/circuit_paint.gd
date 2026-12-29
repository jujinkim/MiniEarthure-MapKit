extends RefCounted
## One opaque, unlit batch. Follow each ribbon independently so cuts, jump
## gaps and alternate routes never acquire a fictitious connection.
const MAX_QUADS := 1536
const CREAM := Color("fff4d9")
const INK := Color("11212b")
var _vertices := PackedVector3Array()
var _colors := PackedColorArray()

static func _point(v: Array) -> Vector3:
	return Vector3(v[0],v[1],-v[2])*.01

func _quad(a: Vector3, b: Vector3, c: Vector3, d: Vector3, color: Color) -> void:
	if _vertices.size() >= MAX_QUADS*6: return
	_vertices.append_array(PackedVector3Array([a,b,c,a,c,d]))
	for i in 6: _colors.append(color)

static func _edge(sample: Dictionary, edge: int, up: Vector3) -> Vector3:
	if sample.has("ribbon_cm"): return _point(sample.ribbon_cm[edge])
	# Ordinary sections may use a symmetric cross section in the v1 sample.
	var side := _point(sample.forward).cross(up).normalized()
	return _point(sample.position_cm)+side*float(sample.lateral_cm)*(.01 if edge else -.01)

func _paint_path(path: Array, accent: Color) -> void:
	var since_arrow := 8.0
	var station := 0.0
	for i in range(1,path.size()):
		if _vertices.size() >= MAX_QUADS*6: return
		var a: Dictionary = path[i-1]
		var b: Dictionary = path[i]
		if a.mode not in ["drive","drift"] or b.mode not in ["drive","drift"]: continue
		var up := _point(a.normal).normalized()
		var up_next := _point(b.normal).normalized()
		if minf(up.y,up_next.y)<.8: continue
		var from := _point(a.position_cm)+up*.012
		var to := _point(b.position_cm)+up_next*.012
		var length := from.distance_to(to)
		if length<.01: continue
		var heading := _point(a.forward).normalized()
		var turn := heading.signed_angle_to(_point(b.forward).normalized(),Vector3.UP)
		var corner := absf(turn)/length > .085
		var half := minf(float(a.lateral_cm),float(b.lateral_cm))*.01
		station+=length
		since_arrow+=length
		for edge in 2:
			var start := _edge(a,edge,up)+up*.012
			var end := _edge(b,edge,up_next)+up_next*.012
			var inward := (from-start).normalized()
			var finish := (to-end).normalized()
			var apex := corner and ((turn>0.0)==(edge==0))
			var inset := minf(half*.26,.19 if apex else .074)
			# Pale edge paint with thicker alternating blocks on the inside.
			_quad(start+inward*.035, end+finish*.035, end+finish*inset, start+inward*inset,
				accent if apex and int(station*1.6)%2==0 else CREAM)
			if apex:
				_quad(start+inward*(inset+.022),end+finish*(inset+.022),
					end+finish*(inset+.052),start+inward*(inset+.052),accent)
		if since_arrow<8.0 or half<.6: continue
		# A small double chevron reads from an overhead camera without hiding
		# the vehicle or covering the edges on narrow sections.
		var side := heading.cross(up).normalized()
		var tip := from+heading*.17
		for row in 2:
			for sign_x in [-1,1]:
				var wing: Vector3 = tip+side*.27*sign_x-heading*.17
				_quad(tip,wing,wing-heading*.074,tip-heading*.074,accent if row==0 else CREAM)
			tip-=heading*.19
		since_arrow=0.0

func _timing_stripe(start: Transform3D, width: float) -> void:
	var across := start.basis.x*(width/16.0)
	var deep := start.basis.z*minf(.18,width/16.0)
	for row in 2:
		for col in 16:
			var p := start.origin+start.basis.y*.023+across*(col-8)+deep*(row-1)
			_quad(p,p+across,p+across+deep,p+deep,CREAM if (row+col)%2==0 else INK)

func build(root: Node3D, assembly: Dictionary, accent: Color, gate: Node3D, width: float) -> void:
	if gate!=null: _timing_stripe(gate.transform,width)
	for piece: Dictionary in assembly.pieces:
		if _vertices.size() >= MAX_QUADS*6: break
		_paint_path(piece.path,accent)
		if piece.has("alternate_path"): _paint_path(piece.alternate_path,accent)
	if _vertices.is_empty(): return
	var arrays := []
	arrays.resize(Mesh.ARRAY_MAX)
	arrays[Mesh.ARRAY_VERTEX] = _vertices
	arrays[Mesh.ARRAY_COLOR] = _colors
	var mesh := ArrayMesh.new()
	mesh.add_surface_from_arrays(Mesh.PRIMITIVE_TRIANGLES,arrays)
	var ink := StandardMaterial3D.new()
	ink.cull_mode = BaseMaterial3D.CULL_DISABLED
	ink.shading_mode = BaseMaterial3D.SHADING_MODE_UNSHADED
	ink.vertex_color_use_as_albedo = true
	ink.vertex_color_is_srgb = true
	var node := MeshInstance3D.new()
	node.name = "DirectionMarkings"
	node.mesh = mesh
	node.material_override = ink
	node.cast_shadow = GeometryInstance3D.SHADOW_CASTING_SETTING_OFF
	root.add_child(node)
