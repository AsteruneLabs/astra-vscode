import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const require = createRequire(import.meta.url);
const textmate = require("vscode-textmate");
const oniguruma = require("vscode-oniguruma");

const here = dirname(fileURLToPath(import.meta.url));
const wasm = readFileSync(join(dirname(require.resolve("vscode-oniguruma")), "onig.wasm")).buffer;
await oniguruma.loadWASM(wasm);
const registry = new textmate.Registry({
	onigLib: Promise.resolve({
		createOnigScanner: (patterns) => new oniguruma.OnigScanner(patterns),
		createOnigString: (text) => new oniguruma.OnigString(text),
	}),
	loadGrammar: async (scope) =>
		scope === "source.astra"
			? textmate.parseRawGrammar(readFileSync(join(here, "..", "syntaxes", "astra.tmLanguage.json"), "utf8"), "astra.json")
			: null,
});
const grammar = await registry.loadGrammar("source.astra");

function tokenize(source) {
	let stack = textmate.INITIAL;
	const out = [];
	for (const line of source.split("\n")) {
		const result = grammar.tokenizeLine(line, stack);
		for (const token of result.tokens) {
			out.push({ text: line.slice(token.startIndex, token.endIndex), scopes: token.scopes });
		}
		stack = result.ruleStack;
	}
	return out;
}

function scopesOf(tokens, text, skip = 0) {
	const found = tokens.filter((token) => token.text === text || token.text.trim() === text);
	assert.ok(found.length > skip, `no token ${JSON.stringify(text)} in ${JSON.stringify(tokens.map((t) => t.text))}`);
	return found[skip].scopes;
}

function expectScope(source, text, scope, skip = 0) {
	const scopes = scopesOf(tokenize(source), text, skip);
	assert.ok(
		scopes.some((candidate) => candidate.startsWith(scope)),
		`${JSON.stringify(text)} in ${JSON.stringify(source)}: wanted ${scope}, got ${scopes.join(" ")}`,
	);
}

function expectNoScope(source, text, scope) {
	const scopes = scopesOf(tokenize(source), text);
	assert.ok(!scopes.some((candidate) => candidate.startsWith(scope)), `${JSON.stringify(text)} has ${scope}`);
}

test("pipelines and try", () => {
	expectScope("local rows = snapshot.live |> Array.filter(keep)", "|>", "keyword.operator.pipeline.astra");
	expectScope("local project = try ProjectFile.decode(raw)", "try", "keyword.control.try.astra");
	expectScope("try buffers.flush()", "try", "keyword.control.try.astra");
	expectNoScope("local ok = Host.try(work)", "try", "keyword.control.try");
	expectNoScope("local try = 1", "try", "keyword.control.try");
});

test("opaque and exported types", () => {
	const source = "export opaque type TaskId = number";
	expectScope(source, "export", "storage.modifier.export.astra");
	expectScope(source, "opaque", "storage.modifier.opaque.astra");
	expectScope(source, "type", "storage.type.type.astra");
	expectScope(source, "TaskId", "entity.name.type.astra");
	expectScope("type Shape<T> = { sides: T }", "Shape", "entity.name.type.astra");
	expectScope("\tread dismiss: () -> (),", "read", "storage.modifier.access.astra");
	expectScope("\twrite toast: number,", "write", "storage.modifier.access.astra");
	expectNoScope("local read = file:read()", "read", "storage.modifier");
});

test("definition files", () => {
	const source = "declare class Part extends BasePart";
	expectScope(source, "Part", "entity.name.type.class.astra");
	expectScope(source, "BasePart", "entity.other.inherited-class.astra");
	expectScope("declare function print(...: any): ()", "print", "entity.name.function.astra");
});

test("functions, methods and attributes", () => {
	expectScope("function Studio.ui.open(name)", "open", "entity.name.function.astra");
	expectScope("function Panel:render()", "render", "entity.name.function.method.astra");
	expectScope("local function helper() end", "helper", "entity.name.function.astra");
	expectScope("@native function fast() end", "native", "entity.name.function.decorator.astra");
	expectScope("@[checked, deprecated] function old() end", "deprecated", "entity.name.function.decorator.astra");
	expectScope("part:Destroy()", "Destroy", "entity.name.function.method.call.astra");
	expectScope("const LIMIT = 10", "const", "storage.modifier.local.astra");
});

test("strings, interpolation and escapes", () => {
	expectScope("print(`hello {name}!`)", "name", "meta.template.expression.astra");
	expectScope("print(`a {x} b`)", "{", "punctuation.definition.template-expression.begin.astra");
	expectScope('local s = "tab\\there"', "\\t", "constant.character.escape.astra");
	expectScope("local s = [==[ ]] still ]==]", " ]] still ", "string.quoted.other.multiline.astra");
});

test("comments, docs and directives", () => {
	expectScope("--!strict", "strict", "keyword.other.directive.astra");
	expectScope("--- @param name the thing", "@param", "storage.type.class.doc.astra");
	expectScope("--- Returns `nil` when gone", "`nil`", "markup.inline.raw.doc.astra");
	expectScope("--[[ block\ncomment ]] local x", "comment", "comment.block.astra");
	expectScope("--[[ block\ncomment ]] local x", "local", "storage.modifier.local.astra");
});

test("numbers and literals", () => {
	expectScope("local n = 0xFF_FF", "0xFF_FF", "constant.numeric.hex.astra");
	expectScope("local n = 0b1010", "0b1010", "constant.numeric.binary.astra");
	expectScope("local n = 1_000.5e-3", "1_000.5e-3", "constant.numeric.decimal.astra");
	expectScope("if x == nil then", "nil", "constant.language.nil.astra");
	expectScope("local v = x :: number", "::", "keyword.operator.cast.astra");
	expectScope("x //= 2", "//=", "keyword.operator.assignment.compound.astra");
	expectScope("for _, v in pairs(t) do continue end", "continue", "keyword.control.flow.astra");
	expectNoScope("local continue = 1", "continue", "keyword.control");
});
