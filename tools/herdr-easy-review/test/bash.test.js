"use strict";

const { describe, it } = require("node:test");
const assert = require("node:assert/strict");
const { spawnSync } = require("node:child_process");

const { BASH } = require("./helpers.js");

describe("the bash under test", () => {
  it("is the major version the run asked for", (t) => {
    const want = process.env.HERDR_TEST_BASH_MAJOR;
    if (!want) {
      t.skip("HERDR_TEST_BASH_MAJOR is not set");
      return;
    }
    const out = spawnSync(BASH, ["-c", 'printf %s "${BASH_VERSINFO[0]}"'], {
      encoding: "utf8",
    });
    assert.equal(out.status, 0, out.stderr);
    assert.equal(out.stdout, want);
  });
});
