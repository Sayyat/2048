import fs from 'node:fs';
import crypto from 'node:crypto';
import assert from 'node:assert/strict';
import {execFileSync} from 'node:child_process';
const root=process.env.SPAWN_AUDIT_ROOT??'.tools/spawn-wait-audit/final',exe=`${root}/audit.exe`;
const sha=p=>crypto.createHash('sha256').update(fs.readFileSync(p)).digest('hex');
const json=p=>JSON.parse(fs.readFileSync(p,'utf8'));
const jsonl=p=>fs.readFileSync(p,'utf8').trim().split(/\r?\n/).filter(Boolean).map(JSON.parse);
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
const exponents=values=>values.map(v=>v?Math.log2(v):0);
function checkCase(row) {
  const c=row.case??row,before=exponents(c.before),slid=slide(before,c.direction).out;
  const empties=slid.flatMap((e,i)=>e===0?[i]:[]);
  assert.equal(c.empty_after_spawn,empties.length-1);assert(c.empty_after_spawn>=3);
  assert.equal(c.outcomes.length,empties.length*2);
  for(const cell of empties)for(const tile of [2,4])assert.equal(c.outcomes.filter(o=>o.cell===cell&&o.tile===tile).length,1);
  const accepted=c.outcomes.filter(o=>o.accepted).length;assert(accepted>=1);
  assert(c.listed<=accepted,`listed option rejected in ${JSON.stringify(c.before)}`);
  assert.equal(c.outcomes.filter(o=>!o.accepted&&o.same_goal_witness).length,0,'a certified same-goal outcome was rejected');
  if(c.kind==='ordinary')assert.equal(c.outcomes.filter(o=>!o.accepted&&o.local_witness).length,0,'ordinary productive outcome rejected');
  return {accepted,outcomes:c.outcomes.length,single:accepted===1};
}
const runs=json(`${root}/runs.json`),reports=[];
for(const job of runs) {
  const prefix=`${root}/${job.name}`,report=json(`${prefix}-result.json`),start=json(`${prefix}-start.json`),end=json(`${prefix}-end.json`);
  let board=start.board,score=start.score,moves=start.moves,undos=start.undos;
  for(const turn of jsonl(`${prefix}-trace.jsonl`)) {
    assert.deepEqual(turn.before,board);const s=slide(board,turn.choice.direction);
    assert.notDeepEqual(s.out,board);assert.equal(s.out[turn.choice.cell],0);assert([1,2].includes(turn.choice.exponent));
    s.out[turn.choice.cell]=turn.choice.exponent;assert.deepEqual(s.out,turn.after);
    score+=s.score;moves++;undos+=turn.rerolls;board=turn.after;
  }
  assert.deepEqual([board,score,moves,undos],[end.board,end.score,end.moves,end.undos]);
  assert.equal(report.moves,moves-start.moves);assert.equal(report.undos,undos-start.undos);
  const cases=jsonl(`${prefix}-cases.jsonl`),checked=cases.map(checkCase);
  assert.equal(cases.length,report.cases);assert.equal(checked.filter(c=>c.single).length,report.single_accepted_cases);
  assert.equal(checked.reduce((s,c)=>s+c.outcomes,0),report.outcomes_probed);
  const replay=execFileSync(exe,[`--replay=${prefix}`],{encoding:'utf8'}).trim();assert(replay.startsWith('REPLAY PASS'));
  fs.writeFileSync(`${prefix}-replay.txt`,replay+'\n');
  reports.push({...job,...report,replay,traceSha256:sha(`${prefix}-trace.jsonl`),casesSha256:sha(`${prefix}-cases.jsonl`)});
}
// Exact reverse graph, implemented independently of the Rust solver.
const snake=[12,13,14,15,11,10,9,8,4,5,6,7,3,2,1,0],goal=Array(16);snake.forEach((i,n)=>goal[i]=17-n);
for(const report of reports.filter(r=>r.cohort==='fixture-finish')) {
  assert.equal(report.status,'Complete');
  assert.deepEqual(report.end,goal.map(e=>2**e),'the full ideal snake, including the missing 64, must finish');
}
const work=[0,1,2,3,7],fixed=snake.slice(0,11),states=7**5;
const mass=b=>work.reduce((s,i)=>s+(b[i]?2**b[i]:0),0),key=b=>work.reduce((k,i,n)=>k+b[i]*7**n,0);
const reverse=Array.from({length:states},()=>[]);
for(let code=0;code<states;code++) {
  const b=goal.slice();let n=code;for(const cell of work){b[cell]=n%7;n=Math.floor(n/7);}if(mass(b)>124)continue;
  for(const direction of ['down','left','right']) {
    const {out}=slide(b,direction);if(out.every((e,i)=>e===b[i])||fixed.some(i=>out[i]!==goal[i])||work.some(i=>out[i]>6))continue;
    for(const cell of work)if(!out[cell])for(const e of [1,2]){const after=out.slice();after[cell]=e;if(mass(after)<=124)reverse[key(after)].push(code);}
  }
}
const winning=new Set([key(goal)]),queue=[key(goal)];
for(let at=0;at<queue.length;at++)for(const from of reverse[queue[at]])if(!winning.has(from)){winning.add(from);queue.push(from);}
assert.equal(winning.size,2253);
const domain=json(`${root}/tail-domain.json`);let domainOutcomes=0;
for(const c of domain) {
  checkCase(c);assert.equal(c.kind,'exact_finish');const slid=slide(exponents(c.before),c.direction).out;
  for(const o of c.outcomes){const after=slid.slice();after[o.cell]=Math.log2(o.tile);assert.equal(o.accepted,winning.has(key(after)));domainOutcomes++;}
}
assert(domain.length>0);
// Probes did not warm or change the three original natural trajectories.
const reference=json('docs/owned-spawn-results.json');
for(const seed of [11,12,13]) {
  const before=json(`.tools/spawn-wait-audit/before/seed-${seed}-result.json`),old=reference.games.find(g=>g.seed===seed);
  assert.deepEqual([before.moves,before.undos,before.score],[old.moves,old.undos,old.score]);
}
const summary={scope:'Six 1000-accepted-turn new-game prefixes; nine seeded fixture continuations; exact fixed-prefix final-five graph. Not new full games or a universal guarantee.',
  thresholdEmptyCells:3,runs:reports,roomyDecisions:reports.reduce((s,r)=>s+r.roomy_seen,0),forkCases:reports.reduce((s,r)=>s+r.cases,0),
  forkOutcomes:reports.reduce((s,r)=>s+r.outcomes_probed,0),singleAcceptedCases:reports.reduce((s,r)=>s+r.single_accepted_cases,0),
  missedSameGoal:reports.reduce((s,r)=>s+r.missed_same_goal,0),tailDomain:{states,winningStates:winning.size,cases:domain.length,outcomes:domainOutcomes,independentOracleAgrees:true},
  independentPhysicsAndScore:true,rngUndoReplays:reports.length,memoIsolationReferenceTrajectories:3,auditBinarySha256:sha(exe),verifierSha256:sha('scripts/verify-spawn-wait-audit.mjs')};
assert.equal(summary.singleAcceptedCases,0,'a roomy observed position still accepts only one spawn');
assert.equal(fs.readFileSync(`${root}/probe-parity.txt`,'utf8').trim(),'PROBE PARITY PASS outcomes=38');
summary.fullAndFastAcceptanceParityOutcomes=38;
summary.sourceSha256=Object.fromEntries(['Cargo.toml','Cargo.lock',...fs.readdirSync('crates',{recursive:true}).filter(p=>/\.(rs|toml)$/.test(p)).map(p=>`crates/${p.replaceAll('\\','/')}`),'scripts/run-spawn-wait-audit.mjs'].sort().map(p=>[p,sha(p)]));
const validationRoot='.tools/spawn-wait-audit';
for(const [file,pattern] of [
  ['final-core-tests.txt',/test result: ok\. 208 passed; 0 failed/],
  ['final-app-tests.txt',/test result: ok\. 15 passed; 0 failed/],
  ['final-bin-tests.txt',/test result: ok\. 8 passed; 0 failed/],
  ['final-clippy.txt',/Finished `dev`/],
  ['final-desktop-build.txt',/Finished `release`/],
  ['final-jni.txt',/JNI smoke: 8 checks passed/],
]) assert.match(fs.readFileSync(`${validationRoot}/${file}`,'utf8'),pattern,file);
summary.validation={coreTests:208,desktopTests:15,binTests:8,jniChecks:8,clippyAllFeatures:true,releaseDesktopBuilt:true,desktopBinarySha256:sha('target/release/snake2048-desktop.exe')};
fs.writeFileSync('docs/spawn-wait-audit-results.json',JSON.stringify(summary,null,2)+'\n');
console.log(JSON.stringify({runs:reports.length,roomyDecisions:summary.roomyDecisions,forkCases:summary.forkCases,forkOutcomes:summary.forkOutcomes,singleAcceptedCases:summary.singleAcceptedCases,missedSameGoal:summary.missedSameGoal,tailDomain:summary.tailDomain}));
