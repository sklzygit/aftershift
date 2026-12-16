// This adapter operates only on the synthetic profile passed to it.
import { copyFileSync, existsSync, mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";

const { AFTERSHIFT_OLD_DATA: oldDir, AFTERSHIFT_NEW_DATA: newDir } = process.env;
mkdirSync(newDir, { recursive: true });

function copyMissing(name) {
  const destination = join(newDir, name);
  if (!existsSync(destination)) copyFileSync(join(oldDir, name), destination);
}

function checkpoint(name) {
  if (process.env.AFTERSHIFT_INTERRUPT !== name) return;
  writeFileSync(process.env.AFTERSHIFT_READY, name, { flag: "wx" });
  // Wait for the parent to terminate this process before the next write.
  Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0);
}

function migrate() {
  // Reproduce a bug: a preferences file alone does not prove notes were copied.
  if (process.argv.includes("--broken") && existsSync(join(newDir, "preferences.json"))) return;
  copyMissing("preferences.json");
  checkpoint("preferences");
  copyMissing("notes.txt");
  checkpoint("notes");
}

migrate();
