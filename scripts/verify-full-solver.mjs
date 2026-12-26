import fs from 'node:fs';
import path from 'node:path';
import assert from 'node:assert/strict';
import {execFileSync} from 'node:child_process';
const [root='.tools/solver-perf/full-final',replay='.tools/solver-perf/replay.exe']=process.argv.slice(2);
const report=JSON.parse(fs.readFileSync(path.join(root,'results.json')));
assert.equal(report.results.length,3);
const order=[12,13,14,15,11,10,9,8,4,5,6,7,3,2,1,0];
for(const r of report.results){
  assert.equal(r.status,'Complete',`seed ${r.seed}: ${r.status}`);
  assert.equal(r.ideal_snake,true);
  const prefix=path.join(root,`seed-${r.seed}`),game=JSON.parse(fs.readFileSync(`${prefix}-game.json`));
  assert.deepEqual(game.board,r.board);
  assert.deepEqual([game.moves,game.undos,game.score],[r.moves,r.undos,r.score]);
  assert.ok(game.board[12]>=16);
  for(let n=0;n<16;n++)assert.equal(game.board[order[n]],game.board[12]-n);
  const stdout=execFileSync(path.resolve(replay),[`--replay=${prefix}-turns.jsonl`],{windowsHide:true,encoding:'utf8',maxBuffer:1024*1024});
  assert.match(stdout,/REPLAY PASS/);
  fs.writeFileSync(`${prefix}-replay.txt`,stdout);
  console.log(stdout.trim());
}
console.log('PASS: all three complete games have ideal snakes and replay every real spawn and Undo.');
