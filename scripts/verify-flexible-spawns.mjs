import fs from 'node:fs';
import crypto from 'node:crypto';
import cp from 'node:child_process';
import assert from 'node:assert/strict';
const root='.tools/flexible-spawn-release-pilot';
const sha=p=>crypto.createHash('sha256').update(fs.readFileSync(p)).digest('hex');
const manifest=JSON.parse(fs.readFileSync(`${root}/manifest.json`,'utf8'));
for(const f of manifest.files) assert.equal(sha(f.path),f.sha256,f.path);
function slide(b,d){
  const out=Array(16).fill(0); let score=0;
  for(let lane=0;lane<4;lane++){
    const ids=Array.from({length:4},(_,i)=>d==='left'?lane*4+i:d==='right'?lane*4+3-i:d==='up'?i*4+lane:(3-i)*4+lane);
    const p=ids.map(i=>b[i]).filter(Boolean),q=[];
    for(let i=0;i<p.length;i++){
      if(p[i]===p[i+1]&&p[i]<31){q.push(p[i]+1);score+=2**(p[i]+1);i++;}
      else q.push(p[i]);
    }
    ids.forEach((cell,i)=>{out[cell]=q[i]??0;});
  }
  return {out,score};
}
const games=[];
for(const variant of ['before','new']) for(const seed of [11,12,13]){
  const path=`${root}/${variant}-${seed}.jsonl`;
  const rows=fs.readFileSync(path,'utf8').trim().split(/\r?\n/).map(JSON.parse);
  const [header,end]=[rows[0],rows.at(-1)];
  assert.equal(header.seed,seed); assert.equal(header.width,128); assert.equal(header.depth,6);
  assert.equal(end.type,'end'); assert.equal(end.status,'SampleLimit'); assert.equal(end.moves,1000);
  let last,score=0,undos=0,moves=0;
  for(const {turn:t} of rows.filter(r=>r.type==='turn')){
    if(last)assert.deepEqual(t.before,last);
    const s=slide(t.before,t.choice.direction);
    assert.notDeepEqual(s.out,t.before); assert.equal(s.out[t.choice.cell],0);
    assert([1,2].includes(t.choice.exponent));
    s.out[t.choice.cell]=t.choice.exponent;
    assert.deepEqual(s.out,t.after);score+=s.score;undos+=t.rerolls;moves++;last=t.after;
  }
  assert.deepEqual([moves,undos,score],[end.moves,end.undos,end.score]);
  assert.equal(Math.max(...last.map(e=>e?2**e:0)),end.max);
  const replayPath=`${root}/${variant}-${seed}-replay.txt`;
  if(variant==='new') fs.writeFileSync(replayPath,cp.execFileSync(`${root}/new.exe`,[`--replay=${path}`],{encoding:'utf8'}));
  else assert.equal(sha(path),manifest.baselineTraceHashes[seed]);
  const replay=fs.readFileSync(replayPath,'utf8').trim();
  assert(replay.startsWith(`REPLAY PASS max=${end.max} moves=${moves} undos=${undos} score=${score};`));
  games.push({variant,seed,max:end.max,moves,undos,score,traceSha256:sha(path),replay});
}
const phone=['roomy2','roomy4','final-four'].map(name=>JSON.parse(fs.readFileSync(`${root}/device-${name}.json`,'utf8')));
for(const p of phone){assert(p.result.startsWith('PASS:'));}
for(const p of phone.slice(0,2)){
  assert.equal(p.moves,1);assert.equal(p.undos,0);assert(p.selectedAlternative);
  assert(p.offeredTwos>=6&&p.offeredFours>=6);
}
assert.equal(phone[2].moves,3);assert.equal(phone[2].undos,2);assert.equal(phone[2].tiles[0],4);
const tests=fs.readFileSync('.tools/flexible-spawn-release-tests.txt','utf8');
assert(!tests.includes('FAILED')&&tests.includes('Doc-tests snake2048_core'));
const testsPassed=[...tests.matchAll(/test result: ok\. (\d+) passed;/g)].reduce((n,m)=>n+Number(m[1]),0);
assert.equal(testsPassed,214);
const totalUndo=variant=>games.filter(g=>g.variant===variant).reduce((n,g)=>n+g.undos,0);
const result={manifest,scope:'Three paired 1000-accepted-turn prefixes, not full games or a 131072 stability test.',
  games,beforeUndos:totalUndo('before'),afterUndos:totalUndo('new'),
  undoReductionPercent:100*(1-totalUndo('new')/totalUndo('before')),phone,
  verification:{testsPassed,rngUndoReplays:6,baselineReplaysReusedWithIdenticalTraceHashes:true,independentPhysicsAndScore:true}};
fs.writeFileSync('docs/flexible-spawn-results.json',JSON.stringify(result,null,2)+'\n');
console.log(JSON.stringify({beforeUndos:result.beforeUndos,afterUndos:result.afterUndos,undoReductionPercent:result.undoReductionPercent,verification:result.verification}));
