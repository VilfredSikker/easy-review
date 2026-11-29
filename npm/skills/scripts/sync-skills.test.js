"use strict";

const { describe, it } = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const { syncSkills, SKILL_DIRS, OUT_ROOT } = require("../scripts/sync-skills.js");

// Repo checkout only — `crates/` is not part of the published package.
const EXPORT_RS = path.join(__dirname, "..", "..", "..", "crates", "er-engine", "src", "review_export.rs");

describe("sync-skills", () => {
  it("copies all ER skills with inlined shared docs", () => {
    const { count } = syncSkills();
    assert.equal(count, SKILL_DIRS.length);
    for (const name of SKILL_DIRS) {
      const file = path.join(OUT_ROOT, name, "SKILL.md");
      assert.ok(fs.existsSync(file), `missing ${file}`);
      const text = fs.readFileSync(file, "utf8");
      assert.ok(!text.includes("../_shared/"), `${name} still has _shared links`);
      if (name === "er-queue") {
        assert.ok(text.includes("MCP server"), `${name} missing prerequisites`);
        assert.ok(text.includes("pr_resolve") || text.includes("ref"), `${name} missing ref docs`);
      } else if (name === "er-review" || name === "er-low-hanging-fruit") {
        assert.ok(text.includes("pr_resolve"), `${name} missing ref resolution`);
      } else {
        assert.ok(text.includes("pr_resolve") || text.includes("ref"), `${name} missing ref docs`);
      }
    }
  });

  // The handling rules live in the skill and in the markdown export preamble.
  // An agent may read either one, so the two must not drift.
  it("keeps er-respond handling rules identical to the export preamble", (t) => {
    if (!fs.existsSync(EXPORT_RS)) {
      t.skip("crates/ not present (published package)");
      return;
    }
    syncSkills();
    const rust = fs.readFileSync(EXPORT_RS, "utf8");
    const literal = rust.match(/pub const HANDLING_RULES: &str = "\\\n([\s\S]*?)\n";/);
    assert.ok(literal, "HANDLING_RULES literal not found in review_export.rs");
    const skill = fs.readFileSync(path.join(OUT_ROOT, "er-respond", "SKILL.md"), "utf8");
    for (const line of literal[1].split("\n").filter((l) => l.trim())) {
      assert.ok(skill.includes(line), `er-respond is missing export rule: ${line}`);
    }
  });
});

// The skills ship with the v1 storage path. 1.0.0 writes nothing under the
// 0.6 data folders or the pre-1.0 config folder that held projects.json (it
// imports that list once), so a skill naming one sends an agent to files the
// app no longer writes. The first test in this file has synced the built
// copies.
const PKG_ROOT = path.join(__dirname, "..");
const OLD_PATHS = [
  /(Application Support|\.local\/share)\/easy-review\/(?!v1\/)/,
  /\.config\/er\//,
  /Application Support\/er\//,
];

function skillFiles() {
  const files = [];
  for (const root of ["source", "skills"]) {
    for (const name of SKILL_DIRS) {
      files.push(path.join(PKG_ROOT, root, name, "SKILL.md"));
    }
  }
  const shared = path.join(PKG_ROOT, "source", "_shared");
  for (const name of fs.readdirSync(shared)) {
    files.push(path.join(shared, name));
  }
  return files;
}

describe("storage path", () => {
  it("names no pre-1.0 storage path in a skill's source or built copy", () => {
    for (const file of skillFiles()) {
      const text = fs.readFileSync(file, "utf8");
      for (const old of OLD_PATHS) {
        const hit = text.match(old);
        assert.equal(hit, null, `${path.relative(PKG_ROOT, file)} names an old path: ${hit && hit[0]}`);
      }
    }
  });

  it("names the v1 storage path where the skills say where PR storage is", () => {
    const shared = fs.readFileSync(path.join(PKG_ROOT, "source", "_shared", "PREREQUISITES.md"), "utf8");
    assert.ok(shared.includes("Application Support/easy-review/v1/"), "macOS path is not v1");
    assert.ok(shared.includes(".local/share/easy-review/v1/"), "Linux path is not v1");
  });
});
