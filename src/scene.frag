#version 300 es
precision highp float;
uniform vec2 screen_size;
uniform float scroll;
uniform float density;
uniform sampler2D wallpaper;
uniform vec2 photo_size;
out vec4 frag;

void main() {
    vec2 p = vec2(gl_FragCoord.x, screen_size.y - gl_FragCoord.y);
#ifdef HOST_GLASS
    frag = vec4(texture(wallpaper, p / screen_size).rgb, 1.0);
#else
    float cover = max(screen_size.x / photo_size.x, screen_size.y / photo_size.y);
    vec2 uv = (p - screen_size * 0.5) / (photo_size * cover) + 0.5;
    uv.y += scroll * density / (photo_size.y * cover);
    uv.y = 1.0 - abs(mod(uv.y, 2.0) - 1.0);
    frag = vec4(texture(wallpaper, uv).rgb, 1.0);
#endif
}
