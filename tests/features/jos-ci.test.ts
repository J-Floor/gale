/**
 * What a project that uses Gale as its CI gate relies on: strict config mode,
 * a pinned Stylelint version, function-style messages as data, GitHub
 * annotations and the exit codes around them.
 */

import { afterAll, describe, expect, test } from "bun:test";

import { cleanupProjects, config, makeProject, runGale } from "./helpers";

afterAll(cleanupProjects);

const EMPTY = "a {}\n";

describe("--strict-config", () => {
  test("fails on a rule Gale does not implement", () => {
    const project = makeProject({
      ".stylelintrc.json": config({ "acme/no-foo": true, "block-no-empty": true }),
      "a.css": EMPTY,
    });
    const lax = runGale(["a.css"], { cwd: project.dir });
    expect(lax.stderr).toContain("did not support".replace("did not", "does not"));
    expect(lax.exitCode).toBe(2);
    const strict = runGale(["a.css", "--strict-config"], { cwd: project.dir });
    expect(strict.exitCode).toBe(78);
    expect(strict.stdout).not.toContain("block-no-empty");
  });

  test("fails on a plugin Gale does not know", () => {
    const project = makeProject({
      ".stylelintrc.json": config({ "block-no-empty": true }, { plugins: ["stylelint-acme"] }),
      "a.css": EMPTY,
    });
    expect(runGale(["a.css", "--strict-config"], { cwd: project.dir }).exitCode).toBe(78);
  });

  test("fails on an extends that does not resolve", () => {
    const project = makeProject({
      ".stylelintrc.json": config({ "block-no-empty": true }, { extends: ["./missing.json"] }),
      "a.css": EMPTY,
    });
    expect(runGale(["a.css", "--strict-config"], { cwd: project.dir }).exitCode).toBe(78);
  });

  test("passes a config that asks for nothing Gale leaves out", () => {
    const project = makeProject({
      ".stylelintrc.json": config({ "block-no-empty": true }),
      "a.css": "a { color: red; }\n",
    });
    expect(runGale(["a.css", "--strict-config"], { cwd: project.dir }).exitCode).toBe(0);
  });

  test("an unknown rule name is an error in every file", () => {
    const project = makeProject({
      ".stylelintrc.json": config({ "not-a-rule": true }),
      "a.css": "a { color: red; }\n",
    });
    expect(runGale(["a.css", "--strict-config"], { cwd: project.dir }).exitCode).not.toBe(0);
  });
});

describe("--stylelint-version", () => {
  test("rejects anything but MAJOR.MINOR.PATCH", () => {
    const project = makeProject({ ".stylelintrc.json": config({}), "a.css": EMPTY });
    expect(runGale(["a.css", "--stylelint-version", "17"], { cwd: project.dir }).exitCode).toBe(64);
  });

  test("words messages for that version whatever node_modules holds", () => {
    const project = makeProject({
      "node_modules/stylelint/package.json": JSON.stringify({ version: "14.16.1" }),
      ".stylelintrc.json": config({ "unit-no-unknown": true }),
      "a.css": "a { height: 100dvh; }\n",
    });
    const pinned = runGale(["a.css", "--stylelint-version", "17.16.0", "--formatter", "unix"], {
      cwd: project.dir,
    });
    expect(pinned.stdout).toBe("");
    const installed = runGale(["a.css", "--formatter", "unix"], { cwd: project.dir });
    expect(installed.stdout).toContain("Unknown unit");
  });
});

describe("message cases", () => {
  const message = {
    cases: [{ when: ["/gap$/"], text: "no flex gap: ${0}" }],
    default: 'bad "${0}"',
  };
  const project = () =>
    makeProject({
      ".stylelintrc.json": config({ "property-disallowed-list": [["gap", "aspect-ratio"], { message }] }),
      "a.css": "a { gap: 1px; aspect-ratio: 1; }\n",
    });

  test("pick the text by the arguments, as a message function would", () => {
    const result = runGale(["a.css", "--formatter", "unix", "--stylelint-version", "17.16.0"], {
      cwd: project().dir,
    });
    expect(result.stdout).toContain("no flex gap: gap (property-disallowed-list)");
    expect(result.stdout).toContain('bad "aspect-ratio" (property-disallowed-list)');
  });

  test("a case that is not valid is an invalid option", () => {
    const bad = makeProject({
      ".stylelintrc.json": config({
        "property-disallowed-list": [["gap"], { message: { cases: [{ when: ["gap"], text: "x" }], default: "y" } }],
      }),
      "a.css": "a { gap: 1px; }\n",
    });
    expect(runGale(["a.css"], { cwd: bad.dir }).exitCode).not.toBe(0);
  });
});

describe("--formatter github", () => {
  test("prints one workflow command per warning with the rule's link", () => {
    const project = makeProject({
      ".stylelintrc.json": config({ "block-no-empty": true }),
      "a.css": EMPTY,
    });
    const result = runGale(["a.css", "--formatter", "github", "--stylelint-version", "17.16.0"], {
      cwd: project.dir,
    });
    expect(result.exitCode).toBe(2);
    expect(result.stdout).toMatch(
      /^::error file=\S+a\.css,line=1,col=3,endLine=1,endColumn=5,title=Stylelint problem::Empty block \(block-no-empty\) - https:\/\/stylelint\.io\/user-guide\/rules\/block-no-empty\n$/,
    );
  });

  test("prints nothing for a clean file", () => {
    const project = makeProject({
      ".stylelintrc.json": config({ "block-no-empty": true }),
      "a.css": "a { color: red; }\n",
    });
    const result = runGale(["a.css", "--formatter", "github"], { cwd: project.dir });
    expect(result.stdout).toBe("");
    expect(result.exitCode).toBe(0);
  });
});

describe("--max-warnings", () => {
  test("fails when warnings exceed it, in Stylelint's words", () => {
    const project = makeProject({
      ".stylelintrc.json": config({ "block-no-empty": [true, { severity: "warning" }] }),
      "a.css": EMPTY,
    });
    const result = runGale(["a.css", "--max-warnings", "0"], { cwd: project.dir });
    expect(result.exitCode).toBe(2);
    expect(result.stderr).toContain("Max warnings exceeded: 1 found. 0 allowed");
  });
});
