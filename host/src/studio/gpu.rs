// Draws a picture with the graphics card, by OpenGL 3.3: the things as boxes, balls and meshes, a map of the sun's shadows,
// then haze, what corners keep from the light, and the glow around bright things. The light has the formulas of `engine/src/render.rt`.
// The picture comes back as pixels, so that the editor's lines and everything else work as they do without a card.
use crate::play::Frame;
use rattle_engine::engine::Engine;
use rattle_engine::fixed::ONE;
use rattle_engine::bounce::MANY;
use rattle_engine::render::{self, Item, Scene};
use rattle_engine::schema::{FOG, INDIRECT, SHADOWS, SKY};
use std::collections::HashMap;
use std::ffi::{CStr, CString, c_char, c_void};
use std::ptr::{null, null_mut};
use windows_sys::Win32::Graphics::Gdi::{GetDC, HDC};
use windows_sys::Win32::Graphics::OpenGL::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, DispatchMessageW, MSG, PM_REMOVE, PeekMessageW, WS_POPUP};

// What `opengl32.dll` doesn't have by itself.
macro_rules! more {
    ($($name:ident($($arg:ty),*) $(-> $out:ty)?;)*) => {
        #[allow(non_snake_case)]
        struct More { $($name: unsafe extern "system" fn($($arg),*) $(-> $out)?,)* }
        impl More {
            fn load() -> Result<More, String> {
                Ok(More { $($name: unsafe {
                    let name = concat!("gl", stringify!($name), "\0");
                    let f = wglGetProcAddress(name.as_ptr()).ok_or(concat!("no gl", stringify!($name)))?;
                    std::mem::transmute::<unsafe extern "system" fn() -> isize, unsafe extern "system" fn($($arg),*) $(-> $out)?>(f)
                },)* })
            }
        }
    };
}

more! {
    CreateShader(u32) -> u32;
    ShaderSource(u32, i32, *const *const c_char, *const i32);
    CompileShader(u32);
    GetShaderiv(u32, u32, *mut i32);
    GetShaderInfoLog(u32, i32, *mut i32, *mut c_char);
    CreateProgram() -> u32;
    AttachShader(u32, u32);
    LinkProgram(u32);
    GetProgramiv(u32, u32, *mut i32);
    GetProgramInfoLog(u32, i32, *mut i32, *mut c_char);
    UseProgram(u32);
    GetUniformLocation(u32, *const c_char) -> i32;
    Uniform1i(i32, i32);
    Uniform1fv(i32, i32, *const f32);
    Uniform3fv(i32, i32, *const f32);
    Uniform4fv(i32, i32, *const f32);
    GenBuffers(i32, *mut u32);
    BindBuffer(u32, u32);
    BufferData(u32, isize, *const c_void, u32);
    GenVertexArrays(i32, *mut u32);
    BindVertexArray(u32);
    EnableVertexAttribArray(u32);
    VertexAttribPointer(u32, i32, u32, u8, i32, *const c_void);
    VertexAttribDivisor(u32, u32);
    DrawArraysInstanced(u32, i32, i32, i32);
    ActiveTexture(u32);
    TexImage3D(u32, i32, i32, i32, i32, i32, i32, u32, u32, *const c_void);
    GenFramebuffers(i32, *mut u32);
    BindFramebuffer(u32, u32);
    CheckFramebufferStatus(u32) -> u32;
    FramebufferTexture2D(u32, u32, u32, u32, i32);
    FramebufferTextureLayer(u32, u32, u32, i32, i32);
    FramebufferRenderbuffer(u32, u32, u32, u32);
    GenRenderbuffers(i32, *mut u32);
    BindRenderbuffer(u32, u32);
    RenderbufferStorageMultisample(u32, i32, u32, i32, i32);
    TexBuffer(u32, u32, u32);
    TexSubImage3D(u32, i32, i32, i32, i32, i32, i32, i32, u32, u32, *const c_void);
    GenerateMipmap(u32);
    BlitFramebuffer(i32, i32, i32, i32, i32, i32, i32, i32, u32, u32);
}

const GL_TEXTURE0: u32 = 0x84C0;
const ARRAY_BUFFER: u32 = 0x8892;
const STREAM_DRAW: u32 = 0x88E0;
const STATIC_DRAW: u32 = 0x88E4;
const FRAMEBUFFER: u32 = 0x8D40;
const READ_FRAMEBUFFER: u32 = 0x8CA8;
const DRAW_FRAMEBUFFER: u32 = 0x8CA9;
const RENDERBUFFER: u32 = 0x8D41;
const COLOR0: u32 = 0x8CE0;
const DEPTH_AT: u32 = 0x8D00;
const RGBA16F: u32 = 0x881A;
const R8: u32 = 0x8229;
const DEPTH32F: u32 = 0x8CAC;
const DEPTH: u32 = 0x1902;
const FLOAT: u32 = 0x1406;
const HALF_FLOAT: u32 = 0x140B;
const TEXTURE_ARRAY: u32 = 0x8C1A;
const EDGE: i32 = 0x812F; // GL_CLAMP_TO_EDGE
const DEPTH_CLAMP: u32 = 0x864F;
const MULTISAMPLE: u32 = 0x809D;
const BGR: u32 = 0x80E0;

const MAP: i32 = 2048; // texels of a side of the shadow map
const SIDE: i32 = 256; // texels of a side of what a lamp sees
const MOST_LAMPS: usize = 16;
const PARTS: usize = 3; // of the shadow map, each for things farther away
const STEPS: usize = 5; // of the glow, each half as large
const SAMPLES: i32 = 4;
const CORNERS: [(usize, f64); 4] = [(96, 150.0), (48, 40.0), (24, 10.0), (12, 0.0)]; // around a ball of more than so many pixels
const PER_THING: usize = 26; // numbers
const TEXTURE_BUFFER: u32 = 0x8C2A;
const RGBA32F: u32 = 0x8814;
const SMALL: usize = 64; // texels of a side of a texture in a mirror
const MOST_FACES: usize = 200; // of a mesh in a mirror; one with more shows as its box
const MOST_SMALL: usize = 64; // of those textures; what has another shows its average color

// One thing: middle, half size, axes, color; then what it is made of.
const THING_VS: &str = "#version 330
layout(location=0) in vec3 at; layout(location=1) in vec3 side;
layout(location=2) in vec3 mid; layout(location=3) in vec3 halved;
layout(location=4) in vec3 ax; layout(location=5) in vec3 ay; layout(location=6) in vec3 az;
layout(location=7) in vec4 paint; layout(location=8) in vec4 stuff; layout(location=9) in vec3 ball;
uniform vec3 right, up, forward; uniform vec4 lens; uniform float flat_;
uniform vec3 map_right, map_up, map_sun, map_mid; uniform vec4 map_size; uniform float to_map;
out vec3 place; out vec3 own_place; flat out vec3 own_half; out vec3 own_side; flat out mat3 axes; flat out vec4 color; flat out vec4 made; flat out float round_; flat out vec2 mirror;
void main() {
  own_half = halved; own_place = at * halved; own_side = side; axes = mat3(ax, ay, az); color = paint; made = stuff; round_ = ball.x; mirror = ball.yz;
  place = mid + axes * own_place;
  if (to_map > 1.5) {
    // One of the six sides of what a lamp sees, a little wider than it has to be, for the soft edge.
    vec3 p = place - map_mid; float z = dot(p, map_sun), n = map_size.y, f = map_size.z;
    gl_Position = vec4(dot(p, map_right) * 0.96, dot(p, map_up) * 0.96, (z * (f + n) - 2.0 * f * n) / (f - n), z);
    return;
  }
  if (to_map > 0.5) {
    vec3 p = place - map_mid;
    gl_Position = vec4(dot(p, map_right) / map_size.x, dot(p, map_up) / map_size.x, (map_size.y - dot(place, map_sun)) / map_size.z, 1.0);
    return;
  }
  float z = dot(place, forward);
  float n = lens.z, f = lens.w;
  gl_Position = flat_ > 0.5 ? vec4(dot(place, right) / lens.x, dot(place, up) / lens.y, 2.0 * (z - n) / (f - n) - 1.0, 1.0)
    : vec4(dot(place, right) / lens.x, dot(place, up) / lens.y, (z * (f + n) - 2.0 * f * n) / (f - n), z);
}";

// The texture's place on a surface, as `unwrap_at` in render.rt has it: the same faces, directions and sizes.
const SKIN: &str = "
in vec3 place; in vec3 own_place; flat in vec3 own_half; in vec3 own_side; flat in mat3 axes; flat in vec4 color; flat in vec4 made; flat in float round_;
uniform sampler2D skin; uniform float skinned;
const float PI = 3.14159265;
struct On { vec2 uv; vec2 dx; vec2 dy; vec3 tu; vec3 tv; };
On unwrap(vec3 n, vec3 at, vec3 own_half, float tile, bool ball, out float whole) {
  On o; vec2 size; whole = 0.0;
  if (ball) {
    n = normalize(at);
    o.uv = vec2(atan(n.x, n.z) / (2.0 * PI) + 0.5, 0.5 - asin(clamp(n.y, -1.0, 1.0)) / PI);
    size = own_half.x * PI * vec2(2.0, 1.0);
    vec2 many = tile > 0.0 ? max(floor(size / tile + 0.5), vec2(1.0)) : vec2(1.0);
    o.uv *= many; whole = many.x;
    o.tu = vec3(n.z, 0.0, -n.x); o.tv = vec3(n.x * n.y, n.y * n.y - 1.0, n.z * n.y);
    o.dx = size / many;
  } else {
    vec3 a = abs(n); vec2 p;
    if (a.x >= a.y && a.x >= a.z) { float s = n.x > 0.0 ? 1.0 : -1.0; p = vec2(-s * at.z, -at.y); size = 2.0 * own_half.zy; o.tu = vec3(0, 0, -s); o.tv = vec3(0, -1, 0); }
    else if (a.y >= a.z) { float s = n.y > 0.0 ? 1.0 : -1.0; p = vec2(at.x, s * at.z); size = 2.0 * own_half.xz; o.tu = vec3(1, 0, 0); o.tv = vec3(0, 0, s); }
    else { float s = n.z > 0.0 ? 1.0 : -1.0; p = vec2(s * at.x, -at.y); size = 2.0 * own_half.xy; o.tu = vec3(s, 0, 0); o.tv = vec3(0, -1, 0); }
    size = max(size, vec2(1e-4));
    p += size * 0.5;
    o.uv = tile > 0.0 ? p / tile : clamp(p / size, 0.0, 0.9999);
    o.dx = tile > 0.0 ? vec2(tile) : size;
  }
  return o; // dx: how much a copy covers
}
On unwrap_at() {
  float whole; On o = unwrap(own_side, own_place, own_half, made.w, round_ > 0.5, whole);
  o.dx = dFdx(o.uv); o.dy = dFdy(o.uv);
  // Around a ball, the last copy meets the first.
  if (whole > 0.0) { o.dx.x -= whole * round(o.dx.x / whole); o.dy.x -= whole * round(o.dy.x / whole); }
  return o;
}";

const MAP_FS: &str = "
uniform vec3 map_sun, map_mid; uniform float to_map;
void main() {
  if (skinned > 1.5) {
    On o = unwrap_at();
    if (dot(axes * (round_ > 0.5 ? own_place : own_side), to_map > 1.5 ? map_mid - place : map_sun) < 0.0 || textureGrad(skin, o.uv, o.dx, o.dy).a < 0.5) discard;
  }
}";

const LIGHT: &str = "
uniform vec3 top, low, sun, sunshine, from_sky, from_ground; uniform float fog, flat_;
vec3 curve(vec3 v) { vec3 y = max(v - 0.75, 0.0); return min(v, 0.75) + y / (4.0 * y + 1.0); }
float peak(float x, float p) { return x / (p - p * x + x); }
vec3 sky(vec3 d, float disc) {
  if (d.y <= 0.0) return low * mix(1.0, 0.6, min(-d.y * 2.0, 1.0));
  float up = min(d.y, 1.0); vec3 v = mix(low, top, up * (2.0 - up)); float x = dot(d, sun);
  if (disc < 0.5 || x <= 0.0 || sun.y <= 0.0) return v;
  float shine = peak(min(x, 1.0), 300.0) * 0.25 + clamp((x - 0.9993) * 2600.0, 0.0, 2.0);
  return min(v + shine * vec3(1.0, 1.0, 0.9), 1.0);
}";

const THING_FS: &str = "
uniform sampler2DArrayShadow map; uniform vec3 map_right, map_up, map_sun; uniform vec3 map_mids[3]; uniform vec4 map_sizes[3]; uniform float shadows;
uniform vec3 forward; uniform float flat_lens;
uniform sampler2DArrayShadow lamp_map; uniform int lamps, shadowed; uniform vec4 lamp_at[16], lamp_kept[16]; uniform vec3 lamp_color[16];
uniform samplerBuffer probes; uniform float indirect;
uniform samplerBuffer around; uniform sampler2DArray smalls; uniform float pixel; flat in vec2 mirror;
out vec4 result;
float bright(vec4 p) { return dot(p.rgb, vec3(0.3008, 0.5898, 0.1094)); }
vec3 shine(vec3 own, vec3 f0, vec3 n, vec3 d, vec3 from, float rough, float metal) {
  float facing = min(dot(n, from), 1.0);
  if (facing <= 0.0) return vec3(0.0);
  float k = rough * rough * rough * rough; vec3 h = normalize(from - d), c = cross(n, h); float left = k / (k + dot(c, c));
  float spot = dot(n, h) <= 0.0 ? 0.0 : left * left * (0.25 / k + 0.75);
  return (own * (1.0 - metal) + f0 * spot) * facing;
}
// The sides are +x -x +y -y +z -z, with the axes that `SIDES` has.
float reached(int i, vec3 place, vec3 n) {
  if (shadows < 0.5 || i >= shadowed || lamp_kept[i].x <= 0.0) return 1.0;
  vec3 p = place - lamp_at[i].xyz; float far = lamp_kept[i].x;
  p += n * length(p) * (3.0 / 256.0);
  vec3 a = abs(p); vec3 v; int side;
  if (a.x >= a.y && a.x >= a.z) { side = p.x > 0.0 ? 0 : 1; v = vec3(p.y, p.z, a.x); }
  else if (a.y >= a.z) { side = p.y > 0.0 ? 2 : 3; v = vec3(p.z, p.x, a.y); }
  else { side = p.z > 0.0 ? 4 : 5; v = vec3(p.x, p.y, a.z); }
  float z = max(v.z * 0.99, 0.021);
  float deep = ((far + 0.02) - 2.0 * far * 0.02 / z) / (far - 0.02) * 0.5 + 0.5;
  vec2 uv = v.xy / v.z * 0.96 * 0.5 + 0.5; float sum = 0.0;
  for (int x = -1; x <= 1; x++) for (int y = -1; y <= 1; y++)
    sum += float((2 - abs(x)) * (2 - abs(y))) * texture(lamp_map, vec4(uv + vec2(x, y) * 1.2 / 256.0, lamp_kept[i].y * 6.0 + float(side), deep));
  return sum / 16.0;
}
float lit(vec3 place, vec3 n) {
  if (shadows < 0.5) return 1.0;
  for (int k = 0; k < 3; k++) {
    vec4 s = map_sizes[k]; float texel = 2.0 * s.x / 2048.0;
    vec3 p = place + n * texel * (1.5 + 2.0 * (1.0 - max(dot(n, sun), 0.0)));
    vec3 q = p - map_mids[k]; vec2 at = vec2(dot(q, map_right), dot(q, map_up)) / s.x;
    if (max(abs(at.x), abs(at.y)) > 0.985) continue;
    float deep = (s.y - dot(p, map_sun)) / s.z * 0.5 + 0.5 - texel / s.z * 0.5;
    // Nine looks of four texels each make a soft edge.
    vec2 uv = at * 0.5 + 0.5; float sum = 0.0;
    for (int i = -1; i <= 1; i++) for (int j = -1; j <= 1; j++)
      sum += float((2 - abs(i)) * (2 - abs(j))) * texture(map, vec4(uv + vec2(i, j) * 1.4 / 2048.0, float(k), deep));
    return sum / 16.0;
  }
  return 1.0;
}
// As `over` in bounce.rt has it.
const ivec3 MANY = ivec3(@X, @Y, @Z);
vec3 everywhere(vec3 at, vec3 n) {
  vec3 plain = mix(from_ground, from_sky, n.y * 0.5 + 0.5);
  if (indirect <= 0.0) return plain;
  vec3 lo = texelFetch(probes, 0).xyz, cell = texelFetch(probes, 1).xyz, x = (at - lo) / cell, last = vec3(MANY - 1);
  vec3 off = max(-x, x - last); float beyond = max(off.x, max(off.y, max(off.z, 0.0)));
  if (beyond >= 2.0) return plain;
  x = clamp(x, vec3(0.0), last);
  ivec3 near = min(ivec3(x), MANY - 2); vec3 part = x - vec3(near), toward = n * n;
  ivec3 side = ivec3(n.x >= 0.0 ? 0 : 1, n.y >= 0.0 ? 2 : 3, n.z >= 0.0 ? 4 : 5);
  float sum = 0.01; vec3 light = plain / 600.0;
  for (int i = 0; i < 8; i++) {
    ivec3 up = ivec3(i & 1, i >> 1 & 1, i >> 2), c = near + up; int p = 2 + ((c.z * MANY.y + c.y) * MANY.x + c.x) * 6;
    vec3 gone = at - lo - vec3(c) * cell, w = mix(1.0 - part, part, vec3(up));
    vec3 free = vec3(texelFetch(probes, p + (gone.x >= 0.0 ? 0 : 1)).a, texelFetch(probes, p + (gone.y >= 0.0 ? 2 : 3)).a, texelFetch(probes, p + (gone.z >= 0.0 ? 4 : 5)).a);
    if (free.x + free.y + free.z == 0.0) continue;
    w *= clamp(1.0 - (abs(gone) - free) / cell * 4.0, 0.0, 1.0);
    float much = w.x * w.y * w.z * (dot(gone, n) > 0.0 ? 0.2 : 1.0);
    if (much <= 0.0) continue;
    light += much * (toward.x * texelFetch(probes, p + side.x).rgb + toward.y * texelFetch(probes, p + side.y).rgb + toward.z * texelFetch(probes, p + side.z).rgb);
    sum += much;
  }
  return mix(plain, mix(light / sum, plain, beyond * 0.5), indirect);
}
// As `mirrored` in render.rt has it. Each thing takes six texels, and those of a mesh name its corners further on.
vec3 mirrored(vec3 from, vec3 d, float far, float rough) {
  float best = 40000.0; int it = -1; vec3 n = vec3(0.0), at = vec3(0.0);
  int start = int(mirror.x), end = start + int(mirror.y) * 6;
  for (int i = start; i < end; i += 6) {
    vec4 a = texelFetch(around, i), h = texelFetch(around, i + 1);
    vec3 o = from - a.xyz; float b = -dot(o, d);
    if (b < -h.w || b - h.w > best) continue;
    vec3 q = o + d * b; float gone = dot(q, q);
    if (gone > h.w * h.w) continue;
    vec3 hit_n; float t; vec3 own;
    if (a.w == 2.0) {
      float k = h.x * h.x - gone; if (k < 0.0) continue;
      t = b - sqrt(k); if (t < 0.0) continue;
      own = o + d * t; hit_n = own / h.x;
    } else {
      mat3 m = mat3(texelFetch(around, i + 2).xyz, texelFetch(around, i + 3).xyz, texelFetch(around, i + 4).xyz);
      vec3 lo = o * m, ld = d * m;
      if (a.w > 2.0) {
        t = best; int f = int(texelFetch(around, i + 5).w), last = f + (int(a.w) - 3) * 3;
        lo += ld * b;
        for (; f < last; f += 3) {
          vec3 x = texelFetch(around, f).xyz * h.xyz, e1 = texelFetch(around, f + 1).xyz * h.xyz - x, e2 = texelFetch(around, f + 2).xyz * h.xyz - x;
          vec3 c = cross(e1, e2); float facing = -dot(c, ld); if (facing <= 0.0) continue;
          vec3 s = lo - x, r = cross(s, ld); float u = dot(e2, r), v = -dot(e1, r), z = dot(c, s) / facing + b;
          if (u >= 0.0 && v >= 0.0 && u + v <= facing && z >= 0.0 && z < t) { t = z; hit_n = normalize(c); }
        }
        if (t >= best) continue;
        lo -= ld * b;
      } else {
        vec3 inv = 1.0 / (mix(vec3(1e-6), abs(ld), greaterThan(abs(ld), vec3(1e-6))) * mix(vec3(-1.0), vec3(1.0), greaterThanEqual(ld, vec3(0.0))));
        vec3 t0 = -lo * inv - h.xyz * abs(inv), t1 = -lo * inv + h.xyz * abs(inv);
        t = max(t0.x, max(t0.y, t0.z)); if (t < 0.0 || t > min(t1.x, min(t1.y, t1.z))) continue;
        hit_n = -sign(ld) * (t == t0.x ? vec3(1, 0, 0) : t == t0.y ? vec3(0, 1, 0) : vec3(0, 0, 1));
      }
      own = lo + ld * t;
    }
    if (t >= best) continue;
    float kind = texelFetch(around, i + 4).w;
    if (kind > 1.5) {
      // A texture with holes.
      float whole; On u = unwrap(hit_n, own, h.xyz, texelFetch(around, i + 3).w, a.w == 2.0, whole);
      if (textureLod(smalls, vec3(u.uv, texelFetch(around, i + 2).w - 1.0), 0.0).a < 0.5) continue;
    }
    best = t; it = i; n = hit_n; at = own;
  }
  if (it < 0) return sky(d, 0.0);
  vec4 a = texelFetch(around, it), h = texelFetch(around, it + 1), x = texelFetch(around, it + 2), y = texelFetch(around, it + 3), z = texelFetch(around, it + 4);
  vec3 own = texelFetch(around, it + 5).rgb;
  if (x.w > 0.5) {
    float whole; On u = unwrap(n, at, h.xyz, y.w, a.w == 2.0, whole);
    float wide = pixel * (flat_lens > 0.5 ? 1.0 : far + best) + best * rough * 0.5;
    own *= textureLod(smalls, vec3(u.uv, x.w - 1.0), log2(max(wide / max(min(u.dx.x, u.dx.y), 1e-4) * 64.0, 1.0))).rgb;
  }
  own *= own;
  if (mod(z.w, 2.0) < 0.5) {
    if (a.w != 2.0) n = mat3(x.xyz, y.xyz, z.xyz) * n;
    vec3 where = from + d * best, light = everywhere(where, n);
    float facing = dot(n, sun);
    if (facing > 0.0) light += sunshine * facing * lit(where, n);
    for (int i = 0; i < lamps; i++) {
      vec3 to = lamp_at[i].xyz - where; float k = length(to) / lamp_at[i].w, toward = dot(normalize(to), n);
      if (k < 1.0 && k > 0.0 && toward > 0.0) { float l = 1.0 - k * k; light += lamp_color[i] * l * l * 1.5 * toward * reached(i, where, n); }
    }
    own *= light;
  }
  return fog > 0.0 ? mix(low, own, exp2(-best / fog)) : own;
}
void main() {
  vec4 p = vec4(1.0); vec3 side = round_ > 0.5 ? normalize(own_place) : own_side; vec3 bent = side;
  float rough = made.x, metal = made.y, bump = made.z;
  if (skinned > 0.5) {
    On o = unwrap_at();
    p = textureGrad(skin, o.uv, o.dx, o.dy);
    if (skinned > 1.5 && p.a < 0.5) discard;
    if (bump > 0.0) {
      float full = float(textureSize(skin, 0).x);
      float wide = max(max(length(o.dx), length(o.dy)), 1.0 / full);
      float h = bright(p);
      float hu = bright(textureGrad(skin, o.uv + vec2(wide, 0.0), o.dx, o.dy)) - h, hv = bright(textureGrad(skin, o.uv + vec2(0.0, wide), o.dx, o.dy)) - h;
      bent = normalize(side - (o.tu * hu + o.tv * hv) * bump * 2.0);
    }
  }
  vec3 flat_n = normalize(axes * side), n = normalize(axes * bent);
  vec3 d = flat_lens > 0.5 ? forward : normalize(place);
  // Only the outside shows, as in render.rt: through a hole one looks out at the back. A ball's rim is a little rough.
  if (dot(flat_n, d) > (round_ > 0.5 ? 0.2 : 0.0)) discard;
  vec3 own = color.rgb * p.rgb; own *= own;
  float t = flat_lens > 0.5 ? dot(place, forward) : length(place);
  float left = fog > 0.0 ? exp2(-max(t, 0.0) / fog) : 1.0;
  if (color.a > 0.5) { result = vec4(mix(low, own, left), 0.6 * left); return; }
  vec3 f0 = mix(vec3(0.04), own, metal);
  float up = n.y * 0.5 + 0.5;
  vec3 plain = mix(from_ground, from_sky, up), wide = everywhere(place, n);
  vec3 v = own * wide * (1.0 - metal);
  float toward = clamp(-dot(n, d), 0.0, 1.0), smooth_ = 1.0 - rough, clear = smooth_ * smooth_;
  float much = clear + metal * (1.0 - clear) * 0.5;
  if (much > 0.01) {
    vec3 back = reflect(d, n), seen = sky(back, 0.0);
    if (mirror.y > 0.0) seen = mix(seen, mirrored(place + flat_n * 0.01, back, t, rough), min((0.6 - rough) * 4.0, 1.0));
    float free = clamp(dot(wide, vec3(1.0)) / max(dot(plain, vec3(1.0)), 1e-5), 0.0, 1.0);
    seen = mix(mix(low, top, up) * free, seen, smooth_);
    float rim = pow(1.0 - toward, 5.0) * smooth_;
    v += seen * (f0 + (1.0 - f0) * rim) * much;
  }
  rough = max(rough, 0.125);
  if (dot(n, sun) > 0.0 && dot(flat_n, sun) > 0.0) v += shine(own, f0, n, d, sun, rough, metal) * sunshine * lit(place, flat_n);
  for (int i = 0; i < lamps; i++) {
    vec3 to = lamp_at[i].xyz - place; float x = length(to) / lamp_at[i].w;
    if (x < 1.0 && x > 0.0) { float l = 1.0 - x * x; v += shine(own, f0, n, d, normalize(to), rough, metal) * lamp_color[i] * l * l * 1.5 * (dot(flat_n, to) > 0.0 ? reached(i, place, flat_n) : 1.0); }
  }
  float over = max(max(v.r, v.g), v.b) - 1.0;
  result = vec4(mix(low, curve(v), left), clamp(over * 0.3, 0.0, 0.5) * left);
}";

const WHOLE_VS: &str = "#version 330
out vec2 uv;
void main() { uv = vec2((gl_VertexID << 1) & 2, gl_VertexID & 2); gl_Position = vec4(uv * 2.0 - 1.0, 1.0, 1.0); }";

const SKY_FS: &str = "
in vec2 uv; uniform vec3 right, up, forward; uniform vec4 lens; uniform vec3 plain; out vec4 result;
void main() {
  if (flat_ > 0.5) { result = vec4(plain, 0.0); return; }
  vec2 s = uv * 2.0 - 1.0; vec3 d = normalize(forward + right * s.x * lens.x + up * s.y * lens.y);
  result = vec4(sky(d, 1.0), clamp((dot(d, sun) - 0.9993) * 2600.0, 0.0, 1.0) * 0.6);
}";

// How much of the sky around a point is hidden by what is near.
const CORNERS_FS: &str = "#version 330
in vec2 uv; uniform sampler2D deep; uniform vec4 lens; uniform float flat_, near_by; out float result;
vec3 at(vec2 p) {
  // The depth is that of a texel's middle, so the place has to be too.
  vec2 many = vec2(textureSize(deep, 0)); p = (clamp(floor(p * many), vec2(0.0), many - 1.0) + 0.5) / many;
  float z = textureLod(deep, p, 0.0).r, n = lens.z, f = lens.w; vec2 s = (p * 2.0 - 1.0) * lens.xy;
  if (flat_ > 0.5) return vec3(s, n + z * (f - n));
  float d = 2.0 * f * n / (f + n - (z * 2.0 - 1.0) * (f - n)); return vec3(s * d, d);
}
void main() {
  if (textureLod(deep, uv, 0.0).r >= 1.0) { result = 1.0; return; }
  vec3 p = at(uv); vec2 px = 1.0 / vec2(textureSize(deep, 0));
  vec3 r = at(uv + vec2(px.x, 0)) - p, l = p - at(uv - vec2(px.x, 0)), u = at(uv + vec2(0, px.y)) - p, b = p - at(uv - vec2(0, px.y));
  // At the picture's edge one of two neighbors is the texel itself.
  vec2 many = vec2(textureSize(deep, 0)), here = floor(uv * many);
  bool left = here.x >= many.x - 1.0 || here.x > 0.0 && abs(l.z) <= abs(r.z), down = here.y >= many.y - 1.0 || here.y > 0.0 && abs(b.z) <= abs(u.z);
  vec3 n = cross(left ? l : r, down ? b : u);
  if (!(dot(n, n) > 0.0)) { result = 1.0; return; }
  n = normalize(n);
  if (dot(n, p) > 0.0 && flat_ < 0.5 || flat_ > 0.5 && n.z > 0.0) n = -n;
  float size = near_by / (flat_ > 0.5 ? 1.0 : p.z);
  float turn = 6.2832 * fract(52.9829 * fract(dot(floor(gl_FragCoord.xy), vec2(0.06711, 0.00584)))), sum = 0.0;
  for (int i = 0; i < 16; i++) {
    float k = (float(i) + 0.5) / 16.0, a = turn + float(i) * 2.39996;
    vec2 q = uv + vec2(cos(a), sin(a)) * sqrt(k) * size / lens.xy * 0.5;
    vec3 v = at(q) - p; float vv = dot(v, v), vn = dot(v, n) - 0.015 - 0.004 * p.z;
    float f = max(near_by * near_by - vv, 0.0) / (near_by * near_by);
    sum += f * f * max(vn / (sqrt(vv) + 0.02), 0.0);
  }
  result = max(1.0 - sum / 16.0 * 2.6, 0.0);
}";

// A ball of haze, on a square that just covers it.
const PUFF_VS: &str = "#version 330
layout(location=0) in vec4 ball; layout(location=1) in vec4 paint; layout(location=2) in float glows;
uniform vec3 right, up, forward; uniform vec4 lens; uniform float flat_;
out vec3 place; flat out vec4 puff; flat out vec4 color; flat out float bright;
void main() {
  vec2 c = vec2(gl_VertexID == 1 || gl_VertexID == 2 || gl_VertexID == 4 ? 1.0 : -1.0, gl_VertexID == 2 || gl_VertexID > 3 ? 1.0 : -1.0);
  puff = ball; color = paint; bright = glows;
  float far = length(ball.xyz), r = ball.w;
  if (flat_ > 0.5) {
    place = ball.xyz + (right * c.x + up * c.y) * r;
    gl_Position = vec4(dot(place, right) / lens.x, dot(place, up) / lens.y, 0.0, 1.0);
  } else if (far < r * 1.1) {
    place = forward + right * c.x * lens.x + up * c.y * lens.y;
    gl_Position = vec4(c, 0.0, 1.0);
  } else {
    vec3 d = ball.xyz / far, x = normalize(cross(abs(d.y) > 0.9 ? vec3(1, 0, 0) : vec3(0, 1, 0), d)), y = cross(d, x);
    place = ball.xyz + (x * c.x + y * c.y) * r * far / sqrt(far * far - r * r);
    gl_Position = vec4(dot(place, right) / lens.x, dot(place, up) / lens.y, 0.0, dot(place, forward));
  }
}";

// As `color` in render.rt has it.
const PUFF_FS: &str = "#version 330
in vec3 place; flat in vec4 puff; flat in vec4 color; flat in float bright;
uniform sampler2D deep; uniform vec3 forward; uniform vec4 lens; uniform float flat_;
layout(location=0, index=0) out vec4 result; layout(location=0, index=1) out vec4 hide;
void main() {
  float z = texelFetch(deep, ivec2(gl_FragCoord.xy), 0).r, n = lens.z, f = lens.w, r = puff.w;
  vec3 d = flat_ > 0.5 ? forward : normalize(place), o = flat_ > 0.5 ? place - forward * dot(place, forward) : vec3(0.0);
  float t = flat_ > 0.5 ? n + z * (f - n) : 2.0 * f * n / (f + n - (z * 2.0 - 1.0) * (f - n)) / dot(d, forward);
  vec3 to = puff.xyz - o; float b = dot(to, d); vec3 off = to - d * b;
  float k = 1.0 - dot(off, off) / (r * r), free = z >= 1.0 ? 1.0 : clamp((t - b + r) / r, 0.0, 1.0);
  if (b <= 0.0 || k <= 0.0) discard;
  float much = color.a * k * k * free;
  result = vec4(color.rgb, bright) * much; hide = vec4(much);
}";

// How bright the picture is on the whole, for the eye that has got used to it.
const GLOW_VS: &str = "#version 330
out vec2 uv; flat out float used; uniform sampler2D from; uniform float how;
void main() {
  uv = vec2((gl_VertexID << 1) & 2, gl_VertexID & 2); gl_Position = vec4(uv * 2.0 - 1.0, 1.0, 1.0); used = 0.0;
  if (how < 0.5 || how > 1.5) return;
  for (int i = 0; i < 24; i++) for (int j = 0; j < 16; j++) {
    float l = dot(textureLod(from, (vec2(i, j) + 0.5) / vec2(24.0, 16.0), 0.0).rgb, vec3(0.3008, 0.5898, 0.1094));
    if (l > 0.0) used += min(l, 1.0) / 384.0;
  }
}";

// Halves a picture, and only what glows and is brighter than the rest the first time; or adds a smaller one to a larger one.
const GLOW_FS: &str = "#version 330
in vec2 uv; flat in float used; uniform sampler2D from; uniform float how; out vec4 result;
vec4 shining(vec4 c) {
  // Unlit scenery in daylight has no halo, a lamp in the dark has all of it.
  float l = dot(c.rgb, vec3(0.3008, 0.5898, 0.1094));
  return l > 0.0 && l < 1000.0 ? vec4(c.rgb * c.a * clamp((l - 1.5 * used) / l, 0.0, 1.0), 1.0) : vec4(0.0, 0.0, 0.0, 1.0);
}
void main() {
  vec2 px = 1.0 / vec2(textureSize(from, 0)); vec4 v = vec4(0.0);
  if (how > 1.5) {
    for (int i = -1; i <= 1; i++) for (int j = -1; j <= 1; j++) v += float((2 - abs(i)) * (2 - abs(j))) / 16.0 * textureLod(from, uv + vec2(i, j) * px, 0.0);
    result = v; return;
  }
  for (int i = 0; i < 4; i++) for (int j = 0; j < 4; j++) {
    vec4 c = textureLod(from, uv + (vec2(i, j) - 1.5) * px * 1.33, 0.0);
    v += how > 0.5 ? shining(c) : c;
  }
  result = v / 16.0;
}";

const LAST_FS: &str = "#version 330
in vec2 uv; uniform sampler2D from, corners, glow; out vec4 result;
void main() {
  // The rows of a bitmap go down.
  vec2 at = vec2(uv.x, 1.0 - uv.y); vec4 c = textureLod(from, at, 0.0); vec2 px = 1.0 / vec2(textureSize(corners, 0));
  float open = 0.0;
  for (int i = 0; i < 4; i++) for (int j = 0; j < 4; j++) open += textureLod(corners, at + (vec2(i, j) - 1.5) * px, 0.0).r / 16.0;
  // The halo is around what glows. The thing itself keeps its color, as in the other renderer.
  vec3 v = c.rgb * mix(open, 1.0, min(c.a * 1.7, 1.0)) + textureLod(glow, at, 0.0).rgb * 0.5 * (1.0 - min(c.a / 0.6, 1.0));
  // A little noise, so that a wide sky has no bands.
  float dust = fract(52.9829 * fract(dot(gl_FragCoord.xy, vec2(0.06711, 0.00584)))) - 0.5;
  result = vec4(sqrt(clamp(v, 0.0, 1.0)) + dust / 255.0, 1.0);
}";

// Sheets of depth that a shader compares with, and a framebuffer for each.
unsafe fn depths(m: &More, side: i32, many: usize) -> Result<(u32, Vec<u32>), String> {
    unsafe {
        let mut map = 0;
        glGenTextures(1, &mut map);
        glBindTexture(TEXTURE_ARRAY, map);
        (m.TexImage3D)(TEXTURE_ARRAY, 0, DEPTH32F as i32, side, side, many as i32, 0, DEPTH, FLOAT, null());
        for (what, how) in [(GL_TEXTURE_MIN_FILTER, GL_LINEAR as i32), (GL_TEXTURE_MAG_FILTER, GL_LINEAR as i32), (GL_TEXTURE_WRAP_S, EDGE), (GL_TEXTURE_WRAP_T, EDGE), (0x884C, 0x884E), (0x884D, GL_LEQUAL as i32)] {
            glTexParameteri(TEXTURE_ARRAY, what, how);
        }
        let mut frames = vec![0; many];
        (m.GenFramebuffers)(many as i32, frames.as_mut_ptr());
        for (k, f) in frames.iter().enumerate() {
            (m.BindFramebuffer)(FRAMEBUFFER, *f);
            (m.FramebufferTextureLayer)(FRAMEBUFFER, DEPTH_AT, map, 0, k as i32);
            glDrawBuffer(GL_NONE);
            glReadBuffer(GL_NONE);
            whole(m)?;
            // Nothing is near, until a shadow is drawn. New memory may hold anything.
            glDepthMask(1);
            glClearDepth(1.0);
            glClear(GL_DEPTH_BUFFER_BIT);
        }
        Ok((map, frames))
    }
}

struct Program {
    id: u32,
    places: HashMap<&'static str, i32>,
}

struct Shape {
    array: u32,
    count: i32,
}

// What is as large as the picture.
#[derive(Default)]
struct Sheets {
    size: (i32, i32),
    many: u32, // framebuffers
    one: u32,
    corners: u32,
    last: u32,
    hazy: u32,
    steps: Vec<(u32, u32, i32, i32)>, // framebuffer, texture, size
    color: u32,
    deep: u32,
    corners_tex: u32,
    made: Vec<u32>, // textures to throw away
    buffers: Vec<u32>, // render buffers
}

pub struct Gpu {
    window: *mut c_void,
    context: HGLRC,
    more: More,
    pub name: String,
    pub soft: bool, // no card, but a program that acts like one
    thing: Program,
    map_program: Program,
    sky: Program,
    corners: Program,
    puff: Program,
    glow: Program,
    last: Program,
    cube: Shape,
    balls: Vec<Shape>,
    meshes: Vec<(Vec<[i64; 3]>, usize, Shape)>,
    things: u32, // the buffer of them
    puffs: (u32, u32), // an array and its buffer
    around: (u32, u32), // what mirrors show: a texture and its buffer
    probes: (u32, u32),
    pub shadowed: usize, // how many lamps throw shadows
    pub waited: std::time::Duration, // for the card, by the last picture
    smalls: u32,
    small: Vec<(usize, u64)>, // by layer: the slot of a texture, and what it was made from
    skins: HashMap<usize, (u64, u32)>, // by slot: what it was made from, and the texture
    empty: u32,
    map: u32,
    map_frames: Vec<u32>,
    lamp_map: u32,
    lamp_frames: Vec<u32>, // six for each lamp
    kept: Vec<Kept>, // whose shadows they hold
    pub sides: (u64, u64), // of lamps, that were drawn, of those that were needed
    count: u64, // pictures
    sheets: Sheets,
}

// The shadows of a lamp that were drawn for an earlier picture. A side is drawn again only if something in it changed.
struct Kept {
    lamp: i64,
    far: f64, // how far they reach, a little more than the light, so that a fire may flicker
    sides: [u64; 6], // prints of what each shows; 0 = nothing yet
    used: u64, // the last picture that needed them
}

// Where each side of a lamp looks, and what is right and up there.
const SIDES: [[[f64; 3]; 3]; 6] = {
    const X: [f64; 3] = [1.0, 0.0, 0.0];
    const Y: [f64; 3] = [0.0, 1.0, 0.0];
    const Z: [f64; 3] = [0.0, 0.0, 1.0];
    [[X, Y, Z], [[-1.0, 0.0, 0.0], Y, Z], [Y, Z, X], [[0.0, -1.0, 0.0], Z, X], [Z, X, Y], [[0.0, 0.0, -1.0], X, Y]]
};

fn real(v: i64) -> f64 {
    v as f64 / ONE as f64
}

fn three(v: [i64; 3]) -> [f64; 3] {
    v.map(real)
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn along(a: [f64; 3], b: [f64; 3], k: f64) -> [f64; 3] {
    [a[0] + b[0] * k, a[1] + b[1] * k, a[2] + b[2] * k]
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn unit(a: [f64; 3]) -> [f64; 3] {
    let n = dot(a, a).sqrt().max(1e-9);
    a.map(|x| x / n)
}

fn small(v: [f64; 3]) -> [f32; 3] {
    v.map(|x| x as f32)
}

fn cube() -> Vec<f32> {
    let mut out = Vec::new();
    for axis in 0..3 {
        for side in [-1.0f32, 1.0] {
            for (a, b) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
                let (mut p, mut n) = ([0.0; 3], [0.0; 3]);
                p[axis] = side;
                n[axis] = side;
                p[(axis + 1) % 3] = a;
                p[(axis + 2) % 3] = b;
                out.extend(p.iter().chain(&n));
            }
        }
    }
    out
}

fn ball(round: usize) -> Vec<f32> {
    let high = round / 2;
    let at = |i: usize, j: usize| {
        let (a, b) = (i as f64 / round as f64 * std::f64::consts::TAU, (j as f64 / high as f64 - 0.5) * std::f64::consts::PI);
        small([a.sin() * b.cos(), b.sin(), a.cos() * b.cos()])
    };
    let mut out = Vec::new();
    for (i, j) in (0..high).flat_map(|j| (0..round).map(move |i| (i, j))) {
        for (a, b) in [(0, 0), (1, 0), (1, 1), (0, 0), (1, 1), (0, 1)] {
            let p = at(i + a, j + b);
            out.extend(p.iter().chain(&p));
        }
    }
    out
}

// DXGI_ADAPTER_DESC1.
#[repr(C)]
struct About {
    name: [u16; 128],
    ids: [u32; 4],
    own_memory: usize,
    system_memory: usize,
    shared_memory: usize,
    luid: [u32; 2],
    flags: u32,
}

#[link(name = "dxgi")]
unsafe extern "system" {
    fn CreateDXGIFactory1(what: *const windows_sys::core::GUID, out: *mut *mut c_void) -> i32;
}

// The name and own memory of each graphics card in the PC, also of those that OpenGL doesn't use.
pub fn cards() -> Vec<(String, u64)> {
    // Places in the tables of IDXGIFactory1 and IDXGIAdapter1.
    const RELEASE: usize = 2;
    const ENUM_ADAPTERS_1: usize = 12;
    const GET_DESC_1: usize = 10;
    unsafe fn call(it: *mut c_void, at: usize) -> *const c_void {
        unsafe { *(*it.cast::<*const *const c_void>()).add(at) }
    }
    type Release = unsafe extern "system" fn(*mut c_void) -> u32;
    type Enum = unsafe extern "system" fn(*mut c_void, u32, *mut *mut c_void) -> i32;
    type Desc = unsafe extern "system" fn(*mut c_void, *mut About) -> i32;
    let factory_1 = windows_sys::core::GUID::from_u128(0x770aae78_f26f_4dba_a829_253c83d1b387);
    let mut out = Vec::new();
    unsafe {
        let mut factory = null_mut();
        if CreateDXGIFactory1(&factory_1, &mut factory) < 0 {
            return out;
        }
        let each: Enum = std::mem::transmute(call(factory, ENUM_ADAPTERS_1));
        let mut card = null_mut();
        while each(factory, out.len() as u32, &mut card) >= 0 {
            let mut d: About = std::mem::zeroed();
            let tell: Desc = std::mem::transmute(call(card, GET_DESC_1));
            tell(card, &mut d);
            let end = d.name.iter().position(|c| *c == 0).unwrap_or(d.name.len());
            out.push((String::from_utf16_lossy(&d.name[..end]).trim().to_string(), d.own_memory as u64));
            let drop: Release = std::mem::transmute(call(card, RELEASE));
            drop(card);
        }
        let drop: Release = std::mem::transmute(call(factory, RELEASE));
        drop(factory);
    }
    out
}

impl Gpu {
    // Has to be called, used and dropped by one thread.
    pub fn new() -> Result<Gpu, String> {
        unsafe {
            let class: Vec<u16> = "STATIC\0".encode_utf16().collect();
            let window = CreateWindowExW(0, class.as_ptr(), null(), WS_POPUP, 0, 0, 16, 16, null_mut(), null_mut(), GetModuleHandleW(null()), null());
            if window.is_null() {
                return Err("no window".into());
            }
            let made = Self::start(window, GetDC(window));
            if made.is_err() {
                wglMakeCurrent(null_mut(), null_mut());
                DestroyWindow(window);
            }
            made
        }
    }

    unsafe fn start(window: *mut c_void, dc: HDC) -> Result<Gpu, String> {
        unsafe {
            let mut want: PIXELFORMATDESCRIPTOR = std::mem::zeroed();
            want.nSize = size_of::<PIXELFORMATDESCRIPTOR>() as u16;
            want.nVersion = 1;
            want.dwFlags = PFD_DRAW_TO_WINDOW | PFD_SUPPORT_OPENGL;
            want.iPixelType = PFD_TYPE_RGBA;
            want.cColorBits = 24;
            let format = ChoosePixelFormat(dc, &want);
            if format == 0 || SetPixelFormat(dc, format, &want) == 0 {
                return Err("no pixel format".into());
            }
            let old = wglCreateContext(dc);
            if old.is_null() || wglMakeCurrent(dc, old) == 0 {
                return Err("no OpenGL".into());
            }
            // The first context only serves to ask for one of 3.3.
            let Some(f) = wglGetProcAddress(c"wglCreateContextAttribsARB".as_ptr().cast()) else { return Err("OpenGL is older than 3.3".into()) };
            let create: unsafe extern "system" fn(HDC, HGLRC, *const i32) -> HGLRC = std::mem::transmute(f);
            let context = create(dc, null_mut(), [0x2091, 3, 0x2092, 3, 0x9126, 1, 0].as_ptr());
            if context.is_null() || wglMakeCurrent(dc, context) == 0 {
                return Err("OpenGL is older than 3.3".into());
            }
            wglDeleteContext(old);
            let more = More::load()?;
            let name = CStr::from_ptr(glGetString(GL_RENDERER).cast()).to_string_lossy().into_owned();
            let lower = name.to_lowercase();
            let soft = ["llvmpipe", "softpipe", "gdi generic", "basic render", "swiftshader"].iter().any(|s| lower.contains(s));
            let head = "#version 330".to_string();
            let thing = program(&more, THING_VS, &[&head, SKIN, LIGHT, THING_FS].concat().replace("fog, flat_;", "fog;").replace("@X, @Y, @Z", &MANY.map(|n| n.to_string()).join(", ")))?;
            let map_program = program(&more, THING_VS, &[&head, SKIN, MAP_FS].concat())?;
            let sky = program(&more, WHOLE_VS, &[&head, LIGHT, SKY_FS].concat())?;
            let corners = program(&more, WHOLE_VS, CORNERS_FS)?;
            let puff = program(&more, PUFF_VS, PUFF_FS)?;
            let glow = program(&more, GLOW_VS, GLOW_FS)?;
            let last = program(&more, WHOLE_VS, LAST_FS)?;
            let mut things = 0;
            (more.GenBuffers)(1, &mut things);
            let mut empty = 0;
            (more.GenVertexArrays)(1, &mut empty);
            let mut puffs = (0, 0);
            (more.GenVertexArrays)(1, &mut puffs.0);
            (more.GenBuffers)(1, &mut puffs.1);
            (more.BindVertexArray)(puffs.0);
            (more.BindBuffer)(ARRAY_BUFFER, puffs.1);
            let numbers = || {
                let mut n = (0, 0);
                glGenTextures(1, &mut n.0);
                (more.GenBuffers)(1, &mut n.1);
                (more.BindBuffer)(TEXTURE_BUFFER, n.1);
                glBindTexture(TEXTURE_BUFFER, n.0);
                (more.TexBuffer)(TEXTURE_BUFFER, RGBA32F, n.1);
                n
            };
            let (around, probes) = (numbers(), numbers());
            let mut smalls = 0;
            glGenTextures(1, &mut smalls);
            glBindTexture(TEXTURE_ARRAY, smalls);
            (more.TexImage3D)(TEXTURE_ARRAY, 0, GL_RGBA8 as i32, SMALL as i32, SMALL as i32, MOST_SMALL as i32, 0, GL_RGBA, GL_UNSIGNED_BYTE, null());
            glTexParameteri(TEXTURE_ARRAY, GL_TEXTURE_MIN_FILTER, GL_LINEAR_MIPMAP_LINEAR as i32);
            glTexParameteri(TEXTURE_ARRAY, GL_TEXTURE_MAG_FILTER, GL_LINEAR as i32);
            (more.GenerateMipmap)(TEXTURE_ARRAY);
            for (k, (from, many)) in [(0, 4), (4, 4), (8, 1)].into_iter().enumerate() {
                (more.EnableVertexAttribArray)(k as u32);
                (more.VertexAttribPointer)(k as u32, many, FLOAT, 0, 9 * 4, (from * 4) as *const c_void);
                (more.VertexAttribDivisor)(k as u32, 1);
            }
            let cube = shape(&more, things, &cube());
            let balls = CORNERS.iter().map(|c| shape(&more, things, &ball(c.0))).collect();

            let (map, map_frames) = depths(&more, MAP, PARTS)?;
            let (lamp_map, lamp_frames) = depths(&more, SIDE, MOST_LAMPS * 6)?;
            Ok(Gpu {
                window, context, more, name, soft, thing, map_program, sky, corners, puff, glow, last, cube, balls, meshes: Vec::new(), things, puffs, around, probes, shadowed: usize::MAX, waited: std::time::Duration::ZERO, smalls, small: Vec::new(), skins: HashMap::new(), empty, map, map_frames, lamp_map, lamp_frames, kept: Vec::new(), sides: (0, 0), count: 0,
                sheets: Sheets::default(),
            })
        }
    }

    // A window that doesn't answer holds up programs that send a message to every window. Call this often.
    pub fn answer(&self) {
        unsafe {
            let mut m: MSG = std::mem::zeroed();
            while PeekMessageW(&mut m, self.window, 0, 0, PM_REMOVE) != 0 {
                DispatchMessageW(&m);
            }
        }
    }

    // An error if the card fails. The world's camera is the one to draw with.
    pub fn draw(&mut self, e: &Engine, scene: &Scene, width: usize, height: usize) -> Result<Frame, String> {
        let (w, bank) = (&e.world, &e.bank);
        let size = (width as i32, height as i32);
        let Scene { all: items, camera, sun, air, puffs, mirrors, .. } = scene;
        let eye = three(camera.at);
        let (right, up, forward, sun) = (three(camera.right), three(camera.up), three(camera.forward), three(*sun));
        let (wide, high) = (real(camera.wide), real(camera.high));

        struct Thing<'a> {
            it: &'a Item,
            mid: [f64; 3],
            half: [f64; 3],
            axes: [[f64; 3]; 3],
            mirror: [f32; 2],
        }
        let mut all: Vec<Thing> = Vec::with_capacity(items.len());
        let (mut near, mut far, mut close) = (f64::MAX, 1.0f64, f64::MAX);
        let (mut sun_low, mut sun_high) = (f64::MAX, f64::MIN);
        let starts = self.around(e, items, mirrors, eye);
        self.bounced(scene, eye);
        for (i, it) in items.iter().enumerate() {
            let mid = along(three(it.center), eye, -1.0);
            let half = three(it.half);
            let axes = it.axes.map(three);
            let reach = |d: [f64; 3]| if it.shape == 2 { half[0] } else { (0..3).map(|k| dot(axes[k], d).abs() * half[k]).sum::<f64>() };
            let z = dot(mid, forward);
            far = far.max(z + reach(forward));
            near = near.min(z - reach(forward));
            if it.shape == 2 {
                close = close.min(dot(mid, mid).sqrt() - half[0]);
            } else {
                let gap: f64 = (0..3).map(|k| (dot(mid, axes[k]).abs() - half[k]).max(0.0).powi(2)).sum();
                close = close.min(gap.sqrt());
            }
            if !it.glow {
                let s = dot(mid, sun);
                sun_low = sun_low.min(s - reach(sun));
                sun_high = sun_high.max(s + reach(sun));
            }
            let mirror = mirrors.of[i].checked_sub(1).map_or([0.0; 2], |m| [starts[m] as f32, mirrors.seen[m].len() as f32]);
            all.push(Thing { it, mid, half, axes, mirror });
        }

        // ---- where shadows are looked for ----
        let shadows = w.settings[SHADOWS] != 0 && sun_low <= sun_high;
        let map_right = unit(cross(if sun[1].abs() > 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] }, sun));
        let map_up = cross(sun, map_right);
        let (mut mids, mut sizes) = (Vec::new(), Vec::new());
        // Nothing is nearer than `close`, and a corner of the picture sees nearer than its middle.
        let front = (close / (1.0 + wide * wide + high * high).sqrt() * 0.9).clamp(0.02, 100.0);
        let (z0, z1) = if camera.ortho { (near - 0.1, far + 0.1) } else { (front, far.max(front * 2.0) * 1.01) };
        if shadows {
            let last = if camera.ortho { z1 } else { z1.min(250.0) };
            let mut from = z0;
            for k in 0..PARTS {
                let part = (k + 1) as f64 / PARTS as f64;
                let start = z0.max(0.5);
                let to = if camera.ortho { z0 + (last - z0) * part } else { 0.75 * start * (last.max(start) / start).powf(part) + 0.25 * (start + (last - start) * part) }.max(from + 0.01);
                // The ball around this part of what the camera sees.
                let edge = |z: f64| if camera.ortho { (wide * wide + high * high).sqrt() } else { (wide * wide + high * high).sqrt() * z };
                let (a, b) = (edge(from), edge(to));
                let mid = ((to * to + b * b - from * from - a * a) / (2.0 * (to - from))).clamp(from, to);
                let r = ((mid - from).powi(2) + a * a).max((to - mid).powi(2) + b * b).sqrt();
                let r = (r * 16.0).ceil() / 16.0;
                let texel = 2.0 * r / MAP as f64;
                let mut at = forward.map(|x| x * mid);
                // It moves by whole texels, so that edges don't crawl.
                for axis in [map_right, map_up] {
                    let s = dot(at, axis) + dot(eye, axis);
                    at = along(at, axis, (s / texel).round() * texel - s);
                }
                mids.extend(small(at));
                let (middle, half) = ((sun_low + sun_high) / 2.0, (sun_high - sun_low) / 2.0 + 0.1);
                sizes.extend([r as f32, middle as f32, half as f32, 0.0]);
                from = to;
            }
        }

        // Things that are drawn at once: for one view, of one shape and one texture. The views are the sun's,
        // the camera's, then six for each lamp. Each leaves out what it can't see, and small balls have fewer corners.
        type Groups = std::collections::BTreeMap<(usize, usize, usize, usize), Vec<f32>>;
        let mut groups = Groups::new();
        // `dots`: half as wide as it looks.
        let add = |groups: &mut Groups, view: usize, t: &Thing, dots: f64| {
            let mesh = if t.it.shape == 3 && t.it.mesh < w.meshes.len() && real(t.it.round) <= 512.0 { t.it.mesh + 1 } else { 0 };
            let (kind, shape) = if mesh > 0 {
                (0, 3)
            } else if t.it.shape == 2 {
                (2 + CORNERS.iter().position(|c| dots > c.1).unwrap_or(CORNERS.len() - 1), 2)
            } else {
                (1, 1)
            };
            put(groups.entry((view, kind, mesh, t.it.skin)).or_default(), t.it, t.mid, t.half, t.axes, shape, t.mirror);
        };
        // Whether the camera sees any of a ball.
        let inside = |at: [f64; 3], r: f64| {
            let (x, y, z) = (dot(at, right).abs(), dot(at, up).abs(), dot(at, forward));
            if camera.ortho {
                x <= wide + r && y <= high + r
            } else {
                z >= -r && x <= wide * z + r * (1.0 + wide * wide).sqrt() && y <= high * z + r * (1.0 + high * high).sqrt()
            }
        };
        for t in &all {
            let r = real(t.it.round).max(0.001);
            for view in 0..if shadows && !t.it.glow { PARTS } else { 0 } {
                let (from, wide) = (&mids[view * 3..view * 3 + 3], sizes[view * 4] as f64);
                let to = [0, 1, 2].map(|k| t.mid[k] - from[k] as f64);
                let dots = r / wide * MAP as f64 / 2.0;
                if dot(to, map_right).abs() <= wide + r && dot(to, map_up).abs() <= wide + r && dots >= 0.5 {
                    add(&mut groups, view, t, dots);
                }
            }
            if inside(t.mid, r) {
                let near = if camera.ortho { 1.0 } else { (dot(t.mid, forward) - r).max(0.01) };
                add(&mut groups, PARTS, t, r / high * height as f64 / 2.0 / near);
            }
        }
        // What each side of each lamp sees. A lamp whose light is out of view needs no shadows.
        self.count += 1;
        let lit: Vec<bool> = air.lamps.iter().take(MOST_LAMPS).enumerate().map(|(i, l)| shadows && i < self.shadowed && inside(along(three(l.at), eye, -1.0), real(l.reach))).collect();
        let mut prints: Vec<u64> = vec![0; if lit.contains(&true) { all.len() } else { 0 }];
        let mut made = HashMap::new();
        let mut due: Vec<(usize, usize, usize)> = Vec::new(); // the lamp, its place among the kept, the side
        for (i, lamp) in air.lamps.iter().enumerate().filter(|l| lit.get(l.0) == Some(&true)) {
            let slot = self.slot(lamp.id, real(lamp.reach), &air.lamps, &lit);
            let (at, far) = (along(three(lamp.at), eye, -1.0), self.kept[slot].far);
            let mut seen: [Vec<(usize, f64)>; 6] = Default::default();
            let mut now = [mix(&[lamp.at[0], lamp.at[1], lamp.at[2]]); 6];
            for (n, t) in all.iter().enumerate().filter(|t| !t.1.it.glow && t.1.it.id != lamp.id) {
                let to = along(t.mid, at, -1.0);
                let r = real(t.it.round).max(0.001);
                let away = dot(to, to).sqrt();
                if away - r > far {
                    continue;
                }
                for (k, [ahead, right, up]) in SIDES.into_iter().enumerate() {
                    let z = dot(to, ahead);
                    let edge = z * 1.05 + r * 1.5;
                    if z > -r && dot(to, right).abs() < edge && dot(to, up).abs() < edge {
                        if prints[n] == 0 {
                            prints[n] = casts(t.it, w, bank, &mut made);
                        }
                        now[k] = (now[k].rotate_left(5) ^ prints[n]).wrapping_mul(MIX);
                        seen[k].push((n, r / (away - r).max(0.01) * SIDE as f64 / 2.0));
                    }
                }
            }
            for k in 0..6 {
                self.sides.1 += 1;
                if self.kept[slot].sides[k] != now[k].max(1) {
                    self.sides.0 += 1;
                    self.kept[slot].sides[k] = now[k].max(1);
                    for (n, dots) in &seen[k] {
                        add(&mut groups, PARTS + 1 + due.len(), &all[*n], *dots);
                    }
                    due.push((i, slot, k));
                }
            }
        }
        let mut numbers: Vec<f32> = Vec::with_capacity(groups.values().map(Vec::len).sum());
        let mut drawn: Vec<([usize; 4], usize, usize)> = Vec::new(); // what a group is, where it starts, how many
        for ((view, kind, mesh, skin), list) in groups {
            drawn.push(([view, kind, mesh, skin], numbers.len(), list.len() / PER_THING));
            numbers.extend(list);
        }

        unsafe {
            for ([_, _, mesh, skin], _, _) in &drawn {
                if *mesh > 0 {
                    self.mesh(*mesh - 1, &w.meshes[*mesh - 1].v, &w.meshes[*mesh - 1].f);
                }
                if *skin > 0 {
                    self.skin(*skin - 1, &bank.textures[*skin - 1]);
                }
            }
            self.resize(size)?;
            let m = &self.more;
            (m.BindBuffer)(ARRAY_BUFFER, self.things);
            (m.BufferData)(ARRAY_BUFFER, (numbers.len() * 4) as isize, numbers.as_ptr().cast(), STREAM_DRAW);
            glDisable(GL_BLEND);
            glEnable(GL_DEPTH_TEST);
            glDepthMask(1);
            glDepthFunc(GL_LEQUAL);

            let run = |p: &Program, of: usize| {
                (m.ActiveTexture)(GL_TEXTURE0);
                p.whole(m, "skin", 0);
                for ([view, kind, mesh, skin], from, many) in &drawn {
                    if *view != of {
                        continue;
                    }
                    let s = match kind {
                        0 => &self.meshes[mesh - 1].2,
                        1 => &self.cube,
                        n => &self.balls[n - 2],
                    };
                    p.one(m, "skinned", if *skin == 0 { 0.0 } else if bank.textures[skin - 1].holes { 2.0 } else { 1.0 });
                    if *skin > 0 {
                        glBindTexture(GL_TEXTURE_2D, self.skins[&(skin - 1)].1);
                    }
                    (m.BindVertexArray)(s.array);
                    (m.BindBuffer)(ARRAY_BUFFER, self.things);
                    aim(m, from * 4);
                    (m.DrawArraysInstanced)(GL_TRIANGLES, 0, s.count, *many as i32);
                }
            };

            // ---- shadows ----
            if shadows {
                let p = &self.map_program;
                (m.UseProgram)(p.id);
                p.one(m, "to_map", 1.0);
                p.three(m, "map_right", &small(map_right));
                p.three(m, "map_up", &small(map_up));
                p.three(m, "map_sun", &small(sun));
                glViewport(0, 0, MAP, MAP);
                glEnable(GL_POLYGON_OFFSET_FILL);
                glPolygonOffset(1.5, 2.0);
                glEnable(DEPTH_CLAMP);
                for k in 0..PARTS {
                    (m.BindFramebuffer)(FRAMEBUFFER, self.map_frames[k]);
                    glClear(GL_DEPTH_BUFFER_BIT);
                    p.three(m, "map_mid", &mids[k * 3..k * 3 + 3]);
                    p.four(m, "map_size", &sizes[k * 4..k * 4 + 4]);
                    run(p, k);
                }
                glDisable(GL_POLYGON_OFFSET_FILL);
                glDisable(DEPTH_CLAMP);
            }

            // ---- shadows of lamps ----
            if !due.is_empty() {
                let p = &self.map_program;
                (m.UseProgram)(p.id);
                p.one(m, "to_map", 2.0);
                glViewport(0, 0, SIDE, SIDE);
                glEnable(GL_POLYGON_OFFSET_FILL);
                glPolygonOffset(1.5, 2.0);
                for (n, (i, slot, k)) in due.iter().enumerate() {
                    let [ahead, right, up] = SIDES[*k];
                    p.three(m, "map_mid", &small(along(three(air.lamps[*i].at), eye, -1.0)));
                    p.four(m, "map_size", &[0.0, 0.02, self.kept[*slot].far as f32, 0.0]);
                    (m.BindFramebuffer)(FRAMEBUFFER, self.lamp_frames[slot * 6 + k]);
                    glClear(GL_DEPTH_BUFFER_BIT);
                    p.three(m, "map_sun", &small(ahead));
                    p.three(m, "map_right", &small(right));
                    p.three(m, "map_up", &small(up));
                    run(p, PARTS + 1 + n);
                }
                glDisable(GL_POLYGON_OFFSET_FILL);
            }

            // ---- things and sky ----
            let lens = [wide as f32, high as f32, z0 as f32, z1 as f32];
            let flat = if camera.ortho { 1.0 } else { 0.0 };
            let light = |p: &Program| {
                for (name, v) in [("top", air.top), ("low", air.low), ("sunshine", air.sunshine), ("from_sky", air.from_sky), ("from_ground", air.from_ground)] {
                    p.three(m, name, &small(three(v)));
                }
                p.three(m, "sun", &small(sun));
                p.three(m, "right", &small(right));
                p.three(m, "up", &small(up));
                p.three(m, "forward", &small(forward));
                p.four(m, "lens", &lens);
                p.one(m, "flat_", flat);
            };
            let s = &self.sheets;
            (m.BindFramebuffer)(FRAMEBUFFER, s.many);
            glViewport(0, 0, size.0, size.1);
            glEnable(MULTISAMPLE);
            glClearColor(0.0, 0.0, 0.0, 0.0);
            glClear(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT);
            let p = &self.thing;
            (m.UseProgram)(p.id);
            light(p);
            p.one(m, "to_map", 0.0);
            p.one(m, "flat_lens", flat);
            p.one(m, "fog", real(w.settings[FOG]) as f32);
            p.one(m, "shadows", if shadows { 1.0 } else { 0.0 });
            if shadows {
                p.three(m, "map_right", &small(map_right));
                p.three(m, "map_up", &small(map_up));
                p.three(m, "map_sun", &small(sun));
                p.three(m, "map_mids", &mids);
                p.four(m, "map_sizes", &sizes);
            }
            (m.ActiveTexture)(GL_TEXTURE0 + 1);
            glBindTexture(TEXTURE_ARRAY, self.map);
            p.whole(m, "map", 1);
            (m.ActiveTexture)(GL_TEXTURE0 + 2);
            glBindTexture(TEXTURE_ARRAY, self.lamp_map);
            p.whole(m, "lamp_map", 2);
            p.whole(m, "lamps", air.lamps.len() as i32);
            p.whole(m, "shadowed", self.shadowed.min(MOST_LAMPS) as i32);
            if !air.lamps.is_empty() {
                let at: Vec<f32> = air.lamps.iter().flat_map(|l| small(along(three(l.at), eye, -1.0)).into_iter().chain([real(l.reach) as f32])).collect();
                let color: Vec<f32> = air.lamps.iter().flat_map(|l| small(three(l.color))).collect();
                // Without shadows that were drawn at some time, a lamp's light goes everywhere.
                let kept: Vec<f32> = air.lamps.iter().flat_map(|l| self.kept.iter().position(|k| k.lamp == l.id).map_or([0.0; 4], |n| [self.kept[n].far as f32, n as f32, 0.0, 0.0])).collect();
                p.four(m, "lamp_at", &at);
                p.four(m, "lamp_kept", &kept);
                p.three(m, "lamp_color", &color);
            }
            (m.ActiveTexture)(GL_TEXTURE0 + 3);
            glBindTexture(TEXTURE_BUFFER, self.around.0);
            (m.TexBuffer)(TEXTURE_BUFFER, RGBA32F, self.around.1);
            p.whole(m, "around", 3);
            (m.ActiveTexture)(GL_TEXTURE0 + 4);
            glBindTexture(TEXTURE_ARRAY, self.smalls);
            p.whole(m, "smalls", 4);
            (m.ActiveTexture)(GL_TEXTURE0 + 5);
            glBindTexture(TEXTURE_BUFFER, self.probes.0);
            (m.TexBuffer)(TEXTURE_BUFFER, RGBA32F, self.probes.1);
            p.whole(m, "probes", 5);
            p.one(m, "indirect", if scene.probes.is_some() { real(w.settings[INDIRECT]) as f32 * 0.8 } else { 0.0 });
            p.one(m, "pixel", (2.0 * high / height as f64) as f32);
            run(p, PARTS);
            (m.BindVertexArray)(self.empty);
            let p = &self.sky;
            (m.UseProgram)(p.id);
            light(p);
            let plain = w.settings[SKY] >> 16;
            p.three(m, "plain", &[16, 8, 0].map(|k| ((plain >> k & 255) as f32 / 255.0).powi(2)));
            glDrawArrays(GL_TRIANGLES, 0, 3);

            // ---- from samples to pixels ----
            (m.BindFramebuffer)(READ_FRAMEBUFFER, s.many);
            (m.BindFramebuffer)(DRAW_FRAMEBUFFER, s.one);
            (m.BlitFramebuffer)(0, 0, size.0, size.1, 0, 0, size.0, size.1, GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT, GL_NEAREST);
            glDisable(GL_DEPTH_TEST);
            glDepthMask(0);
            (m.ActiveTexture)(GL_TEXTURE0);

            // ---- haze ----
            if !puffs.is_empty() {
                let list: Vec<f32> = puffs
                    .iter()
                    .flat_map(|p| {
                        let (at, color) = (small(along(three(p.center), eye, -1.0)), small(three(p.color)));
                        [at[0], at[1], at[2], real(p.r) as f32, color[0], color[1], color[2], real(p.cover) as f32, if p.glow { 0.6 } else { 0.0 }]
                    })
                    .collect();
                (m.BindFramebuffer)(FRAMEBUFFER, s.hazy);
                glViewport(0, 0, size.0, size.1);
                let p = &self.puff;
                (m.UseProgram)(p.id);
                glBindTexture(GL_TEXTURE_2D, s.deep);
                p.whole(m, "deep", 0);
                p.three(m, "right", &small(right));
                p.three(m, "up", &small(up));
                p.three(m, "forward", &small(forward));
                p.four(m, "lens", &lens);
                p.one(m, "flat_", flat);
                (m.BindVertexArray)(self.puffs.0);
                (m.BindBuffer)(ARRAY_BUFFER, self.puffs.1);
                (m.BufferData)(ARRAY_BUFFER, (list.len() * 4) as isize, list.as_ptr().cast(), STREAM_DRAW);
                glEnable(GL_BLEND);
                glBlendFunc(GL_ONE, 0x88FA); // GL_ONE_MINUS_SRC1_COLOR: how much stays is an output of its own
                (m.DrawArraysInstanced)(GL_TRIANGLES, 0, 6, puffs.len() as i32);
                glDisable(GL_BLEND);
                (m.BindVertexArray)(self.empty);
            }

            (m.BindFramebuffer)(FRAMEBUFFER, s.corners);
            glViewport(0, 0, (size.0 / 2).max(1), (size.1 / 2).max(1));
            let p = &self.corners;
            (m.UseProgram)(p.id);
            glBindTexture(GL_TEXTURE_2D, s.deep);
            p.whole(m, "deep", 0);
            p.four(m, "lens", &lens);
            p.one(m, "flat_", flat);
            p.one(m, "near_by", 0.7);
            glDrawArrays(GL_TRIANGLES, 0, 3);

            let p = &self.glow;
            (m.UseProgram)(p.id);
            p.whole(m, "from", 0);
            let mut from = s.color;
            for (k, (frame, tex, a, b)) in s.steps.iter().enumerate() {
                (m.BindFramebuffer)(FRAMEBUFFER, *frame);
                glViewport(0, 0, *a, *b);
                p.one(m, "how", if k == 0 { 1.0 } else { 0.0 });
                glBindTexture(GL_TEXTURE_2D, from);
                glDrawArrays(GL_TRIANGLES, 0, 3);
                from = *tex;
            }
            glEnable(GL_BLEND);
            glBlendFunc(GL_ONE, GL_ONE);
            p.one(m, "how", 2.0);
            for k in (1..s.steps.len()).rev() {
                (m.BindFramebuffer)(FRAMEBUFFER, s.steps[k - 1].0);
                glViewport(0, 0, s.steps[k - 1].2, s.steps[k - 1].3);
                glBindTexture(GL_TEXTURE_2D, s.steps[k].1);
                glDrawArrays(GL_TRIANGLES, 0, 3);
            }
            glDisable(GL_BLEND);

            (m.BindFramebuffer)(FRAMEBUFFER, s.last);
            glViewport(0, 0, size.0, size.1);
            let p = &self.last;
            (m.UseProgram)(p.id);
            for (k, (name, tex)) in [("from", s.color), ("corners", s.corners_tex), ("glow", s.steps[0].1)].into_iter().enumerate() {
                (m.ActiveTexture)(GL_TEXTURE0 + k as u32);
                glBindTexture(GL_TEXTURE_2D, tex);
                p.whole(m, name, k as i32);
            }
            glDrawArrays(GL_TRIANGLES, 0, 3);
            (m.ActiveTexture)(GL_TEXTURE0);

            let stride = (width * 3 + 3) & !3;
            let mut bgr = vec![0u8; stride * height];
            glPixelStorei(GL_PACK_ALIGNMENT, 4);
            // The card works while this program goes on. Here it has to be done.
            let start = std::time::Instant::now();
            glReadPixels(0, 0, size.0, size.1, BGR, GL_UNSIGNED_BYTE, bgr.as_mut_ptr().cast());
            self.waited = start.elapsed();
            let wrong = glGetError();
            if wrong != 0 {
                return Err(format!("OpenGL error {wrong:#x}"));
            }
            Ok(Frame { width, height, bgr })
        }
    }

    // The place of a lamp's shadows: its own from before, a new one, or that of the lamp which hasn't been needed for longest.
    fn slot(&mut self, lamp: i64, reach: f64, lamps: &[render::Lamp], lit: &[bool]) -> usize {
        let at = self.kept.iter().position(|k| k.lamp == lamp).unwrap_or_else(|| {
            let new = Kept { lamp, far: 0.0, sides: [0; 6], used: 0 };
            if self.kept.len() < MOST_LAMPS {
                self.kept.push(new);
                return self.kept.len() - 1;
            }
            let needed = |k: &Kept| lamps.iter().zip(lit).any(|(l, on)| *on && l.id == k.lamp);
            let old = (0..MOST_LAMPS).filter(|n| !needed(&self.kept[*n])).min_by_key(|n| self.kept[*n].used).unwrap_or(0);
            self.kept[old] = new;
            old
        });
        let k = &mut self.kept[at];
        k.used = self.count;
        if reach > k.far || reach < k.far * 0.6 {
            (k.far, k.sides) = ((reach * 1.2).max(0.03), [0; 6]);
        }
        at
    }

    // Draws every lamp's shadows again for the next picture.
    pub fn forget(&mut self) {
        for k in &mut self.kept {
            k.sides = [0; 6];
        }
    }

    // Uploads what each mirror sees, and says where each one's things start.
    fn around(&mut self, e: &Engine, items: &[Item], mirrors: &render::Mirrors, eye: [f64; 3]) -> Vec<usize> {
        let mut used: Vec<usize> = mirrors.seen.iter().flatten().map(|i| items[*i].skin).filter(|s| *s > 0).collect();
        used.sort_unstable();
        used.dedup();
        // Textures that were made again took new places.
        if self.small.len() + used.iter().filter(|s| !self.small.iter().any(|l| l.0 == **s - 1)).count() > MOST_SMALL {
            self.small.clear();
        }
        let layers: HashMap<usize, usize> = used.into_iter().filter_map(|s| Some((s, self.layer(s - 1, &e.bank.textures[s - 1])?))).collect();
        let mut out: Vec<f32> = Vec::new();
        let mut meshes: HashMap<usize, usize> = HashMap::new();
        for it in mirrors.seen.iter().flatten().map(|i| &items[*i]).filter(|i| i.shape == 3) {
            let Some(mesh) = e.world.meshes.get(it.mesh).filter(|m| m.f.len() <= MOST_FACES) else { continue };
            meshes.entry(it.mesh).or_insert_with(|| {
                let start = out.len() / 4;
                for v in mesh.f.iter().flatten() {
                    out.extend(small(three(mesh.v[*v]).map(|x| x * 2.0)).into_iter().chain([0.0]));
                }
                start
            });
        }
        let mut starts = Vec::new();
        for list in &mirrors.seen {
            starts.push(out.len() / 4);
            for it in list.iter().map(|i| &items[*i]) {
                let mesh = meshes.get(&it.mesh).filter(|_| it.shape == 3 && real(it.round) <= 512.0);
                let shape = match mesh {
                    Some(_) => 3 + e.world.meshes[it.mesh].f.len(),
                    None if it.shape == 2 => 2,
                    None => 1,
                };
                let layer = layers.get(&it.skin).map_or(0, |l| l + 1);
                let mut color = it.color.map(|c| c as f32 / 255.0);
                if layer == 0 && it.skin > 0 {
                    let p = e.bank.textures[it.skin - 1].levels.last().map_or([255; 4], |l| l.px[0]);
                    color = [0, 1, 2].map(|k| color[k] * p[k] as f32 / 255.0);
                }
                let kind = if it.glow { 1.0 } else { 0.0 } + if it.holes && layer > 0 { 2.0 } else { 0.0 };
                let [x, y, z] = it.axes.map(three).map(small);
                for (v, w) in [
                    (small(along(three(it.center), eye, -1.0)), shape as f32), (small(three(it.half)), real(it.round) as f32), (x, layer as f32), (y, real(it.tile) as f32), (z, kind),
                    (color, mesh.map_or(0.0, |m| *m as f32)),
                ] {
                    out.extend(v.into_iter().chain([w]));
                }
            }
        }
        out.extend([0.0; 4]);
        unsafe {
            let m = &self.more;
            (m.BindBuffer)(TEXTURE_BUFFER, self.around.1);
            (m.BufferData)(TEXTURE_BUFFER, (out.len() * 4) as isize, out.as_ptr().cast(), STREAM_DRAW);
        }
        starts
    }

    // Uploads the light that bounces: where the grid stands and how wide its cells are, then six texels a probe.
    fn bounced(&mut self, scene: &Scene, eye: [f64; 3]) {
        let mut out: Vec<f32> = Vec::new();
        if let Some(p) = &scene.probes {
            out.extend(small(along(three(p.lo), eye, -1.0)).into_iter().chain([0.0]).chain(small(three(p.cell))).chain([0.0]));
            out.extend(p.all.iter().flatten().flatten().map(|v| real(*v) as f32));
        }
        out.extend([0.0; 4]);
        unsafe {
            (self.more.BindBuffer)(TEXTURE_BUFFER, self.probes.1);
            (self.more.BufferData)(TEXTURE_BUFFER, (out.len() * 4) as isize, out.as_ptr().cast(), STREAM_DRAW);
        }
    }

    // The layer that holds a small copy of a texture.
    fn layer(&mut self, slot: usize, t: &rattle_engine::make::Texture) -> Option<usize> {
        let print = print(t);
        let at = self.small.iter().position(|s| s.0 == slot).unwrap_or(self.small.len());
        if self.small.get(at).is_some_and(|s| s.1 == print) {
            return Some(at);
        }
        if at >= MOST_SMALL {
            return None;
        }
        let l = t.levels.iter().find(|l| l.size <= SMALL)?;
        let px: Vec<[u8; 4]> = (0..SMALL * SMALL).map(|i| l.px[i / SMALL * l.size / SMALL * l.size + i % SMALL * l.size / SMALL]).collect();
        if at == self.small.len() { self.small.push((slot, print)) } else { self.small[at] = (slot, print) }
        unsafe {
            let m = &self.more;
            (m.ActiveTexture)(GL_TEXTURE0);
            glBindTexture(TEXTURE_ARRAY, self.smalls);
            glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
            (m.TexSubImage3D)(TEXTURE_ARRAY, 0, 0, 0, at as i32, SMALL as i32, SMALL as i32, 1, GL_RGBA, GL_UNSIGNED_BYTE, px.as_ptr().cast());
            (m.GenerateMipmap)(TEXTURE_ARRAY);
        }
        Some(at)
    }

    unsafe fn mesh(&mut self, slot: usize, v: &[[i64; 3]], f: &[[usize; 3]]) {
        while self.meshes.len() <= slot {
            self.meshes.push((Vec::new(), 0, Shape { array: 0, count: 0 }));
        }
        if self.meshes[slot].0 == v && self.meshes[slot].1 == f.len() {
            return;
        }
        let mut out = Vec::new();
        for f in f {
            let p = f.map(|i| three(v[i]).map(|x| x * 2.0));
            let n = small(unit(cross(along(p[1], p[0], -1.0), along(p[2], p[0], -1.0))));
            for p in p {
                out.extend(small(p).iter().chain(&n));
            }
        }
        self.meshes[slot] = (v.to_vec(), f.len(), unsafe { shape(&self.more, self.things, &out) });
    }

    unsafe fn skin(&mut self, slot: usize, t: &rattle_engine::make::Texture) {
        // A texture that was made again has other pixels.
        let print = print(t);
        let old = self.skins.get(&slot).copied();
        if old.is_some_and(|o| o.0 == print) {
            return;
        }
        unsafe {
            let mut id = old.map_or(0, |o| o.1);
            if id == 0 {
                glGenTextures(1, &mut id);
            }
            (self.more.ActiveTexture)(GL_TEXTURE0);
            glBindTexture(GL_TEXTURE_2D, id);
            glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
            for (k, l) in t.levels.iter().enumerate() {
                glTexImage2D(GL_TEXTURE_2D, k as i32, GL_RGBA as i32, l.size as i32, l.size as i32, 0, GL_RGBA, GL_UNSIGNED_BYTE, l.px.as_ptr().cast());
            }
            glTexParameteri(GL_TEXTURE_2D, 0x813D, t.levels.len() as i32 - 1);
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR_MIPMAP_LINEAR as i32);
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_LINEAR as i32);
            // Sharp also along a floor, where the card can do it.
            glTexParameterf(GL_TEXTURE_2D, 0x84FE, 8.0);
            glGetError();
            self.skins.insert(slot, (print, id));
        }
    }

    unsafe fn resize(&mut self, size: (i32, i32)) -> Result<(), String> {
        if self.sheets.size == size {
            return Ok(());
        }
        unsafe {
            let m = &self.more;
            let gone = std::mem::take(&mut self.sheets);
            glDeleteTextures(gone.made.len() as i32, gone.made.as_ptr());
            let mut s = Sheets { size, ..Sheets::default() };
            // Framebuffers and render buffers are used again.
            let mut frames = [gone.many, gone.one, gone.corners, gone.last, gone.hazy];
            if gone.many == 0 {
                (m.GenFramebuffers)(5, frames.as_mut_ptr());
            }
            [s.many, s.one, s.corners, s.last, s.hazy] = frames;
            s.buffers = gone.buffers;
            if s.buffers.is_empty() {
                s.buffers = vec![0; 3];
                (m.GenRenderbuffers)(3, s.buffers.as_mut_ptr());
            }
            let mut texture = |form: u32, a: i32, b: i32| {
                let mut id = 0;
                glGenTextures(1, &mut id);
                glBindTexture(GL_TEXTURE_2D, id);
                let (kind, of) = match form {
                    DEPTH32F => (DEPTH, FLOAT),
                    R8 => (GL_RED, GL_UNSIGNED_BYTE),
                    _ => (GL_RGBA, HALF_FLOAT),
                };
                glTexImage2D(GL_TEXTURE_2D, 0, form as i32, a, b, 0, kind, of, null());
                let how = if form == DEPTH32F { GL_NEAREST } else { GL_LINEAR } as i32;
                for (what, how) in [(GL_TEXTURE_MIN_FILTER, how), (GL_TEXTURE_MAG_FILTER, how), (GL_TEXTURE_WRAP_S, EDGE), (GL_TEXTURE_WRAP_T, EDGE)] {
                    glTexParameteri(GL_TEXTURE_2D, what, how);
                }
                s.made.push(id);
                id
            };
            (m.ActiveTexture)(GL_TEXTURE0);
            s.color = texture(RGBA16F, size.0, size.1);
            s.deep = texture(DEPTH32F, size.0, size.1);
            s.corners_tex = texture(R8, (size.0 / 2).max(1), (size.1 / 2).max(1));
            let sizes = (1..=STEPS as u32).map(|k| ((size.0 >> k).max(1), (size.1 >> k).max(1)));
            let glows: Vec<(u32, i32, i32)> = sizes.map(|(a, b)| (texture(RGBA16F, a, b), a, b)).collect();
            for (k, (form, at)) in [(RGBA16F, COLOR0), (DEPTH32F, DEPTH_AT)].into_iter().enumerate() {
                (m.BindRenderbuffer)(RENDERBUFFER, s.buffers[k]);
                (m.RenderbufferStorageMultisample)(RENDERBUFFER, SAMPLES, form, size.0, size.1);
                (m.BindFramebuffer)(FRAMEBUFFER, s.many);
                (m.FramebufferRenderbuffer)(FRAMEBUFFER, at, RENDERBUFFER, s.buffers[k]);
            }
            whole(m)?;
            (m.BindFramebuffer)(FRAMEBUFFER, s.one);
            (m.FramebufferTexture2D)(FRAMEBUFFER, COLOR0, GL_TEXTURE_2D, s.color, 0);
            (m.FramebufferTexture2D)(FRAMEBUFFER, DEPTH_AT, GL_TEXTURE_2D, s.deep, 0);
            whole(m)?;
            (m.BindFramebuffer)(FRAMEBUFFER, s.hazy);
            (m.FramebufferTexture2D)(FRAMEBUFFER, COLOR0, GL_TEXTURE_2D, s.color, 0);
            whole(m)?;
            (m.BindFramebuffer)(FRAMEBUFFER, s.corners);
            (m.FramebufferTexture2D)(FRAMEBUFFER, COLOR0, GL_TEXTURE_2D, s.corners_tex, 0);
            whole(m)?;
            for (k, (tex, a, b)) in glows.into_iter().enumerate() {
                let mut frame = gone.steps.get(k).map_or(0, |g| g.0);
                if frame == 0 {
                    (m.GenFramebuffers)(1, &mut frame);
                }
                (m.BindFramebuffer)(FRAMEBUFFER, frame);
                (m.FramebufferTexture2D)(FRAMEBUFFER, COLOR0, GL_TEXTURE_2D, tex, 0);
                whole(m)?;
                s.steps.push((frame, tex, a, b));
            }
            (m.BindRenderbuffer)(RENDERBUFFER, s.buffers[2]);
            (m.RenderbufferStorageMultisample)(RENDERBUFFER, 0, GL_RGBA8, size.0, size.1);
            (m.BindFramebuffer)(FRAMEBUFFER, s.last);
            (m.FramebufferRenderbuffer)(FRAMEBUFFER, COLOR0, RENDERBUFFER, s.buffers[2]);
            whole(m)?;
            self.sheets = s;
        }
        Ok(())
    }
}

const MIX: u64 = 0x9e37_79b9_7f4a_7c15;

fn mix(all: &[i64]) -> u64 {
    all.iter().fold(MIX, |h, v| (h.rotate_left(5) ^ *v as u64).wrapping_mul(MIX))
}

// Changes with everything that a thing's shadow depends on. `made` holds the prints of meshes and textures, which many things share.
fn casts(it: &Item, w: &rattle_engine::world::World, bank: &rattle_engine::make::Bank, made: &mut HashMap<(bool, usize), u64>) -> u64 {
    let mut h = mix(&[it.shape, it.center[0], it.center[1], it.center[2], it.half[0], it.half[1], it.half[2], it.round]);
    h ^= mix(it.axes.as_flattened()).rotate_left(17);
    if let Some(m) = w.meshes.get(it.mesh).filter(|_| it.shape == 3) {
        h ^= made.entry((true, it.mesh)).or_insert_with(|| mix(m.v.as_flattened()) ^ m.f.iter().flatten().fold(MIX, |h, v| (h ^ *v as u64).wrapping_mul(MIX))).rotate_left(29);
    }
    if it.holes && it.skin > 0 {
        h ^= mix(&[it.tile, *made.entry((false, it.skin)).or_insert_with(|| print(&bank.textures[it.skin - 1])) as i64]).rotate_left(53);
    }
    h.max(1)
}

fn print(t: &rattle_engine::make::Texture) -> u64 {
    t.levels[0].px.iter().fold(t.levels[0].size as u64, |h, p| (h ^ u32::from_le_bytes(*p) as u64).wrapping_mul(0x100000001b3))
}

impl Drop for Gpu {
    fn drop(&mut self) {
        // What the context holds goes with it.
        unsafe {
            wglMakeCurrent(null_mut(), null_mut());
            wglDeleteContext(self.context);
            DestroyWindow(self.window);
        }
    }
}

fn put(list: &mut Vec<f32>, it: &Item, mid: [f64; 3], half: [f64; 3], axes: [[f64; 3]; 3], shape: i64, mirror: [f32; 2]) {
    list.extend(small(mid));
    list.extend(small(half));
    for a in axes {
        list.extend(small(a));
    }
    list.extend(it.color.map(|c| c as f32 / 255.0));
    list.push(if it.glow { 1.0 } else { 0.0 });
    list.extend([it.rough, it.metal, it.bump, it.tile].map(|v| real(v) as f32));
    list.push(match shape {
        2 => 1.0,
        3 => -1.0,
        _ => 0.0,
    });
    list.extend(mirror);
}

impl Program {
    fn at(&self, name: &str) -> i32 {
        self.places.get(name).copied().unwrap_or(-1)
    }

    fn whole(&self, m: &More, name: &str, v: i32) {
        unsafe { (m.Uniform1i)(self.at(name), v) };
    }

    fn one(&self, m: &More, name: &str, v: f32) {
        unsafe { (m.Uniform1fv)(self.at(name), 1, &v) };
    }

    fn three(&self, m: &More, name: &str, v: &[f32]) {
        unsafe { (m.Uniform3fv)(self.at(name), v.len() as i32 / 3, v.as_ptr()) };
    }

    fn four(&self, m: &More, name: &str, v: &[f32]) {
        unsafe { (m.Uniform4fv)(self.at(name), v.len() as i32 / 4, v.as_ptr()) };
    }
}

const NAMES: &[&str] = &[
    "right", "up", "forward", "lens", "flat_", "map_right", "map_up", "map_sun", "map_mid", "map_size", "to_map", "skin", "skinned", "top", "low", "sun", "sunshine",
    "from_sky", "from_ground", "fog", "map", "map_mids", "map_sizes", "shadows", "flat_lens", "lamps", "lamp_at", "lamp_kept", "lamp_color", "lamp_map", "plain", "deep", "near_by", "from",
    "how", "corners", "glow", "around", "smalls", "pixel", "probes", "indirect", "shadowed",
];

fn program(m: &More, vs: &str, fs: &str) -> Result<Program, String> {
    unsafe {
        let id = (m.CreateProgram)();
        for (kind, text) in [(0x8B31, vs), (0x8B30, fs)] {
            // Some drivers want the version on a line of its own.
            let text = CString::new(text.replacen("#version 330", "#version 330\n", 1)).unwrap_or_default();
            let s = (m.CreateShader)(kind);
            (m.ShaderSource)(s, 1, &text.as_ptr(), null());
            (m.CompileShader)(s);
            let (mut ok, mut log) = (0, [0 as c_char; 2000]);
            (m.GetShaderiv)(s, 0x8B81, &mut ok);
            if ok == 0 {
                (m.GetShaderInfoLog)(s, 2000, null_mut(), log.as_mut_ptr());
                return Err(CStr::from_ptr(log.as_ptr()).to_string_lossy().into_owned());
            }
            (m.AttachShader)(id, s);
        }
        (m.LinkProgram)(id);
        let (mut ok, mut log) = (0, [0 as c_char; 2000]);
        (m.GetProgramiv)(id, 0x8B82, &mut ok);
        if ok == 0 {
            (m.GetProgramInfoLog)(id, 2000, null_mut(), log.as_mut_ptr());
            return Err(CStr::from_ptr(log.as_ptr()).to_string_lossy().into_owned());
        }
        let places = NAMES.iter().map(|n| (*n, (m.GetUniformLocation)(id, CString::new(*n).unwrap_or_default().as_ptr()))).collect();
        Ok(Program { id, places })
    }
}

unsafe fn shape(m: &More, things: u32, points: &[f32]) -> Shape {
    unsafe {
        let (mut array, mut buffer) = (0, 0);
        (m.GenVertexArrays)(1, &mut array);
        (m.BindVertexArray)(array);
        (m.GenBuffers)(1, &mut buffer);
        (m.BindBuffer)(ARRAY_BUFFER, buffer);
        (m.BufferData)(ARRAY_BUFFER, (points.len() * 4) as isize, points.as_ptr().cast(), STATIC_DRAW);
        for k in 0..2 {
            (m.EnableVertexAttribArray)(k);
            (m.VertexAttribPointer)(k, 3, GL_FLOAT, 0, 24, (k as usize * 12) as *const c_void);
        }
        (m.BindBuffer)(ARRAY_BUFFER, things);
        for k in 2..10 {
            (m.EnableVertexAttribArray)(k);
            (m.VertexAttribDivisor)(k, 1);
        }
        Shape { array, count: points.len() as i32 / 6 }
    }
}

// Where the numbers of a group's things start.
unsafe fn aim(m: &More, from: usize) {
    let mut at = 0;
    for (k, n) in [3, 3, 3, 3, 3, 4, 4, 3].into_iter().enumerate() {
        unsafe { (m.VertexAttribPointer)(k as u32 + 2, n, GL_FLOAT, 0, PER_THING as i32 * 4, (from + at) as *const c_void) };
        at += n as usize * 4;
    }
}

fn whole(m: &More) -> Result<(), String> {
    match unsafe { (m.CheckFramebufferStatus)(FRAMEBUFFER) } {
        0x8CD5 => Ok(()),
        other => Err(format!("no framebuffer: {other:#x}")),
    }
}
