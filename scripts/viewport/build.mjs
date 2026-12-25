import { build } from 'esbuild';
import { readFileSync,writeFileSync } from 'node:fs';
const rev=JSON.parse(readFileSync('node_modules/three/package.json','utf-8')).version;
const license=readFileSync('node_modules/three/LICENSE','utf-8').trim();
const target=process.argv[2]||'../../studio-ui/three.min.js';
const result=await build({
 entryPoints:['index.mjs'],bundle:true,platform:'browser',minify:true,format:'iife',globalName:'sceneKit',
 target:'es2022',write:false,charset:'utf8',legalComments:'inline',
 banner:{js:'/*! Three.js '+rev+' · build with scripts/viewport/build.mjs\n'+license+'\n*/'}
});
writeFileSync(target,result.outputFiles[0].contents);
console.log(rev+' · '+result.outputFiles[0].contents.length+' bytes');
