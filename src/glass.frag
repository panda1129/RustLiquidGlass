#version 300 es
// Refraction, dispersion, and directional highlight adapted from Shaders.kt.
// Copyright 2025 Kyant, Apache-2.0. Modified for GLES.
precision highp float;

uniform sampler2D blur_tex;
uniform sampler2D scene_tex;
uniform sampler2D ink_tex;
uniform vec2 screen_size;
uniform vec4 roi;
uniform vec4 panel; // screen center, unscaled half size
uniform vec4 slider; // screen center, unscaled half size
uniform vec4 params; // density, press, tab width, count
uniform vec4 transform; // slider scale x/y, panel scale, interactive light
uniform vec2 light_origin;
uniform int rtl;
uniform int dark;
uniform vec3 material; // tint weight, blur radius in dp, immersive light toggle
out vec4 frag;

float capsule(vec2 p, vec2 half_size, out vec2 normal) {
    float radius = min(half_size.x, half_size.y);
    vec2 extent = half_size - radius;
    vec2 q = p - clamp(p, -extent, extent);
    float r = length(q);
    normal = q / max(r, 0.001);
    return r - radius;
}

float capsule(vec2 p, vec2 half_size) {
    vec2 normal;
    return capsule(p, half_size, normal);
}

// The lens is defined in layer coordinates. Its displacement is transformed
// with the layer before looking up the unscaled wallpaper and hidden tab row.
vec2 displace(vec2 normal, float distance, float depth, float amount) {
    float t = clamp(1.0 + distance / max(depth, 0.001), 0.0, 1.0);
    return -normal * amount * (1.0 - sqrt(max(0.0, 1.0 - t * t)));
}

vec3 raw_scene(vec2 p) {
    return texture(scene_tex, vec2(p.x / screen_size.x, 1.0 - p.y / screen_size.y)).rgb;
}

vec3 blurred_scene(vec2 p) {
    vec2 uv = (p - roi.xy) / roi.zw;
    return texture(blur_tex, vec2(uv.x, 1.0 - uv.y)).rgb;
}

float tab_ink(vec2 p, float scale) {
    float cell = clamp(floor(p.x / params.z + params.w * 0.5), 0.0, params.w - 1.0);
    float cx = (cell + 0.5 - params.w * 0.5) * params.z;
    float index = rtl != 0 ? params.w - 1.0 - cell : cell;
    vec2 uv = (p - vec2(cx, 0.0)) / (params.x * scale * vec2(56.0, 54.0)) + 0.5;
    if (any(lessThan(uv, vec2(0.0))) || any(greaterThan(uv, vec2(1.0)))) return 0.0;
#ifdef HOST_GLASS
    vec2 size = vec2(textureSize(ink_tex, 0));
    float tile = size.x / params.w;
    float u = index * tile + clamp(uv.x * tile, 0.5, tile - 0.5);
    return texture(ink_tex, vec2(u / size.x, uv.y)).r;
#else
    return texture(ink_tex, vec2((index + uv.x) / params.w, uv.y)).r;
#endif
}

float coverage(float distance) {
    return 1.0 - smoothstep(-0.5, 0.5, distance);
}

// Normal CDF for a locally straight edge of a Gaussian-blurred mask.
float gaussian_cdf(float x) {
    return 0.5 + 0.5 * tanh(0.79788456 * x * (1.0 + 0.044715 * x * x));
}

float rim(float distance, vec2 normal, float dp) {
#ifdef CLEAR_MATERIAL
    float half_stroke = max(0.7, 0.42 * dp);
    float sigma = 0.36 * dp * 0.57735 + 0.5;
#else
    float half_stroke = ceil(0.5 * dp);
    float sigma = 0.25 * dp * 0.57735 + 0.5;
#endif
#ifdef SKIP_SHADING
    // Both CDF samples saturate to the same value outside this interval.
    if (abs(distance) >= half_stroke + 7.0 * sigma) return 0.0;
#endif
    float stroke = gaussian_cdf((half_stroke - distance) / sigma)
        - gaussian_cdf((-half_stroke - distance) / sigma);
#ifdef CLEAR_MATERIAL
    float facing = dot(normal, vec2(-0.447214, -0.894427));
    return stroke * (0.16 + 0.36 * max(facing, 0.0) + 0.13 * max(-facing, 0.0));
#else
    return 0.5 * stroke * abs(dot(normal, vec2(0.707107)));
#endif
}

vec3 add_rim(vec3 color, float light) {
#ifdef CLEAR_MATERIAL
    return min(color + light * (1.0 - 0.65 * color), 1.0);
#else
    return min(color + light, 1.0);
#endif
}

vec3 bevel_light(vec3 color, float distance_dp, vec2 normal, float press) {
    float depth = max(0.0, -distance_dp);
    float face = max(0.0, dot(normal, vec2(-0.6, -0.8)));
    float edge = 1.0 - smoothstep(0.35, 1.6, depth);
    float shoulder = smoothstep(0.45, 1.5, depth) * (1.0 - smoothstep(1.8, 4.5, depth));
    float highlight = edge * (0.15 * face * face) + shoulder * (0.065 * face);
    float shade = shoulder * 0.09 * max(normal.y, 0.0) * (1.0 - press);
    return color * (1.0 - shade) + (1.0 - color) * highlight;
}

// Add equal light to each channel within the headroom of the brightest one.
// A local reflection then preserves the color separation in the refracted image.
vec3 touch_reflection(vec3 color, float distance_dp, vec2 normal, vec2 p, float strength) {
    vec2 delta = (p - light_origin) / (params.x * vec2(50.0, 58.0));
    float falloff = 1.0 - smoothstep(0.04, 1.0, dot(delta, delta));
    float edge = 1.0 - smoothstep(0.45, 3.2, max(0.0, -distance_dp));
    float facing = 0.72 - 0.28 * normal.y;
    float headroom = 1.0 - max(color.r, max(color.g, color.b));
    return color + headroom * (edge * facing * falloff * strength);
}

float shadow(float distance, vec2 p, vec2 half_size, vec2 offset, float dp) {
#ifdef SKIP_SHADING
    if (distance <= -0.5) return 0.0;
#endif
    float sigma = 24.0 * dp * 0.57735 + 0.5;
    float shifted_distance = capsule(p - offset, half_size);
    float outer = gaussian_cdf(-shifted_distance / sigma);
    return 0.1 * outer * (1.0 - coverage(distance));
}

float inner_shadow(float distance, float shifted_distance, float radius) {
    float sigma = max(0.001, radius * 0.57735 + 0.5);
    return 0.15 * max(0.0, gaussian_cdf(-distance / sigma) - gaussian_cdf(-shifted_distance / sigma));
}

vec3 pane(vec2 p, vec2 half_size, float scale, bool hidden, vec2 normal, float distance) {
    float dp = params.x;
    float lens = hidden ? params.y : 1.0;
    vec2 q = p + displace(normal, distance, 24.0 * dp * lens, 24.0 * dp * lens);
    // Compose's blur input is clamped to the recorded backdrop layer.
    float padding = max(0.0, (material.y - 24.0 * lens) * dp);
    vec2 sample_limit = half_size + padding - 0.5;
    vec2 sample_at = panel.xy + clamp(q, -sample_limit, sample_limit) * scale;
    vec3 sampled = material.y == 0.0 ? raw_scene(sample_at) : blurred_scene(sample_at);
#ifdef CLEAR_MATERIAL
    float tint = dark != 0 ? 0.35 : 0.32;
#else
    float tint = 0.4;
#endif
    if (material.x >= 0.0) tint = material.x;
    vec3 color = mix(sampled, vec3(dark != 0 ? 18.0 / 255.0 : 250.0 / 255.0), tint);
    if (material.z == 0.0 && transform.w > 0.0) {
        vec2 focus = vec2(slider.x - panel.x, 0.0) / scale;
        float light_radius = 3.0 * half_size.y;
        float focus_light = 1.0 - smoothstep(0.5, 1.0, length(p - focus) / light_radius);
        float lift = transform.w * (0.08 + 0.15 * focus_light);
#ifdef SOFT_LIGHT
        color += lift * (1.0 - smoothstep(vec3(0.55), vec3(1.0), color));
#else
        color = min(color + lift, 1.0);
#endif
    }
    vec3 accent = vec3(0.0, dark != 0 ? 145.0 / 255.0 : 136.0 / 255.0, 1.0);
    vec3 ink = hidden ? accent : vec3(dark != 0 ? 1.0 : 0.0);
    float ink_scale = hidden ? 1.0 + 0.2 * params.y : 1.0;
    color = mix(color, ink, tab_ink(p, ink_scale));
    return add_rim(color, rim(distance, normal, dp) * lens);
}

vec3 slider_source(vec2 p) {
    vec2 local = p - panel.xy;
    vec2 half_size = vec2(panel.z, 28.0 * params.x);
    vec2 normal;
    float distance = capsule(local, half_size, normal);
    vec3 wallpaper = raw_scene(p);
    if (distance >= 0.5) {
        return wallpaper;
    }
    return mix(wallpaper, pane(local, half_size, 1.0, true, normal, distance), coverage(distance));
}

vec3 dispersion(vec2 p, vec2 delta) {
    vec3 a = slider_source(p + delta);
    vec3 b = slider_source(p + delta * (2.0 / 3.0));
    vec3 c = slider_source(p + delta * (1.0 / 3.0));
    vec3 d = slider_source(p);
    vec3 e = slider_source(p - delta * (1.0 / 3.0));
    vec3 f = slider_source(p - delta * (2.0 / 3.0));
    vec3 g = slider_source(p - delta);
    return vec3((a.r + b.r + c.r) / 3.5 + g.r / 7.0,
                (c.g + d.g + e.g) / 3.5 + b.g / 7.0,
                (e.b + f.b + g.b) / 3.0);
}

void main() {
    vec2 p = vec2(gl_FragCoord.x, screen_size.y - gl_FragCoord.y);
    float dp = params.x, press = params.y;
    bool immersive = material.z > 0.0;
    float reflection = immersive ? clamp(transform.w, 0.0, 1.0) : 0.0;
    vec2 panel_local = (p - panel.xy) / transform.z;
    vec2 slider_local = (p - slider.xy) / transform.xy;
    vec2 pn, sn;
    float pd = capsule(panel_local, panel.zw, pn);
    float sd = capsule(slider_local, slider.zw, sn);
    if (pd > 48.0 * dp && (press == 0.0 || sd > 48.0 * dp)) discard;

    vec2 shadow_offset = vec2(0.0, 4.0 * dp);
    float panel_shadow = shadow(pd, panel_local, panel.zw, shadow_offset, dp);
#ifdef HOST_GLASS
    vec3 color = vec3(0.0);
    float alpha = panel_shadow;
#else
    vec3 color = raw_scene(p) * (1.0 - panel_shadow);
#endif
    float panel_alpha = coverage(pd * transform.z);
    if (panel_alpha > 0.0) {
        vec3 glass = pane(panel_local, panel.zw, transform.z, false, pn, pd);
        if (immersive && pd > -4.5 * dp) {
            float distance_dp = pd * transform.z / dp;
            glass = bevel_light(glass, pd / dp, pn, press);
            if (reflection > 0.0 && distance_dp > -3.2) {
                glass = touch_reflection(glass, distance_dp, pn, p, 0.52 * reflection);
            }
        }
        color = mix(color, glass, panel_alpha);
#ifdef HOST_GLASS
        alpha = mix(alpha, 1.0, panel_alpha);
#endif
    }
    if (press > 0.0) {
        float slider_shadow = press * shadow(sd, slider_local, slider.zw, shadow_offset, dp);
        color *= 1.0 - slider_shadow;
#ifdef HOST_GLASS
        alpha = mix(alpha, 1.0, slider_shadow);
#endif
    }

    vec2 screen_normal = sn / transform.xy;
    float normal_length = max(length(screen_normal), 0.001);
    float slider_alpha = coverage(sd / normal_length);
    if (slider_alpha > 0.0) {
        float depth = 10.0 * dp * press;
        vec3 glass;
        if (sd < -depth || press == 0.0) {
            glass = slider_source(p);
        } else {
            vec2 normal = sn / max(length(sn), 0.001);
            vec2 shift = displace(normal, sd, depth, 14.0 * dp * press) * transform.xy;
            vec2 uv = slider_local / slider.zw;
            vec2 spread = shift * uv.x * uv.y;
#ifdef CLEAR_MATERIAL
            // Fade the colored fringe into the clear interior of the lens.
            float edge = 1.0 - smoothstep(0.0, max(0.5, 4.0 * dp * press), -sd / normal_length);
            spread *= 0.57 * edge;
#endif
            glass = dispersion(p + shift, spread);
        }
        glass = mix(glass, vec3(dark != 0 ? 1.0 : 0.0), 0.1 * (1.0 - press));
        glass *= 1.0 - (dark != 0 ? 0.03 : 0.02) * press;
        if (press > 0.0) {
            if (!immersive) {
                float radius = 8.0 * dp * press;
                glass *= 1.0 - inner_shadow(sd, capsule(slider_local - vec2(0.0, radius), slider.zw), radius) * press;
            }
            glass = add_rim(glass, rim(sd, screen_normal / normal_length, dp) * press);
        }
        if (immersive && sd > -4.5 * dp * normal_length) {
            vec2 normal = screen_normal / normal_length;
            float distance_dp = sd / (dp * normal_length);
            glass = bevel_light(glass, distance_dp, normal, press);
            if (reflection > 0.0 && distance_dp > -3.2) {
                glass = touch_reflection(glass, distance_dp, normal, p, 0.82 * reflection);
            }
        }
        color = mix(color, glass, slider_alpha);
#ifdef HOST_GLASS
        alpha = mix(alpha, 1.0, slider_alpha);
#endif
    }
#ifdef HOST_GLASS
    frag = vec4(color, alpha);
#else
    frag = vec4(color, 1.0);
#endif
}
