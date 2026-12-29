shader_type spatial;
render_mode cull_disabled;
uniform vec4 base_color : source_color = vec4(0.1,0.4,0.5,1.0);
uniform vec4 accent : source_color = vec4(1.0,0.7,0.1,1.0);
uniform int theme = 0;
uniform bool wall = false;
uniform bool support = false;
uniform bool shell = false;
uniform bool floor_surface = false;
uniform bool environment_enabled = false;
uniform sampler2D environment_data : filter_nearest, repeat_disable;
#include "material_detail.gdshaderinc"
#include "wet_surface.gdshaderinc"
varying vec3 position_world;
varying vec3 normal_world;

void vertex() { position_world = (MODEL_MATRIX * vec4(VERTEX,1.0)).xyz; normal_world = normalize(MODEL_NORMAL_MATRIX*NORMAL); }

void fragment() {
	vec3 color = base_color.rgb;
	vec3 p = position_world;
	vec4 sky = environment_enabled ? texelFetch(environment_data,ivec2(0,0),0) : vec4(0.0,0.0,0.0,1.0);
	float facing_up = smoothstep(0.6,0.96,normal_world.y);
	float footprint = length(fwidth(p.xz));
	float grain = 0.5;
	float effect_weight=surface_effect_weight(length(VERTEX));
	float fine = (1.0-smoothstep(0.004,0.014,footprint))*effect_weight;
	if(fine>0.0) grain=mix(0.5,fract(sin(dot(floor(p.xz*120.0),vec2(12.9898,78.233)))*43758.5453),fine*0.4);
	if(support) {
		// Large formwork panels and dark footings read at distance, with fine
		// joinery fading through the existing material-quality policy.
		float seam=step(.975,fract(p.y/2.4));
		color*=1.0-seam*.23;
		color*=.94+.06*sin(p.x*1.1+p.z*.7);
	} else if(shell) {
		float rib=step(.91,fract((p.x+p.z+p.y)*.5));
		color=mix(color,vec3(.66,.69,.65),rib*.55);
	} else if(wall) {
		// Short reflector blocks keep the edge legible at night. Filter their
		// transitions at distance, including on diagonal barriers.
		float along = (p.x+p.z)*0.48;
		float stripe = smoothstep(0.29,0.29+clamp(footprint,0.01,0.18),abs(fract(along)-0.5));
		color = mix(color,vec3(0.94,0.94,0.82),stripe*.82);
		EMISSION = mix(accent.rgb,color,stripe)*.24*(1.0-sky.w);
	} else if(floor_surface) {
		vec2 tile=abs(fract(p.xz/4.0)-.5);
		float seam=smoothstep(.485-clamp(footprint*.12,0.0,.08),.5,max(tile.x,tile.y));
		if(theme==0) {
			color*=1.0-.20*seam*(1.0-smoothstep(.1,.6,footprint));
			color*=.95+.06*sin(p.x*.55+p.z*.25);
		} else if(theme==1) {
			// Alternating cuts in the turf. The short blades fade with distance.
			float edge=clamp(footprint*.09,.004,.23);
			float stripe=smoothstep(.25-edge,.25+edge,abs(fract(dot(p.xz,vec2(.173,.12)))-.5));
			color*=.87+.12*stripe+.045*sin(p.x*1.4+p.z*.45)+.05*sin(p.z*.41);
			vec2 blade=floor(p.xz*vec2(15.0,24.0));
			float blade_tint=fract(52.982*fract(dot(blade,vec2(.06711,.00584))));
			color*=1.0+(blade_tint-.5)*.23*(1.0-smoothstep(.02,.07,footprint));
		} else {
			float stratum=sin(p.x*.6+sin(p.z*.96));
			color*=.89+.09*stratum+.07*sin(p.z*.47);
			color*=1.0+.045*cos(p.z*6.0+3.0*stratum)*(1.0-smoothstep(.07,.3,footprint));
		}
	} else {
		color *= 0.92+0.16*grain;
	}
	float worn = .5+.5*sin(p.x*.81+sin(p.z*.43)+p.y*.7);
	if(wall) color *= .91+.09*worn;
	if(!wall && !shell && !support && !floor_surface) {
		// The authored road solid supplies its existing side/underside faces.
		// Material relief adds depth without changing a port or collision size.
		float side=1.0-smoothstep(.12,.72,abs(normal_world.y));
		color=mix(color,vec3(.18,.23,.25),side*.42);
		color*=.965+.035*worn;
		if(sky.w<.96) {
			// Fixed, overlapping light pools leave the surface legible between
			// headlights. World coordinates keep seams out of streaming borders.
			vec2 pool=abs(fract(p.xz*.105+vec2(.21,.39))-.5);
			float spot=1.0-smoothstep(.06,.59,length(pool));
			float dusk=1.0-smoothstep(.0,.96,sky.w);
			vec3 flood=mix(vec3(.32,.54,.82),vec3(1.03,.93,.79),spot);
			EMISSION=(color*flood*(.17+.47*spot)+vec3(.007,.009,.014))*dusk*facing_up;
		}
	}
	if(detail_enabled && length(VERTEX)<48.0) {
		vec4 detail=texture(detail_tile,detail_uv(p,normal_world));
		float relief=material_detail_weight(length(VERTEX))*0.9;
		color*=mix(1.0,detail_luminance(detail.r),relief);
		if(detail_quality>1) NORMAL=normalize(NORMAL+(VIEW_MATRIX*vec4(detail_bump(p,normal_world)*relief,0.0)).xyz);
	}
	float wet=sky.x*facing_up;
	float snow=sky.y*facing_up;
	float pool=0.0;
	if(wet>.2 && effect_weight>0.0) pool=puddle_mask(p,normal_world.y,wet,snow)*effect_weight;
	ALBEDO = mix(color*(1.0-.18*wet-.10*pool),vec3(.70,.76,.80),.82*snow);
	float matte = shell ? .65 : (wall || floor_surface || support) ? .91 : .76+.09*worn;
	ROUGHNESS = mix(mix(matte,.35,wet)-.13*pool,.94,snow);
	SPECULAR = mix(.32,.50,pool);
}
