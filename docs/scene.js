// The dusk landscape LogicCut Studio draws behind an empty picture, rebuilt as a live scene.
// Geometry, colours, and seed match drawLandscape() in studio-ui/studio.js, on a 1440 by 810 picture.
const ART = { w: 1440, h: 810 };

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
uniform sampler2D stars,ridges;uniform vec4 rect;uniform vec2 look;uniform float time,near,night,air,top;
float hash(vec2 p){p=fract(p*vec2(.1031,.1030));p+=dot(p,p.yx+33.33);return fract((p.x+p.y)*p.x);}
float noise(vec2 p){vec2 i=floor(p),f=fract(p);f=f*f*(3.-2.*f);return mix(mix(hash(i),hash(i+vec2(1,0)),f.x),mix(hash(i+vec2(0,1)),hash(i+vec2(1,1)),f.x),f.y);}
float cell(float i,float row){vec4 t=texture2D(ridges,vec2((clamp(i,0.,2047.)+.5)/2048.,(row+.5)/8.));return (t.r*65280.+t.g*255.)/65535.*1024.;}
float ridge(float x,float row){x=abs(x);x=x>1440.?2880.-x:x;float u=x/1440.*2047.,i=floor(u);return mix(cell(i,row),cell(i+1.,row),u-i);}
vec3 rgb(float r,float g,float b){return vec3(r,g,b)/255.;}
vec3 pick(float i,vec3 a,vec3 b,vec3 c,vec3 d,vec3 e,vec3 f,vec3 g){return i<.5?a:i<1.5?b:i<2.5?c:i<3.5?d:i<4.5?e:i<5.5?f:g;}
vec3 sky(float y){float s=clamp(y/.16,0.,4.);
  vec3 dusk=mix(rgb(17.,22.,36.),rgb(52.,59.,84.),min(s,1.));dusk=mix(dusk,rgb(153.,104.,119.),clamp(s-1.,0.,1.));dusk=mix(dusk,rgb(255.,173.,114.),clamp(s-2.,0.,1.));dusk=mix(dusk,rgb(239.,148.,92.),clamp(s-3.,0.,1.));
  vec3 dark=mix(rgb(4.,6.,14.),rgb(34.,52.,88.),smoothstep(0.,.72,y));return mix(dusk,dark,night);}
void main(){
  vec2 p=vec2((gl_FragCoord.x-rect.x)/rect.z,1.-(gl_FragCoord.y-rect.y)/rect.w)*vec2(1440.,810.);
  float px=810./rect.w;
  vec2 far=p+look*3.;
  // When the top of the picture is cropped away, the whole sky still fits in view.
  float up=far.y/810.;vec3 c=sky(up<.49?(up-top)/(.49-top)*.49:up);
  vec2 sun=vec2(950.4,396.9)+vec2(0.,-150.)*night;float r=distance(far,sun),t=clamp((r-32.)/538.,0.,1.);
  float breathe=1.+.05*sin(time*.45)*air;
  float a=t<.38?mix(.93,.302,t/.38):mix(.302,0.,(t-.38)/.62);
  vec3 g=t<.38?mix(rgb(255.,213.,156.),rgb(255.,154.,98.),t/.38):mix(rgb(255.,154.,98.),rgb(252.,167.,120.),(t-.38)/.62);
  c=mix(c,mix(g,rgb(120.,152.,206.),night),clamp(a*breathe*mix(1.,.42,night),0.,1.));
  c=mix(c,mix(rgb(255.,243.,207.),rgb(226.,234.,247.),night),1.-smoothstep(-px,px,r-mix(54.,38.,night)));
  vec3 st=texture2D(stars,clamp(far/vec2(1440.,810.),0.,1.)).rgb;
  float tw=1.+air*.7*(noise(far*.11+time*.55)*2.-1.);
  c=mix(c,vec3(1.),clamp((st.r+st.g*night*smoothstep(38.,90.,r))*tw,0.,1.));
  for(int k=0;k<7;k++){
    float i=float(k),d=(i+1.)/7.;
    vec2 q=p+vec2(look.x*(4.+d*d*34.),look.y*(3.+d*d*14.)+near*d*d*96.);
    float below=q.y-ridge(q.x,i);
    vec3 day=pick(i,rgb(177.,110.,101.),rgb(133.,87.,100.),rgb(85.,66.,89.),rgb(51.,49.,71.),rgb(28.,33.,49.),rgb(16.,21.,31.),rgb(9.,13.,20.));
    vec3 dim=pick(i,rgb(38.,56.,92.),rgb(30.,45.,77.),rgb(23.,35.,62.),rgb(17.,26.,48.),rgb(12.,18.,34.),rgb(8.,12.,23.),rgb(5.,8.,15.));
    vec3 m=mix(day,dim,night);
    // Mist settles in the valleys and drifts, slower the further away it is.
    float drift=time*(3.+d*9.);
    float mist=noise(vec2((q.x+drift)*.006+i*7.,q.y*.018))*.65+noise(vec2((q.x-drift*.6)*.016,q.y*.04+i*3.))*.35;
    mist*=smoothstep(4.,70.,below)*(1.-smoothstep(70.,190.,below))*(1.-d*.8);
    m=mix(m,mix(rgb(255.,176.,126.),rgb(112.,142.,196.),night),mist*air*.55);
    c=mix(c,m,smoothstep(-px,px,below));
  }
  c+=(hash(gl_FragCoord.xy+floor(time*12.)*air*17.)-.5)*.047;
  gl_FragColor=vec4(c,1.);
}`;

let land;
/* Returns draw({x,y,w,h,time,near,night,air,lookX,lookY}) in CSS pixels, or null without WebGL. */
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
  const u = Object.fromEntries(['rect', 'look', 'time', 'near', 'night', 'air', 'top'].map(k => [k, at(k)]));
  gl.enable(gl.SCISSOR_TEST);
  return o => {
    const dpr = Math.min(devicePixelRatio || 1, limit), W = Math.round(canvas.clientWidth * dpr), H = Math.round(canvas.clientHeight * dpr);
    if (canvas.width !== W || canvas.height !== H) { canvas.width = W; canvas.height = H; }
    gl.viewport(0, 0, W, H);
    gl.scissor(0, 0, W, H); gl.clear(gl.COLOR_BUFFER_BIT);
    const x = o.x * dpr, w = o.w * dpr, h = o.h * dpr, y = H - o.y * dpr - h;
    const l = Math.max(0, Math.round(x)), b = Math.max(0, Math.round(y));
    const wide = Math.min(W, Math.round(x + w)) - l, tall = Math.min(H, Math.round(y + h)) - b;
    if (wide <= 0 || tall <= 0) return;
    gl.scissor(l, b, wide, tall);
    gl.uniform4f(u.rect, x, y, w, h);
    gl.uniform2f(u.look, o.lookX || 0, o.lookY || 0);
    gl.uniform1f(u.top, Math.min(.4, Math.max(0, -o.y / o.h)));
    gl.uniform1f(u.time, o.time % 3600); gl.uniform1f(u.near, o.near || 0);
    gl.uniform1f(u.night, o.night || 0); gl.uniform1f(u.air, o.air ?? 1);
    gl.drawArrays(gl.TRIANGLES, 0, 3);
  };
}
