import * as fs from "node:fs";
import * as os from "node:os";
import * as path from "node:path";
import * as vscode from "vscode";
import {
	LanguageClient,
	type LanguageClientOptions,
	RevealOutputChannelOn,
	type ServerOptions,
	State,
} from "vscode-languageclient/node";

interface ProjectInfo {
	name: string;
	kind: "game" | "engine" | "folder";
	root: string;
	documents: number;
}

interface Status {
	state: "loading" | "ready";
	projects: ProjectInfo[];
	milliseconds?: number;
	engine?: string;
}

let client: LanguageClient | undefined;
let status: vscode.StatusBarItem;
let output: vscode.OutputChannel;
let lastStatus: Status | undefined;
let lastChecked: { documents: number; milliseconds: number } | undefined;
let watchers: vscode.Disposable[] = [];

const BUILTIN_SCHEME = "astra-builtin";

function expand(file: string): string {
	if (file === "~" || file.startsWith("~/")) {
		return path.join(os.homedir(), file.slice(1));
	}
	return file;
}

function config() {
	return vscode.workspace.getConfiguration("astra");
}

function projectFolders(): string[] {
	const folders = config().get<string[]>("projects", []).map(expand);
	const engine = expand(config().get<string>("enginePath", ""));
	if (engine) {
		folders.unshift(engine);
	}
	return folders.filter((folder) => folder && fs.existsSync(folder));
}

function serverPath(context: vscode.ExtensionContext): string {
	const exe = process.platform === "win32" ? "astra-ls.exe" : "astra-ls";
	const configured = expand(config().get<string>("server.path", ""));
	if (configured) {
		return configured;
	}
	const candidates = [
		context.asAbsolutePath(path.join("server", exe)),
		context.asAbsolutePath(path.join("..", "..", "target", "release", exe)),
		context.asAbsolutePath(path.join("..", "..", "target", "debug", exe)),
	];
	const found = candidates.find((candidate) => fs.existsSync(candidate));
	if (found && process.platform !== "win32") {
		// VSIX packaging can strip the executable bit on Unix.
		try {
			fs.accessSync(found, fs.constants.X_OK);
		} catch {
			fs.chmodSync(found, 0o755);
		}
	}
	return found ?? exe;
}

function describe(project: ProjectInfo): string {
	const kind = { game: "Game", engine: "Studio program", folder: "Folder" }[project.kind];
	return `${kind} · ${project.documents} scripts`;
}

function showStatus() {
	if (!lastStatus) {
		status.text = "$(loading~spin) Astra";
		status.tooltip = "Starting the Astra language server…";
		return;
	}
	if (lastStatus.state === "loading") {
		status.text = "$(loading~spin) Astra";
		status.tooltip = "Reading the projects…";
		return;
	}
	const scripts = lastStatus.projects.reduce((sum, project) => sum + project.documents, 0);
	const studio = lastStatus.projects.some((project) => project.kind === "engine");
	status.text = `$(symbol-namespace) Astra${studio ? " · Studio" : ""}`;
	const tooltip = new vscode.MarkdownString(undefined, true);
	tooltip.appendMarkdown(`**Astra** — ${lastStatus.projects.length} projects, ${scripts} scripts\n\n`);
	for (const project of lastStatus.projects) {
		tooltip.appendMarkdown(`- **${project.name}** — ${describe(project)}\n`);
	}
	if (lastChecked) {
		tooltip.appendMarkdown(
			`\nChecked ${lastChecked.documents} scripts in ${(lastChecked.milliseconds / 1000).toFixed(1)} s`,
		);
	}
	tooltip.appendMarkdown("\n\n_Click for the projects._");
	status.tooltip = tooltip;
}

function fileWatchers(): vscode.FileSystemWatcher[] {
	const pattern = "**/{*.astra,asterune.json,package.json,sourcemap.json,modules.json}";
	const list = [vscode.workspace.createFileSystemWatcher(pattern)];
	for (const folder of projectFolders()) {
		const inside = (vscode.workspace.workspaceFolders ?? []).some((workspace) =>
			folder.startsWith(workspace.uri.fsPath),
		);
		if (!inside) {
			list.push(
				vscode.workspace.createFileSystemWatcher(new vscode.RelativePattern(vscode.Uri.file(folder), pattern)),
			);
		}
	}
	return list;
}

async function start(context: vscode.ExtensionContext) {
	const command = serverPath(context);
	const serverOptions: ServerOptions = {
		run: { command, args: [] },
		debug: { command, args: [] },
	};
	for (const watcher of watchers) {
		watcher.dispose();
	}
	const fileEvents = fileWatchers();
	watchers = fileEvents;
	const clientOptions: LanguageClientOptions = {
		documentSelector: [{ scheme: "file", language: "astra" }],
		synchronize: { fileEvents },
		outputChannel: output,
		revealOutputChannelOn: RevealOutputChannelOn.Never,
		initializationOptions: {
			projects: projectFolders(),
			definitionFiles: config().get<string[]>("definitionFiles", []).map(expand),
			workspaceDiagnostics: config().get<boolean>("diagnostics.workspace", true),
			inlayHints: config().get<boolean>("inlayHints.types", true),
		},
		markdown: { isTrusted: false, supportHtml: false },
	};
	client = new LanguageClient("astra", "Astra", serverOptions, clientOptions);
	client.onDidChangeState((change) => {
		if (change.newState === State.Stopped) {
			status.text = "$(error) Astra";
			status.tooltip = "The Astra language server stopped. Click for its output.";
		}
	});
	lastStatus = undefined;
	lastChecked = undefined;
	showStatus();
	try {
		await client.start();
	} catch (error) {
		const message = error instanceof Error ? error.message : String(error);
		const pick = await vscode.window.showErrorMessage(
			`Astra: could not start the language server (${command}): ${message}`,
			"Set the server path",
			"Show output",
		);
		if (pick === "Set the server path") {
			await vscode.commands.executeCommand("workbench.action.openSettings", "astra.server.path");
		} else if (pick === "Show output") {
			output.show();
		}
		return;
	}
	client.onNotification("astra/status", (params: Status) => {
		lastStatus = params;
		showStatus();
	});
	client.onNotification("astra/checked", (params: { documents: number; milliseconds: number }) => {
		lastChecked = params;
		showStatus();
	});
}

async function stop() {
	if (client) {
		const running = client;
		client = undefined;
		await running.stop().catch(() => undefined);
	}
}

async function restart(context: vscode.ExtensionContext) {
	await stop();
	await start(context);
}

async function showProjects() {
	if (!lastStatus || lastStatus.projects.length === 0) {
		const pick = await vscode.window.showInformationMessage(
			"Astra: no projects are loaded. Open a folder with .astra files, or add one.",
			"Add project folder…",
		);
		if (pick) {
			await vscode.commands.executeCommand("astra.addProject");
		}
		return;
	}
	const items = lastStatus.projects.map((project) => ({
		label: project.name,
		description: describe(project),
		detail: project.root,
		root: project.root,
	}));
	const pick = await vscode.window.showQuickPick(items, {
		title: "Astra projects",
		placeHolder: "Reveal a project's folder",
	});
	if (pick) {
		await vscode.commands.executeCommand("revealFileInOS", vscode.Uri.file(pick.root));
	}
}

async function addProject() {
	const picked = await vscode.window.showOpenDialog({
		canSelectFolders: true,
		canSelectFiles: false,
		canSelectMany: true,
		openLabel: "Load as Astra project",
		title: "A game, a plugin, or an Asterune engine checkout",
	});
	if (!picked || picked.length === 0) {
		return;
	}
	const current = config().get<string[]>("projects", []);
	const added = picked.map((uri) => uri.fsPath).filter((folder) => !current.includes(folder));
	if (added.length === 0) {
		return;
	}
	const target = vscode.workspace.workspaceFolders
		? vscode.ConfigurationTarget.Workspace
		: vscode.ConfigurationTarget.Global;
	await config().update("projects", [...current, ...added], target);
}

class BuiltinProvider implements vscode.TextDocumentContentProvider {
	async provideTextDocumentContent(uri: vscode.Uri): Promise<string> {
		if (!client) {
			return "-- The Astra language server is not running.";
		}
		const file = uri.path.replace(/^\//, "");
		const answer = await client.sendRequest<{ text: string } | null>("astra/builtinSource", { file });
		return answer?.text ?? `-- No definition file ${file}.`;
	}
}

export async function activate(context: vscode.ExtensionContext) {
	output = vscode.window.createOutputChannel("Astra", { log: true });
	status = vscode.window.createStatusBarItem("astra.status", vscode.StatusBarAlignment.Right, 100);
	status.name = "Astra";
	status.command = "astra.showProjects";
	status.show();
	context.subscriptions.push(
		output,
		status,
		vscode.workspace.registerTextDocumentContentProvider(BUILTIN_SCHEME, new BuiltinProvider()),
		vscode.commands.registerCommand("astra.restartServer", () => restart(context)),
		vscode.commands.registerCommand("astra.showProjects", showProjects),
		vscode.commands.registerCommand("astra.addProject", addProject),
		vscode.commands.registerCommand("astra.showOutput", () => output.show()),
		vscode.commands.registerCommand("astra.openEngineApi", async () => {
			const document = await vscode.workspace.openTextDocument(
				vscode.Uri.parse(`${BUILTIN_SCHEME}:/engine-api.d.astra`),
			);
			await vscode.window.showTextDocument(document, { preview: true });
		}),
		vscode.workspace.onDidChangeConfiguration((event) => {
			const restartFor = [
				"astra.projects",
				"astra.enginePath",
				"astra.definitionFiles",
				"astra.diagnostics.workspace",
				"astra.inlayHints.types",
				"astra.server.path",
			];
			if (restartFor.some((key) => event.affectsConfiguration(key))) {
				void restart(context);
			}
		}),
		{ dispose: () => void stop() },
	);
	await start(context);
}

export async function deactivate() {
	for (const watcher of watchers) {
		watcher.dispose();
	}
	await stop();
}
