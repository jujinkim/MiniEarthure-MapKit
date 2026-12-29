extends Node3D
## Public visual consumer. Receives resolved state; never advances a simulation.
const SKY_SHADER := preload("./atmosphere_sky.gdshader")
const PROFILE := preload("./environment_profile.gd")
const SKY_HOUR := preload("./sky_hour.gd")
const SPLASH_SHADER := preload("./rain_splash.gdshader")
var splashes: MultiMeshInstance3D
var splash_material: ShaderMaterial
var _splash_age := PackedFloat32Array()
var _splash_positions := PackedVector3Array()
var _splash_cursor := 0
var _surface_cursor := 0
var surface_ray_count := 0
var _sheltered := false
var color_grade := preload("./color_grade.gd").new()
var settings: Environment
var sun: DirectionalLight3D
var moon: DirectionalLight3D
var sky_material: ShaderMaterial
var lights: Array[SpotLight3D] = []
var precipitation: GPUParticles3D
var particle_material: ParticleProcessMaterial
var _last_update := -1
var _wet := 0.0
var _snow := 0.0
var _clouds := 0.15
var _context: RefCounted
var _light_candidates: Array = []
var _scan_at := 0
var low := false
var quality := preload("./display_quality.gd").active()
var _precipitation_strength := 0.0
var _night_lights := false
var _halos_night := -1 # The night state last sent to display_quality (-1: none yet).
var display_distance := 0.0 # Opt-in scene metres; zero preserves Editor/default weather fog.
var ground_tint := Color(0.08, 0.10, 0.08) # Sky colour well below the horizon.
var ground_tint_weight := 0.0
var _weather_fog_density := 0.0008
var _weather_fog_energy := 0.6
## Public presentation state of the last update_environment: daylight
## (0 night .. 1 day) and the settlement of the design at the camera (urban,
## village or sparse), read by consumers such as ambience audio.
var daylight := 1.0
var settlement := "sparse"

## Far ground seen below the horizon follows the map's ground colour (edge stage skirt).
func set_ground_tint(color: Color, weight := 1.0) -> void:
	ground_tint = color
	ground_tint_weight = clampf(weight, 0.0, 1.0)
	if sky_material != null:
		sky_material.set_shader_parameter("ground_tint", Vector3(color.r, color.g, color.b))
		sky_material.set_shader_parameter("ground_tint_weight", ground_tint_weight)

func set_display_distance(distance: float) -> void:
	if not is_finite(distance) or distance < 0.0: return
	if is_equal_approx(display_distance, distance): return
	display_distance = distance
	_apply_distance_fog()

func _apply_distance_fog() -> void:
	if settings == null: return
	var enabled := display_distance > 0.0
	settings.fog_mode = Environment.FOG_MODE_DEPTH if enabled else Environment.FOG_MODE_EXPONENTIAL
	settings.fog_density = 1.0 if enabled else _weather_fog_density
	settings.fog_aerial_perspective = 1.0 if enabled else 0.0
	settings.fog_sky_affect = 0.0 # The procedural sky owns horizon haze and cloud occlusion.
	settings.fog_light_energy = 1.0 if enabled else _weather_fog_energy
	if enabled:
		settings.fog_depth_begin = display_distance * 0.60
		settings.fog_depth_end = display_distance * 0.95
		settings.fog_depth_curve = 0.7

func configure(environment: Environment, key: DirectionalLight3D, low_quality: bool) -> void:
	settings = environment
	sun = key
	low = low_quality
	settings.background_mode = Environment.BG_SKY
	settings.sky = Sky.new()
	settings.sky.radiance_size = radiance_size(int(quality.get("sky_radiance",32)))
	settings.sky.process_mode = Sky.PROCESS_MODE_INCREMENTAL
	sky_material = ShaderMaterial.new()
	sky_material.shader = SKY_SHADER
	settings.sky.sky_material = sky_material
	settings.ambient_light_source = Environment.AMBIENT_SOURCE_COLOR
	settings.tonemap_mode = Environment.TONE_MAPPER_ACES
	settings.fog_enabled = true
	settings.fog_density = 0.0008
	settings.glow_enabled = false
	settings.adjustment_enabled = true
	settings.adjustment_saturation = .98
	settings.adjustment_contrast = 1.0
	settings.adjustment_color_correction = color_grade.texture
	add_to_group("mapkit_quality_targets")
	sun.directional_shadow_max_distance = 96.0 if low else 160.0
	moon = DirectionalLight3D.new()
	moon.light_color = Color(0.49,0.62,0.83)
	add_child(moon)
	for index in 8:
		var light := SpotLight3D.new()
		# Callers submit world poses from this render frame, already interpolated.
		light.top_level = true
		light.physics_interpolation_mode = Node.PHYSICS_INTERPOLATION_MODE_OFF
		light.spot_range = 24.0
		light.spot_angle = 48.0
		light.light_color = Color(1.0,0.84,0.61)
		light.visible = false
		light.shadow_enabled = index == 0
		add_child(light)
		lights.append(light)
	precipitation = GPUParticles3D.new()
	precipitation.amount = 350 if low else 1100
	precipitation.lifetime = 6.0
	precipitation.visibility_aabb = AABB(Vector3(-15,-15,-15),Vector3(30,40,30))
	precipitation.emitting = false
	particle_material = ParticleProcessMaterial.new()
	particle_material.emission_shape = ParticleProcessMaterial.EMISSION_SHAPE_BOX
	particle_material.emission_box_extents = Vector3(9,1,9)
	particle_material.direction = Vector3(0,-1,0)
	particle_material.spread = 6.0
	particle_material.gravity = Vector3(0,-2,0)
	particle_material.initial_velocity_min = 10
	particle_material.initial_velocity_max = 14
	precipitation.process_material = particle_material
	var mesh := QuadMesh.new()
	mesh.size = Vector2(0.025,0.52)
	var material := StandardMaterial3D.new()
	material.albedo_color = Color(0.72,0.82,0.90,0.65)
	material.transparency = BaseMaterial3D.TRANSPARENCY_ALPHA
	material.billboard_mode = BaseMaterial3D.BILLBOARD_ENABLED
	material.shading_mode = BaseMaterial3D.SHADING_MODE_UNSHADED
	mesh.material = material
	precipitation.draw_pass_1 = mesh
	add_child(precipitation)
	# One shared mesh/material and a fixed pool inside the existing atmosphere
	# reservation. No per-drop collisions, nodes, resources or growing queues.
	splashes = MultiMeshInstance3D.new()
	var splash_mesh := QuadMesh.new()
	splash_mesh.size = Vector2(.24,.24)
	splash_material = ShaderMaterial.new()
	splash_material.shader = SPLASH_SHADER
	splash_mesh.material = splash_material
	splashes.multimesh = MultiMesh.new()
	splashes.multimesh.transform_format = MultiMesh.TRANSFORM_3D
	splashes.multimesh.use_custom_data = true
	splashes.multimesh.mesh = splash_mesh
	splashes.multimesh.instance_count = 24 if low else 64
	splashes.cast_shadow = GeometryInstance3D.SHADOW_CASTING_SETTING_OFF
	add_child(splashes)
	_splash_age.resize(splashes.multimesh.instance_count)
	_splash_positions.resize(splashes.multimesh.instance_count)
	_clear_splashes()
	apply_display_quality(quality)

# A standalone circuit has a permanent lighting rig. An Editor preview or
# a loaded but hidden stage must not brighten a different view or district.
func _in_venue() -> bool:
	if not is_inside_tree(): return false
	for stage: Node3D in get_tree().get_nodes_in_group(&"mapkit_rc_venue"):
		if stage.is_visible_in_tree() and stage.get_world_3d()==get_world_3d(): return true
	return false

func update_environment(state: RefCounted, camera_position: Vector3, _vehicles: Array, resources: RefCounted = null, immediate := false) -> void:
	if state == null or state.config.is_empty(): return
	var celestial: Dictionary = state.celestial()
	var day := float(celestial.daylight)
	daylight = day
	var design := PROFILE.design_at(state.profile,Vector2(camera_position.x,-camera_position.z))
	settlement = str(design.get("settlement","urban" if design.get("concept")=="metropolis" else "sparse"))
	var night_ambient := 0.22 if settlement == "urban" else (0.028 if settlement == "village" else 0.012)
	var night_color := Color(0.42,0.49,0.63) if settlement == "urban" else Color(0.23,0.32,0.48)
	if day<1.0 and _in_venue():
		night_ambient=.58
		night_color=Color(.55,.72,.94)
	var now := Time.get_ticks_msec()
	var delta := 0.1 if _last_update < 0 else clampf(float(now - _last_update) / 1000.0,0.0,0.25)
	_last_update = now
	_wet = float(state.wet)*0.5 if immediate else move_toward(_wet,float(state.wet)*0.5,delta*0.2)
	_snow = float(state.snow)*0.5 if immediate else move_toward(_snow,float(state.snow)*0.5,delta*0.15)
	var cover := {"clear":0.18,"cloudy":0.83,"rain":0.97,"snow":0.94}
	_clouds = lerpf(float(cover.get(state.previous_weather,0.18)),float(cover.get(state.weather,0.18)),state.blend())
	_orient(sun,celestial.sun_direction)
	_orient(moon,celestial.moon_direction)
	# Golden hour (sky_hour.gd): every output below lerps towards its low-sun
	# table by `golden`, which is 0 from 24° up, below -6° and under cloud.
	var deg := rad_to_deg(float(celestial.altitude))
	var golden := SKY_HOUR.golden(deg,_clouds)
	# Direct light retains time-of-day colour; the shared LUT owns the art grade.
	var elevation := maxf(0.0,sin(float(celestial.altitude)))
	var high_sun := smoothstep(0.0,0.65,elevation)
	sun.light_color = SKY_HOUR.blend(Color(1.0,0.85,0.66).lerp(Color(1.0,0.98,0.93),high_sun),SKY_HOUR.LOW_SUN_KEYS,SKY_HOUR.LOW_SUN,deg,golden).lerp(Color(0.92,0.96,1.0),_snow*0.65)
	sun.light_energy = pow(elevation,0.65)*1.45*(1.0-_clouds*0.82)
	moon.light_energy = maxf(0.0,sin(float(celestial.moon_altitude)))*float(celestial.moon_phase)*0.12*(1.0-_clouds*0.85)
	sun.shadow_enabled = float(celestial.altitude) > 0.0
	moon.shadow_enabled = not sun.shadow_enabled and moon.light_energy > 0.01
	settings.ambient_light_color = night_color.lerp(SKY_HOUR.blend(Color(0.72,0.73,0.66),SKY_HOUR.LOW_AMBIENT_KEYS,SKY_HOUR.LOW_AMBIENT,deg,golden),day)
	settings.ambient_light_energy = lerpf(night_ambient,0.52,day)*(1.0-_clouds*0.38)
	# Preserve night blacks and snow whites without a quality-dependent grade.
	color_grade.update(day,clampf(_snow*2.0,0.0,1.0),golden,_wet)
	settings.adjustment_saturation = lerpf(1.0,.98,day*(1.0-_snow*2.0))+0.05*golden
	settings.fog_light_color = Color(0.004,0.007,0.015).lerp(SKY_HOUR.DAY_FOG.lerp(SKY_HOUR.fog(deg),golden),day)
	_weather_fog_density = lerpf(0.0008,0.006,_clouds*float(state.config.intensity))
	_weather_fog_energy = lerpf(0.04,0.6,day)
	_apply_distance_fog()
	sky_material.set_shader_parameter("sun_direction",celestial.sun_direction)
	sky_material.set_shader_parameter("moon_direction",celestial.moon_direction)
	sky_material.set_shader_parameter("daylight",day)
	sky_material.set_shader_parameter("moon_phase",celestial.moon_phase)
	sky_material.set_shader_parameter("cloud_cover",_clouds)
	sky_material.set_shader_parameter("cloud_motion",float(state.elapsed)*0.012)
	sky_material.set_shader_parameter("ground_tint",Vector3(ground_tint.r,ground_tint.g,ground_tint.b))
	sky_material.set_shader_parameter("ground_tint_weight",ground_tint_weight)
	_set_sky_color("day_zenith",SKY_HOUR.blend(SKY_HOUR.DAY_ZENITH,SKY_HOUR.ZENITH_KEYS,SKY_HOUR.ZENITH,deg,golden))
	_set_sky_color("day_horizon",SKY_HOUR.blend(SKY_HOUR.DAY_HORIZON,SKY_HOUR.HORIZON_KEYS,SKY_HOUR.HORIZON,deg,golden))
	_set_sky_color("dusk_color",SKY_HOUR.blend(SKY_HOUR.DUSK_COLOR,SKY_HOUR.DUSK_KEYS,SKY_HOUR.DUSK,deg,golden))
	_set_sky_color("halo_color",SKY_HOUR.blend(SKY_HOUR.HALO_COLOR,SKY_HOUR.HALO_KEYS,SKY_HOUR.HALO,deg,golden))
	_set_sky_color("cloud_day",SKY_HOUR.blend(SKY_HOUR.CLOUD_DAY,SKY_HOUR.CLOUD_LIT_KEYS,SKY_HOUR.CLOUD_LIT,deg,golden))
	var concept := str(design.get("climate",design.get("concept","metropolis")))
	var night: int = PROFILE.night_index(state.seconds)
	var aurora_event := PROFILE.stable_unit("aurora/%s/%d" % [state.seed,night]) < float(state.config.aurora_probability)
	var duration := lerpf(20.0,60.0,PROFILE.stable_unit("aurora-duration/%s/%d" % [state.seed,night]))
	var start := 20.0 + 3.0*PROFILE.stable_unit("aurora-start/%s/%d" % [state.seed,night])
	var night_minute := fposmod(float(state.seconds)-start*3600.0,86400.0)/60.0
	var aurora_strength := sin(PI*clampf(night_minute/duration,0.0,1.0)) if night_minute < duration else 0.0
	sky_material.set_shader_parameter("aurora",aurora_strength if concept == "polar" and aurora_event else 0.0)
	if resources != null and resources.has_method("environment_context"):
		_context = resources.environment_context()
		if _context != null: _context.update(state.seconds,_wet,_snow,float(celestial.altitude),int(celestial.get("sunset_minutes",state.config.sunset_minutes)),_clouds,day)
	_update_precipitation(state,camera_position)
	_update_static_lights(state,camera_position)

func _set_sky_color(parameter: String, color: Color) -> void:
	sky_material.set_shader_parameter(parameter,Vector3(color.r,color.g,color.b))

func _orient(light: DirectionalLight3D, direction: Vector3) -> void:
	light.basis = Basis.looking_at(-direction,Vector3.FORWARD if absf(direction.y)>0.99 else Vector3.UP)

func _update_precipitation(state: RefCounted, camera_position: Vector3) -> void:
	precipitation.global_position = camera_position + Vector3.UP*10.0
	var wet_weather: bool = state.weather in ["rain","snow"]
	var previous_wet: bool = state.previous_weather in ["rain","snow"]
	var strength := lerpf(1.0 if previous_wet else 0.0,1.0 if wet_weather else 0.0,state.blend())*float(state.config.intensity)
	_precipitation_strength = strength
	var query := PhysicsRayQueryParameters3D.create(camera_position,camera_position+Vector3.UP*1000.0)
	query.hit_back_faces = true
	var sheltered := not get_world_3d().direct_space_state.intersect_ray(query).is_empty()
	_sheltered = sheltered
	precipitation.emitting = strength > 0.01 and not sheltered
	precipitation.visible = not sheltered and strength > 0.01
	precipitation.amount_ratio = maxf(0.01,strength) * float(quality.weather_amount)
	var snowing: bool = (state.previous_weather if state.blend()<0.5 else state.weather) == "snow"
	particle_material.initial_velocity_min = 1.0 if snowing else 10.0
	particle_material.initial_velocity_max = 2.5 if snowing else 14.0
	particle_material.gravity = Vector3(0,-0.5 if snowing else -2.0,0)
	precipitation.draw_pass_1.size = Vector2(0.09,0.09) if snowing else Vector2(0.025,0.52)
	if sheltered or snowing or strength <= .01:
		_clear_splashes()
	else:
		_sample_splash_surface(camera_position,strength)

func _clear_splashes() -> void:
	if not is_instance_valid(splashes): return
	for index in _splash_age.size():
		_splash_age[index] = 1.0
		splashes.multimesh.set_instance_transform(index,Transform3D(Basis.from_scale(Vector3.ZERO),Vector3.ZERO))

func _sample_splash_surface(camera_position: Vector3, strength: float) -> void:
	# At most one surface and one shelter ray per environment update (10Hz).
	# Deterministic low-discrepancy sample, independent of particle count.
	var phase := float(_surface_cursor)*2.39996323
	var radius := 1.0+fmod(float(_surface_cursor)*1.618,6.0)
	_surface_cursor += 1
	var center := camera_position+Vector3(cos(phase)*radius,0,sin(phase)*radius)
	var query := PhysicsRayQueryParameters3D.create(center+Vector3.UP*3,center-Vector3.UP*18,1)
	query.hit_back_faces = false
	var hit := get_world_3d().direct_space_state.intersect_ray(query)
	surface_ray_count += 1
	if hit.is_empty() or (hit.normal as Vector3).y<.85: return
	var point: Vector3 = hit.position+hit.normal*.012
	query = PhysicsRayQueryParameters3D.create(point,point+Vector3.UP*1000,1)
	query.hit_back_faces = true
	surface_ray_count += 1
	if not get_world_3d().direct_space_state.intersect_ray(query).is_empty(): return
	var count := maxi(1,roundi(strength*(2 if low else 4)))
	for _index in count:
		var slot := _splash_cursor % _splash_age.size()
		_splash_cursor += 1
		_splash_age[slot] = -float(_index)*.06
		_splash_positions[slot] = point

func _process(delta: float) -> void:
	if not is_instance_valid(splashes): return
	for index in _splash_age.size():
		if _splash_age[index]>=1.0: continue
		_splash_age[index] = minf(1.0,_splash_age[index]+delta*2.8)
		var age := _splash_age[index]
		var basis := Basis(Vector3.RIGHT,-PI*.5).scaled(Vector3.ONE*(0.0 if age<0 or age>=1 else 1.0))
		splashes.multimesh.set_instance_transform(index,Transform3D(basis,_splash_positions[index]))
		splashes.multimesh.set_instance_custom_data(index,Color(maxf(0,age),0,0,0))

func _update_static_lights(state: RefCounted, camera_position: Vector3) -> void:
	_night_lights = float(state.celestial().altitude) < 0.0
	# City lamp halos draw only at night (display_quality.set_night_lights).
	if int(_night_lights) != _halos_night:
		_halos_night = int(_night_lights)
		preload("./display_quality.gd").set_night_lights(get_tree(), _night_lights)
	if Time.get_ticks_msec() >= _scan_at:
		_scan_at = Time.get_ticks_msec()+500
		_light_candidates.clear()
		for root: Node3D in get_tree().get_nodes_in_group("mapkit_environment_cells"):
			if root.get_world_3d() != get_world_3d(): continue
			for candidate: Dictionary in root.get_meta("environment_lamps",[]):
				if candidate.position.distance_squared_to(camera_position) < 1600.0: _light_candidates.append(candidate)
		_light_candidates.sort_custom(func(a: Dictionary,b: Dictionary): return a.position.distance_squared_to(camera_position)<b.position.distance_squared_to(camera_position))
## Consumers supply generic atomic groups in world coordinates; no vehicle design here.
func update_dynamic_lights(camera_position: Vector3, groups: Array) -> void:
	var ordered := groups.duplicate()
	ordered.sort_custom(func(a: Dictionary, b: Dictionary):
		if a.priority != b.priority: return a.priority < b.priority
		return a.position.distance_squared_to(camera_position) < b.position.distance_squared_to(camera_position))
	var selected: Array = []
	for group: Dictionary in ordered:
		if group.lights.is_empty() or selected.size() + group.lights.size() > int(quality.light_count): continue
		if group.position.distance_squared_to(camera_position) > float(group.get("distance", 45.0)) ** 2: continue
		selected.append_array(group.lights)
	if _night_lights:
		for candidate: Dictionary in _light_candidates:
			if selected.size() >= int(quality.light_count): break
			selected.append(candidate)
	for index in lights.size():
		var light := lights[index]
		light.visible = index < selected.size()
		if not light.visible: continue
		var candidate: Dictionary = selected[index]
		light.global_position = candidate.position
		light.global_basis = candidate.basis
		light.light_color = candidate.color
		light.light_energy = candidate.energy
		light.spot_range = candidate.range
		light.spot_angle = float(candidate.get("angle", 48.0))
		light.spot_attenuation = float(candidate.get("attenuation", 1.0))
		light.spot_angle_attenuation = float(candidate.get("angle_attenuation", 1.0))

static func radiance_size(pixels: int) -> Sky.RadianceSize:
	return Sky.RADIANCE_SIZE_128 if pixels >= 128 else (Sky.RADIANCE_SIZE_64 if pixels >= 64 else Sky.RADIANCE_SIZE_32)

func apply_display_quality(value: Dictionary) -> void:
	quality = value.duplicate()
	if sky_material != null: sky_material.set_shader_parameter("quality_level",int(value.sky))
	# Sharper sky reflections (glass, wet roads) per tier: 32/64/128 px.
	if settings != null and settings.sky != null:
		var size := radiance_size(int(value.get("sky_radiance",32)))
		if settings.sky.radiance_size != size: settings.sky.radiance_size = size
	low = int(value.level) == 0
	if sun != null: sun.directional_shadow_max_distance = float(value.shadow_distance)
	if moon != null: moon.directional_shadow_max_distance = float(value.shadow_distance)
	if precipitation != null: precipitation.amount_ratio = maxf(.01,_precipitation_strength)*float(value.weather_amount)
