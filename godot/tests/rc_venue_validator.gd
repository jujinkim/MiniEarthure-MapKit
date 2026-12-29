extends SceneTree
const RENDER := preload("../chunk_renderer.gd")
const PLAN := preload("../render_memory.gd")
const DATA := preload("../chunk_data.gd")
const STAGE := preload("../track_stage.gd")
const VENUE := preload("../rc_venue.gd")
var failed := false
func check(ok: bool, message: String) -> void:
	if not ok: failed=true;push_error(message)
func _initialize() -> void: run.call_deferred()
func run() -> void:
	root.size=Vector2i(1440,900)
	for object_id: String in ["assembled-road-0","assembled-wall-1","assembled-shell-2","assembled-support-3","assembled-terrain-support-0"]:
		var key := VENUE.surface_key(object_id)
		check(not key.is_empty(),"shared track material classification "+object_id)
		check(VENUE.material(key,1).shader!=null,"shared structure material "+key)
	for seed in 3:
		var native: RefCounted = ClassDB.instantiate("MapKitBridge")
		var settings: Dictionary = JSON.parse_string(native.track_catalogue()).data.defaults
		settings.seed=seed;settings.length="short";settings.categories=["driving"]
		var file := ProjectSettings.globalize_path("user://venue-%d.memap" % seed)
		var generated: Dictionary = JSON.parse_string(native.generate_track(JSON.stringify(settings),file))
		check(generated.ok,"generated visual fixture")
		if not generated.ok: quit(1);return
		check(JSON.parse_string(native.open_package(file)).ok,"visual fixture load")
		var assembly: Dictionary = generated.data.document.assembled_track
		var runtime: Dictionary = JSON.parse_string(native.track_json()).data.assembly
		var world := Node3D.new();root.add_child(world)
		var stage := STAGE.create(native.map_bounds(),runtime);world.add_child(stage)
		check(stage.get_meta("rc_venue_theme")==seed,"seeded venue style")
		var lights:=preload("../environment_renderer.gd").new()
		world.add_child(lights)
		check(lights._in_venue(),"stadium bounce applies to its own world")
		stage.hide()
		check(not lights._in_venue(),"hidden stadium has no effect on ambient light")
		stage.show()
		var isolated:=SubViewport.new()
		isolated.own_world_3d=true
		world.add_child(isolated)
		lights.reparent(isolated)
		check(not lights._in_venue(),"preview lights never affect a second world")
		isolated.free()
		var start := STAGE.point(generated.data.document.courses[0].definition.checkpoints[0].position_cm)
		check(stage.get_node("TimingGate").position.is_equal_approx(start),"timing stripe follows first gate")
		check(STAGE.point(STAGE._timing_sample(assembly).position_cm).is_equal_approx(start),"authoring and runtime gates agree")
		var markings: ArrayMesh = stage.get_node("DirectionMarkings").mesh
		var count := markings.surface_get_array_len(0)
		check(count>32*6 and count<=preload("../circuit_paint.gd").MAX_QUADS*6,"bounded stripe and ribbon paint")
		for layer in ["RoadWear","ServiceApron"]:
			var band: MeshInstance3D=stage.get_node(layer)
			var meshes:=band.mesh.surface_get_arrays(0)
			var verts: PackedVector3Array=meshes[Mesh.ARRAY_VERTEX]
			check(not verts.is_empty() and verts.size()<=preload("../circuit_finish.gd").MAX_SEGMENTS*6,layer+" vertex budget")
			check(verts.size()==meshes[Mesh.ARRAY_TEX_UV].size(),layer+" longitudinal texture")
			for v in verts:
				check(v.is_finite(),layer+" finite mesh")
				if layer=="ServiceApron": check(v.y<float(runtime.floor.min_cm[1])*.01+.025,"apron stays below deck")
		var seats: MultiMesh = stage.get_node("Paddock").multimesh
		check(seats.instance_count>60 and seats.instance_count<=512,"bounded arena with instanced details")
		var infield:=preload("../circuit_infield.gd").new()
		var floor_y: float=runtime.floor.min_cm[1]*.01
		check(infield._survey(runtime,floor_y),"deck clearance")
		var shrubs: MultiMesh=stage.get_node("Infield").multimesh
		check(shrubs.instance_count>0 and shrubs.instance_count<=infield.MAX_COPIES,"bounded infield")
		check(shrubs.mesh.get_surface_count()==(2 if seed==0 else 1),"static beacon spill only at the indoor arena")
		var bounds:=shrubs.mesh.get_aabb()
		check(bounds.end.y<1.2 and shrubs.mesh.surface_get_array_len(0)<=240*3,"one low detail model")
		for i in shrubs.instance_count:
			var pose:=shrubs.get_instance_transform(i)
			check(infield._clear(Vector2(pose.origin.x,pose.origin.z)),"clear of every drive ribbon")
			check(is_equal_approx(pose.origin.y,floor_y),"infield grounded")
		var oversized: Array=[]
		oversized.resize(infield.MAX_SPANS+2)
		check(not preload("../circuit_infield.gd").new()._survey({"pieces":[{"path":oversized}]},floor_y),"skip a partial survey")
		var colors := VENUE.palette(seed)
		for road: Color in colors.road:
			check(absf(road.get_luminance()-colors.road[0].get_luminance())<.06,"consistent road brightness")
			check(absf(road.get_luminance()-colors.floor.get_luminance())>.075,"road separates from floor")
		var pending: Array[Node] = [stage];var nodes := 0
		while not pending.is_empty():
			var node: Node = pending.pop_back();nodes+=1
			check(not node is CollisionObject3D,"stage remains display-only")
			pending.append_array(node.get_children())
		check(nodes<180,"bounded stage nodes")
		var cells := {}
		for piece: Dictionary in assembly.pieces:
			for sample: Dictionary in piece.path:
				var pos: Array = sample.position_cm
				var window: Dictionary = JSON.parse_string(native.cell_window(pos[0],pos[2]))
				for cell: Dictionary in window.data.cells: cells[Vector2i(cell.x,cell.y)]=true
		var saw_road := false
		for cell: Vector2i in cells:
			var packed: Dictionary = native.generate_chunk_packed(cell.x,cell.y)
			check(packed.ok,"native fixture geometry")
			var presentation: Dictionary = native.with_presentation(packed.data)
			check(presentation.ok,"native presentation")
			if not presentation.ok: continue
			var chunk: Dictionary = presentation.data.chunk
			check(int(chunk.presentation.track_seed)==seed,"native seed reaches common renderer")
			var view := DATA.view(chunk)
			for i in DATA.count(view):
				if DATA.object_id(view,i).begins_with("assembled-road-"):
					saw_road=true
					check(PLAN.material_key(view,i).begins_with("rc:road:"),"road uses RC material")
			var job := RENDER.begin(chunk,world)
			while not RENDER.advance(job): pass
			check(job.error.is_empty(),"RC render completes")
		check(saw_road,"visible racing surface")
		if DisplayServer.get_name()!="headless":
			var environment := WorldEnvironment.new();environment.environment=Environment.new()
			environment.environment.background_mode=Environment.BG_COLOR
			environment.environment.background_color=Color("bdcfdf")
			environment.environment.ambient_light_source=Environment.AMBIENT_SOURCE_COLOR
			environment.environment.ambient_light_color=Color.WHITE;environment.environment.ambient_light_energy=0.65
			world.add_child(environment)
			var light := DirectionalLight3D.new();world.add_child(light);light.rotation_degrees=Vector3(-65,-25,0)
			var camera := Camera3D.new();world.add_child(camera);camera.current=true
			camera.position=Vector3(20,20,12);camera.look_at(Vector3(0,0,-16))
			camera.fov=60
			for _i in 4: await process_frame
			await RenderingServer.frame_post_draw
			var capture := OS.get_environment("RC_VENUE_CAPTURE")
			if not capture.is_empty(): root.get_texture().get_image().save_png(capture.path_join("venue-%d.png" % seed))
		world.free();await process_frame
	print("rc_venue_validator: ","FAIL" if failed else "PASS")
	quit(1 if failed else 0)
