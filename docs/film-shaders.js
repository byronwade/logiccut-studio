// Shaders for the story on the front page. Light is added in linear color, then developed like film (AgX).
export const CHUNK = `#version 300 es
precision highp float;
in vec2 uv; out vec4 o;
uniform vec2 px, crop; uniform float T, alpha, band, scrim, low, opening; uniform vec4 view;
float hash(vec2 p) { vec3 q = fract(vec3(p.xyx) * .1031); q += dot(q, q.yzx + 33.33); return fract((q.x + q.y) * q.z); }
vec2 at() { return view.xy + vec2(uv.x, uv.y / band) * view.zw; }
vec4 tx(sampler2D s, vec2 p) { return texture(s, vec2((p.x - crop.x) / (crop.y - crop.x), p.y)); }
vec3 dec(vec3 c, float s) { return pow(c, vec3(2.2)) * s; }
vec3 agx(vec3 c, float power, float sat) {
  const mat3 A = mat3(.842479062253094, .0423282422610123, .0423756549057051, .0784335999999992, .878468636469772, .0784336, .0792237451477643, .0791661274605434, .879142973793104);
  const mat3 B = mat3(1.19687900512017, -.0528968517574562, -.0529716355144438, -.0980208811401368, 1.15190312990417, -.0980434501171241, -.0990297440797205, -.0989611768448433, 1.15107367264116);
  vec3 v = clamp((log2(max(A * max(c, 0.), 1e-10)) + 12.47393) / 16.499999, 0., 1.), x2 = v * v, x4 = x2 * x2;
  v = 15.5 * x4 * x2 - 40.14 * x4 * v + 31.96 * x4 - 6.868 * x2 * v + .4298 * x2 + .1191 * v - .00232;
  v = pow(clamp(v, 0., 1.), vec3(power)); float l = dot(v, vec3(.2126, .7152, .0722)); return clamp(B * (l + (v - l) * sat), 0., 1.);
}
/* Last step of every pass: room for words, a soft edge, and grain. */
void show(vec3 c, float a) {
  float y = uv.y / band; vec2 e = uv - .5; c *= 1. - .22 * smoothstep(.25, .95, dot(e, e) * 2.);
  c *= band < 1. ? 1. - smoothstep(.80, 1., y) : (1. - scrim * .88 * smoothstep(low, low + .58, uv.y)) * (1. - opening * .36 * smoothstep(.85, .35, uv.x) * smoothstep(low - .20, low + .06, uv.y));
  c += (hash(gl_FragCoord.xy + fract(T) * 61.) - .5) * .018 * step(y, 1.); a *= alpha; o = vec4(max(c, 0.) * a, a);
}
vec3 stars(vec2 q, float amount) {
  vec3 c = vec3(0.);
  for (int i = 0; i < 2; i++) { float s = i == 0 ? 21. : 47.; vec2 g = floor(q / s), f = q - g * s; float h = hash(g + float(i) * 19.7); vec2 w = vec2(hash(g + 3.1), hash(g + 7.7)) * (s - 6.) + 3.; float r = length(f - w), k = pow(h, 9.) * (.75 + .25 * sin(T * (1. + h * 2.) + h * 90.)); c += mix(vec3(1., .86, .72), vec3(.78, .88, 1.), hash(g + 1.3)) * k * exp(-r * r / (.55 + h * .9)); }
  return c * amount;
}
`;

// Earth from low orbit, worked out for each pixel.
const EARTH = `
uniform float pitch, spin; uniform vec2 sunAt; uniform sampler2D noise;
float vn(vec2 p) { vec2 i = floor(p), f = fract(p); f = f * f * (3. - 2. * f); return textureLod(noise, (i + f + .5) / 256., 0.).r; }
float fb(vec2 p) { float s = 0., k = .5; for (int i = 0; i < 5; i++) { s += k * vn(p); p = mat2(1.6, 1.2, -1.2, 1.6) * p + 17.3; k *= .5; } return s / .97; }
vec3 flame(vec2 f, float w, float len) {
  float y = max(f.y, 0.), k = y / len, n = fb(vec2(f.x / w * .8, (y - T * 1.1) / w * .42)) - .5, wide = w * (.84 + k * 1.7) * (1. - smoothstep(.5, 1.25, k) * .5), x = (f.x + n * w * 1.7 * smoothstep(.05, .7, k)) / wide;
  float body = exp(-x * x * 2.4) * smoothstep(1.25, .05, k + n * .55), core = exp(-pow(f.x / (w * max(.60 - k * .55, .06)), 2.)) * smoothstep(.66, 0., k);
  vec3 c = body * mix(vec3(9., 3.4, .85), vec3(4.2, .72, .10), smoothstep(0., .8, k)) + core * vec3(17., 12.5, 7.5);
  return c * smoothstep(-.012, .006, f.y) + vec3(1., .40, .11) * exp(-length(vec2(f.x, f.y - len * .22) * vec2(1., f.y < len * .22 ? 1.5 : .8)) / (w * 1.7)) * .5;
}
const float DIP = .3586;
vec3 sunDir() { float e = sunAt.y - DIP; return normalize(vec3(sunAt.x * cos(e), cos(e), sin(e))); }
vec3 space(vec2 s, float starry) {
  vec3 ro = vec3(0., 0., 1.068), d = normalize(vec3(s.x * .95, 1., -s.y * .95)), sd = sunDir(); float ca = cos(pitch), sa = sin(pitch); d = vec3(d.x, d.y * ca + d.z * sa, -d.y * sa + d.z * ca);
  float b = dot(ro, d), q = b * b - dot(ro, ro) + 1.; vec3 P = ro - d * b, m = normalize(P); float alt = b < 0. ? length(P) - 1. : 1.; vec3 c = vec3(0.);
  float ang = atan(length(cross(d, sd)), dot(d, sd)), up = smoothstep(-.022, .012, sunAt.y);
  vec3 blue = vec3(.16, .42, 1.), fire = vec3(1., .36, .08), warm = mix(vec3(1., .42, .13), vec3(1., .93, .84), smoothstep(-.03, .14, sunAt.y));
  if (b < 0. && q > 0.) {
    vec3 n = ro + d * (-b - sqrt(q)); float mu = dot(n, sd); vec2 g = n.xy / (1. + n.z) * 9.; g.y += spin;
    float cont = fb(g * .9 + 3.), land = smoothstep(.505, .53, cont), rough = fb(g * 9.); vec2 w = vec2(fb(g * 1.7 + 9.), fb(g * 1.7 + 31.));
    float cl = smoothstep(.47, .80, fb(g * 2.6 + w * 2.4)) * .95 + smoothstep(.55, .8, fb(g * 11. + w * 3.)) * .25;
    vec3 L = max(mu + .015, 0.) * 2.1 * mix(vec3(1., .40, .14), vec3(1., .97, .92), smoothstep(.0, .24, mu)), base = mix(vec3(.004, .020, .058), mix(vec3(.13, .10, .055), vec3(.045, .07, .03), rough), land);
    c = mix(base, vec3(.82, .85, .9), clamp(cl, 0., 1.)) * L; c += pow(max(dot(reflect(d, n), sd), 0.), 42.) * (1. - land) * (1. - clamp(cl * 1.3, 0., 1.)) * L * 1.6;
    float dark = 1. - smoothstep(-.10, .03, mu), town = smoothstep(.56, .80, fb(g * 5. + 40.)) * pow(vn(g * 61.), 3.) * (.25 + pow(vn(g * 173.), 4.) * 5.); c += town * land * dark * vec3(1., .60, .26) * (1. - .85 * clamp(cl, 0., 1.)) * .9; c += clamp(cl, 0., 1.) * dark * vec3(.010, .014, .026);
    float haze = pow(1. - max(dot(n, -d), 0.), 4.5), lit = smoothstep(-.14, .20, mu), low = exp(-pow((mu - .01) / .11, 2.)); c += haze * (blue * lit * .85 + fire * low * .75 * exp(-ang * 1.4));
    c += haze * haze * vec3(.012, .035, .07);
  } else {
    float mu = dot(m, sd), h = max(alt, 0.), lit = smoothstep(-.16, .14, mu), low = exp(-pow((mu + .01) / .13, 2.)), near = exp(-ang * 1.5), air = smoothstep(.062, .024, h);
    c += stars((s + 3.) * 1080., starry) * smoothstep(.012, .03, alt) * (1. - .9 * smoothstep(-.05, .2, mu));
    c += air * blue * (exp(-h / .0125) * (lit * 1.2 + .010) + exp(-pow((h - .0090) / .0060, 2.)) * low * (.10 + near * .95)) + exp(-h / .0046) * vec3(.65, .85, 1.) * lit * .8;
    c += low * (.05 + near) * (vec3(1., .20, .03) * exp(-h / .0018) * 4.2 + vec3(1., .55, .17) * exp(-pow((h - .0026) / .0020, 2.)) * 3.4 + vec3(1., .86, .62) * exp(-pow((h - .0054) / .0024, 2.)) * 1.5);
    c += (1. - lit) * vec3(.020, .034, .016) * exp(-pow((h - .0155) / .0022, 2.));
    c += up * warm * 34. / (1. + exp((ang - .0105) * 900.));
  }
  vec3 r0 = normalize(cross(sd, vec3(0., 0., 1.))); vec2 v = vec2(dot(d, r0), dot(d, cross(r0, sd))); float rays = 0.; // Thin rays, like a lens makes around the sun.
  if (dot(d, sd) > 0.) for (int i = 0; i < 6; i++) { float a = .30 + float(i) * .5236, odd = float(i % 2), off = dot(v, vec2(-sin(a), cos(a))); rays += exp(-pow(off / (.0012 + ang * .0030), 2.)) * exp(-ang * (17. + odd * 13.)) * (1. - odd * .4); }
  rays *= smoothstep(0., .09, sunAt.y);
  c += up * (warm * (.00080 / (ang * ang + .0006) * exp(-ang * 11.) + exp(-ang * 26.) * 1.5 + rays * .9) + vec3(.30, .46, 1.) * .012 * exp(-ang * 4.)); return c;
}`;

export const SHADERS = {
fill: `uniform vec3 color; void main() { show(color, 1.); }`,

plate: `uniform sampler2D a; uniform float feather;
void main() { vec2 p = at(); float k = 1.; if (feather > 0.) { vec2 d = min(p - vec2(crop.x, 0.), vec2(crop.y, 1.) - p); k = smoothstep(0., feather, min(d.x * 1.78, d.y)); } show(tx(a, p).rgb, k); }`,

hill: `uniform sampler2D sunA, skyA, lampA, clouds, ridges; uniform vec3 sky[6], S, K, G, far, near, mist, hs, hk, hl, craft, spark; uniform float disc, star, sunh, glow;
const float HZ = 780. / 1350.;
vec3 grad(float e) { const float s[6] = float[6](0., .09, .22, .40, .64, 1.); vec3 c = sky[0]; for (int i = 1; i < 6; i++) c = mix(c, sky[i], clamp((e - s[i - 1]) / (s[i] - s[i - 1]), 0., 1.)); return c; }
float ridge(int i, float x) { float u = x * 2560. - .5; int a = int(floor(u)); vec2 p = texelFetch(ridges, ivec2(clamp(a, 0, 2559), i), 0).rg, q = texelFetch(ridges, ivec2(clamp(a + 1, 0, 2559), i), 0).rg; return mix(p.x * 65280. + p.y * 255., q.x * 65280. + q.y * 255., fract(u)) / 65535. * .5 - .25; }
float spot(vec2 d) { float r = length(d); return exp(-r * r / 9.) * 7. + exp(-r / 9.) * .55 + exp(-r / 42.) * .05; }
void main() {
  vec2 p = at(), w = p; w.x += sin(T * 1.1 + p.x * 46. + p.y * 30.) * .00045 * smoothstep(.70, .92, p.y);
  vec2 X = vec2(p.x * 2400., (HZ - p.y) * 1350.); float Y = X.y / 1080., e = clamp(X.y / 778., 0., 1.);
  vec3 c = grad(e) / (1. + max(0., X.y / 778. - 1.) * .55); vec2 sun = vec2(1507., sunh * 1080.); float r = length(X - sun) / 1080.;
  c += G * (exp(-r * 6.5) * .9 + exp(-r * 2.) * .20); c += stars(X * vec2(1., 1.) + 4000., star * smoothstep(.12, .7, e) * .55);
  vec3 k = texture(clouds, vec2((X.x + 80.) / 2560. + T * .00020 * (.3 + e * 1.7), 1. - X.y / 1400.)).rgb; float a = k.b * clamp(Y * 30., 0., 1.) * step(X.y, 1400.);
  c = c * (1. - a) + (pow(k.r, 2.2) * 2.6 * S * (.32 + 1.15 * exp(-r * 1.4)) + pow(k.g, 2.2) * K) * step(X.y, 1400.) * step(0., X.y);
  c += disc * vec3(10., 5.6, 2.3) / (1. + exp((r - .030) * 420.)) * (1. - a * .72);
  for (int i = 0; i < 6; i++) {
    float f = float(i) / 5., g = ridge(i, (X.x + 80.) / 2560.), m = 1. / (1. + exp((Y + g) * 950.)), t = pow(1. - f, 1.2), depth = clamp((-Y - g) / (.05 + .02 * float(i)), 0., 1.);
    vec3 q = (far * t + near * (1. - t)) * (1. - .55 * depth) + mist * (1. - f * .8) * .75 * (.55 * depth) * (1. - f * .5); q *= 1. + .55 * exp(-r * 2.2) * disc; c = mix(c, q, m);
  }
  c += vec3(.93, .96, 1.) * spot((p - craft.xy) * vec2(2400., 1350.)) * craft.z;
  vec2 v = (p - spark.xy) * vec2(2400., 1350.); c += vec3(1., .80, .52) * spark.z * (spot(v) + exp(-abs(v.x) / 1.6) * smoothstep(0., 5., v.y) * exp(-v.y / 240.) * .8);
  vec4 h = tx(sunA, w); vec3 g = dec(h.rgb, 4.) * hs + dec(tx(skyA, w).rgb, 2.) * hk + dec(tx(lampA, w).rgb, 4.) * hl * glow; float solid = p.y < 0. ? 0. : h.a;
  show(agx((g * step(0., p.y) + c * (1. - solid)) * 1.1, 1.14, 1.18), 1.);
}`,

/* The room as a phone would measure it: edges and a grid, uncovered as a wave leaves the phone. */
scan: `uniform sampler2D a; uniform float sweep, hold, wall;
void main() {
  vec2 p = at(); vec3 g = tx(a, p).rgb; float d = g.g, on = smoothstep(d - .02, d + .02, sweep), wave = exp(-pow((sweep - d) / .045, 2.)) * step(.001, sweep) * step(sweep, 1.14);
  vec3 c = vec3(.50, .76, 1.) * g.r * (on * hold * .55 + wave * 1.1) + vec3(.35, .62, 1.) * wave * .05;
  vec2 s = (uv - .5) * vec2(px.x / px.y, 1.) * 5.5, l = abs(fract(s - .5) - .5) / fwidth(s); float line = 1. - min(min(l.x, l.y), 1.); c += vec3(1., .66, .34) * line * wall * .34 * smoothstep(.12, .62, length((uv - vec2(.5, .42)) * vec2(1.15, 1.)));
  c *= band < 1. ? 1. - smoothstep(.80, 1., uv.y / band) : 1. - scrim * .7 * smoothstep(low, low + .58, uv.y); o = vec4(c * alpha, 0.);
}`,

set: `uniform sampler2D lampA, keyA, rimA, rest; uniform vec3 w;
void main() { vec2 p = at(); vec3 c = dec(tx(rest, p).rgb, 3.) + dec(tx(lampA, p).rgb, 3.) * w.x + dec(tx(keyA, p).rgb, 3.) * w.y + dec(tx(rimA, p).rgb, 3.) * w.z; show(agx(c * 1.3195, 1.18, 1.12), 1.); }`,

/* A photo of the app on the laptop's screen. Its picture can be a live scene. */
app: `uniform sampler2D laptop, photo, inner; uniform vec4 screenAt, rect; uniform float live;
float inside(vec2 s) { vec2 w = fwidth(s), m = smoothstep(vec2(0.), w, s) * smoothstep(vec2(0.), w, 1. - s); return m.x * m.y; }
void main() {
  vec2 p = at(), s = (p - screenAt.xy) / screenAt.zw, q = (s - rect.xy) / rect.zw; vec3 a = texture(photo, s).rgb; a = mix(a, texture(inner, vec2(q.x, 1. - q.y)).rgb, live * inside(q));
  show(mix(tx(laptop, p).rgb, a, inside(s)), 1.);
}`,

/* The same camera as the flour moon, on the real one. Then the launch. */
moonscape: `uniform sampler2D still, empty, fireA, rocket, noise; uniform float fly, lift, fire, dust;
float vn(vec2 p) { vec2 i = floor(p), f = fract(p); f = f * f * (3. - 2. * f); return textureLod(noise, (i + f + .5) / 256., 0.).r; }
float fb(vec2 p) { float s = 0., k = .5; for (int i = 0; i < 4; i++) { s += k * vn(p); p = mat2(1.6, 1.2, -1.2, 1.6) * p + 17.3; k *= .5; } return s / .94; }
vec3 flame(vec2 f, float w, float len) {
  float y = max(f.y, 0.), k = y / len, n = fb(vec2(f.x / w * .8, (y - T * 1.1) / w * .42)) - .5, wide = w * (.84 + k * 1.7) * (1. - smoothstep(.5, 1.25, k) * .5), x = (f.x + n * w * 1.7 * smoothstep(.05, .7, k)) / wide;
  float body = exp(-x * x * 2.4) * smoothstep(1.25, .05, k + n * .55), core = exp(-pow(f.x / (w * max(.60 - k * .55, .06)), 2.)) * smoothstep(.66, 0., k);
  vec3 c = body * mix(vec3(9., 3.4, .85), vec3(4.2, .72, .10), smoothstep(0., .8, k)) + core * vec3(17., 12.5, 7.5);
  return c * smoothstep(-.012, .006, f.y) + vec3(1., .40, .11) * exp(-length(vec2(f.x, f.y - len * .22) * vec2(1., f.y < len * .22 ? 1.5 : .8)) / (w * 1.7)) * .5;
}
void main() {
  vec2 p = at(); vec3 c = stars(p * vec2(1920., 1080.) + 3000., .8); vec2 e = (p - vec2(.309, .284)) * vec2(16. / 9., 1.) / .038; float r2 = dot(e, e);
  if (r2 < 1.) { vec3 n = vec3(e, sqrt(1. - r2)); float l = max(dot(n, normalize(vec3(-.62, -.30, .55))), 0.); float f = fb(n.xy * 4. + 5.), cl = smoothstep(.48, .75, fb(n.xy * 7. + vec2(fb(n.xy * 3.), 2.) * 2.)); c = (mix(vec3(.02, .07, .22), vec3(.10, .12, .05), smoothstep(.52, .58, f)) * (1. - cl) + cl * .85) * l * 1.5 + vec3(.15, .4, 1.) * pow(1. - n.z, 2.5) * l * 1.4; } else c += vec3(.12, .32, .9) * exp(-(sqrt(r2) - 1.) * 14.) * .28 * smoothstep(.9, -.6, e.x);
  if (fly < .5) { vec4 a = tx(still, p); c = dec(a.rgb, 2.) + c * (1. - a.a); }
  else {
    float beat = .86 + .14 * sin(T * 57.) * sin(T * 23.); vec4 a = tx(empty, p); float solid = p.y < 0. ? 0. : a.a; c = dec(a.rgb, 2.) * step(0., p.y) + dec(tx(fireA, p).rgb, 3.) * fire * beat * 1.5 * exp(-lift * 3.2) + c * (1. - solid);
    c += flame(vec2((p.x - .6417) * 16. / 9., p.y - (.732 - lift)), .048, .20 + .16 * dust) * fire * beat;
    float spread = dust * .62, dx = (p.x - .6417) * 16. / 9., dd = fb(vec2(abs(dx) * 7. - dust * 7., p.y * 15. + dust * 3.) + T * .25), puff = smoothstep(.34, .74, dd) * exp(-pow((p.y - .822 + dust * .035) / (.030 + .05 * dust), 2.)) * smoothstep(spread + .06, spread * .35, abs(dx)) * smoothstep(0., .12, dust);
    c = mix(c, vec3(.40, .38, .36) * (.35 + dd * .9) + vec3(1.5, .58, .16) * fire * exp(-abs(dx) * 7.) * exp(-lift * 2.6), puff * .86);
    vec2 q = p + vec2(0., lift); vec4 b = q.y > 1. ? vec4(0.) : tx(rocket, q); c = c * (1. - b.a) + dec(b.rgb, 2.);
  }
  show(agx(c, 1.18, 1.12), 1.);
}`,

flight: EARTH + `uniform sampler2D body; uniform vec3 put; uniform float roll, speed;
void main() {
  float asp = px.x / (px.y * band); vec2 s = (vec2(uv.x, uv.y / band) - .5) * vec2(asp, 1.); float cr = cos(roll), sr = sin(roll); vec2 t = mat2(cr, -sr, sr, cr) * s; vec3 c = space(t * .92, 0.);
  vec2 q = vec2(t.x * 1080., t.y * 1080. - T * 210. * speed); c += stars(q * vec2(1., .16) + 900., .55) * smoothstep(.10, -.25, t.y);
  vec2 m = (vec2(uv.x, uv.y / band) - put.xy) * vec2(asp, 1.); m = mat2(cos(-.12 + roll * .5), -sin(-.12 + roll * .5), sin(-.12 + roll * .5), cos(-.12 + roll * .5)) * m / put.z; vec2 b = m * vec2(1.5, 1.) + .5;
  c += flame(m - vec2(.0373, .280), .046, .40) * (.88 + .12 * sin(T * 61.) * sin(T * 27.));
  if (b.x > 0. && b.x < 1. && b.y > 0. && b.y < 1.) { vec4 k = texture(body, b); c = c * (1. - k.a) + dec(k.rgb, 2.) * 1.75; }
  show(agx(c, 1.18, 1.14), 1.);
}`,

space: EARTH + `uniform float climb, ping; uniform vec3 spark;
void main() {
  float asp = px.x / (px.y * band); vec2 q = vec2(uv.x, uv.y / band), s = (q - .5) * vec2(asp, 1.); vec3 c = space(s, .9);
  vec2 d = (q - spark.xy) * vec2(asp, 1.) * 1080.; float r = length(d); c += vec3(1., .82, .55) * spark.z * (exp(-r * r / 9.) * 9. + exp(-r / 10.) * .7 + exp(-r / 60.) * .06 + exp(-abs(d.x) / 1.7) * smoothstep(0., 6., d.y) * exp(-d.y / 330.) * 1.1);
  d = (q - vec2(.5, .23)) * vec2(asp, 1.) * 1080.; r = length(d); c += vec3(.92, .96, 1.) * (exp(-r * r / 7.) * (3. + ping * 9.) + ping * (exp(-abs(d.y) * .9 - abs(d.x) / 60.) + exp(-abs(d.x) * .9 - abs(d.y) / 60.)) * 2.2 + ping * exp(-r / 34.) * .5);
  float fog = smoothstep(.30, .72, fb(vec2(s.x * 1.5, s.y * .8 - climb * 9.) * 2.2)) * smoothstep(0., .35, climb) * smoothstep(1., .75, climb); c = mix(c, vec3(.030, .038, .062), fog * .92);
  show(agx(c, 1.18, 1.14), 1.);
}`,

window: EARTH + `uniform sampler2D sunA, earthA, inside, twinSun, twinEarth, twinInside; uniform vec4 box; uniform vec3 floaty; uniform vec2 home; uniform float warm, day, blink;
void main() {
  vec2 p = at(), s = (p - .5) * vec2(16. / 9., 1.); vec3 c = space(s, .35);
  vec2 d = (p - home) * vec2(1920., 1080.); float r = length(d); c += vec3(1., .72, .38) * blink * (exp(-r * r / 9.) * 16. + exp(-r / 9.) * 1.6 + exp(-r / 40.) * .16);
  vec3 S = mix(vec3(1., .93, .84), vec3(1., .40, .12), warm) * (day * .75 + warm * 1.15), E = vec3(.45, .68, 1.15) * (day * .85 + .05), I = vec3(1.);
  vec4 k = tx(sunA, p); c = dec(k.rgb, 3.) * S + dec(tx(earthA, p).rgb, 2.) * E + dec(tx(inside, p).rgb, 2.) * I + c * (1. - k.a);
  vec2 m = (box.xy + box.zw) * .5, q = (p - m - floaty.xy) * vec2(16. / 9., 1.); float a = floaty.z; q = mat2(cos(a), sin(a), -sin(a), cos(a)) * q / vec2(16. / 9., 1.) + m; vec2 b = (q - box.xy) / (box.zw - box.xy);
  if (b.x > 0. && b.x < 1. && b.y > 0. && b.y < 1.) { vec4 t = texture(twinSun, b); c = c * (1. - t.a) + dec(t.rgb, 3.) * S + dec(texture(twinEarth, b).rgb, 2.) * E + dec(texture(twinInside, b).rgb, 2.) * I; }
  show(agx(c * 1.1, 1.18, 1.12), 1.);
}`,
};
