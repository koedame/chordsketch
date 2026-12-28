/**
 * Integration test: a capo change made from the preview after the song
 * was closed and reopened must apply to the reopened document.
 *
 * The panel is driven through `createPreviewSerializer` with a stand-in
 * WebView panel, because a test cannot click inside a real WebView.
 */

import * as assert from "node:assert/strict";
import * as fs from "node:fs";
import * as os from "node:os";
import * as path from "node:path";
import * as vscode from "vscode";

import { activateExtension } from "./helpers.js";

async function waitFor(condition: () => boolean, what: string): Promise<void> {
  const deadline = Date.now() + 20_000;
  while (!condition()) {
    assert.ok(Date.now() < deadline, `timed out waiting for ${what}`);
    await new Promise((resolve) => setTimeout(resolve, 50));
  }
}

suite("preview capo edit", () => {
  test("keeps later edits when the song was closed and reopened", async () => {
    await activateExtension();
    const extensionModule = require(
      path.resolve(__dirname, "..", "..", "..", "dist", "extension.js"),
    );
    const extension = vscode.extensions.getExtension("koedame.chordsketch")!;
    const serializer: vscode.WebviewPanelSerializer = extensionModule.createPreviewSerializer({
      extensionUri: extension.extensionUri,
      subscriptions: [],
    });

    const dir = fs.mkdtempSync(path.join(os.tmpdir(), "chordsketch-capo-"));
    const file = path.join(dir, "song.cho");
    fs.writeFileSync(file, "{title: Old}\n{capo: 1}\n[C]old\n");
    const uri = vscode.Uri.file(file);

    let send: ((message: unknown) => void) | undefined;
    const panel = {
      webview: {
        options: {},
        html: "",
        cspSource: "test:",
        asWebviewUri: (value: vscode.Uri) => value,
        onDidReceiveMessage: (handler: (message: unknown) => void) => {
          send = handler;
          return { dispose() {} };
        },
        postMessage: async () => true,
      },
      onDidDispose: () => ({ dispose() {} }),
      reveal() {},
      dispose() {},
    } as unknown as vscode.WebviewPanel;

    await serializer.deserializeWebviewPanel(panel, { documentUri: uri.toString() });
    const opened = await vscode.workspace.openTextDocument(uri);

    // Close the document the panel was opened with, then change the song.
    const remove = new vscode.WorkspaceEdit();
    remove.deleteFile(uri);
    assert.ok(await vscode.workspace.applyEdit(remove));
    await waitFor(() => opened.isClosed, "the first document to close");
    fs.mkdirSync(dir, { recursive: true });
    fs.writeFileSync(file, "{title: New}\n{capo: 1}\n[C]new line\n[D]another\n");
    const reopened = await vscode.workspace.openTextDocument(uri);
    assert.notStrictEqual(reopened, opened);

    send!({ type: "edit-capo", capo: 3 });
    await waitFor(() => reopened.isDirty, "the capo edit");

    assert.equal(
      reopened.getText(),
      "{title: New}\n{capo: 3}\n[C]new line\n[D]another\n",
    );
    await vscode.window.showTextDocument(reopened);
    await vscode.commands.executeCommand("workbench.action.revertAndCloseActiveEditor");
    fs.rmSync(dir, { recursive: true, force: true });
  });
});
