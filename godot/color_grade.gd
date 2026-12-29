extends RefCounted
## Scene-owned SDR channel curves for Environment's built-in LUT. Canvas UI is
## composed afterwards. A fixed 256px texture fits the existing atmosphere lease.
const STOPS := [0.0,0.08,0.25,0.5,0.75,1.0]
# Separate shaded asphalt from warm paint without pushing the bright end into
# clipping. Wet roads shift the toe and middle towards the sky reflection.
const DAY := [
	Color(.008,.014,.016), Color(.068,.089,.084), Color(.247,.278,.254),
	Color(.578,.554,.468), Color(.828,.797,.729), Color(1,.98,.91)]
const WET := [
	Color(.005,.012,.021), Color(.062,.087,.101), Color(.228,.274,.293),
	Color(.524,.548,.542), Color(.811,.793,.753), Color(1,.985,.95)]
const NIGHT := [
	Color.BLACK, Color(.064,.089,.114), Color(.216,.27,.304),
	Color(.478,.529,.561), Color(.775,.787,.785), Color(1,.99,.96)]
var texture := GradientTexture1D.new()
var _day := -1.0
var _snow := -1.0
var _golden := -1.0
var _wet := -1.0

func _init() -> void:
	texture.width = 256
	texture.use_hdr = true
	texture.gradient = Gradient.new()
	texture.gradient.offsets = PackedFloat32Array(STOPS)
	update(1.0,0.0)

## Golden-hour daylight stop: warmer and less blue as the stop brightens
## (w = smoothstep(0, 0.6, stop)), clamped to 1. Stop 0 is unchanged and stop
## 0.08 moves by under 0.001, so shadows keep their olive; 0.25 and up warm.
static func golden_stop(index: int) -> Color:
	var w := smoothstep(0.0,0.6,float(STOPS[index]))
	var day: Color = DAY[index]
	return Color(minf(day.r*(1.0+0.07*w),1.0),minf(day.g,1.0),minf(day.b*(1.0-0.10*w),1.0))

## `golden` (sky_hour.gd) blends the daylight curves towards golden_stop.
func update(daylight: float, snow_cover: float, golden := 0.0, wetness := 0.0) -> void:
	var day := clampf(daylight,0.0,1.0)
	var snow := clampf(snow_cover,0.0,1.0)
	var warm := clampf(golden,0.0,1.0)
	var wet := clampf(wetness,0.0,1.0)
	if absf(day-_day)<0.002 and absf(snow-_snow)<0.002 and absf(warm-_golden)<0.002 and absf(wet-_wet)<0.002: return
	_day = day
	_snow = snow
	_golden = warm
	_wet = wet
	var colors := PackedColorArray()
	for index in STOPS.size():
		var neutral := Color(STOPS[index],STOPS[index],STOPS[index])
		var lit := (DAY[index] as Color).lerp(WET[index],wet).lerp(golden_stop(index),warm)
		colors.append(NIGHT[index].lerp(lit.lerp(neutral,snow*0.92),day))
	texture.gradient.colors = colors
