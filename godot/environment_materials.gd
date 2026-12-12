extends RefCounted
const SURFACE := preload("./atmosphere_surface.gdshader")
const PROFILE := preload("./environment_profile.gd")
const DETAIL := preload("./material_detail.gdshaderinc")
# Ten racing detail tiles (`tiles`), then the five facade relief layers
# (`facades`, one Texture2DArray in FACADE_LAYERS order) for generated walls.
const TILE_KINDS := ["brick","plaster","wood","stone","asphalt","concrete","earth","grass","metal","leaf","facade:brick","facade:plaster","facade:concrete","facade:stone","facade:metal"]
const FACADE_LAYERS := ["brick","plaster","concrete","stone","metal"]
# Same conservative CPU/GPU/import allowance as validated package bitmaps.
# Storefront signs are procedural (facade_signs.gdshaderinc) and need no texture.
const MEMORY_BYTES := 1048576 + 15 * 256 * 256 * 24
var tiles: Dictionary = {}
var facades: Texture2DArray
var _facade_images: Array[Image] = []
var _facade_missing := false
var pixels: Image
var texture: ImageTexture
var materials: Dictionary = {}
var shader: Shader
var normal_shader := Shader.new()
var tile_size := 256
var tile_cursor := 0
var tile_kinds: Array = TILE_KINDS.duplicate()
var tile_image: Image
var load_failed := false

func _init(size := 256, deferred_tiles := false, requested: Array = TILE_KINDS) -> void:
	tile_kinds = requested.duplicate()
	tile_size = size
	pixels = Image.create(2,1,false,Image.FORMAT_RGBAF)
	pixels.set_pixel(0,0,Color(0,0,0.18,1))
	pixels.set_pixel(1,0,Color(43200,0,1,64800))
	texture = ImageTexture.create_from_image(pixels)
	shader = Shader.new()
	shader.code = SURFACE.code.replace('#include "wet_surface.gdshaderinc"',preload("./wet_surface.gdshaderinc").code).replace('#include "material_detail.gdshaderinc"',DETAIL.code).replace('#include "facade_signs.gdshaderinc"',preload("./facade_signs.gdshaderinc").code).replace('#include "sky_hour.gdshaderinc"',preload("./sky_hour.gdshaderinc").code)
	if not deferred_tiles:
		while not prepare_tile(): pass

func prepare_tile(lease: RefCounted = null) -> bool:
	if tile_cursor >= tile_kinds.size() or load_failed: return true
	var kind: String = tile_kinds[tile_cursor]
	if tile_image == null:
		# Facade layers stop at 256 px (display_quality.FACADE_TILE_MAX).
		var facade := kind.begins_with("facade:")
		var size := mini(tile_size,preload("./display_quality.gd").FACADE_TILE_MAX) if facade else tile_size
		var path: String = get_script().resource_path.get_base_dir().path_join(("textures/facade/" if facade else "textures/regional/" if kind in ["sand","rock","tile","glass","pavers","snow","ice"] else "textures/racing/")+(str(size)+"/" if size != 256 else "")+kind.trim_prefix("facade:")+".png")
		# Trusted engine import remapping also works in exports. Decode and GPU
		# upload are separate admitted steps; never preload texture owners.
		var tile := ResourceLoader.load(path,"Texture2D",ResourceLoader.CACHE_MODE_IGNORE) as Texture2D
		tile_image = tile.get_image() if tile != null else null
		if facade and (tile_image == null or tile_image.is_empty()):
			# Facade relief is optional decoration: a missing layer keeps walls
			# on the racing tiles.
			tile_image = null
			_facade_missing = true
			_facade_images.clear()
			tile_cursor += 1
			return tile_cursor >= tile_kinds.size()
		load_failed = tile_image == null or tile_image.is_empty()
		if lease != null and tile_image != null: lease.track(tile_image)
		return load_failed
	tile_image.generate_mipmaps()
	if kind.begins_with("facade:"):
		# Layers wait as mipmapped images; the last one uploads the whole array.
		if not _facade_missing: _facade_images.append(tile_image)
		tile_image = null
		if _facade_images.size() == FACADE_LAYERS.size():
			var layers := Texture2DArray.new()
			if layers.create_from_images(_facade_images) == OK:
				facades = layers
				if lease != null: lease.track(facades)
			_facade_images.clear()
		tile_cursor += 1
		return tile_cursor >= tile_kinds.size()
	var uploaded := ImageTexture.create_from_image(tile_image)
	tiles[kind] = uploaded
	if lease != null: lease.track(uploaded)
	tile_image = null
	tile_cursor += 1
	return tile_cursor >= tile_kinds.size()

## Environment pixels: (wet, snow, cloud cover, daylight) and (seconds, night,
## sun altitude, sunset seconds). Cloud cover and daylight drive the glass
## reflection; without the renderer's values daylight follows the sun altitude.
func update(seconds: float, wet: float, snow: float, sun_altitude: float, sunset_minutes: int, clouds := 0.18, daylight := -1.0) -> void:
	if daylight < 0.0: daylight = smoothstep(-0.05,0.15,sun_altitude)
	pixels.set_pixel(0,0,Color(wet,snow,clouds,daylight))
	pixels.set_pixel(1,0,Color(fposmod(seconds,86400.0),PROFILE.night_index(seconds),sun_altitude,sunset_minutes*60.0))
	texture.update(pixels)

## A uniform branch alone still requires vertex tangents on the Mobile renderer.
## Keep the second program dormant for cells without an actual normal bitmap.
func _surface_program(normal_map: bool) -> Shader:
	if not normal_map: return shader
	if normal_shader.code.is_empty():
		normal_shader.code = "#define MAPKIT_TANGENT_NORMAL\n" + shader.code
	return normal_shader

func surface_material(source: Material, role: int, use_instances := false, defer_shader := false) -> Material:
	if source is ShaderMaterial and source.get_meta("mapkit_pending_surface",false):
		if not defer_shader:
			source.shader = _surface_program(source.get_shader_parameter("normal_texture") != null)
			source.remove_meta("mapkit_pending_surface")
		return source
	if not source is StandardMaterial3D: return source
	if source.transparency != BaseMaterial3D.TRANSPARENCY_DISABLED: return source
	var key := "%d/%d/%d" % [source.get_instance_id(),role,int(use_instances)]
	if materials.has(key) and materials[key].get_ref() != null:
		return surface_material(materials[key].get_ref(),role,use_instances,defer_shader)
	if materials.size() >= 256:
		for retired: String in materials.keys():
			if materials[retired].get_ref() == null: materials.erase(retired)
	var result := ShaderMaterial.new()
	if defer_shader: result.set_meta("mapkit_pending_surface",true)
	else: result.shader = _surface_program(source.normal_enabled and source.normal_texture != null)
	result.set_shader_parameter("environment_data",texture)
	result.set_shader_parameter("base_color",source.albedo_color)
	result.set_shader_parameter("roughness",source.roughness)
	result.set_shader_parameter("metallic",source.metallic)
	result.set_shader_parameter("vertex_tinted",source.vertex_color_use_as_albedo)
	result.set_shader_parameter("lighting_role",role)
	result.set_shader_parameter("instanced",use_instances)
	result.set_shader_parameter("uv_scale",source.uv1_scale)
	result.set_shader_parameter("uv_offset",source.uv1_offset)
	for slot: String in ["normal","ao","roughness","metallic"]:
		var bitmap: Texture2D = source.get(slot+"_texture")
		if bitmap == null: continue
		if slot in ["normal","ao"] and not source.get(slot+"_enabled"): continue
		result.set_shader_parameter(slot+"_enabled",true)
		result.set_shader_parameter(slot+"_texture",bitmap)
		if slot != "normal": result.set_shader_parameter(slot+"_channel",channel(int(source.get(slot+"_texture_channel"))))
	result.set_shader_parameter("normal_strength",source.normal_scale)
	result.set_shader_parameter("ao_uv2",source.ao_on_uv2)
	result.set_shader_parameter("ao_light_affect",source.ao_light_affect)
	var kind := source.resource_name.trim_prefix("mk_")
	_finish_surface(result,kind)
	if source.albedo_texture != null:
		result.set_shader_parameter("textured",true)
		result.set_shader_parameter("albedo_texture",source.albedo_texture)
	materials[key] = weakref(result)
	return result

## Generated opaque faces already know their appearance. No temporary imported
## material, texture scan or identity-cache entry is needed; the cell owns this binding.
## Deferred quality is only for a fresh binding whose caller applies node quality
## synchronously before publication. Existing or borrowed bindings must use live updates.
func generated_material(color: Color, kind: String, metallic := 0.0, roughness := 0.9, defer_quality := false) -> ShaderMaterial:
	var result := ShaderMaterial.new()
	result.shader = shader
	result.set_shader_parameter("environment_data",texture)
	result.set_shader_parameter("base_color",color)
	result.set_shader_parameter("roughness",roughness)
	result.set_shader_parameter("metallic",metallic)
	_finish_surface(result,kind,defer_quality)
	return result

func _finish_surface(result: ShaderMaterial, kind: String, defer_quality := false) -> void:
	# Apply detail quality with wind below, or once the attaching node is tracked.
	bind_detail(result,kind,false)
	# Wall materials of generated buildings (and their imported/preview wrappers,
	# so both paths stay identical) carry the facade array; only a finish bound
	# by chunk_renderer.bind_facade makes the shader sample it.
	if kind in ["brick","wood","concrete"]: bind_facade_tiles(result)
	result.set_meta("mapkit_surface",true)
	result.set_meta("mapkit_vegetation",kind == "leaf")
	result.set_shader_parameter("vegetation",kind == "leaf")
	if not defer_quality:
		preload("./display_quality.gd").apply_material(result,preload("./display_quality.gd").active())
	result.set_shader_parameter("terrain_surface",kind in ["grass","earth","sand","rock","snow","ice"])
	result.set_shader_parameter("lawn",kind == "grass")
	if kind.begins_with("water_"):
		result.set_shader_parameter("water_kind",1 if kind == "water_flow" else 2)
		result.set_meta("mapkit_water",true)
	result.set_meta("mapkit_opaque",true)

static func channel(value: int) -> Vector4:
	return [Vector4(1,0,0,0),Vector4(0,1,0,0),Vector4(0,0,1,0),Vector4(0,0,0,1),Vector4(0.333333,0.333333,0.333333,0)][clampi(value,0,4)]

func bind_detail(material: ShaderMaterial, kind: String, apply_quality := true) -> void:
	if not tiles.has(kind): return
	material.set_meta("mapkit_detail",true)
	if apply_quality:
		var quality := preload("./display_quality.gd").active()
		material.set_shader_parameter("detail_quality",int(quality.material_detail))
		material.set_shader_parameter("surface_effect_distance",float(quality.surface_effect_distance))
	material.set_shader_parameter("detail_enabled",true)
	material.set_shader_parameter("detail_tile",tiles[kind])
	material.set_shader_parameter("detail_scale",0.5 if kind in ["asphalt","concrete","plaster","metal"] else (1.0 if kind in ["leaf","earth","grass"] else 0.75))

## Generated building walls with a finish (facade_palette.json `finishes`) draw
## their relief from the shared facade tile array instead of the racing tile.
## Bound with the surface for brick, wood and concrete materials.
func bind_facade_tiles(material: ShaderMaterial) -> void:
	if facades == null: return
	material.set_shader_parameter("facade_tiles",facades)
	material.set_shader_parameter("facade_tiles_enabled",true)

## Park vegetation materials (vegetation_meshes.gd) read wet/snow weather from
## the context's environment pixels.
func bind_vegetation(material: ShaderMaterial) -> void:
	material.set_shader_parameter("environment_data",texture)
	material.set_shader_parameter("environment_enabled",true)

## Commercial generated facades draw procedural storefront signs and window
## lettering (facade_signs.gdshaderinc); no texture is bound.
func bind_signs(material: ShaderMaterial) -> void:
	material.set_shader_parameter("signs_enabled",true)

func style_mesh(mesh: Mesh, binding: Dictionary, instances := false, observer := Callable()) -> Mesh:
	# Own surface bindings; vertex/index buffers and texture resources remain shared.
	var started := Time.get_ticks_usec()
	var copy: Mesh = mesh.duplicate()
	preload("./display_quality.gd").observe_mesh(observer,"material_duplicate",started)
	for index in copy.get_surface_count():
		style_surface(copy,binding,index,instances,observer)
	return copy

## Snapshot imported parameters before the engine uploads an unused source shader.
## The unpublished template binds the shared shader in its admitted surface step.
func import_surface(source: Material, index: int, binding: Dictionary, roles: Variant = null) -> Material:
	return surface_material(source,surface_role(source,binding,index,roles),false,true)

## Immutable, preparation-only lookup for a claimed asset's light binding.
## Fill windows last to preserve their precedence for direct callers too.
static func prepare_light_roles(binding: Dictionary) -> Dictionary:
	var roles := {}
	for value in binding.get("bulb_materials",[]): roles[int(value)] = 2
	for value in binding.get("window_materials",[]): roles[int(value)] = 1
	roles.make_read_only()
	return roles

static func surface_role(source: Material, binding: Dictionary, index: int, roles: Variant = null) -> int:
	var material_index := int(source.get_meta("mapkit_material_index",index)) if source != null else index
	# Null means a mutable direct caller; an empty prepared lookup is authoritative.
	if roles != null: return int(roles.get(material_index,0))
	return 1 if binding.get("window_materials",[]).any(func(value): return int(value)==material_index) else (2 if binding.get("bulb_materials",[]).any(func(value): return int(value)==material_index) else 0)

## Mutates only a caller-owned unpublished mesh; previews still use style_mesh.
## Returns whether the binding changed. In-place shader activation and transparent
## passthrough retain the source bitmaps already tracked by immutable templates.
func style_surface(mesh: Mesh, binding: Dictionary, index: int, instances := false, observer := Callable(), roles: Variant = null) -> bool:
	var started := Time.get_ticks_usec()
	var source := mesh.surface_get_material(index)
	var material := surface_material(source,surface_role(source,binding,index,roles),instances)
	var replaced := material != source
	# Shader activation mutates the existing binding; transparent passthrough
	# also leaves it in place. Only a new wrapper changes the mesh's surface.
	if replaced: mesh.surface_set_material(index, material)
	preload("./display_quality.gd").observe_mesh(observer,"material_bind",started,index)
	started = Time.get_ticks_usec()
	source = null
	preload("./display_quality.gd").observe_mesh(observer,"material_source_release",started,index)
	return replaced

func track(lease: RefCounted) -> void:
	if lease == null: return
	lease.track(pixels)
	lease.track(texture)
	lease.track(shader)
	lease.track(normal_shader)
	for tile: Texture2D in tiles.values(): lease.track(tile)
	if facades != null: lease.track(facades)
	for reference: WeakRef in materials.values():
		if reference.get_ref() != null: lease.track(reference.get_ref())
