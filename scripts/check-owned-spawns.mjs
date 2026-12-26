// Reproducible host check. No phone, ADB, UI, or game account is used.
import fs from 'node:fs';
import crypto from 'node:crypto';
import path from 'node:path';
import {execFileSync, execFile} from 'node:child_process';
import {promisify} from 'node:util';
import assert from 'node:assert/strict';
const run = promisify(execFile);
const out = '.tools/owned-spawn-check';
fs.mkdirSync(out, {recursive:true});
const sha = file => crypto.createHash('sha256').update(fs.readFileSync(file)).digest('hex');
execFileSync('cargo', ['build','--release','-p','snake2048-core','--bin','apex-bench'], {stdio:'inherit'});
const exe = `${out}/new.exe`;
fs.copyFileSync('target/release/apex-bench.exe', exe);
const source = [];
function freeze(dir) {
  for (const entry of fs.readdirSync(dir,{withFileTypes:true})) {
    const file=path.posix.join(dir,entry.name);
    if(entry.isDirectory()) freeze(file);
    else if(file.endsWith('.rs') || file.endsWith('Cargo.toml')) {
      const dest=`${out}/source/${file}`;
      fs.mkdirSync(path.dirname(dest),{recursive:true});fs.copyFileSync(file,dest);
      source.push({file,sha256:sha(dest)});
    }
  }
}
freeze('crates/core');
for(const file of ['Cargo.toml','Cargo.lock']) {
  fs.copyFileSync(file,`${out}/source/${file}`);source.push({file,sha256:sha(file)});
}
// Independent tile physics and score, in addition to production RNG replay.
function slide(board,direction) {
  const result=Array(16).fill(0);let score=0;
  for(let lane=0;lane<4;lane++) {
    const ids=Array.from({length:4},(_,i)=>direction==='left'?lane*4+i:direction==='right'?lane*4+3-i:direction==='up'?i*4+lane:(3-i)*4+lane);
    const packed=ids.map(i=>board[i]).filter(Boolean),merged=[];
    for(let i=0;i<packed.length;i++) {
      if(packed[i]===packed[i+1]&&packed[i]<31){merged.push(packed[i]+1);score+=2**(packed[i]+1);i++;}
      else merged.push(packed[i]);
    }
    ids.forEach((cell,i)=>{result[cell]=merged[i]??0;});
  }
  return {result,score};
}
function verify(file) {
  const rows=fs.readFileSync(file,'utf8').trim().split(/\r?\n/).map(JSON.parse);
  const end=rows.at(-1);assert.equal(end.status,'SampleLimit');assert.equal(end.moves,1000);
  let last,score=0,undos=0,moves=0;
  for(const {turn:t} of rows.filter(x=>x.type==='turn')) {
    if(last)assert.deepEqual(t.before,last);
    const s=slide(t.before,t.choice.direction);assert.notDeepEqual(s.result,t.before);
    assert.equal(s.result[t.choice.cell],0);assert([1,2].includes(t.choice.exponent));
    s.result[t.choice.cell]=t.choice.exponent;assert.deepEqual(s.result,t.after);
    score+=s.score;undos+=t.rerolls;moves++;last=t.after;
  }
  assert.deepEqual([moves,undos,score],[end.moves,end.undos,end.score]);
  assert.equal(Math.max(...last.map(e=>e?2**e:0)),end.max);
  return {...end,traceSha256:sha(file)};
}
const games=await Promise.all([11,12,13].map(async seed=>{
  const file=`${out}/new-${seed}.jsonl`;
  const {stdout,stderr}=await run(exe,[String(seed),'128','6','--until-game-over','--max-moves=1000',`--trace=${file}`],{maxBuffer:4*1024*1024});
  fs.writeFileSync(`${out}/new-${seed}.txt`,stdout+stderr);
  const result=verify(file);
  const replay=execFileSync(exe,[`--replay=${file}`],{encoding:'utf8'});
  assert(replay.startsWith('REPLAY PASS'));fs.writeFileSync(`${out}/new-${seed}-replay.txt`,replay);
  console.log(`seed ${seed}: Undo ${result.undos}, score ${result.score}, RNG replay passed`);
  return {seed,...result};
}));
const previous=JSON.parse(fs.readFileSync('docs/flexible-spawn-results.json','utf8'));
const comparison=games.map(game=>{
  const old=previous.games.find(x=>x.variant==='new'&&x.seed===game.seed);
  assert(old);
  const trace=`.tools/flexible-spawn-release-pilot/new-${game.seed}.jsonl`;
  assert.equal(sha(trace),old.traceSha256);
  const before=verify(trace);
  const replay=execFileSync(exe,[`--replay=${trace}`],{encoding:'utf8'});
  assert(replay.startsWith('REPLAY PASS'));
  fs.writeFileSync(`${out}/before-${game.seed}-replay.txt`,replay);
  return {seed:game.seed,beforeUndos:before.undos,afterUndos:game.undos,beforeScore:before.score,afterScore:game.score,beforeTraceSha256:sha(trace)};
});
const beforeUndos=comparison.reduce((n,g)=>n+g.beforeUndos,0);
const afterUndos=comparison.reduce((n,g)=>n+g.afterUndos,0);
const report={scope:'Three 1000-accepted-turn prefixes; not full games or a 131072 stability claim.',source,binarySha256:sha(exe),scriptSha256:sha('scripts/check-owned-spawns.mjs'),games,comparison,beforeUndos,afterUndos,undoReductionPercent:100*(1-afterUndos/beforeUndos),independentPhysics:true,rngUndoReplays:6};
fs.writeFileSync('docs/owned-spawn-results.json',JSON.stringify(report,null,2)+'\n');
console.log('Saved docs/owned-spawn-results.json');
