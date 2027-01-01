import json
import pathlib

IDENT = r"[A-Za-z_][A-Za-z0-9_]*"
# Lookahead matching tokens that can follow the contextual `try` keyword.
TRY_NEXT = r"(?=[ \t]+(?:[A-Za-z_0-9\"'`{(\[#-]|\.\.\.))"

def capture(*names):
    return {str(index + 1): {"name": name} for index, name in enumerate(names) if name}

repository = {
    "shebang": {
        "match": r"\A(#!).*$",
        "name": "comment.line.shebang.astra",
    },
    "directive": {
        "match": r"^(--!)(strict|nonstrict|nocheck|native|optimize(?:\s+\d)?)\s*$",
        "captures": capture("punctuation.definition.directive.astra", "keyword.other.directive.astra"),
        "name": "meta.directive.astra",
    },
    "comments": {
        "patterns": [
            {
                "begin": r"--\[(=*)\[",
                "end": r"\]\1\]",
                "name": "comment.block.astra",
                "beginCaptures": {"0": {"name": "punctuation.definition.comment.begin.astra"}},
                "endCaptures": {"0": {"name": "punctuation.definition.comment.end.astra"}},
            },
            {
                "begin": r"---(?!-)",
                "end": r"$",
                "name": "comment.line.documentation.astra",
                "beginCaptures": {"0": {"name": "punctuation.definition.comment.astra"}},
                "patterns": [
                    {
                        "match": r"(@[A-Za-z_]+)\b(?:\s+(" + IDENT + r"))?",
                        "captures": capture("storage.type.class.doc.astra", "variable.parameter.doc.astra"),
                    },
                    {"match": r"`[^`]*`", "name": "markup.inline.raw.doc.astra"},
                ],
            },
            {
                "begin": r"--",
                "end": r"$",
                "name": "comment.line.double-dash.astra",
                "beginCaptures": {"0": {"name": "punctuation.definition.comment.astra"}},
                "patterns": [{"match": r"\b(TODO|FIXME|XXX|HACK|NOTE)\b", "name": "keyword.other.todo.astra"}],
            },
        ]
    },
    "escapes": {
        "patterns": [
            {"match": r"\\(?:[abfnrtvz\\\"'`{}\n]|x\h{2}|\d{1,3}|u\{\h+\})", "name": "constant.character.escape.astra"},
            {"match": r"\\.", "name": "invalid.illegal.escape.astra"},
        ]
    },
    "strings": {
        "patterns": [
            {
                "begin": r"\[(=*)\[",
                "end": r"\]\1\]",
                "name": "string.quoted.other.multiline.astra",
                "beginCaptures": {"0": {"name": "punctuation.definition.string.begin.astra"}},
                "endCaptures": {"0": {"name": "punctuation.definition.string.end.astra"}},
            },
            {
                "begin": "\"",
                "end": "\"|$",
                "name": "string.quoted.double.astra",
                "beginCaptures": {"0": {"name": "punctuation.definition.string.begin.astra"}},
                "endCaptures": {"0": {"name": "punctuation.definition.string.end.astra"}},
                "patterns": [{"include": "#escapes"}],
            },
            {
                "begin": "'",
                "end": "'|$",
                "name": "string.quoted.single.astra",
                "beginCaptures": {"0": {"name": "punctuation.definition.string.begin.astra"}},
                "endCaptures": {"0": {"name": "punctuation.definition.string.end.astra"}},
                "patterns": [{"include": "#escapes"}],
            },
            {
                "begin": "`",
                "end": "`",
                "name": "string.interpolated.astra",
                "beginCaptures": {"0": {"name": "punctuation.definition.string.begin.astra"}},
                "endCaptures": {"0": {"name": "punctuation.definition.string.end.astra"}},
                "patterns": [
                    {"include": "#escapes"},
                    {
                        "begin": r"\{",
                        "end": r"\}",
                        "name": "meta.template.expression.astra",
                        "contentName": "meta.embedded.line.astra",
                        "beginCaptures": {"0": {"name": "punctuation.definition.template-expression.begin.astra"}},
                        "endCaptures": {"0": {"name": "punctuation.definition.template-expression.end.astra"}},
                        "patterns": [{"include": "#expression"}],
                    },
                ],
            },
        ]
    },
    "numbers": {
        "patterns": [
            {"match": r"\b0[xX][0-9A-Fa-f_]+\b", "name": "constant.numeric.hex.astra"},
            {"match": r"\b0[bB][01_]+\b", "name": "constant.numeric.binary.astra"},
            {
                "match": r"(?:\b\d[\d_]*(?:\.[\d_]*)?|(?<![\w.])\.\d[\d_]*)(?:[eE][+-]?\d[\d_]*)?\b",
                "name": "constant.numeric.decimal.astra",
            },
        ]
    },
    "attributes": {
        "patterns": [
            {
                "begin": r"(@)(\[)",
                "end": r"\]",
                "beginCaptures": capture("punctuation.definition.attribute.astra", "punctuation.definition.attribute.begin.astra"),
                "endCaptures": {"0": {"name": "punctuation.definition.attribute.end.astra"}},
                "name": "meta.attribute.astra",
                "patterns": [
                    {"match": IDENT, "name": "entity.name.function.decorator.astra"},
                    {"include": "#strings"},
                    {"include": "#numbers"},
                ],
            },
            {
                "match": r"(@)(" + IDENT + r")",
                "captures": capture("punctuation.definition.attribute.astra", "entity.name.function.decorator.astra"),
                "name": "meta.attribute.astra",
            },
        ]
    },
    "type-declaration": {
        "patterns": [
            {
                "match": r"^\s*(?:(export)\s+)?(?:(opaque)\s+)?(type)\s+(?:(function)\s+)?(" + IDENT + r")",
                "captures": capture(
                    "storage.modifier.export.astra",
                    "storage.modifier.opaque.astra",
                    "storage.type.type.astra",
                    "storage.type.function.astra",
                    "entity.name.type.astra",
                ),
            },
            {
                "match": r"^\s*(declare)\s+(?:(extern)\s+)?(class|type)\s+(" + IDENT + r")(?:\s+(extends)\s+(" + IDENT + r"))?",
                "captures": capture(
                    "storage.modifier.declare.astra",
                    "storage.modifier.extern.astra",
                    "storage.type.class.astra",
                    "entity.name.type.class.astra",
                    "storage.modifier.extends.astra",
                    "entity.other.inherited-class.astra",
                ),
            },
            {
                "match": r"^\s*(declare)\s+(function)\s+(" + IDENT + r")",
                "captures": capture("storage.modifier.declare.astra", "storage.type.function.astra", "entity.name.function.astra"),
            },
            {
                "match": r"^\s*(declare)\s+(" + IDENT + r")\s*(?=:)",
                "captures": capture("storage.modifier.declare.astra", "variable.other.global.astra"),
            },
        ]
    },
    "function-definition": {
        "patterns": [
            {
                "match": r"\b(?:(local|export)\s+)?(function)\s+((?:" + IDENT + r"\s*\.\s*)*)(" + IDENT + r")(?:\s*(:)\s*(" + IDENT + r"))?",
                "captures": {
                    "1": {"name": "storage.modifier.local.astra"},
                    "2": {"name": "storage.type.function.astra"},
                    "3": {"name": "entity.name.namespace.astra", "patterns": [{"match": r"\.", "name": "punctuation.accessor.astra"}]},
                    "4": {"name": "entity.name.function.astra"},
                    "5": {"name": "punctuation.accessor.method.astra"},
                    "6": {"name": "entity.name.function.method.astra"},
                },
            },
            {"match": r"\bfunction\b", "name": "storage.type.function.astra"},
        ]
    },
    "keywords": {
        "patterns": [
            {"match": r"\b(local|const)\b", "name": "storage.modifier.local.astra"},
            {"match": r"\b(read|write)\b(?=[ \t]+[A-Za-z_][A-Za-z0-9_]*[ \t]*:)", "name": "storage.modifier.access.astra"},
            {"match": r"\b(export)\b(?=\s+(?:type|opaque|const|function)\b)", "name": "storage.modifier.export.astra"},
            {"match": r"\b(if|then|else|elseif|end|for|in|do|while|repeat|until)\b", "name": "keyword.control.astra"},
            {"match": r"\b(return|break)\b", "name": "keyword.control.flow.astra"},
            {"match": r"\b(continue)\b(?=\s*(?:$|--|;|\bend\b|\belse))", "name": "keyword.control.flow.astra"},
            {"match": r"(?<![.:])\b(try)\b" + TRY_NEXT, "name": "keyword.control.try.astra"},
            {"match": r"\b(and|or|not)\b", "name": "keyword.operator.logical.astra"},
            {"match": r"\b(nil)\b", "name": "constant.language.nil.astra"},
            {"match": r"\b(true|false)\b", "name": "constant.language.boolean.astra"},
            {"match": r"\.\.\.", "name": "constant.language.vararg.astra"},
            {"match": r"\b(self)\b", "name": "variable.language.self.astra"},
        ]
    },
    "operators": {
        "patterns": [
            {"match": r"\|>", "name": "keyword.operator.pipeline.astra"},
            {"match": r"::", "name": "keyword.operator.cast.astra"},
            {"match": r"->", "name": "keyword.operator.arrow.astra"},
            {"match": r"\.\.=?", "name": "keyword.operator.concatenation.astra"},
            {"match": r"(?://|[+\-*/%^])=", "name": "keyword.operator.assignment.compound.astra"},
            {"match": r"==|~=|<=|>=|<|>", "name": "keyword.operator.comparison.astra"},
            {"match": r"//|[+\-*/%^]", "name": "keyword.operator.arithmetic.astra"},
            {"match": r"#", "name": "keyword.operator.length.astra"},
            {"match": r"=", "name": "keyword.operator.assignment.astra"},
            {"match": r"[&|?]", "name": "keyword.operator.type.astra"},
        ]
    },
    "builtins": {
        "patterns": [
            {
                "match": r"(?<![.:])\b(math|string|table|coroutine|bit32|utf8|os|debug|buffer|vector|task|json)\b(?=\s*[.:])",
                "name": "support.class.library.astra",
            },
            {
                "match": r"(?<![.:])\b(print|warn|error|assert|type|typeof|tostring|tonumber|pairs|ipairs|next|select|pcall|xpcall|require|setmetatable|getmetatable|rawget|rawset|rawequal|rawlen|unpack|collectgarbage|gcinfo|newproxy)\b(?=\s*[(\"'`{]|\s*\[\[)",
                "name": "support.function.builtin.astra",
            },
            {
                "match": r"(?<![.:])\b(game|script|world|shared|_G|_VERSION|Enum|Instance|Entities|Entity|System)\b",
                "name": "support.variable.global.astra",
            },
        ]
    },
    "calls": {
        "patterns": [
            {
                "match": r"(:)\s*(" + IDENT + r")\s*(?=[(\"'`{]|\[\[)",
                "captures": capture("punctuation.accessor.method.astra", "entity.name.function.method.call.astra"),
            },
            {
                "match": r"(?<![\w])(" + IDENT + r")\s*(?=[(\"'`{]|\[\[)",
                "captures": capture("entity.name.function.call.astra"),
            },
        ]
    },
    "members": {
        "patterns": [
            {
                "match": r"(\.)\s*(" + IDENT + r")",
                "captures": capture("punctuation.accessor.astra", "variable.other.property.astra"),
            },
        ]
    },
    "constants": {
        "match": r"\b[A-Z][A-Z0-9_]*[A-Z0-9]\b",
        "name": "variable.other.constant.astra",
    },
    "punctuation": {
        "patterns": [
            {"match": r"[,;]", "name": "punctuation.separator.astra"},
            {"match": r"[()]", "name": "punctuation.brackets.round.astra"},
            {"match": r"[\[\]]", "name": "punctuation.brackets.square.astra"},
            {"match": r"[{}]", "name": "punctuation.brackets.curly.astra"},
            {"match": r":", "name": "punctuation.separator.type.astra"},
        ]
    },
    "expression": {
        "patterns": [
            {"include": "#comments"},
            {"include": "#strings"},
            {"include": "#numbers"},
            {"include": "#attributes"},
            {"include": "#type-declaration"},
            {"include": "#function-definition"},
            {"include": "#keywords"},
            {"include": "#builtins"},
            {"include": "#calls"},
            {"include": "#members"},
            {"include": "#operators"},
            {"include": "#constants"},
            {"include": "#punctuation"},
        ]
    },
}

grammar = {
    "$schema": "https://raw.githubusercontent.com/martinring/tmlanguage/master/tmlanguage.json",
    "name": "Astra",
    "scopeName": "source.astra",
    "fileTypes": ["astra"],
    "patterns": [
        {"include": "#shebang"},
        {"include": "#directive"},
        {"include": "#expression"},
    ],
    "repository": repository,
}

out = pathlib.Path(__file__).resolve().parent.parent / "syntaxes" / "astra.tmLanguage.json"
out.write_text(json.dumps(grammar, indent="\t") + "\n")
print(f"wrote {out}")
