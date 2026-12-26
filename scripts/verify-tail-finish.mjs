import fs from 'node:fs';
import crypto from 'node:crypto';
import assert from 'node:assert/strict';
import {execFileSync} from 'node:child_process';
const dir='.tools/missing-sixty-four', dest=`${dir}/replanned`;
const sha=p=>crypto.createHash('sha256').update(fs.readFileSync(p)).digest('hex');
const read=p=>fs.readFileSync(p,'utf8').trim().split(/\r?\n/);
const source='.tools/final-four-proof/seed13.jsonl';
const original=read(source), lines=read(`${dest}/tail.jsonl`);
const result=JSON.parse(fs.readFileSync(`${dest}/result.json`,'utf8'));
assert.deepEqual(lines.slice(0,result.cutTurn+1),original.slice(0,result.cutTurn+1));
function slide(board,direction) {
  const out=Array(16).fill(0);let score=0;
  for(let lane=0;lane<4;lane++) {
    const ids=Array.from({length:4},(_,i)=>direction==='left'?lane*4+i:direction==='right'?lane*4+3-i:direction==='up'?i*4+lane:(3-i)*4+lane);
    const packed=ids.map(i=>board[i]).filter(Boolean),merged=[];
    for(let i=0;i<packed.length;i++) {
      if(packed[i]===packed[i+1]&&packed[i]<31){merged.push(packed[i]+1);score+=2**(packed[i]+1);i++;}
      else merged.push(packed[i]);
    }
    ids.forEach((cell,i)=>out[cell]=merged[i]??0);
  }
  return {out,score};
}
let last,score=0,undos=0,moves=0;
for(const line of lines) {
  const record=JSON.parse(line);if(record.type!=='turn')continue;
  const t=record.turn;if(last)assert.deepEqual(t.before,last);
  const s=slide(t.before,t.choice.direction);assert.notDeepEqual(s.out,t.before);
  assert.equal(s.out[t.choice.cell],0);assert([1,2].includes(t.choice.exponent));
  s.out[t.choice.cell]=t.choice.exponent;assert.deepEqual(s.out,t.after);
  last=t.after;score+=s.score;undos+=t.rerolls;moves++;
}
const end=JSON.parse(lines.at(-1));
assert.deepEqual([moves,undos,score],[end.moves,end.undos,end.score]);assert.equal(end.status,'Complete');
const snake=[12,13,14,15,11,10,9,8,4,5,6,7,3,2,1,0],goal=Array(16);
snake.forEach((i,n)=>goal[i]=17-n);assert.deepEqual(last,goal);
// Independently enumerate the ENTIRE fixed-prefix, five-cell domain.
const work=[0,1,2,3,7], fixed=snake.slice(0,11), base=7, states=base**5;
const mass=b=>work.reduce((sum,i)=>sum+(b[i]?2**b[i]:0),0);
const key=b=>work.reduce((k,i,n)=>k+b[i]*base**n,0);
const reverse=Array.from({length:states},()=>[]);let edges=0;
for(let k=0;k<states;k++) {
  const board=goal.slice();let v=k;
  for(const cell of work){board[cell]=v%base;v=Math.floor(v/base);}
  if(mass(board)>124)continue;
  for(const direction of ['down','left','right']) {
    const {out}=slide(board,direction);
    if(out.every((e,i)=>e===board[i])||fixed.some(i=>out[i]!==goal[i])||work.some(i=>out[i]>6))continue;
    for(const cell of work) {
      if(out[cell])continue;
      for(const e of [1,2]) {
        const after=out.slice();after[cell]=e;if(mass(after)>124)continue;
        reverse[key(after)].push(k);edges++;
      }
    }
  }
}
const winning=new Set([key(goal)]),queue=[key(goal)];
for(let at=0;at<queue.length;at++)for(const from of reverse[queue[at]])if(!winning.has(from)){winning.add(from);queue.push(from);}
const trap=JSON.parse(original[106304]).turn;
assert.deepEqual(trap.before.slice(0,4),[2,3,1,1]);
assert.deepEqual(trap.after.slice(0,4),[2,2,3,2]);
assert(winning.has(key(trap.before)));assert(!winning.has(key(trap.after)));
const checkpoint=JSON.parse(original[result.cutTurn]).turn.after;
assert(winning.has(key(checkpoint)));
const replay=execFileSync('target/release/apex-bench.exe',[`--replay=${dest}/tail.jsonl`],{encoding:'utf8'}).trim();
assert(replay.startsWith(`REPLAY PASS max=131072 moves=${moves} undos=${undos} score=${score};`));
fs.writeFileSync(`${dest}/rng-replay.txt`,replay+'\n');
const report={...result,sourceSha256:sha(source),traceSha256:sha(`${dest}/tail.jsonl`),independentPhysicsAndScore:true,unchangedPrefixTurns:result.cutTurn,
  exactFixedPrefixGraph:{states,edges,winningStates:winning.size,historicalBadTurn:106304,beforeWinning:true,afterWinning:false},
  rngUndoReplay:replay,
  scriptSha256:sha('scripts/verify-tail-finish.mjs')};
fs.writeFileSync('docs/tail-finish-results.json',JSON.stringify(report,null,2)+'\n');
console.log(JSON.stringify({tailMoves:report.tailMoves,tailUndos:report.tailUndos,score:report.score,exactFixedPrefixGraph:report.exactFixedPrefixGraph,independentPhysicsAndScore:true}));
