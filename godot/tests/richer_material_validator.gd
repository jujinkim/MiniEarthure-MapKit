extends SceneTree
const MATERIALS := preload("../environment_materials.gd")
const CACHE := preload("../render_resource_cache.gd")
const QUALITY := preload("../display_quality.gd")
var failed := false
class Lease extends RefCounted:
	var bytes: int
	var refs: Array[WeakRef] = []
	var sealed := false
	func _init(amount: int) -> void: bytes=amount
	func track(value: Object) -> void: refs.append(weakref(value))
	func seal() -> void: sealed=true
	func retired() -> bool: return sealed and refs.all(func(r): return r.get_ref()==null)
func check(value: bool, label: String) -> void:
	if not value: failed=true;push_error(label)
func _initialize() -> void: run.call_deferred()
func run() -> void:
	var denied := CACHE.new(func(_bytes): return null)
	denied.environment_profile={"lights":[]}
	check(denied.environment_context()==null and denied.bytes()==0,"denial allocates no tiles or context")
	denied.shutdown()
	var phased := CACHE.new(func(bytes): return Lease.new(bytes))
	phased.environment_profile={"lights":[]}
	check(phased.begin_environment() and phased._environment.tiles.is_empty(),"streaming admission allocates no tile uploads")
	check(not phased.prepare_environment() and phased._environment.tile_image!=null,"one step decodes one tile")
	check(phased.environment_context()==null and phased._environment.tiles.is_empty(),"observer cannot synchronously finish partial preparation")
	phased.shutdown()
	for i in 3: await process_frame
	check(phased.bytes()==0,"partial tile cancellation retires decoded image and shared lease")
	var cache := CACHE.new(func(bytes): return Lease.new(bytes))
	cache.environment_profile={"lights":[]}
	var context: RefCounted=cache.environment_context()
	check(context!=null and cache.bytes()==MATERIALS.MEMORY_BYTES,"shared texture charge before materialization")
	check(context.tiles.size()==10,"ten common 256px packed tiles")
	check(MATERIALS.TILE_KINDS.size()==15 and MATERIALS.FACADE_LAYERS.size()==QUALITY.FACADE_TILE_LAYERS and MATERIALS.TILE_KINDS.slice(10)==MATERIALS.FACADE_LAYERS.map(func(layer): return "facade:"+layer) and MATERIALS.MEMORY_BYTES==QUALITY.tile_bytes(256,MATERIALS.TILE_KINDS.size()),"context charge counts ten racing tiles and five facade layers")
	var facades: Texture2DArray=context.facades
	check(facades!=null and facades.get_layers()==5 and facades.get_width()==256 and facades.get_height()==256 and facades.has_mipmaps(),"five 256px mipmapped facade relief layers")
	for layer: String in MATERIALS.FACADE_LAYERS:
		for size in [128,256]:
			var path:=(MATERIALS as Script).resource_path.get_base_dir().path_join("textures/facade/"+("" if size==256 else str(size)+"/")+layer+".png")
			var source:=Image.load_from_file(ProjectSettings.globalize_path(path))
			check(source!=null and source.get_width()==size and source.get_height()==size,"facade tile %s at %d px"%[layer,size])
	facades=null
	check(not context.tiles.has("facade:brick"),"facade layers never bind as racing detail tiles")
	check(not ("signs" in context) and MATERIALS.MEMORY_BYTES==1048576+15*256*256*24,"storefront signs are procedural: no sign atlas is loaded or charged")
	surface_factory_quality(context)
	surface_grit_binding(cache,context)
	var source:=StandardMaterial3D.new()
	var picture:=Image.create(128,128,false,Image.FORMAT_RGBA8);picture.fill(Color(.5,.5,1,1))
	var bitmap:=ImageTexture.create_from_image(picture)
	source.albedo_texture=bitmap;source.normal_enabled=true;source.normal_texture=bitmap
	source.normal_scale=.43;source.ao_enabled=true;source.ao_texture=bitmap;source.ao_texture_channel=BaseMaterial3D.TEXTURE_CHANNEL_BLUE
	source.ao_on_uv2=true;source.ao_light_affect=.7
	source.roughness_texture=bitmap;source.roughness_texture_channel=BaseMaterial3D.TEXTURE_CHANNEL_GREEN
	source.metallic_texture=bitmap;source.metallic_texture_channel=BaseMaterial3D.TEXTURE_CHANNEL_RED
	source.uv1_scale=Vector3(2,3,1);source.uv1_offset=Vector3(.2,.3,0)
	var styled: ShaderMaterial=context.surface_material(source,0)
	var disabled_normal := StandardMaterial3D.new()
	disabled_normal.normal_texture = bitmap
	var no_normal: ShaderMaterial = context.surface_material(disabled_normal, 0)
	check(no_normal.shader == context.shader and styled.shader == context.normal_shader and styled.shader != no_normal.shader and
		styled.shader.code.begins_with("#define MAPKIT_TANGENT_NORMAL"),
		"only enabled normal maps select the shared tangent shader")
	disabled_normal = null
	no_normal = null
	for slot: String in ["albedo","normal","ao","roughness","metallic"]:
		check(styled.get_shader_parameter(slot+"_texture")==bitmap,slot+" original texture retained")
	check(styled.get_shader_parameter("normal_strength")==source.normal_scale,"normal scale")
	check(styled.get_shader_parameter("ao_channel")==Vector4(0,0,1,0) and styled.get_shader_parameter("ao_uv2"),"AO channel and UV2")
	check(styled.get_shader_parameter("roughness_channel")==Vector4(0,1,0,0) and styled.get_shader_parameter("metallic_channel")==Vector4(1,0,0,0),"packed GLB channels")
	check(styled.get_shader_parameter("uv_scale")==source.uv1_scale,"UV scale survives weather wrapper")
	var pending_source: StandardMaterial3D=source.duplicate()
	var pending_material: ShaderMaterial=context.import_surface(pending_source,0,{})
	check(pending_material.shader==null and pending_material.get_meta("mapkit_pending_surface",false),"import snapshots bitmap bindings before shader activation")
	for slot: String in ["albedo","normal","ao","roughness","metallic"]:
		check(pending_material.get_shader_parameter(slot+"_texture")==bitmap,"deferred "+slot+" preserves texture identity")
	for parameter in ["normal_strength","ao_channel","ao_uv2","ao_light_affect","roughness_channel","metallic_channel","uv_scale","uv_offset"]:
		check(pending_material.get_shader_parameter(parameter)==styled.get_shader_parameter(parameter),"deferred parameter preserved: "+parameter)
	check(context.surface_material(pending_source,0)==pending_material and pending_material.shader==styled.shader,"ordinary cached access activates the same pending binding")
	check(not pending_material.has_meta("mapkit_pending_surface"),"activated source has no pending marker")
	pending_source=null;pending_material=null
	var texture_lease:=Lease.new(128*128*24)
	CACHE._track_material(texture_lease,styled)
	check(texture_lease.refs.size()==6,"all five bitmap slots participate in lifetime accounting")
	var plain:=StandardMaterial3D.new();plain.resource_name="mk_brick"
	var tile_material: ShaderMaterial=context.surface_material(plain,0,true)
	var other:=StandardMaterial3D.new();other.resource_name="mk_brick"
	var tile_other: ShaderMaterial=context.surface_material(other,0)
	check(tile_material.get_shader_parameter("detail_tile")==tile_other.get_shader_parameter("detail_tile"),"templates share tile identity")
	context.update(72000,.8,.3,-.2,1080)
	check(is_equal_approx(context.pixels.get_pixel(0,0).r,.8),"weather remains shared")
	# Actual import tests the material names, metre UVs and night-window binding.
	var path: String=get_script().resource_path.get_base_dir().path_join("../../assets/richer-library/assets/shop-0.glb")
	var bytes:=FileAccess.get_file_as_bytes(path)
	var assets={"shop":{"path":"shop.glb","bytes":bytes,"material_json":"null","content_hash":bytes.hex_encode().sha256_text(),"memory_bytes":4194304}}
	var asset_denied := CACHE.new(func(_amount): return null)
	check(asset_denied.claim("shop",assets).is_empty() and asset_denied.entries.is_empty(),"admission denial creates no template or occluder")
	asset_denied.shutdown()
	await partial_occluder_cancel(assets)
	cache.environment_profile={"lights":[{"asset_id":"shop","window_materials":[4],"bulb_materials":[]}]}
	var key: String=cache.claim("shop",assets)
	var shared_key: String=cache.claim("shop",assets)
	check(shared_key==key,"simultaneous cells share the preparation claim")
	check(not cache.prepare_template(key,"shop",assets),"import yields before LOD/material/GPU preparation")
	var stages := []
	while cache.entries[key].stage != "done":
		stages.append(cache.entries[key].stage)
		cache.prepare_template(key,"shop",assets)
	var template: Node3D=cache.template(key,"shop",assets)
	check(stages.has("lod") and stages.has("materials") and stages.has("occluder") and cache.imports==1,"LOD, styling and occluder preparation use separate admitted steps")
	var preparation: Dictionary=cache.diagnostics().preparation_usec
	cache.release(shared_key)
	check(cache.template(key,"shop",assets)==template and cache.imports==1,"second consumer reuses prepared resources")
	check(cache.diagnostics().preparation_usec==preparation,"second consumer does not repeat derived preparation")
	check(template!=null,"actual GLB imports with shared textured materials")
	var held_shape: ArrayOccluder3D
	var template_bytes: int=cache.entries[key].bytes
	if template!=null:
		var pending: Array[Node]=[template];var details:=0
		while not pending.is_empty():
			var node: Node=pending.pop_back()
			if node is MeshInstance3D:
				check(node.mesh.has_meta("mapkit_occluder_preparation"),"every styled template mesh has a prepared result")
				var occluder := QUALITY.occluder(node.mesh,null)
				var reference := QUALITY._occluder_shape(node.mesh)
				check((occluder==null)==(reference==null),"actual GLB CPU preparation preserves empty/nonempty occlusion")
				if occluder!=null:
					check(reference!=null and occluder.occluder.vertices==reference.vertices and occluder.occluder.indices==reference.indices,"actual compressed GLB keeps exact post-LOD occluder geometry")
					held_shape=occluder.occluder
					occluder.free()
				for i in node.mesh.get_surface_count():
					var mat: Material=node.mesh.surface_get_material(i)
					if mat is ShaderMaterial and mat.get_shader_parameter("detail_enabled"): details+=1
			pending.append_array(node.get_children())
		check(details>=3,"GLB material roles select brick/wood/stone shared tiles")
	check(held_shape!=null,"fixture lends a standalone occluder resource")
	# Compile both textured wrapper and urban shader on the real renderer.
	var mesh:=MeshInstance3D.new();mesh.mesh=BoxMesh.new();mesh.material_override=styled;root.add_child(mesh)
	var camera:=Camera3D.new();camera.position=Vector3(0,1,3);root.add_child(camera);camera.look_at(Vector3.ZERO)
	var road:=MeshInstance3D.new();road.mesh=PlaneMesh.new();road.position.y=-.6;root.add_child(road)
	var road_material:=ShaderMaterial.new();road_material.shader=cache.urban_shader();context.bind_detail(road_material,"asphalt");road.material_override=road_material
	for i in 4: await process_frame
	mesh.free();road.free();camera.free();road_material=null
	var held_tile: Texture2D=tile_material.get_shader_parameter("detail_tile")
	var held_source:=StandardMaterial3D.new();held_source.resource_name="mk_leaf"
	var held_pending: ShaderMaterial=context.import_surface(held_source,0,{})
	held_source=null
	cache.release(key);cache.release(key);cache.shutdown()
	context=null;styled=null;tile_material=null;tile_other=null;template=null;source=null;plain=null;other=null;bitmap=null;picture=null
	for i in 6: await process_frame
	check(cache.bytes()==MATERIALS.MEMORY_BYTES+template_bytes,"borrowed tile and occluder retain their independent shared leases")
	held_tile=null
	for i in 6: await process_frame
	check(cache.bytes()==MATERIALS.MEMORY_BYTES+template_bytes,"pending surface and standalone occluder retain independent leases")
	held_shape=null
	for i in 3: await process_frame
	check(cache.bytes()==MATERIALS.MEMORY_BYTES and held_pending.shader==null,"last unpublished surface borrower retains the context without shader activation")
	held_pending=null
	for i in 3: await process_frame
	check(cache.bytes()==0,"last shared borrower releases the complete charge")
	print("richer_material_validator: ","FAIL" if failed else "PASS")
	quit(1 if failed else 0)

func surface_factory_quality(context: RefCounted) -> void:
	var saved := QUALITY.current
	for level in 3:
		QUALITY.current = QUALITY.profile(level)
		for kind: String in ["brick","grass","leaf","unclassified"]:
			var source := StandardMaterial3D.new();source.resource_name = "mk_"+kind
			var direct: ShaderMaterial = context.generated_material(source.albedo_color,kind)
			var wrapped: ShaderMaterial = context.surface_material(source,0)
			var pending: ShaderMaterial = context.import_surface(source,0,{"window_materials":[0]})
			var label := "%s/%d"%[kind,level]
			check(pending.shader == null and pending.get_meta("mapkit_pending_surface",false),label+" GLB binding stays unpublished")
			for material: ShaderMaterial in [direct,wrapped,pending]:
				check_surface_quality(material,level,label+" initial factory")
				check(material.get_meta("mapkit_surface",false) and material.get_meta("mapkit_opaque",false),label+" finished opaque surface")
				check(material.get_meta("mapkit_vegetation",false) == (kind == "leaf") and material.get_shader_parameter("vegetation") == (kind == "leaf"),label+" leaf role")
				check(material.get_shader_parameter("terrain_surface") == (kind == "grass"),label+" terrain role")
				check(material.get_meta("mapkit_detail",false) == context.tiles.has(kind),label+" detail metadata")
				if context.tiles.has(kind):
					check(material.get_shader_parameter("detail_enabled") == true and material.get_shader_parameter("detail_tile") == context.tiles[kind],label+" detail texture identity")
					check(material.get_shader_parameter("detail_scale") == (.75 if kind == "brick" else 1.0),label+" detail scale")
			check(context.surface_material(source,0) == wrapped,label+" ordinary identity cache")
			check(context.surface_material(source,1) == pending and pending.shader == direct.shader and not pending.has_meta("mapkit_pending_surface"),label+" activates cached GLB binding")
			check_surface_quality(pending,level,label+" activated GLB")
			check(pending.get_shader_parameter("lighting_role") == 1,label+" GLB window role")
			for material: ShaderMaterial in [direct,wrapped,pending]:
				material.set_shader_parameter("detail_quality",-7)
				material.set_shader_parameter("wind_strength",-7.0)
				material.set_shader_parameter("base_color",Color.RED)
				QUALITY.apply_material(material,QUALITY.active())
				check_surface_quality(material,level,label+" same-preset repair")
				QUALITY.apply_material(material,QUALITY.profile((level+1)%3))
				check_surface_quality(material,(level+1)%3,label+" live quality")
				check(material.get_shader_parameter("base_color") == Color.RED,label+" quality preserves appearance edits")
		var detail_only := ShaderMaterial.new()
		context.bind_detail(detail_only,"brick")
		check(detail_only.get_shader_parameter("detail_quality") == level,"standalone bind_detail applies active quality")
	var transparent := StandardMaterial3D.new();transparent.resource_name = "mk_leaf"
	transparent.transparency = BaseMaterial3D.TRANSPARENCY_ALPHA
	check(context.surface_material(transparent,0) == transparent and context.import_surface(transparent,0,{}) == transparent,"transparent factory passthrough")
	QUALITY.current = saved

## Voxel ground grain (surface_grit): off on every tier, bound and clamped on
## surface materials only, and reaching distant terrain both when its job binds
## the active profile and through the quality-target group afterwards.
class DistantGeometry extends RefCounted:
	func view() -> Dictionary:
		return {"vertices":PackedVector3Array([Vector3(0,2,0),Vector3(4,2,0),Vector3(0,2,4)]),
			"normals":PackedVector3Array([Vector3.UP,Vector3.UP,Vector3.UP]),
			"colors":PackedColorArray([Color(.5,.45,.35),Color(.5,.45,.35),Color(.5,.45,.35)]),
			"light_data":PackedVector2Array([Vector2(0,-1),Vector2(0,-1),Vector2(0,-1)])}
func surface_grit_binding(cache: RefCounted, context: RefCounted) -> void:
	var saved := QUALITY.current
	for level in 3: check(float(QUALITY.profile(level).surface_grit) == 0.0,"voxel grain off on tier %d"%level)
	QUALITY.current = {}
	var earth: ShaderMaterial = context.generated_material(Color(.5,.45,.35),"grass")
	check(earth.get_shader_parameter("surface_grit") == 0.0,"new terrain material binds the grain off")
	var on := QUALITY.profile(1)
	for pair in [[1.0,1.0],[0.5,0.5],[3.0,1.0],[-1.0,0.0]]:
		on.surface_grit = pair[0]
		QUALITY.apply_material(earth,on)
		var bound: Variant = earth.get_shader_parameter("surface_grit")
		check(bound is float and is_equal_approx(bound,pair[1]),"grain %.1f binds as %.1f"%pair)
	var missing := QUALITY.profile(1); missing.erase("surface_grit")
	QUALITY.apply_material(earth,missing)
	check(earth.get_shader_parameter("surface_grit") == 0.0,"a profile without the key turns the grain off")
	var road := ShaderMaterial.new(); road.shader = cache.urban_shader(); context.bind_detail(road,"asphalt")
	on.surface_grit = 1.0
	QUALITY.apply_material(road,on)
	check(road.get_shader_parameter("surface_grit") == null,"roads and sidewalks never take the grain")
	var parent := Node3D.new(); root.add_child(parent)
	var lease := Lease.new(0)
	var viewport_state := [root.scaling_3d_scale,root.use_occlusion_culling]
	QUALITY.apply(root,on)
	var job: Dictionary = preload("../distant_renderer.gd").begin({"geometry":DistantGeometry.new()},parent,lease,cache)
	while not preload("../distant_renderer.gd").advance(job): pass
	var distant: MeshInstance3D = job.root.get_child(0) if job.root.get_child_count() == 1 else null
	var far: ShaderMaterial = distant.material_override if distant != null and distant.material_override is ShaderMaterial else null
	check(far != null and far.get_shader_parameter("distant") == true and far.get_meta("mapkit_surface",false),"distant terrain uses the surface shader")
	if far != null:
		check(far.get_shader_parameter("surface_grit") == 1.0,"a distant job binds the Client's current grain")
		on.surface_grit = 0.0
		QUALITY.apply(root,on)
		check(far.get_shader_parameter("surface_grit") == 0.0,"distant terrain follows the grain switch through the quality targets")
	preload("../distant_renderer.gd").cancel(job)
	parent.free()
	root.scaling_3d_scale = viewport_state[0]; root.use_occlusion_culling = viewport_state[1]
	QUALITY.current = saved

func check_surface_quality(material: ShaderMaterial, level: int, label: String) -> void:
	check(material.get_shader_parameter("detail_quality") == level,label+" detail quality")
	check(material.get_shader_parameter("surface_effect_distance") == QUALITY.profile(level).surface_effect_distance,label+" imported/generated effects distance")
	check(material.get_shader_parameter("wind_strength") == float(QUALITY.profile(level).vegetation_motion),label+" wind quality")

func partial_occluder_cancel(assets: Dictionary) -> void:
	for finish_shape in [false,true]:
		var cache := CACHE.new(func(bytes): return Lease.new(bytes))
		var key: String=cache.claim("shop",assets)
		var shared: String=cache.claim("shop",assets)
		while cache.entries[key].stage not in ["occluder","done"]:
			cache.prepare_template(key,"shop",assets)
		check(cache.entries[key].stage=="occluder","fixture reaches staged occluder preparation")
		if finish_shape: cache.prepare_template(key,"shop",assets)
		cache.shutdown();cache.release(key)
		check(cache.entries.has(shared),"one cancelled claim cannot evict another consumer's partial template")
		cache.release(shared)
		for i in 3: await process_frame
		check(cache.entries.is_empty() and cache.bytes()==0,"cancel before/after occluder preparation drops pending nodes and resources")
