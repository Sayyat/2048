import fs from 'node:fs';
import {execFile} from 'node:child_process';
import {promisify} from 'node:util';
const run=promisify(execFile),root=process.env.SPAWN_AUDIT_ROOT??'.tools/spawn-wait-audit/final',exe=`${root}/audit.exe`;
fs.mkdirSync(root,{recursive:true});
const jobs=[11,12,13,21,37,73].map(seed=>({name:`seed-${seed}`,seed,turns:1000,cohort:'new-game-prefix',extra:['--sample-every=25']}));
const fixtures={
  phone:[0,0,0,2,4,32,0,0,8,64,2,2,2048,256,128,64],
  carry:[2,16,8,2,8,32,2,2,8,64,256,1024,32768,16384,4096,2048],
  finish:[0,0,0,2,512,256,128,0,1024,2048,4096,8192,131072,65536,32768,16384],
};
for(const [name,board] of Object.entries(fixtures))for(const seed of [7,731,1945])jobs.push({name:`${name}-${seed}`,seed,turns:100,cohort:`fixture-${name}`,extra:[`--board=${board.join(',')}`,'--sample-every=5']});
const priority=['phone-731','phone-1945','seed-21','seed-37'];
jobs.sort((a,b)=>(priority.includes(a.name)?priority.indexOf(a.name):priority.length)-(priority.includes(b.name)?priority.indexOf(b.name):priority.length));
fs.writeFileSync(`${root}/runs.json`,JSON.stringify(jobs,null,2)+'\n');
let next=0;
async function worker(){
  while(next<jobs.length){const job=jobs[next++],prefix=`${root}/${job.name}`;
    try {
      const {stdout,stderr}=await run(exe,[String(job.seed),String(job.turns),'100000',prefix,...job.extra],{maxBuffer:8*1024*1024});
      fs.writeFileSync(`${prefix}.txt`,stdout+stderr);
      const r=JSON.parse(fs.readFileSync(`${prefix}-result.json`,'utf8'));
      console.log(`${job.name}: moves=${r.moves}, roomy=${r.roomy_seen}, probes=${r.outcomes_probed}, single=${r.single_accepted_cases}, same-goal misses=${r.missed_same_goal}`);
    }catch(error){fs.writeFileSync(`${prefix}-error.txt`,String(error.stdout??'')+String(error.stderr??'')+String(error));throw error;}
  }
}
const results=await Promise.allSettled([worker(),worker(),worker()]);
const failures=results.filter(r=>r.status==='rejected');if(failures.length)throw new Error(failures.map(r=>r.reason).join('\n'));
console.log(`Completed ${jobs.length} isolated trials; no phone used.`);
