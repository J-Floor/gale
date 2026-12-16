/**
 * Stylelint lets every CLI switch also be set from the config file. These
 * tests cover the config keys Gale accepts only as CLI flags today.
 */

import { afterAll, describe, expect, test } from "bun:test";

import {
  EMPTY_BLOCK,
  UPPER_HEX,
  cleanupProjects,
  config,
  makeProject,
  reportedPath,
  runGale,
  runGaleJson,
} from "./helpers";

afterAll(cleanupProjects);

describe("ignoreDisables config key", () => {
  const source = "/* stylelint-disable block-no-empty */\na {}\n";

  test("disable comments apply when the key is absent", () => {
    const project = makeProject({
      ".stylelintrc.json": config({ "block-no-empty": true }),
      "a.css": source,
    });

    expect(runGaleJson(["a.css"], { cwd: project.dir }).warnings()).toHaveLength(0);
  });

  test("the --ignore-disables flag reports the suppressed warning", () => {
    const project = makeProject({
      ".stylelintrc.json": config({ "block-no-empty": true }),
      "a.css": source,
    });

    const warnings = runGaleJson(["--ignore-disables", "a.css"], { cwd: project.dir }).warnings();
    expect(warnings.map((w) => w.rule)).toEqual(["block-no-empty"]);
  });

  test("ignoreDisables: true reports the suppressed warning", () => {
    const project = makeProject({
      ".stylelintrc.json": config({ "block-no-empty": true }, { ignoreDisables: true }),
      "a.css": source,
    });

    const warnings = runGaleJson(["a.css"], { cwd: project.dir }).warnings();
    expect(warnings.map((w) => w.rule)).toEqual(["block-no-empty"]);
  });

  test("ignoreDisables: false keeps the default behaviour", () => {
    const project = makeProject({
      ".stylelintrc.json": config({ "block-no-empty": true }, { ignoreDisables: false }),
      "a.css": source,
    });

    expect(runGaleJson(["a.css"], { cwd: project.dir }).warnings()).toHaveLength(0);
  });
});

describe("allowEmptyInput config key", () => {
  test("no matching files is an error by default", () => {
    const project = makeProject({
      ".stylelintrc.json": config({ "block-no-empty": true }),
    });

    expect(runGale(["missing/**/*.css"], { cwd: project.dir }).exitCode).not.toBe(0);
  });

  test("the --allow-empty-input flag makes no matches succeed", () => {
    const project = makeProject({
      ".stylelintrc.json": config({ "block-no-empty": true }),
    });

    expect(
      runGale(["--allow-empty-input", "missing/**/*.css"], { cwd: project.dir }).exitCode,
    ).toBe(0);
  });

  test("allowEmptyInput: true makes no matches succeed", () => {
    const project = makeProject({
      ".stylelintrc.json": config({ "block-no-empty": true }, { allowEmptyInput: true }),
    });

    expect(runGale(["missing/**/*.css"], { cwd: project.dir }).exitCode).toBe(0);
  });
});

describe("quiet config key", () => {
  const rules = { "block-no-empty": [true, { severity: "warning" }] };

  test("warnings are reported when the key is absent", () => {
    const project = makeProject({
      ".stylelintrc.json": config(rules),
      "a.css": EMPTY_BLOCK,
    });

    expect(runGaleJson(["a.css"], { cwd: project.dir }).warnings()).toHaveLength(1);
  });

  test("quiet: true drops warning-severity problems", () => {
    const project = makeProject({
      ".stylelintrc.json": config(rules, { quiet: true }),
      "a.css": EMPTY_BLOCK,
    });

    expect(runGaleJson(["a.css"], { cwd: project.dir }).warnings()).toHaveLength(0);
  });

  test("quiet: true keeps error-severity problems", () => {
    const project = makeProject({
      ".stylelintrc.json": config({ "block-no-empty": true }, { quiet: true }),
      "a.css": EMPTY_BLOCK,
    });

    expect(runGaleJson(["a.css"], { cwd: project.dir }).warnings()).toHaveLength(1);
  });
});

describe("fix config key", () => {
  const rules = { "color-hex-case": "lower" };

  test("files are left alone when the key is absent", () => {
    const project = makeProject({
      ".stylelintrc.json": config(rules),
      "a.css": UPPER_HEX,
    });

    runGale(["a.css"], { cwd: project.dir });
    expect(project.read("a.css")).toBe(UPPER_HEX);
  });

  test("fix: true rewrites the file in place", () => {
    const project = makeProject({
      ".stylelintrc.json": config(rules, { fix: true }),
      "a.css": UPPER_HEX,
    });

    const result = runGale(["a.css"], { cwd: project.dir });
    expect(project.read("a.css")).toBe("a { color: #fff; }\n");
    expect(result.exitCode).toBe(0);
  });

  test('fix: "lax" is accepted like --fix=lax', () => {
    const project = makeProject({
      ".stylelintrc.json": config(rules, { fix: "lax" }),
      "a.css": UPPER_HEX,
    });

    runGale(["a.css"], { cwd: project.dir });
    expect(project.read("a.css")).toBe("a { color: #fff; }\n");
  });
});

describe("cache and cacheLocation config keys", () => {
  test("no cache file is written when the key is absent", () => {
    const project = makeProject({
      ".stylelintrc.json": config({ "block-no-empty": true }),
      "a.css": "a { color: red; }\n",
    });

    runGale(["a.css"], { cwd: project.dir });
    expect(project.exists(".gale_cache")).toBe(false);
  });

  test("cache: true writes the default cache file", () => {
    const project = makeProject({
      ".stylelintrc.json": config({ "block-no-empty": true }, { cache: true }),
      "a.css": "a { color: red; }\n",
    });

    runGale(["a.css"], { cwd: project.dir });
    expect(project.exists(".gale_cache")).toBe(true);
  });

  test("cacheLocation moves the cache file", () => {
    const project = makeProject({
      ".stylelintrc.json": config(
        { "block-no-empty": true },
        { cache: true, cacheLocation: "tmp/lint.cache" },
      ),
      "a.css": "a { color: red; }\n",
    });

    runGale(["a.css"], { cwd: project.dir });
    expect(project.exists("tmp/lint.cache")).toBe(true);
    expect(project.exists(".gale_cache")).toBe(false);
  });
});

describe("formatter config key", () => {
  test("picks the output format when no --formatter flag is given", () => {
    const project = makeProject({
      ".stylelintrc.json": config({ "block-no-empty": true }, { formatter: "compact" }),
      "a.css": EMPTY_BLOCK,
    });

    const result = runGale(["a.css"], { cwd: project.dir });
    // The compact formatter prints the absolute path, as Stylelint's does.
    expect(result.stdout).toBe(
      `${reportedPath(project.dir, "a.css")}: line 1, col 3, error - Empty block (block-no-empty)\n`,
    );
  });

  test("gives way to the --formatter flag", () => {
    const project = makeProject({
      ".stylelintrc.json": config({ "block-no-empty": true }, { formatter: "compact" }),
      "a.css": EMPTY_BLOCK,
    });

    const warnings = runGaleJson(["a.css"], { cwd: project.dir }).warnings();
    expect(warnings.map((w) => w.rule)).toEqual(["block-no-empty"]);
  });

  test("an unknown name is a configuration error, not a fallback to text", () => {
    const project = makeProject({
      ".stylelintrc.json": config({ "block-no-empty": true }, { formatter: "nope" }),
      "a.css": EMPTY_BLOCK,
    });

    const result = runGale(["a.css"], { cwd: project.dir });
    expect(result.exitCode).toBe(78);
    expect(result.stdout).toBe("");
    expect(result.stderr).toContain('formatter "nope"');
    expect(result.stderr).toContain("You must use a valid formatter option:");
  });
});

describe("extends config key", () => {
  test("warns once about each entry it cannot resolve", () => {
    const project = makeProject({
      "stylelint.config.js": `module.exports = {
  extends: [
    '@wordpress/stylelint-tools/config',
    'stylelint-config-not-installed',
  ],
  rules: { 'block-no-empty': true },
};
`,
      "a.css": EMPTY_BLOCK,
      "nested/b.css": EMPTY_BLOCK,
    });

    const result = runGale(["a.css", "nested/b.css"], { cwd: project.dir });

    const warnings = result.stderr.split("\n").filter((l) => l.startsWith("warning:"));
    expect(warnings).toHaveLength(2);
    expect(warnings[0]).toContain('could not resolve extends "@wordpress/stylelint-tools/config"');
    expect(warnings[1]).toContain('could not resolve extends "stylelint-config-not-installed"');
    // The config's own rules still apply.
    expect(result.exitCode).toBe(2);
  });

  test("warns about an entry that is not a string", () => {
    // Without Node.js the config is read without running it, and an
    // expression it cannot evaluate is no string.
    const project = makeProject({
      "stylelint.config.js": `module.exports = {
  extends: [ path.join( __dirname, 'base.js' ) ],
  rules: { 'block-no-empty': true },
};
`,
      "a.css": EMPTY_BLOCK,
    });

    const result = runGale(["a.css"], { cwd: project.dir, env: { PATH: "/gale-no-node" } });
    expect(result.stderr).toContain("could not resolve an extends entry");
    expect(result.stderr).toContain("it is not a string");
    expect(result.exitCode).toBe(2);
  });

  test("follows an absolute path, as require.resolve gives it", () => {
    const project = makeProject({
      "stylelint.config.js": `module.exports = {
  extends: [ require.resolve('./base.js') ],
};
`,
      "base.js": `module.exports = { rules: { 'block-no-empty': true } };\n`,
      "a.css": EMPTY_BLOCK,
    });

    const result = runGaleJson(["a.css"], { cwd: project.dir });
    expect(result.warnings().map((w) => w.rule)).toEqual(["block-no-empty"]);
  });
});
