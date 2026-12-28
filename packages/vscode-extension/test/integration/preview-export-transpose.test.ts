/**
 * Integration test: "Export As…" writes the song in the key the preview
 * is showing. The preview is a real WebView; only the pickers are
 * stubbed, because a test cannot answer them.
 */

import * as assert from "node:assert/strict";
import * as fs from "node:fs";
import * as os from "node:os";
import * as path from "node:path";
import * as vscode from "vscode";

import { activateExtension } from "./helpers.js";

/** Runs `convertTo` as plain text and returns what was written. */
async function exportText(target: string): Promise<string> {
  const window = vscode.window as unknown as Record<string, unknown>;
  const original = {
    showQuickPick: window.showQuickPick,
    showSaveDialog: window.showSaveDialog,
    showInformationMessage: window.showInformationMessage,
  };
  window.showQuickPick = async () => "Plain text";
  window.showSaveDialog = async () => vscode.Uri.file(target);
  window.showInformationMessage = async () => undefined;
  try {
    await vscode.commands.executeCommand("chordsketch.convertTo");
  } finally {
    Object.assign(window, original);
  }
  return fs.readFileSync(target, "utf-8");
}

/** Exports until the output matches, as the WebView answers asynchronously. */
async function exportUntil(target: string, expected: RegExp): Promise<string> {
  const deadline = Date.now() + 30_000;
  let output = await exportText(target);
  while (!expected.test(output) && Date.now() < deadline) {
    await new Promise((resolve) => setTimeout(resolve, 200));
    output = await exportText(target);
  }
  return output;
}

suite("export while the preview is transposed", () => {
  test("writes the transposed key, and the written key once the preview is closed", async function () {
    // Loads a real WebView and polls it.
    this.timeout(180_000);
    await activateExtension();
    await vscode.commands.executeCommand("workbench.action.closeAllEditors");

    const dir = fs.mkdtempSync(path.join(os.tmpdir(), "chordsketch-export-"));
    const file = path.join(dir, "song.cho");
    const target = path.join(dir, "song.txt");
    fs.writeFileSync(file, "{title: Song}\n[C]one\n");
    const document = await vscode.workspace.openTextDocument(vscode.Uri.file(file));
    await vscode.window.showTextDocument(document, vscode.ViewColumn.One);

    await vscode.commands.executeCommand("chordsketch.openPreviewToSide");
    // The preview takes the focus; the commands act on the text editor.
    await vscode.window.showTextDocument(document, vscode.ViewColumn.One);
    // Give the WebView time to start listening for transpose messages.
    await new Promise((resolve) => setTimeout(resolve, 5_000));
    await vscode.commands.executeCommand("chordsketch.transposeUp");
    await vscode.commands.executeCommand("chordsketch.transposeUp");

    assert.match(await exportUntil(target, /^D\b/m), /^D\b/m);

    await vscode.commands.executeCommand("workbench.action.closeAllEditors");
    await vscode.window.showTextDocument(document, vscode.ViewColumn.One);
    assert.match(await exportUntil(target, /^C\b/m), /^C\b/m);

    await vscode.commands.executeCommand("workbench.action.closeAllEditors");
    fs.rmSync(dir, { recursive: true, force: true });
  });
});
