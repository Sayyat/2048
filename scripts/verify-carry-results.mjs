// Run after the three uncapped apex-bench games have stopped.
// node scripts/verify-carry-results.mjs
import fs from 'node:fs';
import crypto from 'node:crypto';
import cp from 'node:child_process';
import assert from 'node:assert/strict';
import readline from 'node:readline';

const root = '.tools/ready-carry-full';
const binary = `${root}/apex-carry.exe`;
const baseline = JSON.parse(fs.readFileSync('docs/main-delivery-results.json', 'utf8'));
const sha = p => crypto.createHash('sha256').update(fs.readFileSync(p)).digest('hex');
const manifest = JSON.parse(fs.readFileSync(`${root}/manifest.json`, 'utf8'));
for (const file of manifest.files) assert.equal(sha(file.path), file.sha256, file.path);

function slide(board, direction) {
  const after = Array(16).fill(0);
  let score = 0;
  for (let lane = 0; lane < 4; lane++) {
    const cells = Array.from({length: 4}, (_, n) =>
      direction === 'left' ? lane * 4 + n :
      direction === 'right' ? lane * 4 + 3 - n :
      direction === 'up' ? n * 4 + lane : (3 - n) * 4 + lane);
    const tiles = cells.map(i => board[i]).filter(Boolean);
    const merged = [];
    for (let n = 0; n < tiles.length; n++) {
      if (tiles[n] === tiles[n + 1] && tiles[n] < 31) {
        merged.push(tiles[n] + 1);
        score += 2 ** (tiles[n] + 1);
        n++;
      } else merged.push(tiles[n]);
    }
    cells.forEach((cell, n) => { after[cell] = merged[n] ?? 0; });
  }
  return {after, score};
}

const games = [];
for (const seed of [11, 12, 13]) {
  const trace = `${root}/seed${seed}.jsonl`;
  let header, end, last, score = 0, undos = 0, moves = 0;
  for await (const line of readline.createInterface({input: fs.createReadStream(trace)})) {
    const record = JSON.parse(line);
    assert(!end, 'records after end');
    if (record.type === 'header') {
      assert(!header);
      header = record;
      assert.equal(record.seed, seed);
    } else if (record.type === 'turn') {
      assert(header);
      const t = record.turn;
      if (last) assert.deepEqual(t.before, last);
      const s = slide(t.before, t.choice.direction);
      assert.notDeepEqual(s.after, t.before, 'no-op');
      assert.equal(s.after[t.choice.cell], 0);
      assert([1, 2].includes(t.choice.exponent));
      s.after[t.choice.cell] = t.choice.exponent;
      assert.deepEqual(s.after, t.after);
      score += s.score;
      undos += t.rerolls;
      moves++;
      last = t.after;
    } else {
      assert.equal(record.type, 'end');
      end = record;
    }
  }
  assert(end && last, 'unfinished game');
  assert.equal(end.status, 'NoEscape', 'game must run to its actual stopping point');
  assert.deepEqual([moves, undos, score], [end.moves, end.undos, end.score]);
  const replay = cp.execFileSync(binary, [`--replay=${trace}`], {encoding: 'utf8'}).trim();
  fs.writeFileSync(`${root}/seed${seed}-replay.txt`, replay + '\n');
  const finalCheck = JSON.parse(cp.execFileSync(binary,
    [`--analyze-save=${root}/seed${seed}-save.json`], {encoding: 'utf8'}));
  assert.equal(finalCheck.status, 'no_one_undo_escape');
  const old = baseline.games.find(g => g.seed === seed);
  const final = last.map(e => e ? 2 ** e : 0);
  assert.equal(Math.max(...final), end.max);
  const summary = fs.readFileSync(`${root}/seed${seed}.txt`, 'utf8').trim().split(/\r?\n/).at(-1);
  games.push({seed, ...end, type: undefined, final, replay, finalCheck, summary,
    traceSha256: sha(trace), baseline: {max: old.max, score: old.score},
    scorePercentChange: (score / old.score - 1) * 100});
}
const meanScore = games.reduce((sum, g) => sum + g.score, 0) / games.length;
const localLog = fs.readFileSync('.tools/ready-carry-local-tests.txt', 'utf8');
const historicalCarryExecutions = [...localLog.matchAll(
  /CARRY factor=(\d+) seed=(\d+) moves=(\d+) undos=(\d+) target=(\d+)/g
)].map(m => Object.fromEntries(['factor', 'seed', 'moves', 'undos', 'target']
  .map((key, i) => [key, Number(m[i + 1])])));
assert.equal(historicalCarryExecutions.length, 6);
const testLog = fs.readFileSync('.tools/ready-carry-tests.txt', 'utf8');
assert(!testLog.includes('FAILED'));
assert(testLog.includes('Doc-tests snake2048_core'));
const testsPassed = [...testLog.matchAll(/test result: ok\. (\d+) passed;/g)]
  .reduce((sum, m) => sum + Number(m[1]), 0);
assert.equal(testsPassed, 204);
const results = {manifest, games, meanScore, baselineMeanScore: baseline.meanScore,
  meanScorePercentChange: (meanScore / baseline.meanScore - 1) * 100,
  achieved131072Games: games.filter(g => g.max >= 131072).length,
  historicalCarryExecutions,
  verification: {testsPassed, fullRngUndoReplays: 3, independentPhysicsAndScore: true,
    finalSingleUndoChecks: 3, moveOrTimeCensoring: false},
  limits: 'Three reused seeds are a regression comparison, not a stability estimate.'};
fs.writeFileSync('docs/carry-delivery-results.json', JSON.stringify(results, null, 2) + '\n');
console.log(JSON.stringify(results, null, 2));
