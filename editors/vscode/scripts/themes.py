"""Generates themes/asterune-{dark,light}-color-theme.json.

Synced from engine/assets/studio/features/editor/EditorTheme.astra (SYNTAX)
and engine/assets/scripts/core/ui/Tokens.astra (Ink/Paper palettes).
"""
import json
import pathlib

SYNTAX = {
    "dark": {
        "keyword": "#B8B1FA", "literal": "#FF9E7A", "operator": "#B1ACCA", "punctuation": "#8A85AB",
        "number": "#F2A160", "string": "#F2B47E", "comment": "#7A759E", "docComment": "#8A85B8",
        "local": "#EDEAF8", "parameter": "#F5C2A8", "selfName": "#F08BB8", "function": "#8FD3E8",
        "global": "#7EE0E0", "library": "#7EE0E0", "property": "#A9CCE6", "method": "#8FD3E8",
        "event": "#F4A6E0", "field": "#D6D2E8", "type": "#9BE0B0", "class": "#9BE0B0",
        "enumItem": "#8FE3C8", "child": "#9EE6A8", "constant": "#F2A160", "unresolved": "#FF8A8A",
        "plain": "#EDEAF8",
    },
    "light": {
        "keyword": "#4B3FC4", "literal": "#B5481F", "operator": "#47435F", "punctuation": "#625D80",
        "number": "#B85A16", "string": "#9C4A12", "comment": "#7B7597", "docComment": "#6A6590",
        "local": "#15122A", "parameter": "#8C4A2F", "selfName": "#A3346A", "function": "#1D6A85",
        "global": "#106E6E", "library": "#106E6E", "property": "#1F5F85", "method": "#1D6A85",
        "event": "#9A3A86", "field": "#2B2745", "type": "#2B7A4B", "class": "#2B7A4B",
        "enumItem": "#1C7A5E", "child": "#2E7D3A", "constant": "#B85A16", "unresolved": "#C4323A",
        "plain": "#15122A",
    },
}

PALETTE = {
    "dark": {
        "ground": "#0D0B17", "band": "#13101F", "panel": "#171425", "raised": "#1E1B2E", "hover": "#221E34",
        "sunken": "#09080F", "control": "#2C2842", "line": "#26223A", "lineStrong": "#3A3554",
        "text": "#EDEAF8", "textSoft": "#D6D2E8", "textMuted": "#B1ACCA", "textSubtle": "#8A85AB",
        "icon": "#B8B3D0", "danger": "#F2737A", "warning": "#F2C14E", "success": "#7BD88F",
        "accent": "#B8B1FA", "action": "#7C6CF0", "actionInk": "#FFFFFF",
    },
    "light": {
        "ground": "#E4E1F2", "band": "#EDEBF8", "panel": "#F7F6FD", "raised": "#FFFFFF", "hover": "#ECE9F7",
        "sunken": "#FFFFFF", "control": "#D3CEE6", "line": "#DCD8EC", "lineStrong": "#BAB3D6",
        "text": "#15122A", "textSoft": "#2B2745", "textMuted": "#47435F", "textSubtle": "#625D80",
        "icon": "#4A4566", "danger": "#C4323A", "warning": "#9A6400", "success": "#2B8A3E",
        "accent": "#4B3FC4", "action": "#5B4BD6", "actionInk": "#FFFFFF",
    },
}


def mix(a, b, t):
    pa = [int(a[i:i + 2], 16) for i in (1, 3, 5)]
    pb = [int(b[i:i + 2], 16) for i in (1, 3, 5)]
    return "#" + "".join(f"{round(x + (y - x) * t):02X}" for x, y in zip(pa, pb))


def alpha(color, a):
    return color + f"{round(a * 255):02X}"


def theme(look):
    s, c = SYNTAX[look], PALETTE[look]
    light = look == "light"
    canvas = c["raised"] if light else mix(c["ground"], c["panel"], 0.5)
    current_line = mix(canvas, c["hover"] if light else c["raised"], 0.7)
    selection = mix(c["action"], canvas, 0.72 if light else 0.45)
    colors = {
        "focusBorder": alpha(c["accent"], 0.6),
        "foreground": c["textSoft"],
        "descriptionForeground": c["textSubtle"],
        "errorForeground": c["danger"],
        "icon.foreground": c["icon"],
        "widget.border": c["line"],
        "widget.shadow": "#00000040" if not light else "#281E5022",
        "selection.background": alpha(c["action"], 0.4),
        "textLink.foreground": c["accent"],
        "textLink.activeForeground": c["accent"],
        "textCodeBlock.background": c["sunken"],
        "textPreformat.foreground": s["string"],
        "editor.background": canvas,
        "editor.foreground": s["plain"],
        "editorLineNumber.foreground": c["textSubtle"],
        "editorLineNumber.activeForeground": c["textSoft"],
        "editorCursor.foreground": c["accent"],
        "editor.lineHighlightBackground": current_line,
        "editor.lineHighlightBorder": current_line,
        "editor.selectionBackground": selection,
        "editor.inactiveSelectionBackground": mix(c["lineStrong"], canvas, 0.35),
        "editor.selectionHighlightBackground": alpha(c["lineStrong"], 0.6),
        "editor.wordHighlightBackground": mix(c["lineStrong"], canvas, 0.15),
        "editor.wordHighlightStrongBackground": mix(c["warning"], canvas, 0.75),
        "editor.findMatchBackground": mix(c["warning"], canvas, 0.35),
        "editor.findMatchHighlightBackground": mix(c["warning"], canvas, 0.7),
        "editorBracketMatch.background": alpha(c["accent"], 0.18),
        "editorBracketMatch.border": alpha(c["accent"], 0.6),
        "editorBracketHighlight.foreground1": s["keyword"],
        "editorBracketHighlight.foreground2": s["function"],
        "editorBracketHighlight.foreground3": s["string"],
        "editorIndentGuide.background1": c["line"],
        "editorIndentGuide.activeBackground1": c["lineStrong"],
        "editorWhitespace.foreground": mix(c["textSubtle"], canvas, 0.5),
        "editorRuler.foreground": mix(canvas, c["line"], 0.5),
        "editorError.foreground": c["danger"],
        "editorWarning.foreground": c["warning"],
        "editorInfo.foreground": c["accent"],
        "editorHint.foreground": c["textSubtle"],
        "editorInlayHint.foreground": c["textSubtle"],
        "editorInlayHint.background": alpha(c["control"], 0.35),
        "editorInlayHint.typeForeground": c["textSubtle"],
        "editorCodeLens.foreground": c["textSubtle"],
        "editorGutter.background": canvas,
        "editorGutter.foldingControlForeground": c["textSubtle"],
        "editorWidget.background": c["panel"],
        "editorWidget.border": c["line"],
        "editorSuggestWidget.background": c["panel"],
        "editorSuggestWidget.border": c["line"],
        "editorSuggestWidget.selectedBackground": c["hover"],
        "editorSuggestWidget.highlightForeground": c["accent"],
        "editorSuggestWidget.focusHighlightForeground": c["accent"],
        "editorHoverWidget.background": c["panel"],
        "editorHoverWidget.border": c["line"],
        "editorOverviewRuler.border": "#00000000",
        "editorOverviewRuler.errorForeground": c["danger"],
        "editorOverviewRuler.warningForeground": c["warning"],
        "scrollbarSlider.background": alpha(c["lineStrong"], 0.5),
        "scrollbarSlider.hoverBackground": alpha(c["textSubtle"], 0.5),
        "scrollbarSlider.activeBackground": alpha(c["textSubtle"], 0.7),
        "editorGroupHeader.tabsBackground": c["band"],
        "editorGroupHeader.tabsBorder": c["line"],
        "editorGroup.border": c["line"],
        "tab.activeBackground": canvas,
        "tab.activeForeground": c["text"],
        "tab.inactiveBackground": c["band"],
        "tab.inactiveForeground": c["textSubtle"],
        "tab.border": c["line"],
        "tab.activeBorderTop": c["accent"],
        "tab.hoverBackground": c["hover"],
        "breadcrumb.foreground": c["textSubtle"],
        "breadcrumb.focusForeground": c["text"],
        "breadcrumbPicker.background": c["panel"],
        "sideBar.background": c["band"],
        "sideBar.foreground": c["textSoft"],
        "sideBar.border": c["line"],
        "sideBarTitle.foreground": c["text"],
        "sideBarSectionHeader.background": c["band"],
        "sideBarSectionHeader.border": c["line"],
        "list.activeSelectionBackground": mix(c["action"], c["band"], 0.6),
        "list.activeSelectionForeground": c["text"],
        "list.inactiveSelectionBackground": c["hover"],
        "list.hoverBackground": c["hover"],
        "list.focusOutline": alpha(c["accent"], 0.6),
        "list.highlightForeground": c["accent"],
        "list.errorForeground": c["danger"],
        "list.warningForeground": c["warning"],
        "activityBar.background": c["ground"],
        "activityBar.foreground": c["text"],
        "activityBar.inactiveForeground": c["textSubtle"],
        "activityBar.border": c["line"],
        "activityBar.activeBorder": c["accent"],
        "activityBarBadge.background": c["action"],
        "activityBarBadge.foreground": c["actionInk"],
        "titleBar.activeBackground": c["ground"],
        "titleBar.activeForeground": c["textSoft"],
        "titleBar.inactiveBackground": c["ground"],
        "titleBar.inactiveForeground": c["textSubtle"],
        "titleBar.border": c["line"],
        "statusBar.background": c["ground"],
        "statusBar.foreground": c["textMuted"],
        "statusBar.border": c["line"],
        "statusBar.noFolderBackground": c["ground"],
        "statusBar.debuggingBackground": c["warning"],
        "statusBar.debuggingForeground": c["ground"] if not light else "#FFFFFF",
        "statusBarItem.hoverBackground": c["hover"],
        "statusBarItem.remoteBackground": c["action"],
        "statusBarItem.remoteForeground": c["actionInk"],
        "panel.background": c["band"],
        "panel.border": c["line"],
        "panelTitle.activeForeground": c["text"],
        "panelTitle.inactiveForeground": c["textSubtle"],
        "panelTitle.activeBorder": c["accent"],
        "terminal.background": c["band"],
        "terminal.foreground": c["textSoft"],
        "input.background": c["sunken"],
        "input.border": c["line"],
        "input.foreground": c["text"],
        "input.placeholderForeground": c["textSubtle"],
        "inputOption.activeBorder": c["accent"],
        "dropdown.background": c["panel"],
        "dropdown.border": c["line"],
        "button.background": c["action"],
        "button.foreground": c["actionInk"],
        "button.hoverBackground": mix(c["action"], c["accent"], 0.25),
        "button.secondaryBackground": c["control"],
        "button.secondaryForeground": c["text"],
        "badge.background": c["control"],
        "badge.foreground": c["text"],
        "progressBar.background": c["accent"],
        "quickInput.background": c["panel"],
        "quickInputList.focusBackground": c["hover"],
        "menu.background": c["panel"],
        "menu.border": c["line"],
        "menu.selectionBackground": c["hover"],
        "notifications.background": c["panel"],
        "notifications.border": c["line"],
        "peekView.border": c["accent"],
        "peekViewEditor.background": c["sunken"],
        "peekViewResult.background": c["panel"],
        "peekViewTitle.background": c["band"],
        "diffEditor.insertedTextBackground": alpha(c["success"], 0.15),
        "diffEditor.removedTextBackground": alpha(c["danger"], 0.15),
        "gitDecoration.modifiedResourceForeground": c["warning"],
        "gitDecoration.untrackedResourceForeground": c["success"],
        "gitDecoration.deletedResourceForeground": c["danger"],
        "editorError.background": "#00000000",
    }

    def rule(scope, color, style=None):
        settings = {"foreground": color}
        if style:
            settings["fontStyle"] = style
        return {"scope": scope, "settings": settings}

    token_colors = [
        rule(["comment", "punctuation.definition.comment"], s["comment"]),
        rule(["comment.line.documentation"], s["docComment"]),
        rule(["storage.type.class.doc", "keyword.other.todo"], s["keyword"]),
        rule(["variable.parameter.doc"], s["parameter"]),
        rule(["markup.inline.raw.doc"], s["string"]),
        rule(["keyword.other.directive", "punctuation.definition.directive"], s["docComment"], "italic"),
        rule(["keyword", "keyword.control", "storage.type", "storage.modifier", "keyword.operator.logical"], s["keyword"]),
        rule(["keyword.operator.pipeline", "keyword.control.try"], s["keyword"], "bold"),
        rule(["keyword.operator"], s["operator"]),
        rule(["constant.language"], s["literal"]),
        rule(["constant.numeric"], s["number"]),
        rule(["string", "punctuation.definition.string"], s["string"]),
        rule(["constant.character.escape"], s["literal"]),
        rule(["punctuation.definition.template-expression"], s["keyword"]),
        rule(["meta.template.expression"], s["plain"]),
        rule(["punctuation", "punctuation.separator", "punctuation.brackets", "punctuation.accessor"], s["punctuation"]),
        rule(["entity.name.function", "entity.name.function.call", "support.function"], s["function"]),
        rule(["entity.name.function.method", "entity.name.function.method.call"], s["method"]),
        rule(["entity.name.function.decorator", "punctuation.definition.attribute"], s["event"]),
        rule(["entity.name.type", "entity.other.inherited-class", "entity.name.type.class"], s["type"]),
        rule(["entity.name.namespace"], s["local"]),
        rule(["support.class.library"], s["library"]),
        rule(["support.function.builtin", "support.variable.global", "variable.other.global"], s["global"]),
        rule(["variable.language.self"], s["selfName"]),
        rule(["variable.other.property"], s["field"]),
        rule(["variable.other.constant"], s["constant"]),
        rule(["variable", "variable.other"], s["local"]),
        rule(["invalid"], s["unresolved"]),
    ]

    semantic = {
        "keyword": s["keyword"],
        "literal": s["literal"],
        "operator": s["operator"],
        "number": s["number"],
        "string": s["string"],
        "comment": s["comment"],
        "comment.documentation": s["docComment"],
        "variable": s["local"],
        "parameter": s["parameter"],
        "selfParameter": s["selfName"],
        "function": s["function"],
        "global": s["global"],
        "library": s["library"],
        "property": s["property"],
        "method": s["method"],
        "event": s["event"],
        "field": s["field"],
        "type": s["type"],
        "class": s["class"],
        "enumMember": s["enumItem"],
        "child": s["child"],
        "constant": s["constant"],
        "unresolved": s["unresolved"],
        "*.deprecated": {"strikethrough": True},
    }

    return {
        "$schema": "vscode://schemas/color-theme",
        "name": "Asterune " + ("Light" if light else "Dark"),
        "type": look,
        "semanticHighlighting": True,
        "colors": colors,
        "tokenColors": token_colors,
        "semanticTokenColors": semantic,
    }


root = pathlib.Path(__file__).resolve().parent.parent / "themes"
root.mkdir(exist_ok=True)
for look in ("dark", "light"):
    path = root / f"asterune-{look}-color-theme.json"
    path.write_text(json.dumps(theme(look), indent="\t") + "\n")
    print(f"wrote {path}")
