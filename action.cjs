"use strict";
const fs = require("node:fs");
const path = require("node:path");
const { spawnSync } = require("node:child_process");

function argumentsFor(inputs, event) {
  const baseline = inputs.from || event.pull_request?.base?.sha || "previous";
  const args = ["check", "--json", "--from=" + baseline];
  for (const key of ["to", "framework", "config", "platform", "scenario", "timeout"]) {
    if (inputs[key]) args.push("--" + key + "=" + inputs[key]);
  }
  if (!["true", "false", ""].includes(inputs.repeat || "")) {
    throw Error("repeat must be true or false");
  }
  if (inputs.repeat === "true") args.push("--repeat");
  if (inputs.interrupt) {
    for (const point of inputs.interrupt.split(",")) {
      args.push("--interrupt=" + point.trim());
    }
  }
  if (inputs.adapter) {
    let parts;
    try { parts = JSON.parse(inputs.adapter); }
    catch { throw Error("adapter must be a JSON array of strings"); }
    if (!Array.isArray(parts) || !parts[0] || !parts.every(x => typeof x === "string")) {
      throw Error("adapter must include an executable and optional string arguments");
    }
    args.push("--", ...parts);
  }
  return args;
}

// Keep arbitrary filenames and messages inside a Markdown code span.
function cell(value) {
  return "`" + String(value).replace(/[\r\n|\x60]/g, " ") + "`";
}

function summary(report) {
  const failures = report.checks.filter(c => !c.passed);
  const rows = [
    "## Aftershift " + (failures.length ? "failed" : "passed"),
    cell(report.baseline) + " → " + cell(report.target) + " · " + report.mode + " / " + report.framework,
    "", cell(report.from) + " → " + cell(report.to),
    "", report.failed + " failed out of " + report.checks.length + " checks.",
    "", "| Layout | Passed | Failed |", "|---|---:|---:|"
  ];
  for (const platform of new Set(report.checks.map(c => c.platform))) {
    const checks = report.checks.filter(c => c.platform === platform);
    const passed = checks.filter(c => c.passed).length;
    rows.push("| " + platform + " | " + passed + " | " + (checks.length - passed) + " |");
  }
  if (report.mode === "layout only") {
    rows.push("", "Only default paths were compared. Use a scenario to verify contents.");
  }
  if (failures.length) {
    rows.push("", "### First failures");
    for (const f of failures.slice(0, 20)) {
      rows.push("- " + cell(f.platform + " / " + f.step + " / " + f.subject) + " " + cell(f.message));
    }
  }
  return rows.join("\n") + "\n";
}

function error(message) {
  const safe = String(message).replaceAll("%", "%25").replaceAll("\r", "%0D").replaceAll("\n", "%0A");
  console.log("::error title=Aftershift::" + safe);
  process.exitCode = 1;
}

function run() {
  const env = process.env;
  const inputs = {};
  for (const key of ["from","to","framework","interrupt","config","platform","scenario","timeout","repeat","adapter"]) {
    inputs[key] = env["INPUT_" + key.toUpperCase()]?.trim();
  }
  const event = JSON.parse(fs.readFileSync(env.GITHUB_EVENT_PATH, "utf8"));
  const args = argumentsFor(inputs, event);
  const dir = fs.mkdtempSync(path.join(env.RUNNER_TEMP, "aftershift-"));
  const build = spawnSync("cargo", ["build", "--locked", "--bin", "aftershift", "--target-dir", dir],
    {cwd: __dirname, stdio: "inherit"});
  if (build.error) throw build.error;
  if (build.status !== 0) throw Error("Cannot build Aftershift. Install stable Rust with Cargo.");
  const exe = path.join(dir, "debug", process.platform === "win32" ? "aftershift.exe" : "aftershift");
  const result = spawnSync(exe, args, {
    cwd: env.GITHUB_WORKSPACE, encoding: "utf8", maxBuffer: 32 * 1024 * 1024
  });
  if (result.error) throw result.error;
  if (![0, 1].includes(result.status) || !result.stdout) {
    throw Error(result.stderr || "Aftershift exited without a report");
  }
  const report = JSON.parse(result.stdout);
  const file = path.join(dir, "report.json");
  fs.writeFileSync(file, result.stdout);
  for (const [key, value] of Object.entries({
    baseline: report.baseline, total: report.checks.length, failed: report.failed, report: file
  })) {
    if (/[\r\n]/.test(value)) throw Error("Invalid multiline output: " + key);
    fs.appendFileSync(env.GITHUB_OUTPUT, key + "=" + value + "\n");
  }
  fs.appendFileSync(env.GITHUB_STEP_SUMMARY, summary(report));
  console.log("Aftershift: " + report.failed + " failures in " + report.checks.length + " checks.");
  for (const f of report.checks.filter(c => !c.passed).slice(0, 10)) {
    error(f.platform + " / " + f.step + " / " + f.subject + ": " + f.message);
  }
  if (result.status !== 0) process.exitCode = 1;
}

if (require.main === module) {
  try { run(); } catch (e) { error(e.message); }
}
module.exports = {argumentsFor, summary};
