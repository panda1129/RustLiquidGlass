#version 300 es
precision highp float;
uniform sampler2D source_tex;
uniform vec2 target_size;
uniform vec4 area_uv;
uniform vec2 axis;
out vec4 frag;

vec4 source(vec2 uv) {
    vec4 color = texture(source_tex, uv);
    if (axis.x != 0.0) {
        float luma = dot(color.rgb, vec3(0.213, 0.715, 0.072));
        color.rgb = clamp(mix(vec3(luma), color.rgb, 1.5), 0.0, 1.0);
    }
    return color;
}

void main() {
    vec2 uv = area_uv.xy + (gl_FragCoord.xy / target_size) * area_uv.zw;
    frag = source(uv) * 0.227027;
    frag += (source(uv - axis * 1.384615) + source(uv + axis * 1.384615)) * 0.316216;
    frag += (source(uv - axis * 3.230769) + source(uv + axis * 3.230769)) * 0.070270;
}
