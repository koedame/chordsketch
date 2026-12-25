// Smoke verification for the multi-`{key}` transpose integration.
//
// Every `{key:}` directive line carries its own `soundingKey` across the
// wasm boundary. The React unit tests hand-build the AST and the Rust unit
// tests call the parser directly, so only loading the bundle in a browser
// shows that the walker reads what the parser writes.
//
// Structural assertions only (DOM class names + text content).

import { expect, test, type Page } from "@playwright/test";

const MULTI_KEY_SOURCE = [
  "{title: Multi Key Transpose}",
  "{key: G}",
  "[G]first section in G",
  "{key: D}",
  "[D]second section in D",
  "{key: A}",
  "[A]third section in A",
].join("\n");

async function setSource(page: Page, text: string): Promise<void> {
  // Mirror the replace-the-sample dance used by the other specs:
  // wait for CodeMirror to claim keyboard focus before select-all +
  // delete, otherwise the type APPENDS to the bundled sample.
  const editor = page.locator(".cm-content");
  await editor.waitFor({ state: "visible" });
  await editor.click();
  await page.keyboard.press("ControlOrMeta+a");
  await page.keyboard.press("Backspace");
  await page.keyboard.type(text);
}

test.describe("multi-{key} transpose", () => {
  test("every {key} directive renders an Original → Playing pair after transpose", async ({
    page,
  }) => {
    const errors: string[] = [];
    page.on("pageerror", (e) => errors.push(String(e)));

    await page.goto("chordpro/", { waitUntil: "networkidle" });
    await setSource(page, MULTI_KEY_SOURCE);

    // Drive a +2 transpose through the performance toolbar.
    const transposeGroup = page.getByRole("group", { name: "Transpose" });
    await transposeGroup
      .getByRole("combobox", { name: "Transpose" })
      .selectOption("2");

    // All THREE `{key}` directives must surface the paired
    // "Original → Playing" marker. Before the fix only the
    // song-primary key paired (the `soundingKey` fallback), so this
    // count was 1 while the other two stayed plain `.meta-inline--key`
    // chips. `toHaveCount` auto-retries past the preview debounce.
    const pairs = page.locator(".meta-inline--key-pair");
    await expect(pairs).toHaveCount(3);

    // Spot-check the transposed (Playing) values so the assertion
    // fails if the pairing renders but with the wrong key: each pair's
    // second `.meta-inline__group` carries the sounding key. The
    // canonical rendered form is spelled out, so the chips
    // read "A major" / "E major" / "B major".
    // G + 2 = A, D + 2 = E, A + 2 = B.
    const playing = await pairs.evaluateAll((els) =>
      els.map(
        (el) =>
          el
            .querySelectorAll(".meta-inline__group")[1]
            ?.querySelector(".meta-inline__value")?.textContent ?? "",
      ),
    );
    expect(playing).toEqual(["A major", "E major", "B major"]);

    expect(errors).toEqual([]);
  });
});

test.describe("in-source {transpose}", () => {
  test("when the source transposes with f and s suffixes, the preview spells each section accordingly and replays the chorus transposed", async ({
    page,
  }) => {
    const errors: string[] = [];
    page.on("pageerror", (e) => errors.push(String(e)));

    await page.goto("chordpro/", { waitUntil: "networkidle" });
    await setSource(
      page,
      [
        "{key: C}",
        "{start_of_chorus}",
        "[C]chorus line",
        "{end_of_chorus}",
        "{transpose: 3f}",
        "[C]one [F]two [G]three",
        "{transpose}",
        "{transpose: 3s}",
        "[C]one [F]two [G]three",
        "{chorus}",
      ].join("\n"),
    );

    await expect(page.locator(".song .line .chord")).toHaveText([
      "C",
      "E♭",
      "A♭",
      "B♭",
      "D♯",
      "G♯",
      "A♯",
      "D♯",
    ]);
    expect(errors).toEqual([]);
  });
});
