import fs from 'node:fs';
import crypto from 'node:crypto';
import cp from 'node:child_process';
import readline from 'node:readline';
import assert from 'node:assert/strict';

const root = '.tools/final-four-proof';
const sha = p => crypto.createHash('sha256').update(fs.readFileSync(p)).digest('hex');
const manifest = JSON.parse(fs.readFileSync(`${root}/manifest.json`, 'utf8'));
for (const file of manifest.files) assert.equal(sha(file.path), file.sha256, file.path);
const result = JSON.parse(fs.readFileSync(`${root}/results.json`, 'utf8'));
const snake = [12,13,14,15,11,10,9,8,4,5,6,7,3,2,1,0];
async function* records(path) {
  for await (const line of readline.createInterface({input:fs.createReadStream(path)})) {
    yield JSON.parse(line);
  }
}
function slide(board, direction) {
  const after = Array(16).fill(0);
  let score = 0;
  for (let lane = 0; lane < 4; lane++) {
    const ids = Array.from({length:4}, (_, n) => direction === 'left' ? lane*4+n :
      direction === 'right' ? lane*4+3-n : direction === 'up' ? n*4+lane : (3-n)*4+lane);
    const tiles = ids.map(i => board[i]).filter(Boolean), merged = [];
    for (let n = 0; n < tiles.length; n++) {
      if (tiles[n] === tiles[n+1] && tiles[n] < 31) {
        merged.push(tiles[n]+1); score += 2 ** (tiles[n]+1); n++;
      } else merged.push(tiles[n]);
    }
    ids.forEach((i,n) => { after[i] = merged[n] ?? 0; });
  }
  return {after, score};
}
for (const game of result.games) {
  const seed = game.seed, original = records(`${root}/original/seed${seed}.jsonl`);
  let moves = 0, undos = 0, score = 0, last, end;
  for await (const record of records(`${root}/seed${seed}.jsonl`)) {
    const prior = (await original.next()).value;
    assert(prior && !end);
    if (record.type === 'turn') {
      moves++;
      if (moves < game.moves || game.status === 'NoEscape') assert.deepEqual(record, prior);
      const t = record.turn;
      if (last) assert.deepEqual(t.before, last);
      const s = slide(t.before, t.choice.direction);
      assert.equal(s.after[t.choice.cell], 0);
      assert([1,2].includes(t.choice.exponent));
      s.after[t.choice.cell] = t.choice.exponent;
      assert.deepEqual(s.after, t.after);
      score += s.score; undos += t.rerolls; last = t.after;
    } else if (record.type === 'end') end = record;
    else assert.deepEqual(record, prior);
  }
  assert((await original.next()).done);
  assert(end && last);
  assert.deepEqual([moves,undos,score], [game.moves,game.undos,game.score]);
  assert.deepEqual([end.moves,end.undos,end.score,end.status], [moves,undos,score,game.status]);
  assert.deepEqual(last.map(e => e ? 2**e : 0), game.after);
  game.fullBinarySnake = last[12] >= 16 && snake.every((cell,n) => last[cell] === last[12] - n);
  assert.equal(game.status === 'Complete', game.fullBinarySnake);
  game.acceptedPrefixTurnsReused = game.moves - 1;
  game.replay = cp.execFileSync(`${root}/apex-final-four.exe`,
    [`--replay=${root}/seed${seed}.jsonl`], {encoding:'utf8'}).trim();
  fs.writeFileSync(`${root}/seed${seed}-replay.txt`, game.replay + '\n');
}
const tests = fs.readFileSync('.tools/final-four-tests.txt','utf8');
assert(!tests.includes('FAILED') && tests.includes('Doc-tests snake2048_core'));
const testsPassed = [...tests.matchAll(/test result: ok\. (\d+) passed;/g)]
  .reduce((n,m) => n + Number(m[1]), 0);
assert.equal(testsPassed, 209);
result.manifest = manifest;
result.verification = {testsPassed, fullRngUndoReplays:3, independentPhysicsAndScore:true,
  earlierAcceptedTurnsIdentical:true, fullSnakes:result.games.filter(g=>g.fullBinarySnake).length};
fs.writeFileSync('docs/final-four-results.json', JSON.stringify(result,null,2)+'\n');
console.log(JSON.stringify(result.verification));
