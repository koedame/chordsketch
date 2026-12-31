/**
 * Integration test: accepting a completion in the middle of a word must
 * replace what was typed, not add the full name after it.
 *
 * Needs a `chordsketch-lsp` binary: run `cargo build -p chordsketch-lsp` first.
 */

import * as assert from "node:assert/strict";
import * as fs from "node:fs";
import * as os from "node:os";
import * as path from "node:path";
import * as vscode from "vscode";

import { activateExtension } from "./helpers.js";

const server = path.resolve(
  __dirname,
  "../../../../..",
  "target/debug",
  process.platform === "win32" ? "chordsketch-lsp.exe" : "chordsketch-lsp",
);

const sleep = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));

/** Opens a song holding `typed`, accepts the first suggestion and returns the text. */
async function complete(dir: string, name: string, typed: string): Promise<string> {
  const file = path.join(dir, `${name}.cho`);
  fs.writeFileSync(file, typed);
  const document = await vscode.workspace.openTextDocument(vscode.Uri.file(file));
  const editor = await vscode.window.showTextDocument(document);
  const end = new vscode.Position(0, typed.length);
  editor.selection = new vscode.Selection(end, end);

  // Wait until the language server answers for this document.
  const deadline = Date.now() + 30_000;
  for (;;) {
    const list = await vscode.commands.executeCommand<vscode.CompletionList>(
      "vscode.executeCompletionItemProvider",
      document.uri,
      end,
    );
    if (list.items.some((item) => item.kind !== vscode.CompletionItemKind.Text)) break;
    assert.ok(Date.now() < deadline, "the language server offered no completion");
    await sleep(200);
  }

  while (document.getText() === typed && Date.now() < deadline) {
    await vscode.commands.executeCommand("editor.action.triggerSuggest");
    await sleep(1_000);
    await vscode.commands.executeCommand("acceptSelectedSuggestion");
    await sleep(200);
  }
  const text = document.getText();
  await vscode.commands.executeCommand("workbench.action.revertAndCloseActiveEditor");
  return text;
}

suite("language server completion", () => {
  const config = () => vscode.workspace.getConfiguration("chordsketch.lsp");
  let dir: string;

  suiteSetup(async () => {
    assert.ok(fs.existsSync(server), "run `cargo build -p chordsketch-lsp` first");
    await activateExtension();
    await config().update("path", server, vscode.ConfigurationTarget.Global);
    dir = fs.mkdtempSync(path.join(os.tmpdir(), "chordsketch-completion-"));
  });

  suiteTeardown(async () => {
    await config().update("path", undefined, vscode.ConfigurationTarget.Global);
    if (dir) fs.rmSync(dir, { recursive: true, force: true });
  });

  test("replaces a partly typed directive name", async () => {
    assert.equal(await complete(dir, "open", "{start_of_"), "{start_of_abc");
    assert.equal(await complete(dir, "partial", "{start_of_ch"), "{start_of_chorus");
  });
});
