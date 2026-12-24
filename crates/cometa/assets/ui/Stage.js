import{D as e,K as t,Q as n,X as r,Y as i,Z as a,c as o,ct as s,j as c,lt as l,n as u,ot as d,q as f,ut as p}from"./layout.js";var m=`#version 300 es
out vec2 uv;
void main() {
  vec2 p = vec2((gl_VertexID << 1) & 2, gl_VertexID & 2);
  uv = vec2(p.x, 1. - p.y);
  gl_Position = vec4(p * 2. - 1., 0, 1);
}`,h=`#version 300 es
precision highp float;
in vec2 uv;
uniform sampler2D picture;
uniform sampler2D chroma;
uniform vec3 levels;
uniform vec3 weights;
out vec4 color;
void main() {
  color.a = 1.;
  if (weights == vec3(0)) {
    // RGB. No graphics card has textures of three bytes, and the browser converts
    // them one pixel at a time: here each pixel is three texels.
    ivec2 at = ivec2(uv * vec2(textureSize(picture, 0) / ivec2(3, 1))) * ivec2(3, 1);
    color.r = texelFetch(picture, at, 0).r;
    color.g = texelFetch(picture, at + ivec2(1, 0), 0).r;
    color.b = texelFetch(picture, at + ivec2(2, 0), 0).r;
    return;
  }
  // Luma of every pixel, and chroma of every four: that of the left column.
  float y = (texture(picture, uv).r - levels.x) * levels.y;
  vec2 left = vec2(.25 / float(textureSize(chroma, 0).x), 0);
  vec2 c = (texture(chroma, uv + left).rg - 128. / 255.) * levels.z;
  color.r = y + 2. * (1. - weights.r) * c.y;
  color.b = y + 2. * (1. - weights.b) * c.x;
  color.g = (y - weights.r * color.r - weights.b * color.b) / weights.g;
}`;function g(e,t,n){let r=e.createProgram();for(let[i,a]of[[e.VERTEX_SHADER,t],[e.FRAGMENT_SHADER,n]]){let t=e.createShader(i);if(!t)throw Error(`WebGL`);if(e.shaderSource(t,a),e.compileShader(t),!e.getShaderParameter(t,e.COMPILE_STATUS))throw Error(e.getShaderInfoLog(t)??`WebGL`);e.attachShader(r,t)}return e.linkProgram(r),r}var _=new Map;function v(e,t,n){let r=_.get(e)??new Map;_.set(e,r),n?r.set(t,n):r.delete(t);let[a,o]=[...r.values()].reduce((e,t)=>t[0]>e[0]?t:e,[0,0]);i({t:`see`,ch:e,w:a,h:o})}function y(e,n,r){let a=e.getContext(`webgl2`,{alpha:!1,antialias:!1,depth:!1,desynchronized:!0});if(!a)throw Error(`WebGL`);let o=g(a,m,h),s=e=>a.getUniformLocation(o,e),c=``;a.useProgram(o),a.uniform1i(s(`chroma`),1);for(let e of[a.TEXTURE0,a.TEXTURE1]){a.activeTexture(e),a.bindTexture(a.TEXTURE_2D,a.createTexture());for(let[e,t]of[[a.TEXTURE_MIN_FILTER,a.LINEAR],[a.TEXTURE_MAG_FILTER,a.LINEAR],[a.TEXTURE_WRAP_S,a.CLAMP_TO_EDGE],[a.TEXTURE_WRAP_T,a.CLAMP_TO_EDGE]])a.texParameteri(a.TEXTURE_2D,e,t)}a.pixelStorei(a.UNPACK_ALIGNMENT,1);let l=()=>{let t=e=>Math.round(e*devicePixelRatio);v(n,e,[t(e.clientWidth),t(e.clientHeight)])},u=new ResizeObserver(l);u.observe(e);let d=t.subscribe(e=>e&&l()),p=f(t=>{let o=new DataView(t,0,12);if(o.getUint8(8)!==n)return;let l=o.getUint16(4,!0),u=o.getUint16(6,!0),d=o.getUint8(9),f=o.getUint8(10),p=new Uint8Array(t,12),m=`${l} ${u} ${d} ${f}`,h=m===c;c=m,h||(e.width=l,e.height=u,a.viewport(0,0,l,u),a.uniform3fv(s(`weights`),d?d===1?[.2126,.7152,.0722]:d===9?[.2627,.678,.0593]:[.299,.587,.114]:[0,0,0]),a.uniform3fv(s(`levels`),f?[0,1,1]:[16/255,255/219,255/224]),r(l,u));let g=(e,t,n,r,i,o)=>{a.activeTexture(e),h?a.texSubImage2D(a.TEXTURE_2D,0,0,0,r,i,n,a.UNSIGNED_BYTE,o):a.texImage2D(a.TEXTURE_2D,0,t,r,i,0,n,a.UNSIGNED_BYTE,o)};g(a.TEXTURE0,a.R8,a.RED,d?l:l*3,u,p),d&&g(a.TEXTURE1,a.RG8,a.RG,l/2,u/2,p.subarray(l*u)),a.drawArrays(a.TRIANGLES,0,3),a.flush(),i({t:`ack`,ch:n,seq:o.getUint32(0,!0)})});return()=>{p(),d(),u.disconnect(),v(n,e)}}var b=[85,95],x=[240,265],S=[.25,4500],C=(e,t)=>[e[0]-t[0],e[1]-t[1],e[2]-t[2]],w=(e,t)=>e[0]*t[0]+e[1]*t[1]+e[2]*t[2],T=(e,t)=>[e[1]*t[2]-e[2]*t[1],e[2]*t[0]-e[0]*t[2],e[0]*t[1]-e[1]*t[0]],E=e=>{let t=Math.hypot(...e)||1;return[e[0]/t,e[1]/t,e[2]/t]};function ee(e,t,n,r,i){return new Float32Array([e[0],t[0],n[0],r[0],e[1],t[1],n[1],r[1],e[2],t[2],n[2],r[2],i[0],i[1],i[2],i[3]])}var D=(e,t)=>[e[0]*t,e[1]*t,e[2]*t];function te({at:e,f:t,r:n,u:r,tan:i},a){let[o,s]=S,c=(s+o)/(s-o),l=D(n,1/i),u=D(r,a/i);return ee(l,u,D(t,c),t,[-w(l,e),-w(u,e),-w(t,e)*c-2*s*o/(s-o),-w(t,e)])}function ne(e,t){let n=D(e,300),r=E(D(n,-1)),i=E(T(r,[0,0,1])),a=T(i,r),[o,s]=[10,700],c=2/(s-o);return ee(D(i,1/t),D(a,1/t),D(r,c),[0,0,0],[-w(i,n)/t,-w(a,n)/t,-w(r,n)*c-(s+o)/(s-o),1])}var O=(e,t,n)=>e+(t-e)*n,k=(e,t,n)=>[O(e[0],t[0],n),O(e[1],t[1],n),O(e[2],t[2],n)];function re(e,t,n){if(n>=1||Math.hypot(...C(t.at,e.at))>5)return t;let r=Math.max(0,n),i=E(k(e.f,t.f,r)),a=E(T(i,k(e.u,t.u,r))),o=e.walker&&t.walker?t.walker.map((t,n)=>n===2?t:O(e.walker?.[n]??t,t,r)):t.walker;return{at:k(e.at,t.at,r),f:i,r:a,u:T(a,i),tan:O(e.tan,t.tan,r),drone:k(e.drone,t.drone,r),walker:o}}function ie(e,t,n,r){let i=0,a=0;for(let o=0;o<e.length;o+=8){let s=Math.hypot(e[o]-t[0],e[o+1]-t[1]);if(!(s>x[1])){if(s<=b[1]){for(let t=0;t<8;t++)n[i*8+t]=e[o+t];i++}if(s>=b[0]){for(let t=0;t<8;t++)r[a*8+t]=e[o+t];a++}}}return[i,a]}function A({nx:e,ny:t,cell:n,west:r,south:i,heights:a},o,s){if(e<2||t<2)return 0;let c=Math.min(Math.max((o-r)/n,0),e-1),l=Math.min(Math.max((s-i)/n,0),t-1),u=Math.min(Math.floor(c),e-2),d=Math.min(Math.floor(l),t-2),f=(t,n)=>a[(d+n)*e+u+t];return O(O(f(0,0),f(1,0),c-u),O(f(0,1),f(1,1),c-u),l-d)}function j(e,t,n,r){let i=Math.max(e,1)*Math.min(Math.max(n,.5),4)*Math.min(Math.max(r,.3),1),a=i*Math.max(t,1)/Math.max(e,1),o=Math.min(1,1920/i,1080/a);i*=o,a*=o;let s=(e,t)=>Math.max(t,Math.round(e/2)*2);return[s(i,320),s(a,180)]}var M=`#version 300 es
precision highp float;
precision highp int;
precision highp sampler2D;
`,N=`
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
`,ae=`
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
`,oe=`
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
`,se=`${M}
out vec2 ndc;
void main() {
  ndc = vec2(gl_VertexID == 1 ? 3.0 : -1.0, gl_VertexID == 2 ? 3.0 : -1.0);
  gl_Position = vec4(ndc, 0.0, 1.0);
}`,ce=`${M}${N}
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
}`,le=`${M}${ae}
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
}`,ue=`${M}${N}${ae}${oe}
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
}`,de=`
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
`,et=`${M}${de}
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
}`,tt=`${M}${N}${oe}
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
}`,nt=`${M}${de}
uniform mat4 u_vp;
void main() {
  mat2 turn;
  gl_Position = u_vp * vec4(place(turn), 1.0);
}`,rt=`${M}
void main() {}`,it=`${M}${N}${ae}${oe}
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
}`,at=`${M}${N}
in vec3 v_col;
out vec4 color;
void main() { color = vec4(screen(v_col), 1.0); }`,ot=`${M}
layout(location = 0) in vec3 a_pos;
layout(location = 1) in vec3 a_col;
uniform mat4 u_vp;
out vec3 v_col;
out vec3 v_world;
void main() {
  v_col = a_col;
  v_world = a_pos;
  gl_Position = u_vp * vec4(a_pos, 1.0);
}`,st=`${M}${N}
in vec3 v_col;
in vec3 v_world;
uniform vec3 u_eye;
out vec4 color;
void main() { color = vec4(screen(fogged(linear(v_col) * 1.15, v_world - u_eye)), 1.0); }`,P={sky:[se,ce],terrain:[le,ue],tree:[et,tt],shadow:[nt,rt],grass:[it,at],walker:[ot,st]},F=8,ct=1024;function lt([e,t,n,r],i,a){let o=A(i,e,t),s=Math.sin(n),c=Math.cos(n),l=(n,r,i)=>[e+n*c+r*s,t-n*s+r*c,o+i],u=[],d=[],f=(e,t)=>{t.forEach(([n,r,i,o,s],c)=>{let f=u.length/6;for(let d=0;d<F;d++){let f=2*Math.PI*d/F,p=Math.cos(f),m=Math.sin(f),h=c+1===t.length?1.18:.67+.35*Math.max(0,p*a[0]+m*a[1])+.055*c;u.push(...l(n+p*o,r+m*s,i),...e.map(e=>Math.min(1,e*h/255)))}if(c!==0)for(let e=0;e<F;e++){let t=f+e,n=f+(e+1)%F;d.push(t-F,n-F,n,t-F,n,t)}})},p=r,m=.032*Math.sin(2*Math.PI*p),h=.91-.026*Math.cos(4*Math.PI*p),g=[242,128,27],_=[37,62,65];for(let e of[-1,1]){let t=(p+(e>0?.5:0))%1,n=Math.PI*Math.max(0,(t-.57)/.43),r=t<.57?.383-1.344*t:-.383*Math.cos(n),a=e*.105,[s,c]=l(a,r,0),u=A(i,s,c)-o+Math.sin(n)*.13,d=h-u-.08,_=Math.max(Math.hypot(d,r),.01),v=Math.sqrt(Math.max(0,.46**2-.25*_*_))/_,y=[a,.5*r+v*d,h-.5*d+v*r];f([74,47,30],[[a,r+.055,u,.066,.139],[a,r+.055,u+.055,.072,.14],[a,r,u+.14,.061,.071]]),f([40,47,55],[[a,r,u+.106,.063,.075],[a,y[1],y[2],.081,.086],[a+m,0,h,.098,.116]]);let b=e*.22+m,x=-r*.49,S=.053-r*.085,C=[b+.04*e,-r*.85+.08,h-.064+.34*r*r];f([187,125,86],[[C[0],C[1]+.025,C[2]-.09,.046,.05],[C[0],C[1],C[2]+.026,.047,.055]]),f(g,[[C[0],C[1],C[2],.057,.065],[b+.045*e,x,h+.19,.07,.08],[b,S,h+.49,.087,.092],[b,S,h+.56,0,0]])}f(g,[[m,0,h-.04,.204,.148],[m,.012,h+.12,.18,.14],[m,.054,h+.455,.234,.163],[m,.07,h+.557,.185,.133],[m,.07,h+.588,0,0]]),f([69,44,31],[[m,.078,h+.545,.078,.065],[m,.092,h+.65,.106,.109],[m,.095,h+.764,.099,.098]]),f([255,177,49],[[m,.083,h+.707,.118,.117],[m,.083,h+.761,.113,.115],[m,.09,h+.82,.074,.072],[m,.09,h+.844,0,0]]),f([201,88,23],[[m,.08,h+.706,.121,.123],[m,.08,h+.738,.122,.122]]),f([226,102,17],[[m,0,h+.51,.14,.142],[m,0,h+.592,.147,.133],[m,.032,h+.611,.105,.09]]);for(let e of[-1,1])f(_,[[m+e*.126,-.083,h+.373,.028,.039],[m+e*.163,-.054,h+.502,.027,.041],[m+e*.15,.02,h+.565,.023,.04]]);return f(_,[[m,-.149,h+.035,.134,.096],[m,-.141,h+.189,.163,.113],[m,-.099,h+.482,.152,.119],[m,-.09,h+.545,.108,.092],[m,-.09,h+.562,0,0]]),f([64,97,96],[[m,-.244,h+.086,.119,.024],[m,-.232,h+.281,.124,.047],[m,-.225,h+.314,0,0]]),f([216,197,135],[[m,-.208,h+.365,.097,.027],[m,-.204,h+.39,.097,.027]]),{vertices:new Float32Array(u),indices:new Uint16Array(d)}}var I=[960,540],ut=8,L=2048,dt=260,en=[[84,98,46],[52,80,54],[96,104,58]],tn=90,R=.62;function z(e,[t,n]){let r=g(e,t,n);if(!e.getProgramParameter(r,e.LINK_STATUS))throw Error(e.getProgramInfoLog(r)??`link`);let i=new Map;return{use:()=>e.useProgram(r),at:t=>(i.has(t)||i.set(t,e.getUniformLocation(r,t)),i.get(t)??null)}}function B(e,t,n){let r=e.createTexture();e.activeTexture(e.TEXTURE0+t),e.bindTexture(e.TEXTURE_2D,r);let i=[[e.TEXTURE_MIN_FILTER,n],[e.TEXTURE_MAG_FILTER,n===e.NEAREST?e.NEAREST:e.LINEAR],[e.TEXTURE_WRAP_S,e.CLAMP_TO_EDGE],[e.TEXTURE_WRAP_T,e.CLAMP_TO_EDGE]];for(let[t,n]of i)e.texParameteri(e.TEXTURE_2D,t,n);return r}function V(e,t,n,r=e.STATIC_DRAW){let i=e.createBuffer();return e.bindBuffer(t,i),e.bufferData(t,n,r),i}function H(e,t,n,r,i,a=0){e.enableVertexAttribArray(t),e.vertexAttribPointer(t,n,e.FLOAT,!1,r,i),e.vertexAttribDivisor(t,a)}function nn(e,t){let n=1024,r=document.createElement(`canvas`);r.width=r.height=n;let i=r.getContext(`2d`);if(!i)throw Error(`2d`);let a=n/(2*dt);i.fillStyle=`#000`,i.fillRect(0,0,n,n);for(let{stand:r}of e)for(let e=0;e<r.length;e+=8){let[o=0,s=0,,c=0,l=0]=r.subarray(e,e+5),u=n/2+(o-t[0]*c*.25)*a,d=n/2+(s-t[1]*c*.25)*a,f=Math.max(l*1.35*a,1),p=i.createRadialGradient(u,d,0,u,d,f);p.addColorStop(0,`rgba(255,255,255,0.85)`),p.addColorStop(.55,`rgba(255,255,255,0.55)`),p.addColorStop(1,`rgba(255,255,255,0)`),i.fillStyle=p,i.fillRect(u-f,d-f,f*2,f*2)}return r}function rn(e,t){let n=z(e,P.sky),r=z(e,P.terrain),i=z(e,P.tree),a=z(e,P.shadow),o=z(e,P.grass),s=z(e,P.walker),c=e.createVertexArray(),{grid:l,sun:u}=t,d=ne(u,dt);B(e,0,e.NEAREST),e.pixelStorei(e.UNPACK_ALIGNMENT,1),e.texImage2D(e.TEXTURE_2D,0,e.R32F,l.nx,l.ny,0,e.RED,e.FLOAT,l.heights);let f=e.getExtension(`EXT_texture_filter_anisotropic`);t.photos.forEach((t,n)=>{B(e,1+n,e.LINEAR_MIPMAP_LINEAR),e.texImage2D(e.TEXTURE_2D,0,e.RGB8,e.RGB,e.UNSIGNED_BYTE,t.image),t.image.close(),e.generateMipmap(e.TEXTURE_2D),f&&e.texParameterf(e.TEXTURE_2D,f.TEXTURE_MAX_ANISOTROPY_EXT,8)});let p=B(e,4,e.NEAREST);e.texStorage2D(e.TEXTURE_2D,1,e.DEPTH_COMPONENT24,L,L),B(e,5,e.LINEAR),e.texImage2D(e.TEXTURE_2D,0,e.R8,e.RED,e.UNSIGNED_BYTE,nn(t.trees,u));let m=t.rings.map(t=>{let n=e.createVertexArray();return e.bindVertexArray(n),V(e,e.ARRAY_BUFFER,t.verts),H(e,0,2,8,0),V(e,e.ELEMENT_ARRAY_BUFFER,t.indices),{vao:n,count:t.indices.length,step:t.step}}),h=t.trees.map(({crown:t,meshes:n,stand:r})=>({crown:t,stand:r,lists:n.map(()=>new Float32Array(r.length)),meshes:n.map(({verts:t,indices:n})=>{let i=e.createVertexArray();e.bindVertexArray(i),V(e,e.ARRAY_BUFFER,t),H(e,0,3,32,0),H(e,1,3,32,12),H(e,2,2,32,24),V(e,e.ELEMENT_ARRAY_BUFFER,n);let a=V(e,e.ARRAY_BUFFER,r.byteLength,e.DYNAMIC_DRAW);return H(e,3,4,32,0,1),H(e,4,4,32,16,1),{vao:i,count:n.length,places:a}})})),g={vao:e.createVertexArray(),count:0,verts:null,index:null};e.bindVertexArray(g.vao),g.verts=V(e,e.ARRAY_BUFFER,ct*24,e.DYNAMIC_DRAW),H(e,0,3,24,0),H(e,1,3,24,12),g.index=V(e,e.ELEMENT_ARRAY_BUFFER,ct*12,e.DYNAMIC_DRAW),e.bindVertexArray(null);let _=e.createFramebuffer();e.bindFramebuffer(e.FRAMEBUFFER,_),e.framebufferTexture2D(e.FRAMEBUFFER,e.DEPTH_ATTACHMENT,e.TEXTURE_2D,p,0),e.drawBuffers([e.NONE]),e.viewport(0,0,L,L),e.enable(e.DEPTH_TEST),e.clear(e.DEPTH_BUFFER_BIT),a.use(),e.uniformMatrix4fv(a.at(`u_vp`),!1,d);for(let t of h){let n=t.meshes[0];n&&(e.uniform2fv(a.at(`u_crown`),t.crown),e.bindVertexArray(n.vao),e.bindBuffer(e.ARRAY_BUFFER,n.places),e.bufferSubData(e.ARRAY_BUFFER,0,t.stand),e.drawElementsInstanced(e.TRIANGLES,n.count,e.UNSIGNED_INT,0,t.stand.length/8))}e.deleteFramebuffer(_);let v=Math.min(4,e.getParameter(e.MAX_SAMPLES)),[y,S,C]=[e.createFramebuffer(),e.createFramebuffer(),e.createFramebuffer()],w=e.createRenderbuffer(),T=e.createRenderbuffer(),E=e.createRenderbuffer(),ee=e.createRenderbuffer();function D(t,n){e.bindFramebuffer(e.FRAMEBUFFER,t);for(let[t,r,i,a,o,s]of n)e.bindRenderbuffer(e.RENDERBUFFER,r),e.renderbufferStorageMultisample(e.RENDERBUFFER,s,i,a,o),e.framebufferRenderbuffer(e.FRAMEBUFFER,t,e.RENDERBUFFER,r);if(e.checkFramebufferStatus(e.FRAMEBUFFER)!==e.FRAMEBUFFER_COMPLETE)throw Error(`framebuffer`)}D(C,[[e.COLOR_ATTACHMENT0,ee,e.RGBA8,I[0],I[1],0]]);let O=[0,0];function k(t,n){(O[0]!==t||O[1]!==n)&&(O=[t,n],D(y,[[e.COLOR_ATTACHMENT0,w,e.RGBA8,t,n,v],[e.DEPTH_ATTACHMENT,T,e.DEPTH_COMPONENT24,t,n,v]]),D(S,[[e.COLOR_ATTACHMENT0,E,e.RGBA8,t,n,0]]))}let re=[[0,0,b[0],b[1]],[b[0],b[1],x[0],x[1]]],A=new Uint8Array(ut+I[0]*I[1]*4);A[0]=2;let j=V(e,e.PIXEL_PACK_BUFFER,I[0]*I[1]*4,e.STREAM_READ);e.bindBuffer(e.PIXEL_PACK_BUFFER,null);let M=null,N=e.getExtension(`WEBGL_debug_renderer_info`);return{draw:function(a,f,p,_){k(f,p);let v=f/p,b=te(a,v);e.bindFramebuffer(e.FRAMEBUFFER,y),e.viewport(0,0,f,p),e.depthMask(!0),e.clear(e.DEPTH_BUFFER_BIT),e.disable(e.DEPTH_TEST),e.disable(e.CULL_FACE),n.use(),e.uniform3fv(n.at(`u_sun`),u),e.uniform3fv(n.at(`u_eye`),a.at),e.uniform3fv(n.at(`u_f`),a.f),e.uniform3f(n.at(`u_r`),a.r[0]*a.tan,a.r[1]*a.tan,a.r[2]*a.tan);let x=a.tan/v;e.uniform3f(n.at(`u_u`),a.u[0]*x,a.u[1]*x,a.u[2]*x),e.bindVertexArray(c),e.drawArrays(e.TRIANGLES,0,3),e.enable(e.DEPTH_TEST);let C=n=>{n.use(),e.uniformMatrix4fv(n.at(`u_vp`),!1,b),e.uniformMatrix4fv(n.at(`u_light`),!1,d),e.uniform3fv(n.at(`u_sun`),u),e.uniform3fv(n.at(`u_eye`),a.at),e.uniform4f(n.at(`u_grid`),l.west,l.south,l.cell,0),e.uniform1i(n.at(`u_heights`),0),e.uniform1i(n.at(`u_shadow`),4),e.uniform1i(n.at(`u_canopy`),5),e.uniform3fv(n.at(`u_mean`),t.mean),t.photos.forEach((t,r)=>{e.uniform1i(n.at(`u_ortho${r}`),1+r),e.uniform4fv(n.at(`u_xform[${r}]`),t.xform),e.uniform2fv(n.at(`u_edge[${r}]`),t.edge)})};if(C(r),e.uniform3fv(r.at(`u_drone`),a.drone),e.uniform3f(r.at(`u_walker`),_?.[0]??0,_?.[1]??0,+!!_),e.enable(e.CULL_FACE),m.forEach((t,n)=>{n&&e.enable(e.POLYGON_OFFSET_FILL),e.polygonOffset(n,1.5*n),e.uniform2f(r.at(`u_origin`),Math.round(a.at[0]/t.step)*t.step,Math.round(a.at[1]/t.step)*t.step),e.bindVertexArray(t.vao),e.drawElements(e.TRIANGLES,t.count,e.UNSIGNED_INT,0)}),e.disable(e.POLYGON_OFFSET_FILL),e.disable(e.CULL_FACE),i.use(),e.uniformMatrix4fv(i.at(`u_vp`),!1,b),e.uniformMatrix4fv(i.at(`u_light`),!1,d),e.uniform3fv(i.at(`u_sun`),u),e.uniform3fv(i.at(`u_eye`),a.at),e.uniform1i(i.at(`u_shadow`),4),h.forEach((t,n)=>{let[r,o]=t.lists,s=en[n];if(!r||!o||!s)return;let c=ie(t.stand,a.at,r,o);e.uniform2fv(i.at(`u_crown`),t.crown),e.uniform3f(i.at(`u_leaf`),s[0]/255,s[1]/255,s[2]/255),t.meshes.forEach((n,r)=>{let a=c[r],o=t.lists[r],s=re[r];a&&o&&s&&(e.uniform4fv(i.at(`u_fade`),s),e.bindVertexArray(n.vao),e.bindBuffer(e.ARRAY_BUFFER,n.places),e.bufferSubData(e.ARRAY_BUFFER,0,o,0,a*8),e.drawElementsInstanced(e.TRIANGLES,n.count,e.UNSIGNED_INT,0,a))})}),_){let t=lt(_,l,u);s.use(),e.uniformMatrix4fv(s.at(`u_vp`),!1,b),e.uniform3fv(s.at(`u_sun`),u),e.uniform3fv(s.at(`u_eye`),a.at),e.bindVertexArray(g.vao),e.bindBuffer(e.ARRAY_BUFFER,g.verts),e.bufferSubData(e.ARRAY_BUFFER,0,t.vertices),e.bufferSubData(e.ELEMENT_ARRAY_BUFFER,0,t.indices),e.drawElements(e.TRIANGLES,t.indices.length,e.UNSIGNED_SHORT,0)}if(a.drone[2]<45){C(o);let t=tn*R/4,n=e=>Math.round((a.at[e]+a.f[e]*t)/R)*R;e.uniform2f(o.at(`u_origin`),n(0),n(1)),e.uniform1f(o.at(`u_step`),R),e.uniform1i(o.at(`u_side`),tn),e.bindVertexArray(c),e.drawArraysInstanced(e.TRIANGLES,0,9,8100)}e.bindVertexArray(null),e.bindFramebuffer(e.READ_FRAMEBUFFER,y),e.bindFramebuffer(e.DRAW_FRAMEBUFFER,S),e.blitFramebuffer(0,0,f,p,0,0,f,p,e.COLOR_BUFFER_BIT,e.NEAREST),e.bindFramebuffer(e.READ_FRAMEBUFFER,S),e.bindFramebuffer(e.DRAW_FRAMEBUFFER,null),e.blitFramebuffer(0,0,f,p,0,0,f,p,e.COLOR_BUFFER_BIT,e.NEAREST)},capture:function(t){if(M)return!1;let[n,r]=I;e.bindFramebuffer(e.READ_FRAMEBUFFER,S),e.bindFramebuffer(e.DRAW_FRAMEBUFFER,C);let[i=0,a=0]=O;e.blitFramebuffer(0,0,i,a,0,r,n,0,e.COLOR_BUFFER_BIT,e.LINEAR),e.bindFramebuffer(e.READ_FRAMEBUFFER,C),e.bindBuffer(e.PIXEL_PACK_BUFFER,j),e.readPixels(0,0,n,r,e.RGBA,e.UNSIGNED_BYTE,0),e.bindBuffer(e.PIXEL_PACK_BUFFER,null);let o=e.fenceSync(e.SYNC_GPU_COMMANDS_COMPLETE,0);return o&&(M={sync:o,at:t}),e.flush(),!0},collect:function(t){if(!M)return null;let n=e.clientWaitSync(M.sync,0,0);if(n===e.TIMEOUT_EXPIRED)return null;let{sync:r,at:i}=M;return M=null,e.deleteSync(r),n===e.WAIT_FAILED?null:(e.bindBuffer(e.PIXEL_PACK_BUFFER,j),e.getBufferSubData(e.PIXEL_PACK_BUFFER,0,A,ut),e.bindBuffer(e.PIXEL_PACK_BUFFER,null),new DataView(A.buffer).setUint32(4,Math.max(0,Math.round(t-i)),!0),A)},card:String(e.getParameter(N?N.UNMASKED_RENDERER_WEBGL:e.RENDERER))}}function an(e){let t=new DataView(e).getUint32(0,!0),n=JSON.parse(new TextDecoder().decode(new Uint8Array(e,4,t))),r=4+t,i=({at:t,len:n})=>new Float32Array(e,r+t,n),a=({at:t,len:n})=>new Uint32Array(e,r+t,n);return{grid:{...n.grid,heights:i(n.grid.heights)},rings:n.rings.map(e=>({step:e.step,verts:i(e.verts),indices:a(e.indices)})),trees:n.trees.map(e=>({crown:e.crown,stand:i(e.stand),meshes:e.meshes.map(e=>({verts:i(e.verts),indices:a(e.indices)}))})),ortho:n.ortho,mean:n.mean,sun:n.sun}}async function on(e){let t=async t=>{let n=await fetch(new URL(`scene/${e}/${t}`,document.baseURI));if(!n.ok)throw Error(`${t}: ${n.status}`);return n},{ortho:n,...r}=an(await(await t(`scene.bin`)).arrayBuffer()),i=await Promise.all(n.map(async({xform:e,fade:n},r)=>({image:await createImageBitmap(await(await t(`ortho${r}.jpg`)).blob()),xform:e,edge:n})));return{...r,photos:i}}var sn=250,cn=1e4,ln=1e3/30,un=3e4,dn=`released`,U=document.createElement(`canvas`);U.className=`invisible block h-full w-full`,U.setAttribute(`aria-hidden`,`true`);var W=null,er=null,G=``,tr=!1,K=[],nr=0,rr=0,q=null,J=null,Y=``,ir=0,X=0,Z=4,ar=!1,or=0,Q=0,sr=[],cr=0,lr=function(){let e=1,t=0,n=0,r=[];return i=>{if(r.push(i),r.length<90)return e;let a=r.sort((e,t)=>e-t)[60];return r=[],n>0&&n--,a>20&&e>.5?(e=Math.max(.5,e*.85),n=20,t=0):a<17.5&&e<1&&!n&&++t>=4&&(e=Math.min(1,e*1.1),t=0),e}}(),ur=1,dr=new TextEncoder;function $(e){let t=dr.encode(JSON.stringify(e)),n=new Uint8Array(t.length+1);n[0]=1,n.set(t,1),r(n)}function ei(e){U.classList.toggle(`invisible`,!e);for(let{copy:t}of K)t.classList.toggle(`invisible`,!e)}function ti(){for(let{box:e,copy:t}of K){if(!t.isConnected)continue;let[n,r]=j(e.clientWidth,e.clientHeight,devicePixelRatio,1);(t.width!==n||t.height!==r)&&(t.width=n,t.height=r),t.getContext(`2d`,{alpha:!1})?.drawImage(U,0,0,n,r)}}function ni(e,t=!0){G=String(e instanceof Error?e.message:e).slice(0,200),W=null,ei(!1),$({state:`off`,why:G}),console.warn(`world`,G),t&&setTimeout(()=>{G=``},cn)}async function ri(e){tr=!0,$({state:`loading`});try{if(!(er??=U.getContext(`webgl2`,{alpha:!1,antialias:!1,depth:!1,powerPreference:`high-performance`})))throw Error(`WebGL 2`);let t=await on(e.version);if(er.isContextLost())throw Error(`context lost`);W=rn(er,t),Y=``}catch(e){ni(e)}tr=!1}U.addEventListener(`webglcontextlost`,e=>{e.preventDefault(),G!==dn&&ni(`context lost`,!1)}),U.addEventListener(`webglcontextrestored`,()=>{G=``}),document.addEventListener(`visibilitychange`,()=>{document.hidden&&K.length&&$({state:`off`,why:`hidden`})});function ii(e){nr=requestAnimationFrame(ii);let t=e-or;or=e,t<100&&(!ar||t<Z*.75)&&(Z+=(t-Z)/20),ar=!1;let n=a(`scene`).peek();if(!n){q=J=null,ei(!1);return}let i=n.readback&&W?.collect(performance.now());if(i&&r(i),Q&&e-Q<(Math.round(n.rest/Z)-.5)*Z)return;if(!W){!tr&&!G&&ri(n),e-X>=sn&&(X=e,$(G?{state:`off`,why:G}:{state:`loading`}));return}let o=a(`pose`).peek();if(!o)return;J?.pose!==o&&(q=J,J={pose:o,at:e});let s=Q?e-Q:0;Q=e;let c=K.at(-1)?.box;if(!c?.clientWidth)return;let l=q?J.at-q.at:0,u=l>0&&l<200?(e-J.at)/l:1,d=q?re(q.pose,J.pose,u):J.pose,f=n.readback?Math.max(1,I[0]/c.clientWidth/devicePixelRatio):1,[p,m]=j(c.clientWidth*f,c.clientHeight*f,devicePixelRatio,n.quality*ur);(U.width!==p||U.height!==m)&&(U.width=p,U.height=m,Y=``),U.style.imageRendering=n.fast?`pixelated`:`auto`;let h=n.readback&&e>=ir-3,g=JSON.stringify(d);if(g!==Y||h){try{W.draw(d,p,m,d.walker),ar=!0,ti(),h&&W.capture(e)&&(ir=(e-ir<ln?ir:e)+ln)}catch(e){ni(e);return}g!==Y&&s>0&&s<250&&(ur=lr(t),sr.push(Math.round(s*100)/100)),Y=g,ei(!0)}if(cr++,e-X>=sn){let t=X?cr*1e3/(e-X):0;X=e,cr=0,U.dataset.fps=t.toFixed(0),U.dataset.size=`${p}x${m}`,$({state:`on`,w:p,h:m,fps:t,gpu:W.card,ms:sr}),sr=[]}}function ai(){for(let{box:e,copy:t}of K.slice(0,-1))e.append(t);let e=K.at(-1);e?(e.copy.remove(),e.box.append(U)):U.remove(),Y=``,Q=0}function oi(){let e=er?.getExtension(`WEBGL_lose_context`);e&&(G=dn,W=null,ei(!1),e.loseContext(),setTimeout(()=>e.restoreContext(),1e3))}function si(e){let t=document.createElement(`canvas`);t.className=U.className,t.setAttribute(`aria-hidden`,`true`);let n={box:e,copy:t};return K.push(n),clearTimeout(rr),ai(),nr||=requestAnimationFrame(ii),()=>{K.splice(K.indexOf(n),1),t.remove(),ai(),K.length||(cancelAnimationFrame(nr),nr=0,rr=setTimeout(oi,un))}}function ci({onShow:t}){let r=n(`scene`);n(`pose`);let i=d(null),a=!!r;return l(()=>{if(a&&i.current)return t(),si(i.current)},[a]),e(`div`,{ref:i,class:`pointer-events-none absolute inset-0`})}function li({channel:t,fill:n,children:r,class:i}){let a=d(null),[o,u]=s(16/9);return l(()=>{if(a.current)return y(a.current,t,(e,t)=>u(e/t))},[t]),e(`div`,{class:c(`@container-size absolute inset-0 overflow-hidden`,i),children:e(`div`,{class:`absolute top-1/2 left-1/2 -translate-x-1/2 -translate-y-1/2`,style:{aspectRatio:o,width:`${n?`max`:`min`}(100cqw, calc(100cqh * ${o}))`},children:[e(`canvas`,{ref:a,class:`block h-full w-full`}),t===0&&e(ci,{onShow:()=>u(16/9)}),r]})})}function ui({boxes:t}){return e(p,{children:t.map(t=>e(`div`,{class:c(`absolute border-2 border-current shadow-[0_0_0_1px_rgb(0_0_0/.5)]`,o[t.tone]),style:{left:`${t.x*100}%`,top:`${t.y*100}%`,width:`${t.w*100}%`,height:`${t.h*100}%`},children:e(`span`,{class:c(`absolute left-[-2px] whitespace-nowrap px-1.5 font-semibold text-ink text-xs`,u[t.tone],t.y>.05?`bottom-full`:`top-0`),children:t.label})},`${t.label}${t.x}${t.y}`))})}function di({x:t,y:n,label:r,tone:i,ring:a}){return e(`div`,{class:c(`absolute inset-0`,o[i]),children:[a&&e(`svg`,{class:`absolute inset-0 h-full w-full`,viewBox:`0 0 1 1`,preserveAspectRatio:`none`,"aria-hidden":`true`,children:e(`polygon`,{points:a.map(e=>e.join()).join(` `),fill:`none`,stroke:`currentColor`,"stroke-width":`2`,"stroke-dasharray":`6 5`,"vector-effect":`non-scaling-stroke`})}),t>=0&&t<=1&&n>=0&&n<=1&&e(`span`,{class:`absolute grid -translate-x-1/2 -translate-y-full justify-items-center gap-1 pb-1`,style:{left:`${t*100}%`,top:`${n*100}%`},children:[e(`span`,{class:`on-video whitespace-nowrap font-medium text-sm`,children:r}),e(`span`,{class:`size-2 rotate-45 bg-current`})]})]})}function ea({children:t}){let n=a(`picture`).value,r=a(`boxes`).value,i=a(`aim`).value;return e(li,{channel:0,fill:n.fill,class:c(!n.live&&`[&_canvas]:opacity-35`),children:[t,i&&e(di,{...i}),e(ui,{boxes:r})]})}export{ea as n,li as r,ui as t};