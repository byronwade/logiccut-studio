// The dusk landscape LogicCut Studio draws behind an empty picture, rebuilt as a live scene.
// Geometry, colours, and seed match drawLandscape() in studio-ui/studio.js, on a 1440 by 810 picture.
const ART = { w: 1440, h: 810 };

// Light through the day. 0 is daylight, .5 is the app's own sunset, 1 is night.
const rgb = h => [1, 3, 5].map(i => parseInt(h.slice(i, i + 2), 16));
const light = (at, sky, hills, disc, glow, mist, strength, stars, moon) =>
  ({ at, sky: sky.split(' ').flatMap(rgb), hills: hills.split(' ').flatMap(rgb), disc: rgb(disc), glow: glow.split(' ').flatMap(rgb), mist: rgb(mist), strength: [strength], stars: [stars], moon: [moon] });
const DAY = [
  light(0, '#14406f #3f7cb3 #86b3d3 #c3d9e0 #dfe6dd', '#8aa9b3 #668d98 #497480 #345a60 #234344 #152c2c #0b1b1c', '#fffdf2', '#fffbe6 #fff1cf', '#dfeaec', .5, 0, 0),
  light(.28, '#12263f #43637f #c4a98f #ffc985 #f6b26b', '#bd8f6c #916f62 #675a5b #474a4d #2c363b #192227 #0e1519', '#fff6d8', '#ffe3a6 #ffbd6e', '#ffd39a', .8, .2, 0),
  light(.5, '#111624 #343b54 #996877 #ffad72 #ef945c', '#b16e65 #855764 #554259 #333147 #1c2131 #10151f #090d14', '#fff3cf', '#ffd59c #ff9a62', '#ffb07e', 1, 1, 0),
  light(.72, '#0a0f1e #1c2743 #4a4668 #8a5f78 #a5677a', '#5f5270 #4a4463 #363553 #262842 #171d30 #0d121f #070b14', '#ffd9a8', '#ff9f74 #c26a72', '#a77f9c', .7, 1, 0),
  light(1, '#04060e #080e1b #0f182d #17243f #1d2d4d', '#26385c #1e2d4d #17233e #111a30 #0c1222 #080c17 #05080f', '#e2eaf7', '#7898ce #7898ce', '#708ec4', 0, 1, 1),
];
export const DAWN = light(0, '#1b2748 #4a5c8a #b48aa8 #f6b9a4 #ffdcb4', '#a5879d #7c7091 #595c7e #3d4664 #283349 #182031 #0c121c', '#fff4e0', '#ffe0c2 #ffb59c', '#f4c4bd', .8, .35, 0);
export function lightAt(t) {
  const i = Math.max(1, DAY.findIndex(d => d.at >= t)), a = DAY[i - 1], b = DAY[i], k = Math.min(1, Math.max(0, (t - a.at) / (b.at - a.at)));
  const out = {};
  for (const key of Object.keys(a)) out[key] = Array.isArray(a[key]) ? a[key].map((v, n) => v + (b[key][n] - v) * k) : t;
  return out;
}
export const MOON = [950.4, 246.9];
/* Where the sun is at a time of day, in picture units. `sway` narrows its path on tall screens. */
export function sunAt(t, sway = 1) {
  const k = t < .5 ? 1 - t * 2 : t * 2 - 1;
  return t < .5 ? [950.4 - 500 * k * sway, 396.9 - 277 * k] : [950.4 + 200 * k * sway, 396.9 + 170 * k];
}

function landscape() {
  let seed = 730;
  const random = () => ((seed = Math.imul(seed, 1664525) + 1013904223 >>> 0) / 4294967296);
  const { w, h } = ART, x = w * .66;
  const sky = document.createElement('canvas');
  sky.width = 2048; sky.height = 1024;
  const ctx = sky.getContext('2d');
  ctx.fillStyle = '#000'; ctx.fillRect(0, 0, 2048, 1024);
  ctx.scale(2048 / w, 1024 / h);
  // Red holds the app's 280 stars. Green holds extra ones that only show at night.
  for (let i = 0; i < 280; i++) {
    ctx.fillStyle = `rgb(${Math.round(random() * .55 * 255)},0,0)`;
    ctx.fillRect(random() * w, random() * h * .32, random() * 2, 1.5);
  }
  const ridges = ['r', 'r', 'r', 'r', 'r', 'r', 'r'].map((_, i) => {
    const low = 475 + i * 47, points = [[0, low - 165]];
    const split = (a, b, c, d) => {
      if (c - a < 2) { points.push([c, d]); return; }
      const m = (a + c) / 2, n = (b + d) / 2 + (random() - .5) * Math.pow(c - a, .78) * .62;
      split(a, b, m, n); split(m, n, c, d);
    };
    split(0, low - 165, x, low); split(x, low, w, low - 130);
    return points;
  });
  ctx.globalCompositeOperation = 'lighter';
  for (let i = 0; i < 420; i++) {
    ctx.fillStyle = `rgb(0,${Math.round(random() * 200)},0)`;
    const s = .8 + random() * 1.3;
    ctx.fillRect(random() * w, random() * h * .7, s, s);
  }
  // One row per ridge, heights packed into 16 bits.
  const data = new Uint8Array(2048 * 8 * 4);
  ridges.forEach((points, row) => {
    let k = 0;
    for (let i = 0; i < 2048; i++) {
      const at = i / 2047 * w;
      while (k < points.length - 2 && points[k + 1][0] < at) k++;
      const [a, b] = points[k], [c, d] = points[k + 1];
      const v = Math.round((b + (d - b) * Math.min(1, Math.max(0, (at - a) / (c - a)))) / 1024 * 65535), o = (row * 2048 + i) * 4;
      data[o] = v >> 8; data[o + 1] = v & 255; data[o + 3] = 255;
    }
  });
  return { sky, data };
}

const FRAGMENT = `precision highp float;
uniform sampler2D stars,ridges;uniform vec4 rect;uniform vec2 look,sun,high,warm;uniform vec3 sky[5],hills[7],disc,glow[2],mist,primary;uniform float time,near,air,top,strength,shine,moon,dolly,wipe,wide,fade;
float hash(vec2 p){p=fract(p*vec2(.1031,.1030));p+=dot(p,p.yx+33.33);return fract((p.x+p.y)*p.x);}
float noise(vec2 p){vec2 i=floor(p),f=fract(p);f=f*f*(3.-2.*f);return mix(mix(hash(i),hash(i+vec2(1,0)),f.x),mix(hash(i+vec2(0,1)),hash(i+vec2(1,1)),f.x),f.y);}
float cell(float i,float row){vec4 t=texture2D(ridges,vec2((clamp(i,0.,2047.)+.5)/2048.,(row+.5)/8.));return (t.r*65280.+t.g*255.)/65535.*1024.;}
float ridge(float x,float row){x=abs(x);x=x>1440.?2880.-x:x;float u=x/1440.*2047.,i=floor(u);return mix(cell(i,row),cell(i+1.,row),u-i);}
vec3 heaven(float y){float s=clamp(y/.16,0.,4.);vec3 c=mix(sky[0],sky[1],min(s,1.));
  c=mix(c,sky[2],clamp(s-1.,0.,1.));c=mix(c,sky[3],clamp(s-2.,0.,1.));return mix(c,sky[4],clamp(s-3.,0.,1.));}
// A lamp in the sky: a disc with the app's two-step glow around it.
vec3 lamp(vec3 c,vec2 p,vec2 at,float size,vec3 inner,vec3 outer,vec3 face,float power,float px){
  float r=distance(p,at),t=clamp((r-32.)/538.,0.,1.),a=t<.38?mix(.93,.302,t/.38):mix(.302,0.,(t-.38)/.62);
  c=mix(c,t<.38?mix(inner,outer,t/.38):outer,clamp(a*power,0.,1.));return mix(c,face,1.-smoothstep(-px,px,r-size));}
void main(){
  vec2 p=vec2((gl_FragCoord.x-rect.x)/rect.z,1.-(gl_FragCoord.y-rect.y)/rect.w)*vec2(1440.,810.);
  float px=810./rect.w;
  vec2 far=p+look*3.;
  // When the top of the picture is cropped away, the whole sky still fits in view.
  float up=far.y/810.;vec3 c=heaven(up<.49?(up-top)/(.49-top)*.49:up);
  float breathe=1.+.05*sin(time*.45)*air;
  if(strength>0.)c=lamp(c,far,sun,54.,glow[0],glow[1],disc,strength*breathe,px);
  if(moon>0.)c=mix(c,lamp(c,far,high,38.,glow[0],glow[1],vec3(.886,.918,.969),.42*breathe,px),moon);
  vec3 st=texture2D(stars,clamp(far/vec2(1440.,810.),0.,1.)).rgb;
  float tw=1.+air*.7*(noise(far*.11+time*.55)*2.-1.);
  c=mix(c,vec3(1.),clamp((st.r+st.g*moon*smoothstep(38.,90.,distance(far,high)))*shine*tw,0.,1.));
  for(int k=0;k<7;k++){
    float i=float(k),d=(i+1.)/7.;
    // Moving the camera forward spreads the near ridges apart faster than the far ones.
    float z=1.+dolly*d*d*2.6;
    vec2 q=(p-vec2(sun.x,250.))/z+vec2(sun.x,250.)+vec2(look.x*(4.+d*d*34.),look.y*(3.+d*d*14.)+near*d*d*96.);
    float below=q.y-ridge(q.x,i),drift=time*(3.+d*9.);
    // Mist settles in the valleys and drifts, slower the further away it is.
    float fog=noise(vec2((q.x+drift)*.006+i*7.,q.y*.018))*.65+noise(vec2((q.x-drift*.6)*.016,q.y*.04+i*3.))*.35;
    fog*=smoothstep(4.,70.,below)*(1.-smoothstep(70.,190.,below))*(1.-d*.8);
    c=mix(c,mix(hills[k],mist,fog*air*.55),smoothstep(-px,px,below*z));
  }
  // The Color room's five primaries, in the same order the app applies them.
  if(gl_FragCoord.x>wipe*wide){
    c=(c-.5)*(primary.y<0.?1./(1.-primary.y):1.+primary.y)+.5+primary.x*.15;
    c=mix(vec3(dot(c,vec3(.299,.587,.114))),c,1.+primary.z);
    c*=vec3(1.-max(-warm.x,0.)*.3-max(warm.y,0.)*.1,1.-abs(warm.y)*.25,1.-max(warm.x,0.)*.3-max(-warm.y,0.)*.1);
  }
  c+=(hash(gl_FragCoord.xy+floor(time*12.)*air*17.)-.5)*.047;
  gl_FragColor=vec4(clamp(c,0.,1.),1.)*fade;
}`;

let land;
/* Returns draw(shot), or null without WebGL. A shot places the picture at x, y, w, h in CSS pixels. */
export function createScene(canvas, limit = 1.75) {
  const gl = canvas.getContext('webgl', { antialias: false, alpha: true, powerPreference: 'low-power', failIfMajorPerformanceCaveat: true });
  if (!gl || gl.getShaderPrecisionFormat(gl.FRAGMENT_SHADER, gl.HIGH_FLOAT).precision < 23) return null;
  const program = gl.createProgram();
  for (const [type, text] of [[gl.VERTEX_SHADER, 'attribute vec2 p;void main(){gl_Position=vec4(p,0.,1.);}'], [gl.FRAGMENT_SHADER, FRAGMENT]]) {
    const s = gl.createShader(type);
    gl.shaderSource(s, text); gl.compileShader(s); gl.attachShader(program, s);
  }
  gl.bindAttribLocation(program, 0, 'p');
  gl.linkProgram(program);
  if (!gl.getProgramParameter(program, gl.LINK_STATUS)) return null;
  gl.useProgram(program);
  gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer());
  gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 3, -1, -1, 3]), gl.STATIC_DRAW);
  gl.enableVertexAttribArray(0);
  gl.vertexAttribPointer(0, 2, gl.FLOAT, false, 0, 0);
  land ||= landscape();
  const texture = (unit, filter, upload) => {
    gl.activeTexture(gl.TEXTURE0 + unit);
    gl.bindTexture(gl.TEXTURE_2D, gl.createTexture());
    upload();
    for (const [k, v] of [['WRAP_S', 'CLAMP_TO_EDGE'], ['WRAP_T', 'CLAMP_TO_EDGE'], ['MIN_FILTER', filter], ['MAG_FILTER', filter]])
      gl.texParameteri(gl.TEXTURE_2D, gl['TEXTURE_' + k], gl[v]);
  };
  texture(0, 'LINEAR', () => gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, gl.RGBA, gl.UNSIGNED_BYTE, land.sky));
  texture(1, 'NEAREST', () => gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, 2048, 8, 0, gl.RGBA, gl.UNSIGNED_BYTE, land.data));
  const at = k => gl.getUniformLocation(program, k);
  gl.uniform1i(at('stars'), 0); gl.uniform1i(at('ridges'), 1);
  const u = Object.fromEntries(['rect', 'look', 'sun', 'high', 'warm', 'sky', 'hills', 'disc', 'glow', 'mist', 'primary', 'time', 'near', 'air', 'top', 'strength', 'shine', 'moon', 'dolly', 'wipe', 'wide', 'fade'].map(k => [k, at(k)]));
  gl.enable(gl.SCISSOR_TEST);
  gl.enable(gl.BLEND); gl.blendFunc(gl.ONE, gl.ONE_MINUS_SRC_ALPHA);
  const unit = v => new Float32Array(v.map(n => n / 255));
  const draw = o => {
    const dpr = Math.min(devicePixelRatio || 1, draw.limit), W = Math.round(canvas.clientWidth * dpr), H = Math.round(canvas.clientHeight * dpr);
    if (canvas.width !== W || canvas.height !== H) { canvas.width = W; canvas.height = H; }
    gl.viewport(0, 0, W, H);
    gl.scissor(0, 0, W, H); if (o.fade === undefined) gl.clear(gl.COLOR_BUFFER_BIT);
    const x = o.x * dpr, w = o.w * dpr, h = o.h * dpr, y = H - o.y * dpr - h;
    const l = Math.max(0, Math.round(x)), b = Math.max(0, Math.round(y));
    const wide = Math.min(W, Math.round(x + w)) - l, tall = Math.min(H, Math.round(y + h)) - b;
    if (wide <= 0 || tall <= 0) return;
    gl.scissor(l, b, wide, tall);
    gl.uniform4f(u.rect, o.flip ? x + w : x, y, o.flip ? -w : w, h);
    gl.uniform2f(u.look, o.lookX || 0, o.lookY || 0);
    gl.uniform1f(u.top, Math.min(.4, Math.max(0, -o.y / o.h)));
    const glint = o.light || lightAt(o.t ?? .5), sun = o.sun || sunAt(o.t ?? .5), g = o.grade || [0, 0, 0, 0, 0];
    gl.uniform3fv(u.sky, unit(glint.sky)); gl.uniform3fv(u.hills, unit(glint.hills)); gl.uniform3fv(u.glow, unit(glint.glow));
    gl.uniform3fv(u.disc, unit(glint.disc)); gl.uniform3fv(u.mist, unit(glint.mist));
    gl.uniform1f(u.strength, glint.strength[0]); gl.uniform1f(u.shine, glint.stars[0]); gl.uniform1f(u.moon, glint.moon[0]);
    const high = o.high || MOON;
    gl.uniform2f(u.sun, sun[0], sun[1]); gl.uniform2f(u.high, high[0], high[1]);
    gl.uniform3f(u.primary, g[0], g[1], g[4]); gl.uniform2f(u.warm, g[2], g[3]);
    gl.uniform1f(u.wipe, o.wipe ?? 2); gl.uniform1f(u.wide, W); gl.uniform1f(u.fade, o.fade ?? 1); gl.uniform1f(u.dolly, o.dolly || 0);
    gl.uniform1f(u.time, o.time % 3600); gl.uniform1f(u.near, o.near || 0); gl.uniform1f(u.air, o.air ?? 1);
    gl.drawArrays(gl.TRIANGLES, 0, 3);
  };
  draw.limit = limit;
  return draw;
}
