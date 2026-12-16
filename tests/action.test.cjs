const {test} = require("node:test");
const assert = require("node:assert/strict");
const {argumentsFor,summary} = require("../action.cjs");

test("PR base, default tag and explicit overrides", () => {
  const pr = {pull_request:{base:{sha:"abc123"}}};
  assert.ok(argumentsFor({},pr).includes("--from=abc123"));
  assert.ok(argumentsFor({},{}).includes("--from=previous"));
  assert.ok(argumentsFor({from:"v1.0.0"},pr).includes("--from=v1.0.0"));
});
test("argument boundaries survive whitespace and flags", () => {
  const args = argumentsFor({
    config:"--repeat", scenario:"my test", repeat:"true",
    adapter:JSON.stringify(["tool path","file name","--option"])
  },{});
  assert.deepEqual(args.slice(-7),["--config=--repeat","--scenario=my test","--repeat","--","tool path","file name","--option"]);
  for (const adapter of ["cmd","[]","[42]","{}"]) {
    assert.throws(()=>argumentsFor({adapter},{}),/adapter/);
  }
  assert.throws(()=>argumentsFor({repeat:"yes"},{}),/repeat/);
});
test("summary counts by platform and escapes fixture names", () => {
  const report={baseline:"v1",target:"HEAD",from:"old",to:"new",mode:"layout only",failed:1,
    checks:[{platform:"windows",passed:true},{platform:"linux",passed:false,subject:"a\n|b\x60",step:"pass 1",message:"missing"}]};
  const md=summary(report);
  assert.match(md,/1 failed out of 2/);
  assert.ok(md.includes("| linux | 0 | 1 |"));
  assert.ok(md.includes("| windows | 1 | 0 |"));
  assert.ok(md.includes("Only default paths"));
  assert.ok(!md.includes("a\n|b"));
});
test("a failed check blocks release but preserves the report", {timeout:180000}, t => {
  const fs = require("node:fs");
  const path = require("node:path");
  const {spawnSync} = require("node:child_process");
  const dir = fs.mkdtempSync(path.join(require("node:os").tmpdir(),"aftershift-test-"));
  t.after(() => fs.rmSync(dir, {recursive:true,force:true,maxRetries:3}));
  const event = path.join(dir,"event.json");
  const summaryFile = path.join(dir,"summary");
  const outputs = path.join(dir,"outputs");
  fs.writeFileSync(event,"{}");
  const child = spawnSync(process.execPath,["action.cjs"],{
    encoding:"utf8", env:{...process.env,
      RUNNER_TEMP:dir,GITHUB_WORKSPACE:process.cwd(),GITHUB_EVENT_PATH:event,
      GITHUB_STEP_SUMMARY:summaryFile,GITHUB_OUTPUT:outputs,
      INPUT_FROM:"file:examples/rename/old.json",INPUT_TO:"file:examples/rename/new.json",
      INPUT_SCENARIO:"examples/rename",INPUT_PLATFORM:"linux"
    }
  });
  assert.equal(child.status,1);
  assert.match(child.stdout,/::error title=Aftershift::linux/);
  assert.match(fs.readFileSync(summaryFile,"utf8"),/2 failed out of 2/);
  const content=fs.readFileSync(outputs,"utf8");
  const file=content.match(/^report=(.+)$/m)[1];
  assert.equal(JSON.parse(fs.readFileSync(file,"utf8")).failed,2);
  assert.match(content,/failed=2/);
});
test("Electron recovery forwards named checkpoints as separate arguments", () => {
  const args = argumentsFor({framework:"electron",interrupt:"prefs, notes",adapter:'["node","adapter.js"]'}, {});
  assert.deepEqual(args.slice(-6),["--framework=electron","--interrupt=prefs","--interrupt=notes","--","node","adapter.js"]);
});
