import fs from 'node:fs';
import path from 'node:path';
import assert from 'node:assert/strict';
import {execFileSync} from 'node:child_process';
const [before='.tools/solver-perf/full-final',after='.tools/solver-perf/full-c9',replay='.tools/solver-perf/replay.exe']=process.argv.slice(2);
const results=[];
for(const seed of [11,12,13]){
  const a=path.join(before,`seed-${seed}`),b=path.join(after,`seed-${seed}`);
  const old=JSON.parse(fs.readFileSync(`${a}-result.json`)),current=JSON.parse(fs.readFileSync(`${b}-result.json`));
  assert.equal(fs.readFileSync(`${a}-game.json`,'utf8'),fs.readFileSync(`${b}-game.json`,'utf8'),`seed ${seed}: exact Game/RNG/history bytes changed`);
  assert.equal(fs.readFileSync(`${a}-turns.jsonl`,'utf8'),fs.readFileSync(`${b}-turns.jsonl`,'utf8'),`seed ${seed}: physical trajectory changed`);
  assert.deepEqual([old.status,old.ideal_snake],[current.status,current.ideal_snake]);
  const stdout=execFileSync(path.resolve(replay),[`--replay=${b}-turns.jsonl`],{windowsHide:true,encoding:'utf8',maxBuffer:1024*1024});
  assert.match(stdout,/REPLAY PASS/);fs.writeFileSync(`${b}-replay.txt`,stdout);
  results.push({seed,status:current.status,max:current.max,ideal:current.ideal_snake,moves:current.moves,identical_game_rng_history:true,identical_every_turn_and_retry:true,replay_passed:true,before_seconds:old.seconds,after_seconds:current.seconds,before_cpu_seconds:old.cpu_seconds,after_cpu_seconds:current.cpu_seconds});
  console.log(`seed=${seed}: identical full Game and physical trajectory; ${current.status}, max=${current.max}, ideal=${current.ideal_snake}`);
}
fs.writeFileSync(path.join(after,'equivalence.json'),JSON.stringify({verification:'full trajectory equivalence, not a claim of universal ideal wins',results},null,2)+'\n');
