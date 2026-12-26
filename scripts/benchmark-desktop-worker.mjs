import fs from 'node:fs';
import assert from 'node:assert/strict';
import {execFile} from 'node:child_process';
import {promisify} from 'node:util';
const exec=promisify(execFile),root='.tools/desktop-perf',out=`${root}/results`;
fs.mkdirSync(out,{recursive:true});
const reports=[];
async function run(version,seed,moves,mode,board,name=`${version}-${mode}-${seed}`){
  const prefix=`${out}/${name}`;
  const {stdout,stderr}=await exec(`${root}/${version==='legacy'?'legacy':'new'}.exe`,[String(seed),String(moves),prefix,mode,...(board?[board.join(',')]:[])],{maxBuffer:4*1024*1024});
  fs.writeFileSync(`${prefix}.txt`,stdout+stderr);
  const r=JSON.parse(fs.readFileSync(`${prefix}-result.json`,'utf8'));
  reports.push({...r,name});console.log(`${name}: ${r.seconds.toFixed(3)}s, calls=${r.calls}, moves=${r.moves}, undo=${r.undos}`);
  return {r,prefix,game:fs.readFileSync(`${prefix}-game.json`,'utf8')};
}
const comparisons=[];
for(const seed of [11,12,13]) {
  const order=seed===12?['new','legacy']:['legacy','new'];const pair={};
  for(const version of order)pair[version]=await run(version,seed,256,'step');
  const direct=await run('new',seed,pair.new.r.moves,'direct');
  assert.equal(pair.new.game,direct.game,'Batched new worker must exactly match one-pass controller, including RNG and Undo history');
  comparisons.push({seed,mode:'step',oldSeconds:pair.legacy.r.seconds,newSeconds:pair.new.r.seconds,sameLegacyGame:pair.legacy.game===pair.new.game,exactDirectReplay:true});
}
for(const seed of [11,12,13]) {
  const old=await run('legacy',seed,256,'turbo');const next=await run('new',seed,256,'turbo');
  const direct=await run('new',seed,next.r.moves,'direct',undefined,`direct-turbo-${seed}`);
  assert.equal(next.game,direct.game,'Turbo batches must match the uninterrupted controller');
  comparisons.push({seed,mode:'turbo',oldSeconds:old.r.seconds,newSeconds:next.r.seconds,oldMoves:old.r.moves,newMoves:next.r.moves,sameLegacyGame:old.game===next.game,exactDirectReplay:true});
}
const tail=[0,0,0,2,512,256,128,0,1024,2048,4096,8192,131072,65536,32768,16384];
for(const seed of [7,731,1945]) {
  for(const version of ['legacy','new']) {
    const result=await run(version,seed,1000,'turbo',tail,`${version}-finish-${seed}`);
    assert.equal(result.r.status,'Complete');
    const board=JSON.parse(result.game).board;
    const snake=[12,13,14,15,11,10,9,8,4,5,6,7,3,2,1,0];
    assert(snake.every((cell,i)=>board[cell]===17-i),'full ideal snake must remain complete');
  }
}
const pilot=JSON.parse(fs.readFileSync(`${root}/pilot-1000-result.json`,'utf8'));
const heavy=await run('new',11,1000,'step',undefined,'new-heavy-1000');
const reference=await run('new',11,1000,'direct',undefined,'direct-heavy-1000');
assert.equal(heavy.game,reference.game,'Heavy prefix must also match the uninterrupted controller');
reports.push({...pilot,name:'legacy-heavy-1000'});
comparisons.push({seed:11,mode:'step-heavy-1000',oldSeconds:pilot.seconds,newSeconds:heavy.r.seconds,oldLongestSeconds:pilot.longest_seconds,newLongestSeconds:heavy.r.longest_seconds,sameLegacyGame:fs.readFileSync(`${root}/pilot-1000-game.json`,'utf8')===heavy.game,exactDirectReplay:true});
fs.writeFileSync('docs/desktop-worker-performance.json',JSON.stringify({scope:'Three 256-turn prefixes in step and Turbo modes, one 1000-turn heavier prefix, exact one-pass controller comparisons, three ideal finish fixtures. Not new full games or a prediction of full-game runtime.',reports,comparisons},null,2)+'\n');
console.log('Worker comparisons and complete ideal finishes PASS');
