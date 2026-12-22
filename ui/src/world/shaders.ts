/** The GLSL of El Encinar: a late afternoon over a holm oak wood. */

const HEAD = `#version 300 es
precision highp float;
precision highp int;
precision highp sampler2D;
`

// Shared by the sky and everything that fades into it, so the horizon has no seam.
const AIR = `
uniform vec3 u_sun;
vec3 linear(vec3 c) { return pow(clamp(c, 0.0, 1.0), vec3(2.2)); }
vec3 screen(vec3 c) {
  // A soft shoulder keeps sunlit straw from clipping to white.
  c = c * (1.0 + c / 3.2) / (1.0 + c / 1.55);
  return pow(clamp(c * 1.09, 0.0, 1.0), vec3(1.0 / 2.2));
}
vec3 haze(vec3 dir) {
  float towards = max(dot(normalize(dir.xy + 1e-5), normalize(u_sun.xy)), 0.0);
  return mix(linear(vec3(0.76, 0.81, 0.86)), linear(vec3(0.97, 0.87, 0.72)), 0.25 + 0.75 * towards * towards);
}
vec3 fogged(vec3 col, vec3 from_eye) {
  float d = length(from_eye);
  float fog = (1.0 - exp(-d / 1250.0)) * (1.0 - 0.45 * clamp(from_eye.z / 160.0, 0.0, 1.0));
  return mix(col, haze(from_eye), fog);
}
float hash21(vec2 p) {
  p = fract(p * vec2(123.34, 456.21));
  p += dot(p, p + 45.32);
  return fract(p.x * p.y);
}
float vnoise(vec2 p) {
  vec2 i = floor(p);
  vec2 f = fract(p);
  vec2 s = f * f * (3.0 - 2.0 * f);
  float a = hash21(i);
  float b = hash21(i + vec2(1.0, 0.0));
  float c = hash21(i + vec2(0.0, 1.0));
  float d = hash21(i + vec2(1.0, 1.0));
  return mix(mix(a, b, s.x), mix(c, d, s.x), s.y);
}
`

// Where the ground is, and which photo paints it.
const GROUND = `
uniform sampler2D u_heights;
uniform vec4 u_grid; // west, south, cell
uniform sampler2D u_ortho0;
uniform sampler2D u_ortho1;
uniform sampler2D u_ortho2;
uniform vec4 u_xform[3]; // home u, v; photo widths and heights per metre
uniform vec2 u_edge[3];
uniform vec3 u_mean;

float height(vec2 en) {
  ivec2 size = textureSize(u_heights, 0);
  vec2 g = clamp((en - u_grid.xy) / u_grid.z, vec2(0.0), vec2(size - 1));
  ivec2 i = min(ivec2(floor(g)), size - 2);
  vec2 f = g - vec2(i);
  float a = texelFetch(u_heights, i, 0).r;
  float b = texelFetch(u_heights, i + ivec2(1, 0), 0).r;
  float c = texelFetch(u_heights, i + ivec2(0, 1), 0).r;
  float d = texelFetch(u_heights, i + ivec2(1, 1), 0).r;
  return mix(mix(a, b, f.x), mix(c, d, f.x), f.y);
}
// Coarse to fine: each photo fades into the wider one at its edge.
#define LAYER(tex, n) { \\
  vec2 uv = vec2(u_xform[n].x + en.x * u_xform[n].z, u_xform[n].y - en.y * u_xform[n].w); \\
  vec2 edge = clamp(min(uv, 1.0 - uv) / u_edge[n], 0.0, 1.0); \\
  col = mix(col, texture(tex, uv).rgb, min(edge.x, edge.y)); }
vec3 photo(vec2 en) {
  vec3 col = u_mean;
  LAYER(u_ortho2, 2)
  LAYER(u_ortho1, 1)
  LAYER(u_ortho0, 0)
  return col;
}
`

const SUNLIGHT = `
uniform sampler2D u_shadow;
uniform sampler2D u_canopy;
uniform mat4 u_light;
// 1 in the sun, 0 in the shade of a tree.
float lit(vec3 world, float bias, int reach) {
  vec3 p = (u_light * vec4(world, 1.0)).xyz * 0.5 + 0.5;
  if (p.x <= 0.01 || p.x >= 0.99 || p.y <= 0.01 || p.y >= 0.99 || p.z > 1.0) return 1.0;
  vec2 texel = 1.0 / vec2(textureSize(u_shadow, 0));
  float sum = 0.0;
  for (int y = -reach; y <= reach; y++)
    for (int x = -reach; x <= reach; x++)
      sum += p.z - bias <= texture(u_shadow, p.xy + vec2(x, y) * texel * 1.6).r ? 1.0 : 0.0;
  float border = min(min(p.x, 1.0 - p.x), min(p.y, 1.0 - p.y));
  return mix(1.0, sum / float((2 * reach + 1) * (2 * reach + 1)), smoothstep(0.01, 0.06, border));
}
// How much of the sky the crowns above take away.
float canopy(vec2 en) {
  return texture(u_canopy, en / 520.0 + 0.5).r;
}
`

const SKY_VERT = `${HEAD}
out vec2 ndc;
void main() {
  ndc = vec2(gl_VertexID == 1 ? 3.0 : -1.0, gl_VertexID == 2 ? 3.0 : -1.0);
  gl_Position = vec4(ndc, 0.0, 1.0);
}`

const SKY_FRAG = `${HEAD}${AIR}
in vec2 ndc;
out vec4 color;
uniform vec3 u_eye;
uniform vec3 u_f;
uniform vec3 u_r; // times the tangent of half the field of view
uniform vec3 u_u;
void main() {
  vec3 dir = normalize(u_f + u_r * ndc.x + u_u * ndc.y);
  float up = clamp(dir.z, 0.0, 1.0);
  vec3 zenith = linear(vec3(0.19, 0.40, 0.66));
  vec3 middle = linear(vec3(0.48, 0.66, 0.84));
  vec3 col = mix(middle, zenith, smoothstep(0.08, 0.75, up));
  col = mix(haze(dir), col, smoothstep(-0.02, 0.30, up));
  float s = max(dot(dir, u_sun), 0.0);
  if (up > 0.02) {
    // Broken high clouds on a plane, thinning into the haze.
    vec2 uv = (u_eye.xy + 700.0 * dir.xy / (up + 0.04)) / 720.0;
    mat2 turn = mat2(1.6, -1.2, 1.2, 1.6);
    float cloud = 0.0;
    float weight = 0.53;
    for (int i = 0; i < 4; i++) {
      cloud += weight * vnoise(uv);
      uv = turn * uv;
      weight *= 0.52;
    }
    float cover = smoothstep(0.50, 0.80, cloud) * smoothstep(0.02, 0.26, up);
    vec3 shade = linear(vec3(0.72, 0.74, 0.80));
    vec3 bright = linear(vec3(1.0, 0.95, 0.86));
    col = mix(col, mix(bright, shade, smoothstep(0.62, 0.92, cloud)), cover * 0.82);
  }
  col += vec3(1.0, 0.86, 0.62) * (0.20 * pow(s, 18.0) + 0.55 * pow(s, 300.0) + smoothstep(0.9993, 0.9998, s));
  color = vec4(screen(col), 1.0);
}`

const TERRAIN_VERT = `${HEAD}${GROUND}
layout(location = 0) in vec2 a_xy;
uniform mat4 u_vp;
uniform vec2 u_origin;
out vec3 v_world;
out vec3 v_normal;
void main() {
  vec2 en = u_origin + a_xy;
  float d = max(u_grid.z, 0.5);
  float dx = (height(en + vec2(d, 0.0)) - height(en - vec2(d, 0.0))) / (2.0 * d);
  float dy = (height(en + vec2(0.0, d)) - height(en - vec2(0.0, d))) / (2.0 * d);
  v_world = vec3(en, height(en));
  v_normal = vec3(-dx, -dy, 1.0);
  gl_Position = u_vp * vec4(v_world, 1.0);
}`

const TERRAIN_FRAG = `${HEAD}${AIR}${GROUND}${SUNLIGHT}
in vec3 v_world;
in vec3 v_normal;
out vec4 color;
uniform vec3 u_eye;
uniform vec3 u_drone;
uniform vec3 u_walker; // east, north, present
void main() {
  vec2 en = v_world.xy;
  vec3 albedo = linear(photo(en));
  float dist = length(v_world - u_eye);

  // Up close the photo turns to mush: dry grass, earth and pebbles of our own,
  // filtered by their size on screen so the horizon does not shimmer.
  float footprint = max(length(dFdx(en)), length(dFdy(en)));
  float near = 1.0 - smoothstep(0.02, 0.30, footprint);
  if (near > 0.001) {
    float patch_ = vnoise(en * 0.31 + 7.0) - 0.5;
    float clump = vnoise(en * 2.1) - 0.5;
    float grain = vnoise(mat2(8.5, -11.5, 8.5, 11.5) * en) - 0.5;
    float fine = 1.0 - smoothstep(0.018, 0.075, footprint);
    float straw = (vnoise(mat2(34.0, -8.0, 12.0, 21.0) * en) - 0.5) * fine;
    float stone = smoothstep(0.76, 0.94, vnoise(mat2(11.0, -7.0, 7.0, 11.0) * en)) * fine;
    float grass = 1.0 - smoothstep(0.10, 0.32, albedo.g);
    float rough = (0.30 * clump + 0.42 * grain + 0.60 * straw) * (0.45 + 0.55 * grass);
    vec3 tint = vec3(1.0, 0.35, -1.0) * grass * patch_ * 0.34;
    albedo *= max(vec3(0.12), 1.0 + near * (rough + tint + 0.28 * stone));
  }

  // The last few decimetres before touching down.
  float close_ = 1.0 - smoothstep(0.001, 0.006, footprint);
  float grit = close_ > 0.001 ? (vnoise(en * 90.0) + vnoise(en * 260.0) - 1.0) * close_ : 0.0;
  albedo *= 1.0 + 0.5 * grit;

  // The take-off pad, 2.3 m, as the core draws it.
  float home = length(en);
  if (home < 2.3) {
    vec2 a = abs(en);
    bool mark = (home >= 1.85 && home <= 2.05) || (a.x >= 0.55 && a.x <= 0.80 && a.y < 1.0) || (a.x < 0.80 && a.y < 0.12);
    float wear = 0.9 + 0.2 * vnoise(en * 9.0) + 0.3 * grit;
    vec3 pad = linear(mark ? vec3(0.91, 0.90, 0.86) : vec3(0.24, 0.25, 0.27)) * wear;
    albedo = mix(albedo, pad, 1.0 - smoothstep(2.22, 2.30, home));
  }

  vec3 n = normalize(v_normal);
  float sun = max(dot(n, u_sun), 0.0) * lit(v_world, 0.0014, 1);
  float shade = canopy(en);
  vec3 light = vec3(0.47, 0.55, 0.72) * (1.0 - 0.55 * shade) + vec3(0.93, 0.74, 0.47) * sun * (1.0 - 0.4 * shade);

  // The drone's shadow along the sun's ray: the higher, the wider and fainter.
  float agl = max(u_drone.z - v_world.z, 0.0);
  if (agl < 24.0) {
    vec2 under = u_drone.xy - u_sun.xy * (agl / max(u_sun.z, 0.25));
    float radius = 0.20 + 0.06 * agl;
    float dark = 0.66 * exp(-agl / 9.0) * (1.0 - smoothstep(radius * 0.45, radius * 1.5, length(en - under)));
    light *= 1.0 - dark;
  }
  if (u_walker.z > 0.5) {
    vec2 away = normalize(-u_sun.xy);
    vec2 to = en - u_walker.xy;
    float along = dot(to, away);
    float across = dot(to, vec2(-away.y, away.x));
    float d = length(vec2((along - 0.55) / 0.95, across / 0.30));
    light *= 1.0 - 0.5 * (1.0 - smoothstep(0.55, 1.15, d));
  }
  color = vec4(screen(fogged(albedo * light, v_world - u_eye)), 1.0);
}`

// Trunk and limbs in multiples of the trunk radius; crown and sprigs inside the ellipsoid.
const PLACE = `
layout(location = 0) in vec3 a_pos;
layout(location = 1) in vec3 a_normal;
layout(location = 2) in vec2 a_part;
layout(location = 3) in vec4 i_stand; // east, north, base, height
layout(location = 4) in vec4 i_shape; // crown radius, trunk radius, turn, seed
uniform vec2 u_crown; // centre and half height, as fractions of the height
vec3 place(out mat2 turn) {
  float c = cos(i_shape.z);
  float s = sin(i_shape.z);
  turn = mat2(c, s, -s, c);
  float h = i_stand.w;
  vec3 local = a_part.x < 0.5
    ? vec3(a_pos.xy * max(i_shape.y, 0.08), a_pos.z * h)
    : vec3(a_pos.xy * i_shape.x, u_crown.x * h + a_pos.z * u_crown.y * h);
  return vec3(i_stand.xy + turn * local.xy, i_stand.z + local.z);
}
`

const TREE_VERT = `${HEAD}${PLACE}
uniform mat4 u_vp;
out vec3 v_world;
out vec3 v_normal;
out vec2 v_corner;
flat out float v_part;
out float v_ao;
flat out float v_seed;
uniform vec3 u_eye;
uniform vec4 u_fade; // swaps in between x and y metres, out between z and w
void main() {
  mat2 turn;
  v_world = place(turn);
  // Past the far mesh a tree sinks into the ground: no dotted silhouettes against the sky.
  if (u_fade.w > 200.0) {
    float gone = smoothstep(u_fade.z, u_fade.w, distance(i_stand.xy, u_eye.xy));
    v_world = mix(v_world, vec3(i_stand.xy, i_stand.z), gone);
  }
  v_normal = vec3(turn * a_normal.xy, a_normal.z);
  v_corner = vec2(gl_VertexID & 1, (gl_VertexID >> 1) & 1) * 2.0 - 1.0;
  v_part = a_part.x;
  v_ao = a_part.y;
  v_seed = i_shape.w;
  gl_Position = u_vp * vec4(v_world, 1.0);
}`

const TREE_FRAG = `${HEAD}${AIR}${SUNLIGHT}
in vec3 v_world;
in vec3 v_normal;
in vec2 v_corner;
flat in float v_part;
in float v_ao;
flat in float v_seed;
out vec4 color;
uniform vec3 u_eye;
uniform vec3 u_leaf;
uniform vec4 u_fade;

float bayer(vec2 p) {
  ivec2 c = ivec2(mod(floor(p), 4.0));
  int a = ((c.x & 1) ^ (c.y & 1)) * 2 + (c.y & 1);
  int b = (((c.x >> 1) & 1) ^ ((c.y >> 1) & 1)) * 2 + ((c.y >> 1) & 1);
  return (float(a * 4 + b) + 0.5) / 16.0;
}

void main() {
  float dist = length(v_world.xy - u_eye.xy);
  // Near and far mesh take complementary pixels, so the swap has no holes.
  if (u_fade.y > u_fade.x && smoothstep(u_fade.x, u_fade.y, dist) < 1.0 - bayer(gl_FragCoord.xy)) discard;
  if (u_fade.w > u_fade.z && u_fade.w < 200.0 && 1.0 - smoothstep(u_fade.z, u_fade.w, dist) < bayer(gl_FragCoord.xy)) discard;

  float footprint = max(length(dFdx(v_world)), length(dFdy(v_world)));
  vec3 n = normalize(v_normal);
  vec3 eye = normalize(u_eye - v_world);
  vec3 albedo;
  float ndl;
  float open = v_ao;
  if (v_part < 0.5) {
    float ridge = vnoise(vec2(dot(v_world.xy, vec2(18.0, 24.0)), v_world.z * 3.5)) - 0.5;
    float crack = vnoise(vec2(dot(v_world.xy, vec2(43.0, -32.0)), v_world.z * 6.0)) - 0.5;
    albedo = linear(vec3(0.38, 0.29, 0.22)) * (1.0 + 0.88 * ridge + 0.60 * crack);
    ndl = max(dot(n, u_sun), 0.0);
  } else {
    vec2 uv = vec2(dot(v_world, vec3(1.0, 0.53, 0.34)), dot(v_world, vec3(-0.32, 0.62, 1.0)));
    float clump = vnoise(uv * vec2(2.35, 2.65)) - 0.5;
    float tuft = vnoise((v_world.xy + vec2(1.0, -1.0) * v_world.z) * 6.5) - 0.5;
    float leaf = 0.0;
    if (footprint < 0.085) {
      float layer = v_world.z * 17.0;
      vec2 shift = vec2(31.0, -17.0);
      vec2 coord = v_world.xy * vec2(18.0, 22.0) + floor(layer) * shift;
      leaf = mix(vnoise(coord), vnoise(coord + shift), smoothstep(0.0, 1.0, fract(layer)));
      leaf = (leaf - 0.5) * (1.0 - smoothstep(0.018, 0.085, footprint));
    }
    float dapple = clump * 0.55 + tuft * 0.68 + leaf * 0.80;
    if (v_part > 1.5) {
      // A sprig: a ragged cluster of leaves cut out of its square.
      vec2 q = v_corner;
      float cut = vnoise(q * 3.3 + v_seed * 91.0 + floor(v_world.z * 3.0));
      float holes = vnoise(q * 6.5 - v_seed * 47.0);
      if (length(q) > 0.45 + 0.75 * cut || holes < 0.22) discard;
    } else {
      // Only the rims of the clumps are hollowed out.
      float edge = dot(n, eye);
      if (edge * edge < (0.26 - 0.86 * dapple) * (1.0 - smoothstep(48.0, 92.0, dist))) discard;
    }
    ndl = clamp(0.14 + dot(n, u_sun) * 0.86 + 0.55 * dapple, 0.0, 1.0);
    float shift = (v_seed - 0.5) * 0.30;
    vec3 tint = u_leaf * vec3(1.0 + shift, 1.0 + shift * 0.45, 1.0 - shift * 0.5);
    albedo = linear(tint) * max(0.15, 1.0 + 1.2 * dapple);
  }

  float sun = lit(v_world, 0.004, 0) * 0.62 + 0.38;
  float hemi = 0.5 + 0.5 * n.z;
  vec3 ambient = mix(vec3(0.24, 0.27, 0.26), vec3(0.42, 0.52, 0.68), hemi);
  vec3 light = ambient * open + vec3(1.72, 1.30, 0.76) * ndl * sun * (0.45 + 0.55 * open);
  // Light through the leaves when looking towards the sun.
  if (v_part > 0.5) light += vec3(0.55, 0.50, 0.12) * pow(max(dot(-u_sun, eye), 0.0), 3.0);
  color = vec4(screen(fogged(albedo * light, v_world - u_eye)), 1.0);
}`

const SHADOW_VERT = `${HEAD}${PLACE}
uniform mat4 u_vp;
void main() {
  mat2 turn;
  gl_Position = u_vp * vec4(place(turn), 1.0);
}`
const SHADOW_FRAG = `${HEAD}
void main() {}`

// Tufts of dry grass around the camera, so that the ground has height close by.
const GRASS_VERT = `${HEAD}${AIR}${GROUND}${SUNLIGHT}
uniform mat4 u_vp;
uniform vec3 u_eye;
uniform vec2 u_origin;
uniform float u_step;
uniform int u_side;
out vec3 v_col;
void main() {
  vec2 cell = u_origin + (vec2(gl_InstanceID % u_side, gl_InstanceID / u_side) - float(u_side) * 0.5) * u_step;
  vec2 seed = floor(cell / u_step + 0.5);
  float a = hash21(seed);
  float b = hash21(seed + 17.0);
  vec2 en = cell + (vec2(a, b) - 0.5) * u_step * 1.4;
  float z = height(en);
  vec3 ground = photo(en);
  float dist = length(vec3(en, z) - u_eye);
  float reach = float(u_side) * 0.5 * u_step;
  // None on the pad, the dirt track or bare rock, fewer under the crowns.
  float grow = (1.0 - smoothstep(reach * 0.55, reach, dist))
    * step(2.6, length(en))
    * (1.0 - smoothstep(0.55, 0.66, ground.g))
    * step(0.30, hash21(seed + 5.0) + vnoise(en * 0.35) - 0.35);
  int blade = gl_VertexID / 3;
  int point = gl_VertexID % 3;
  float turn = a * 6.28 + float(blade) * 2.2;
  vec2 side = vec2(cos(turn), sin(turn));
  float tall = (0.08 + 0.17 * b * b) * grow;
  vec3 p = vec3(en + side * 0.05 * float(blade - 1), z);
  if (point == 0) p.xy -= side * 0.018 * grow;
  if (point == 1) p.xy += side * 0.018 * grow;
  if (point == 2) p += vec3(vec2(-side.y, side.x) * tall * 0.55 + side * tall * 0.2 * (b - 0.5), tall);
  vec3 albedo = linear(ground) * mix(vec3(0.85, 0.92, 0.70), vec3(1.55, 1.30, 0.75), hash21(seed + 3.0));
  float sun = u_sun.z * lit(vec3(en, z + 0.15), 0.0014, 0);
  float shade = canopy(en);
  vec3 light = vec3(0.47, 0.55, 0.72) * (1.0 - 0.55 * shade) + vec3(0.93, 0.74, 0.47) * sun * (1.0 - 0.4 * shade);
  v_col = fogged(albedo * light * (point == 2 ? 1.25 : 0.72), p - u_eye);
  gl_Position = u_vp * vec4(p, 1.0);
}`
const GRASS_FRAG = `${HEAD}${AIR}
in vec3 v_col;
out vec4 color;
void main() { color = vec4(screen(v_col), 1.0); }`

const WALKER_VERT = `${HEAD}
layout(location = 0) in vec3 a_pos;
layout(location = 1) in vec3 a_col;
uniform mat4 u_vp;
out vec3 v_col;
out vec3 v_world;
void main() {
  v_col = a_col;
  v_world = a_pos;
  gl_Position = u_vp * vec4(a_pos, 1.0);
}`
const WALKER_FRAG = `${HEAD}${AIR}
in vec3 v_col;
in vec3 v_world;
uniform vec3 u_eye;
out vec4 color;
void main() { color = vec4(screen(fogged(linear(v_col) * 1.15, v_world - u_eye)), 1.0); }`

export const SHADERS = {
  sky: [SKY_VERT, SKY_FRAG],
  terrain: [TERRAIN_VERT, TERRAIN_FRAG],
  tree: [TREE_VERT, TREE_FRAG],
  shadow: [SHADOW_VERT, SHADOW_FRAG],
  grass: [GRASS_VERT, GRASS_FRAG],
  walker: [WALKER_VERT, WALKER_FRAG],
} as const
