extends RefCounted
## Two small batches fitted to the v1 driving ribbons. The apron sits on the
## floor and tyre wear lies just above the driving deck. Each quad spans one pair of adjacent samples.
const PAINT := preload("./circuit_paint.gd")
const MAX_SEGMENTS := 768
const TROUGHS := preload("./circuit_apron.gdshader")
const RUBBER := preload("./circuit_rubber.gdshader")

class Strip extends RefCounted:
	var points := PackedVector3Array()
	var uv := PackedVector2Array()
	var normals := PackedVector3Array()

	func add(a: Vector3, b: Vector3, c: Vector3, d: Vector3, start: float, end: float,
			n: Vector3, m: Vector3, x0 := -1.0, x1 := 1.0) -> void:
		points.append_array(PackedVector3Array([a,b,c,a,c,d]))
		normals.append_array(PackedVector3Array([n,n,m,n,m,m]))
		uv.append_array(PackedVector2Array([Vector2(x0,start),Vector2(x1,start),Vector2(x1,end),
			Vector2(x0,start),Vector2(x1,end),Vector2(x0,end)]))

	func mount(root: Node3D, title: String, shader: Shader, tints := {}) -> void:
		if points.is_empty(): return
		var arrays := []
		arrays.resize(Mesh.ARRAY_MAX)
		arrays[Mesh.ARRAY_VERTEX] = points
		arrays[Mesh.ARRAY_NORMAL] = normals
		arrays[Mesh.ARRAY_TEX_UV] = uv
		var mesh:=ArrayMesh.new()
		mesh.add_surface_from_arrays(Mesh.PRIMITIVE_TRIANGLES,arrays)
		var material:=ShaderMaterial.new()
		material.shader=shader
		for key: String in tints: material.set_shader_parameter(key,tints[key])
		var display:=MeshInstance3D.new()
		display.name=title
		display.mesh=mesh
		display.material_override=material
		display.cast_shadow=GeometryInstance3D.SHADOW_CASTING_SETTING_OFF
		root.add_child(display)

static func build(root: Node3D, assembly: Dictionary, colors: Dictionary, floor_y: float, arena: bool) -> void:
	var apron:=Strip.new()
	var rubber:=Strip.new()
	var station:=0.0
	for piece: Dictionary in assembly.pieces:
		if rubber.points.size()>=MAX_SEGMENTS*6: break
		var path: Array=piece.path
		for i in range(1,path.size()):
			if rubber.points.size()>=MAX_SEGMENTS*6: break
			var a: Dictionary=path[i-1]
			var b: Dictionary=path[i]
			if a.mode not in ["drive","drift"] or b.mode not in ["drive","drift"]: continue
			var from:=PAINT._point(a.position_cm)
			var to:=PAINT._point(b.position_cm)
			var length:=from.distance_to(to)
			if length<.02 or length>5.0: continue
			var first:=station
			station+=length
			var n:=PAINT._point(a.normal).normalized()
			var m:=PAINT._point(b.normal).normalized()
			if minf(n.y,m.y)<.85: continue
			var left:=PAINT._edge(a,0,n)
			var right:=PAINT._edge(a,1,n)
			var left_end:=PAINT._edge(b,0,m)
			var right_end:=PAINT._edge(b,1,m)
			if (right-left).dot(right_end-left_end)<=.05: continue
			# On transitions into a bank, approximate the bilinear surface
			# laterally too. A single flat quad cuts through the raised side.
			var twist:=absf(((right-left)-(right_end-left_end)).dot((n+m).normalized()))
			var slices:=clampi(ceili(twist/.034),1,8)
			if rubber.points.size()+slices*6>MAX_SEGMENTS*6: break
			const LIFT:=.022
			for k in slices:
				var u:=float(k)/slices
				var v:=float(k+1)/slices
				rubber.add(left.lerp(right,u)+n*LIFT,left.lerp(right,v)+n*LIFT,
					left_end.lerp(right_end,v)+m*LIFT,left_end.lerp(right_end,u)+m*LIFT,
					first,station,n,m,u*2.0-1.0,v*2.0-1.0)
			if not arena or minf(from.y,to.y)<floor_y+.28: continue
			var across:=(right-left).slide(Vector3.UP)
			var across_end:=(right_end-left_end).slide(Vector3.UP)
			var start_offset:=across.normalized()*minf(3.45,across.length()*.5+2.25)
			var end_offset:=across_end.normalized()*minf(3.45,across_end.length()*.5+2.25)
			# Keep the inner edge from folding inside a tight hairpin.
			var width_limit:=length/maxf(.01,across.normalized().distance_to(across_end.normalized()))*.86
			start_offset=start_offset.limit_length(width_limit)
			end_offset=end_offset.limit_length(width_limit)
			from.y=floor_y+.013
			to.y=from.y
			apron.add(from-start_offset,from+start_offset,to+end_offset,to-end_offset,first,station,Vector3.UP,Vector3.UP)
	rubber.mount(root,"RoadWear",RUBBER)
	apron.mount(root,"ServiceApron",TROUGHS,{"floor_tint":colors.floor,"accent":colors.accent,"trim":colors.barrier})
