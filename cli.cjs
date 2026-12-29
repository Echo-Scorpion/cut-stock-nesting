"use strict";
const fs = require("node:fs");
const path = require("node:path");
const {loadCutstock} = require("./web/bridge.js");
try {
  const args = process.argv.slice(2);
  const review = args[0] === "--review";
  if (review) args.shift();
  if (args.length > 1) throw new Error("Usage: node cli.cjs [--review] [job.json | directory | -]");
  let file = args[0];
  if (file && file !== "-" && fs.statSync(file).isDirectory()) file = path.join(file, "input.json");
  const input = fs.readFileSync(!file || file === "-" ? 0 : file, "utf8");
  const engine = loadCutstock(fs.readFileSync(path.join(__dirname, "web/cutstock.wasm")));
  process.stdout.write((review ? engine.reviewText(input) : engine.planText(input)) + "\n");
} catch (error) {
  process.stderr.write(error.message + "\n");
  process.exitCode = 2;
}
