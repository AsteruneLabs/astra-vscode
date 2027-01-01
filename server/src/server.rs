use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use asterune_luau_lang::analysis::{DeclKind, DiagnosticTag, Severity};
use asterune_luau_lang::features::completion::CompletionKind;
use asterune_luau_lang::features::highlight::{self, HighlightKind};
use asterune_luau_lang::features::{
    Target, completion, folding, hover, navigation, signature, symbols,
};
use asterune_luau_lang::{DocId, GlobalEnv, LineIndex, Workspace};
use lsp_server::{Connection, ErrorCode, Message, Notification, Request, Response};
use lsp_types::*;
use serde_json::{Value, json};

use asterune_luau_lang::edits;
use crate::projects::Projects;
use crate::type_highlights;
use crate::text::{Text, builtin_uri, path_to_uri, uri_to_path, utf16_range};

#[derive(Clone, Debug, Default, serde::Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Options {
    pub projects: Vec<PathBuf>,
    pub definition_files: Vec<PathBuf>,
    pub workspace_diagnostics: Option<bool>,
    pub inlay_hints: Option<bool>,
}

pub const TOKEN_TYPES: &[&str] = &[
    "keyword",
    "literal",
    "operator",
    "number",
    "string",
    "comment",
    "variable",
    "parameter",
    "selfParameter",
    "function",
    "global",
    "library",
    "property",
    "method",
    "event",
    "field",
    "type",
    "class",
    "enumMember",
    "child",
    "constant",
    "unresolved",
];

pub const TOKEN_MODIFIERS: &[&str] = &[
    "declaration",
    "deprecated",
    "readonly",
    "unused",
    "modification",
    "documentation",
    "defaultLibrary",
];

fn token_type(kind: HighlightKind) -> Option<u32> {
    let name = match kind {
        HighlightKind::Keyword => "keyword",
        HighlightKind::Literal => "literal",
        HighlightKind::Operator => "operator",
        HighlightKind::Number => "number",
        HighlightKind::String => "string",
        HighlightKind::Comment | HighlightKind::DocComment => "comment",
        HighlightKind::Local => "variable",
        HighlightKind::Parameter => "parameter",
        HighlightKind::SelfName => "selfParameter",
        HighlightKind::Function => "function",
        HighlightKind::Global => "global",
        HighlightKind::Library => "library",
        HighlightKind::Property => "property",
        HighlightKind::Method => "method",
        HighlightKind::Event => "event",
        HighlightKind::Field => "field",
        HighlightKind::Type => "type",
        HighlightKind::Class => "class",
        HighlightKind::EnumItem => "enumMember",
        HighlightKind::Child => "child",
        HighlightKind::Constant => "constant",
        HighlightKind::Unresolved => "unresolved",
        HighlightKind::Punctuation | HighlightKind::Plain => return None,
    };
    TOKEN_TYPES.iter().position(|candidate| *candidate == name).map(|index| index as u32)
}

fn token_modifiers(highlight: &highlight::Highlight) -> u32 {
    let mut bits = 0;
    let mut set = |name: &str| {
        if let Some(index) = TOKEN_MODIFIERS.iter().position(|candidate| *candidate == name) {
            bits |= 1 << index;
        }
    };
    let flags = highlight.modifiers;
    if flags & highlight::DECLARATION != 0 {
        set("declaration");
    }
    if flags & highlight::DEPRECATED != 0 {
        set("deprecated");
    }
    if flags & highlight::READONLY != 0 {
        set("readonly");
    }
    if flags & highlight::UNUSED != 0 {
        set("unused");
    }
    if flags & highlight::WRITE != 0 {
        set("modification");
    }
    match highlight.kind {
        HighlightKind::DocComment => set("documentation"),
        HighlightKind::Library | HighlightKind::Global => set("defaultLibrary"),
        _ => {}
    }
    bits
}

fn completion_kind(kind: CompletionKind) -> CompletionItemKind {
    match kind {
        CompletionKind::Local | CompletionKind::Parameter => CompletionItemKind::VARIABLE,
        CompletionKind::Function | CompletionKind::Callback => CompletionItemKind::FUNCTION,
        CompletionKind::Global => CompletionItemKind::VARIABLE,
        CompletionKind::Library | CompletionKind::Module | CompletionKind::Service => CompletionItemKind::MODULE,
        CompletionKind::Keyword => CompletionItemKind::KEYWORD,
        CompletionKind::Snippet => CompletionItemKind::SNIPPET,
        CompletionKind::Property => CompletionItemKind::PROPERTY,
        CompletionKind::Method => CompletionItemKind::METHOD,
        CompletionKind::Event => CompletionItemKind::EVENT,
        CompletionKind::Field => CompletionItemKind::FIELD,
        CompletionKind::Class => CompletionItemKind::CLASS,
        CompletionKind::Enum => CompletionItemKind::ENUM,
        CompletionKind::EnumItem => CompletionItemKind::ENUM_MEMBER,
        CompletionKind::Type => CompletionItemKind::INTERFACE,
        CompletionKind::Child => CompletionItemKind::REFERENCE,
        CompletionKind::Value => CompletionItemKind::VALUE,
    }
}

fn symbol_kind(kind: symbols::SymbolKind) -> SymbolKind {
    match kind {
        symbols::SymbolKind::Function => SymbolKind::FUNCTION,
        symbols::SymbolKind::Method => SymbolKind::METHOD,
        symbols::SymbolKind::Variable => SymbolKind::VARIABLE,
        symbols::SymbolKind::Constant => SymbolKind::CONSTANT,
        symbols::SymbolKind::Module => SymbolKind::MODULE,
        symbols::SymbolKind::Class => SymbolKind::CLASS,
        symbols::SymbolKind::Field => SymbolKind::FIELD,
        symbols::SymbolKind::Type => SymbolKind::INTERFACE,
    }
}

fn snippet(insert: &str) -> Option<String> {
    if !insert.contains("$0") {
        return None;
    }
    let mut out = String::with_capacity(insert.len() + 8);
    let mut chars = insert.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '$' if chars.peek() == Some(&'0') => {
                chars.next();
                out.push_str("$0");
            }
            '$' | '}' | '\\' => {
                out.push('\\');
                out.push(c);
            }
            c => out.push(c),
        }
    }
    Some(out)
}

pub struct Server {
    connection: Connection,
    projects: Projects,
    options: Options,
    queue: VecDeque<DocId>,
    queued: HashSet<DocId>,
    urgent: Vec<DocId>,
    published: HashMap<DocId, u64>,
    reload: HashSet<PathBuf>,
    busy: Option<(Instant, usize)>,
}

type Answer = Result<Value, (i32, String)>;

fn not_found() -> Answer {
    Ok(Value::Null)
}

impl Server {
    pub fn new(connection: Connection, options: Options, roots: Vec<PathBuf>) -> Self {
        let env = Arc::new(environment(&options.definition_files));
        let mut server = Server {
            connection,
            projects: Projects::new(env),
            options,
            queue: VecDeque::new(),
            queued: HashSet::new(),
            urgent: Vec::new(),
            published: HashMap::new(),
            reload: HashSet::new(),
            busy: None,
        };
        let mut all = roots;
        all.extend(server.options.projects.iter().cloned());
        server.status("loading", None);
        let started = Instant::now();
        server.projects.load(&all);
        server.status("ready", Some(started.elapsed()));
        server.queue_everything();
        server
    }

    fn workspace_diagnostics(&self) -> bool {
        self.options.workspace_diagnostics.unwrap_or(true)
    }

    fn shown(&self, doc: DocId) -> bool {
        self.workspace_diagnostics() && !self.projects.quiet(doc)
    }

    fn status(&self, state: &str, took: Option<Duration>) {
        let projects: Vec<Value> = self
            .projects
            .projects
            .iter()
            .map(|project| {
                json!({
                    "name": project.name,
                    "kind": crate::projects::kind_name(project.kind),
                    "root": project.root.to_string_lossy(),
                    "documents": project.documents.len(),
                })
            })
            .collect();
        self.notify(
            "astra/status",
            json!({
                "state": state,
                "projects": projects,
                "milliseconds": took.map(|took| took.as_millis() as u64),
                "engine": self.projects.engine.as_ref().map(|engine| engine.to_string_lossy().into_owned()),
            }),
        );
    }

    fn notify(&self, method: &str, params: Value) {
        let _ = self
            .connection
            .sender
            .send(Message::Notification(Notification::new(method.to_owned(), params)));
    }

    fn queue_everything(&mut self) {
        let mut docs: Vec<DocId> = self.projects.open_documents();
        if self.workspace_diagnostics() {
            for project in &self.projects.projects {
                if !project.quiet {
                    docs.extend(project.documents.iter().filter(|doc| !project.derived.contains(doc)));
                }
            }
        }
        for doc in docs {
            self.enqueue(doc);
        }
    }

    fn enqueue(&mut self, doc: DocId) {
        if self.queued.insert(doc) {
            self.queue.push_back(doc);
            self.busy.get_or_insert((Instant::now(), 0));
        }
    }

    fn changed(&mut self, doc: DocId) {
        if !self.urgent.contains(&doc) {
            self.urgent.push(doc);
        }
        let mut dependents = Vec::new();
        for project in &self.projects.projects {
            if project.holds(doc) {
                dependents.extend(project.documents.iter().filter(|other| {
                    !project.derived.contains(other) && (self.shown(**other) || self.projects.is_open(**other))
                }));
            }
        }
        for other in dependents {
            self.enqueue(other);
        }
    }

    pub fn run(mut self) {
        loop {
            // Drain pending messages before running idle work so bursts of edits are coalesced.
            let first = if self.urgent.is_empty() && self.queue.is_empty() && self.reload.is_empty() {
                match self.connection.receiver.recv() {
                    Ok(message) => Some(message),
                    Err(_) => return,
                }
            } else {
                self.connection.receiver.try_recv().ok()
            };
            if let Some(message) = first {
                if !self.handle(message) {
                    return;
                }
                while let Ok(message) = self.connection.receiver.try_recv() {
                    if !self.handle(message) {
                        return;
                    }
                }
                continue;
            }
            self.idle_step();
        }
    }

    fn idle_step(&mut self) {
        if !self.reload.is_empty() {
            let roots: Vec<PathBuf> = self.reload.drain().collect();
            self.status("loading", None);
            let started = Instant::now();
            let before: HashSet<DocId> = self.projects.projects.iter().flat_map(|project| project.documents.clone()).collect();
            for root in roots {
                self.projects.reload_root(&root);
            }
            let after: HashSet<DocId> = self.projects.projects.iter().flat_map(|project| project.documents.clone()).collect();
            for gone in before.difference(&after) {
                self.clear(*gone);
            }
            self.status("ready", Some(started.elapsed()));
            self.queue_everything();
            return;
        }
        if !self.urgent.is_empty() {
            for doc in std::mem::take(&mut self.urgent) {
                self.publish(doc);
            }
            return;
        }
        let deadline = Instant::now() + Duration::from_millis(30);
        while Instant::now() < deadline {
            let Some(doc) = self.queue.pop_front() else { break };
            self.queued.remove(&doc);
            self.publish(doc);
            if let Some((_, count)) = &mut self.busy {
                *count += 1;
            }
            if !self.connection.receiver.is_empty() {
                break;
            }
        }
        if self.queue.is_empty()
            && let Some((since, count)) = self.busy.take()
        {
            self.notify("astra/checked", json!({ "documents": count, "milliseconds": since.elapsed().as_millis() as u64 }));
        }
    }

    fn clear(&mut self, doc: DocId) {
        if self.published.remove(&doc).is_none() {
            return;
        }
        let Some(path) = self.projects.path(doc) else { return };
        let params = PublishDiagnosticsParams::new(path_to_uri(path), Vec::new(), None);
        self.notify("textDocument/publishDiagnostics", serde_json::to_value(params).unwrap_or_default());
    }

    fn publish(&mut self, doc: DocId) {
        if !self.shown(doc) && !self.projects.is_open(doc) {
            return self.clear(doc);
        }
        let Some(path) = self.projects.path(doc).map(PathBuf::from) else { return };
        if path.to_string_lossy().ends_with(".d.astra") {
            return;
        }
        let diagnostics = guarded(|| {
            let workspace = self.projects.workspace(doc)?;
            let analysis = workspace.analysis(doc)?;
            let text = Text { source: &analysis.source, lines: &analysis.parsed.lines };
            Some(
                analysis
                    .diagnostics
                    .iter()
                    .map(|diagnostic| {
                        let mut out = lsp_types::Diagnostic::new(
                            text.range(diagnostic.span.start, diagnostic.span.end),
                            Some(match diagnostic.severity {
                                Severity::Error => DiagnosticSeverity::ERROR,
                                Severity::Warning => DiagnosticSeverity::WARNING,
                                Severity::Information => DiagnosticSeverity::INFORMATION,
                                Severity::Hint => DiagnosticSeverity::HINT,
                            }),
                            Some(NumberOrString::String(diagnostic.code.to_owned())),
                            Some("astra".to_owned()),
                            diagnostic.message.clone(),
                            None,
                            None,
                        );
                        out.tags = diagnostic.tag.map(|tag| {
                            vec![match tag {
                                DiagnosticTag::Unnecessary => lsp_types::DiagnosticTag::UNNECESSARY,
                                DiagnosticTag::Deprecated => lsp_types::DiagnosticTag::DEPRECATED,
                            }]
                        });
                        out
                    })
                    .collect::<Vec<_>>(),
            )
        })
        .flatten();
        let Some(diagnostics) = diagnostics else { return };
        let value = serde_json::to_value(PublishDiagnosticsParams::new(path_to_uri(&path), diagnostics, None))
            .unwrap_or_default();
        let hash = {
            use std::hash::{Hash, Hasher};
            let mut hasher = std::collections::hash_map::DefaultHasher::new();
            value.to_string().hash(&mut hasher);
            hasher.finish()
        };
        if self.published.get(&doc) == Some(&hash) {
            return;
        }
        self.published.insert(doc, hash);
        self.notify("textDocument/publishDiagnostics", value);
    }

    fn handle(&mut self, message: Message) -> bool {
        match message {
            Message::Request(request) => {
                if self.connection.handle_shutdown(&request).unwrap_or(true) {
                    return false;
                }
                let id = request.id.clone();
                let answer = guarded(|| self.request(request)).unwrap_or_else(|| {
                    Err((ErrorCode::InternalError as i32, "the Astra checker failed on this request".to_owned()))
                });
                let response = match answer {
                    Ok(value) => Response { id, result: Some(value), error: None },
                    Err((code, message)) => Response::new_err(id, code, message),
                };
                let _ = self.connection.sender.send(Message::Response(response));
            }
            Message::Notification(notification) => {
                if notification.method == "exit" {
                    return false;
                }
                guarded(|| self.notification(notification));
            }
            Message::Response(_) => {}
        }
        true
    }

    fn notification(&mut self, notification: Notification) {
        match notification.method.as_str() {
            "textDocument/didOpen" => {
                let Ok(params) = serde_json::from_value::<DidOpenTextDocumentParams>(notification.params) else { return };
                let Some(path) = uri_to_path(&params.text_document.uri) else { return };
                let doc = self.projects.set_open(&path, &params.text_document.text);
                self.changed(doc);
            }
            "textDocument/didChange" => {
                let Ok(params) = serde_json::from_value::<DidChangeTextDocumentParams>(notification.params) else { return };
                let Some(path) = uri_to_path(&params.text_document.uri) else { return };
                let Some(change) = params.content_changes.into_iter().last() else { return };
                let doc = self.projects.set_open(&path, &change.text);
                self.changed(doc);
            }
            "textDocument/didClose" => {
                let Ok(params) = serde_json::from_value::<DidCloseTextDocumentParams>(notification.params) else { return };
                let Some(path) = uri_to_path(&params.text_document.uri) else { return };
                self.projects.close(&path);
                if let Some(doc) = self.projects.doc_of(&path) {
                    if self.projects.owner(doc).is_some() {
                        self.changed(doc);
                    } else {
                        self.clear(doc);
                    }
                }
            }
            "workspace/didChangeWatchedFiles" => {
                let Ok(params) = serde_json::from_value::<DidChangeWatchedFilesParams>(notification.params) else { return };
                for change in params.changes {
                    let Some(path) = uri_to_path(&change.uri) else { continue };
                    let structural = change.typ != FileChangeType::CHANGED || self.projects.is_input(&path);
                    if structural {
                        if let Some(root) = self.projects.root_of(&path) {
                            self.reload.insert(root);
                        }
                    } else if path.extension().is_some_and(|extension| extension == "astra") {
                        self.projects.file_changed(&path);
                        if let Some(doc) = self.projects.doc_of(&path) {
                            self.changed(doc);
                        }
                    }
                }
            }
            "workspace/didChangeWorkspaceFolders" => {
                let Ok(params) = serde_json::from_value::<DidChangeWorkspaceFoldersParams>(notification.params) else { return };
                for removed in params.event.removed {
                    if let Some(path) = uri_to_path(&removed.uri) {
                        self.projects.projects.retain(|project| project.group != path);
                        self.projects.roots.retain(|root| *root != path);
                    }
                }
                let added: Vec<PathBuf> = params.event.added.iter().filter_map(|folder| uri_to_path(&folder.uri)).collect();
                self.projects.load(&added);
                self.status("ready", None);
                self.queue_everything();
            }
            _ => {}
        }
    }

    fn request(&mut self, request: Request) -> Answer {
        let params = request.params;
        macro_rules! parse {
            ($ty:ty) => {
                match serde_json::from_value::<$ty>(params) {
                    Ok(params) => params,
                    Err(error) => return Err((ErrorCode::InvalidParams as i32, error.to_string())),
                }
            };
        }
        match request.method.as_str() {
            "textDocument/completion" => {
                let params = parse!(CompletionParams);
                self.completion(&params.text_document_position)
            }
            "textDocument/hover" => {
                let params = parse!(HoverParams);
                self.hover(&params.text_document_position_params)
            }
            "textDocument/signatureHelp" => {
                let params = parse!(SignatureHelpParams);
                self.signature(&params.text_document_position_params)
            }
            "textDocument/definition" | "textDocument/declaration" | "textDocument/typeDefinition" => {
                let params = parse!(TextDocumentPositionParams);
                self.definition(&params)
            }
            "textDocument/references" => {
                let params = parse!(ReferenceParams);
                self.references(&params.text_document_position, params.context.include_declaration)
            }
            "textDocument/documentHighlight" => {
                let params = parse!(DocumentHighlightParams);
                self.occurrences(&params.text_document_position_params)
            }
            "textDocument/prepareRename" => {
                let params = parse!(TextDocumentPositionParams);
                self.prepare_rename(&params)
            }
            "textDocument/rename" => {
                let params = parse!(RenameParams);
                self.rename(&params.text_document_position, &params.new_name)
            }
            "textDocument/documentSymbol" => {
                let params = parse!(DocumentSymbolParams);
                self.document_symbols(&params.text_document.uri)
            }
            "workspace/symbol" => {
                let params = parse!(WorkspaceSymbolParams);
                self.workspace_symbols(&params.query)
            }
            "textDocument/foldingRange" => {
                let params = parse!(FoldingRangeParams);
                self.folding(&params.text_document.uri)
            }
            "textDocument/semanticTokens/full" => {
                let params = parse!(SemanticTokensParams);
                self.semantic_tokens(&params.text_document.uri, None)
            }
            "textDocument/semanticTokens/range" => {
                let params = parse!(SemanticTokensRangeParams);
                self.semantic_tokens(&params.text_document.uri, Some(params.range))
            }
            "textDocument/inlayHint" => {
                let params = parse!(InlayHintParams);
                self.inlay_hints(&params.text_document.uri, params.range)
            }
            "textDocument/formatting" => {
                let params = parse!(DocumentFormattingParams);
                self.format(&params.text_document.uri, &params.options)
            }
            "textDocument/codeAction" => {
                let params = parse!(CodeActionParams);
                self.code_actions(&params)
            }
            "astra/builtinSource" => {
                let file = params.get("file").and_then(Value::as_str).unwrap_or_default().to_owned();
                Ok(self
                    .projects
                    .env
                    .files
                    .iter()
                    .find(|candidate| candidate.name == file)
                    .map(|found| json!({ "text": &*found.source }))
                    .unwrap_or(Value::Null))
            }
            "astra/projects" => {
                self.status("ready", None);
                Ok(json!(self.projects.projects.len()))
            }
            _ => Err((ErrorCode::MethodNotFound as i32, format!("no method {}", request.method))),
        }
    }

    fn at(&self, uri: &Uri, position: Option<Position>) -> Option<(DocId, &Workspace, u32)> {
        let path = uri_to_path(uri)?;
        let doc = self.projects.doc_of(&path)?;
        let workspace = self.projects.workspace(doc)?;
        let offset = match position {
            Some(position) => {
                let document = workspace.document(doc)?;
                let parsed = workspace.parsed(doc)?;
                Text { source: &document.source, lines: &parsed.lines }.offset(position)
            }
            None => 0,
        };
        Some((doc, workspace, offset))
    }

    fn with_text<T>(&self, workspace: &Workspace, doc: DocId, run: impl FnOnce(Text<'_>) -> T) -> Option<T> {
        let document = workspace.document(doc)?;
        let parsed = workspace.parsed(doc)?;
        Some(run(Text { source: &document.source, lines: &parsed.lines }))
    }

    fn location(&self, workspace: &Workspace, doc: DocId, start: u32, end: u32) -> Option<Location> {
        let path = self.projects.path(doc)?;
        let range = self.with_text(workspace, doc, |text| text.range(start, end))?;
        Some(Location::new(path_to_uri(path), range))
    }

    fn target(&self, workspace: &Workspace, target: Target) -> Option<Location> {
        match target {
            Target::Source { doc, start, end } => self.location(workspace, DocId(doc), start, end),
            Target::Builtin { file, start, end } => {
                let found = workspace.env().files.iter().find(|candidate| candidate.name == file)?;
                let lines = LineIndex::new(&found.source);
                let text = Text { source: &found.source, lines: &lines };
                Some(Location::new(builtin_uri(&file), text.range(start, end)))
            }
            Target::Instance { id } => {
                let tree = workspace.tree();
                let node = tree.by_external(id)?;
                let doc = tree.get(node)?.document?;
                self.location(workspace, doc, 0, 0)
            }
        }
    }

    fn required_at(&self, doc: DocId, workspace: &Workspace, offset: u32) -> Option<DocId> {
        let analysis = workspace.analysis(doc)?;
        let call = analysis.calls.iter().find(|call| {
            call.callee_magic(&analysis) == Some(asterune_luau_lang::types::Magic::Require)
                && call.arg_spans.first().is_some_and(|span| span.start <= offset && offset <= span.end)
        })?;
        let span = call.arg_spans.first()?;
        let literal = analysis.source.get(span.start as usize..span.end as usize)?;
        let spec = literal.trim_matches(|c| c == '"' || c == '\'' || c == '`');
        workspace.resolve_require(doc, spec)
    }

    fn completion(&self, at: &TextDocumentPositionParams) -> Answer {
        let Some((doc, workspace, offset)) = self.at(&at.text_document.uri, Some(at.position)) else { return not_found() };
        let Some(found) = completion::complete(workspace, doc, offset) else { return not_found() };
        let Some(items) = self.with_text(workspace, doc, |text| {
            let range = text.range(found.start, found.end);
            found
                .items
                .iter()
                .map(|item| {
                    let snippet = snippet(&item.insert);
                    let format = if snippet.is_some() { InsertTextFormat::SNIPPET } else { InsertTextFormat::PLAIN_TEXT };
                    let insert = snippet.unwrap_or_else(|| item.insert.clone());
                    CompletionItem {
                        label: item.label.clone(),
                        kind: Some(completion_kind(item.kind)),
                        detail: item.detail.clone().or_else(|| item.class.clone()),
                        documentation: item.documentation.as_ref().map(|documentation| {
                            Documentation::MarkupContent(MarkupContent {
                                kind: MarkupKind::Markdown,
                                value: documentation.clone(),
                            })
                        }),
                        sort_text: Some(item.sort.clone()),
                        filter_text: item.filter.clone(),
                        insert_text_format: Some(format),
                        text_edit: Some(CompletionTextEdit::Edit(lsp_types::TextEdit::new(range, insert))),
                        additional_text_edits: (!item.edits.is_empty()).then(|| {
                            item.edits
                                .iter()
                                .map(|edit| lsp_types::TextEdit::new(text.range(edit.start, edit.end), edit.text.clone()))
                                .collect()
                        }),
                        tags: item.deprecated.then(|| vec![CompletionItemTag::DEPRECATED]),
                        label_details: item.class.as_ref().filter(|_| item.detail.is_some()).map(|class| {
                            CompletionItemLabelDetails { detail: None, description: Some(class.clone()) }
                        }),
                        ..CompletionItem::default()
                    }
                })
                .collect::<Vec<_>>()
        }) else {
            return not_found();
        };
        Ok(serde_json::to_value(CompletionResponse::List(CompletionList { is_incomplete: false, items }))
            .unwrap_or_default())
    }

    fn hover(&self, at: &TextDocumentPositionParams) -> Answer {
        let Some((doc, workspace, offset)) = self.at(&at.text_document.uri, Some(at.position)) else { return not_found() };
        let Some(found) = hover::hover(workspace, doc, offset) else { return not_found() };
        let mut value = format!("```astra\n{}\n```", found.code);
        let mut facts: Vec<String> = Vec::new();
        if let Some(path) = &found.path {
            facts.push(format!("`{path}`"));
        }
        facts.extend(found.tags.iter().map(|tag| format!("*{tag}*")));
        if !facts.is_empty() {
            value.push_str("\n\n");
            value.push_str(&facts.join(" · "));
        }
        if let Some(documentation) = &found.documentation {
            value.push_str("\n\n---\n\n");
            value.push_str(documentation);
        }
        let range = self.with_text(workspace, doc, |text| text.range(found.start, found.end));
        Ok(serde_json::to_value(Hover {
            contents: HoverContents::Markup(MarkupContent { kind: MarkupKind::Markdown, value }),
            range,
        })
        .unwrap_or_default())
    }

    fn signature(&self, at: &TextDocumentPositionParams) -> Answer {
        let Some((doc, workspace, offset)) = self.at(&at.text_document.uri, Some(at.position)) else { return not_found() };
        let Some(help) = signature::signature_help(workspace, doc, offset) else { return not_found() };
        let signatures = help
            .signatures
            .iter()
            .map(|signature| SignatureInformation {
                label: signature.label.clone(),
                documentation: signature.documentation.as_ref().map(|documentation| {
                    Documentation::MarkupContent(MarkupContent { kind: MarkupKind::Markdown, value: documentation.clone() })
                }),
                parameters: Some(
                    signature
                        .parameters
                        .iter()
                        .map(|(start, end)| ParameterInformation {
                            label: ParameterLabel::LabelOffsets(utf16_range(&signature.label, *start, *end)),
                            documentation: None,
                        })
                        .collect(),
                ),
                active_parameter: None,
            })
            .collect();
        Ok(serde_json::to_value(SignatureHelp {
            signatures,
            active_signature: Some(help.active_signature as u32),
            active_parameter: Some(help.active_parameter as u32),
        })
        .unwrap_or_default())
    }

    fn definition(&self, at: &TextDocumentPositionParams) -> Answer {
        let Some((doc, workspace, offset)) = self.at(&at.text_document.uri, Some(at.position)) else { return not_found() };
        let mut locations: Vec<Location> = navigation::definition(workspace, doc, offset)
            .into_iter()
            .filter_map(|target| self.target(workspace, target))
            .collect();
        if locations.is_empty()
            && let Some(module) = self.required_at(doc, workspace, offset)
        {
            locations.extend(self.location(workspace, module, 0, 0));
        }
        Ok(serde_json::to_value(GotoDefinitionResponse::Array(locations)).unwrap_or_default())
    }

    fn references(&self, at: &TextDocumentPositionParams, declaration: bool) -> Answer {
        let Some((doc, workspace, offset)) = self.at(&at.text_document.uri, Some(at.position)) else { return not_found() };
        let locations: Vec<Location> = navigation::references(workspace, doc, offset, declaration)
            .into_iter()
            .filter_map(|reference| self.location(workspace, DocId(reference.doc), reference.start, reference.end))
            .collect();
        Ok(serde_json::to_value(locations).unwrap_or_default())
    }

    fn occurrences(&self, at: &TextDocumentPositionParams) -> Answer {
        let Some((doc, workspace, offset)) = self.at(&at.text_document.uri, Some(at.position)) else { return not_found() };
        let found = navigation::highlights(workspace, doc, offset);
        let highlights = self.with_text(workspace, doc, |text| {
            found
                .iter()
                .filter(|reference| reference.doc == doc.0)
                .map(|reference| DocumentHighlight {
                    range: text.range(reference.start, reference.end),
                    kind: Some(if reference.write { DocumentHighlightKind::WRITE } else { DocumentHighlightKind::READ }),
                })
                .collect::<Vec<_>>()
        });
        Ok(serde_json::to_value(highlights).unwrap_or_default())
    }

    fn prepare_rename(&self, at: &TextDocumentPositionParams) -> Answer {
        let Some((doc, workspace, offset)) = self.at(&at.text_document.uri, Some(at.position)) else { return not_found() };
        match navigation::prepare_rename(workspace, doc, offset) {
            Ok(target) => {
                let range = self.with_text(workspace, doc, |text| text.range(target.start, target.end));
                Ok(serde_json::to_value(range.map(|range| PrepareRenameResponse::RangeWithPlaceholder {
                    range,
                    placeholder: target.text,
                }))
                .unwrap_or_default())
            }
            Err(message) => Err((ErrorCode::RequestFailed as i32, message)),
        }
    }

    fn rename(&self, at: &TextDocumentPositionParams, name: &str) -> Answer {
        let Some((doc, workspace, offset)) = self.at(&at.text_document.uri, Some(at.position)) else { return not_found() };
        let edits = navigation::rename(workspace, doc, offset, name).map_err(|message| (ErrorCode::RequestFailed as i32, message))?;
        let mut changes: HashMap<Uri, Vec<lsp_types::TextEdit>> = HashMap::new();
        for document in edits {
            let target = DocId(document.doc);
            let Some(path) = self.projects.path(target) else { continue };
            let Some(list) = self.with_text(workspace, target, |text| {
                document
                    .edits
                    .iter()
                    .map(|edit| lsp_types::TextEdit::new(text.range(edit.start, edit.end), edit.text.clone()))
                    .collect::<Vec<_>>()
            }) else {
                continue;
            };
            changes.entry(path_to_uri(path)).or_default().extend(list);
        }
        Ok(serde_json::to_value(WorkspaceEdit::new(changes)).unwrap_or_default())
    }

    fn document_symbols(&self, uri: &Uri) -> Answer {
        let Some((doc, workspace, _)) = self.at(uri, None) else { return not_found() };
        let found = symbols::document_symbols(workspace, doc);
        #[allow(deprecated)]
        fn convert(text: &Text<'_>, symbol: &symbols::DocumentSymbol) -> DocumentSymbol {
            DocumentSymbol {
                name: symbol.name.clone(),
                detail: symbol.detail.clone(),
                kind: symbol_kind(symbol.kind),
                tags: None,
                deprecated: None,
                range: text.range(symbol.start, symbol.end),
                selection_range: text.range(symbol.name_start, symbol.name_end),
                children: (!symbol.children.is_empty())
                    .then(|| symbol.children.iter().map(|child| convert(text, child)).collect()),
            }
        }
        let symbols = self.with_text(workspace, doc, |text| found.iter().map(|symbol| convert(&text, symbol)).collect::<Vec<_>>());
        Ok(serde_json::to_value(symbols).unwrap_or_default())
    }

    fn workspace_symbols(&self, query: &str) -> Answer {
        let query = query.to_lowercase();
        let matches = |name: &str| {
            let mut wanted = query.chars().peekable();
            for c in name.to_lowercase().chars() {
                if wanted.peek() == Some(&c) {
                    wanted.next();
                }
            }
            wanted.peek().is_none()
        };
        let mut out: Vec<WorkspaceSymbol> = Vec::new();
        let mut seen = HashSet::new();
        'projects: for project in &self.projects.projects {
            for doc in &project.documents {
                if project.derived.contains(doc) || !seen.insert(*doc) {
                    continue;
                }
                let Some(path) = self.projects.path(*doc) else { continue };
                // Skip unanalyzed documents to avoid triggering full-workspace typechecking on symbol search.
                if project.workspace.last_analysis(*doc).is_none() {
                    continue;
                }
                let found = symbols::document_symbols(&project.workspace, *doc);
                let container = path.file_stem().map(|stem| stem.to_string_lossy().into_owned());
                let mut stack: Vec<&symbols::DocumentSymbol> = found.iter().collect();
                while let Some(symbol) = stack.pop() {
                    stack.extend(symbol.children.iter());
                    if !matches(&symbol.name) {
                        continue;
                    }
                    let Some(location) = self.location(&project.workspace, *doc, symbol.name_start, symbol.name_end) else { continue };
                    out.push(WorkspaceSymbol {
                        name: symbol.name.clone(),
                        kind: symbol_kind(symbol.kind),
                        tags: None,
                        container_name: container.clone(),
                        location: OneOf::Left(location),
                        data: None,
                    });
                    if out.len() >= 500 {
                        break 'projects;
                    }
                }
            }
        }
        Ok(serde_json::to_value(WorkspaceSymbolResponse::Nested(out)).unwrap_or_default())
    }

    fn folding(&self, uri: &Uri) -> Answer {
        let Some((doc, workspace, _)) = self.at(uri, None) else { return not_found() };
        let (Some(document), Some(parsed)) = (workspace.document(doc), workspace.parsed(doc)) else { return not_found() };
        let ranges: Vec<FoldingRange> = folding::folding_ranges(&document.source, &parsed)
            .iter()
            .map(|fold| FoldingRange {
                start_line: fold.start,
                end_line: fold.end,
                kind: match fold.kind {
                    "comment" => Some(FoldingRangeKind::Comment),
                    "region" => Some(FoldingRangeKind::Region),
                    _ => None,
                },
                ..FoldingRange::default()
            })
            .collect();
        Ok(serde_json::to_value(ranges).unwrap_or_default())
    }

    fn semantic_tokens(&self, uri: &Uri, range: Option<lsp_types::Range>) -> Answer {
        let Some((doc, workspace, _)) = self.at(uri, None) else { return not_found() };
        let mut highlights = highlight::highlights(workspace, doc);
        if let Some(parsed) = workspace.parsed(doc) {
            type_highlights::apply(&mut highlights, &type_highlights::type_names(&parsed, workspace.env()));
        }
        highlights.sort_by_key(|highlight| (highlight.start, highlight.end));
        let data = self.with_text(workspace, doc, |text| {
            let (from, to) = match range {
                Some(range) => (text.offset(range.start), text.offset(range.end)),
                None => (0, u32::MAX),
            };
            let mut data: Vec<SemanticToken> = Vec::new();
            let (mut last_line, mut last_start) = (0u32, 0u32);
            for highlight in &highlights {
                if highlight.end <= from || highlight.start >= to {
                    continue;
                }
                let Some(kind) = token_type(highlight.kind) else { continue };
                let modifiers = token_modifiers(highlight);
                // LSP semantic tokens cannot span multiple lines; split multiline tokens per line.
                let mut start = highlight.start;
                while start < highlight.end {
                    let position = text.lines.position(start);
                    let line_end = text.lines.line_end(position.line).max(start);
                    let end = highlight.end.min(line_end);
                    if end > start {
                        let a = text.position(start);
                        let b = text.position(end);
                        let delta_line = a.line - last_line;
                        let delta_start = if delta_line == 0 { a.character - last_start } else { a.character };
                        data.push(SemanticToken {
                            delta_line,
                            delta_start,
                            length: b.character - a.character,
                            token_type: kind,
                            token_modifiers_bitset: modifiers,
                        });
                        last_line = a.line;
                        last_start = a.character;
                    }
                    if position.line as usize + 1 >= text.lines.line_count() {
                        break;
                    }
                    start = text.lines.line_start(position.line + 1);
                }
            }
            data
        });
        Ok(serde_json::to_value(SemanticTokens { result_id: None, data: data.unwrap_or_default() }).unwrap_or_default())
    }

    fn inlay_hints(&self, uri: &Uri, range: lsp_types::Range) -> Answer {
        if !self.options.inlay_hints.unwrap_or(true) {
            return Ok(json!([]));
        }
        let Some((doc, workspace, _)) = self.at(uri, None) else { return not_found() };
        let Some(analysis) = workspace.analysis(doc) else { return not_found() };
        let text = Text { source: &analysis.source, lines: &analysis.parsed.lines };
        let (from, to) = (text.offset(range.start), text.offset(range.end));
        let mut hints = Vec::new();
        for decl in &analysis.decls {
            if decl.annotated
                || decl.name.starts_with('_')
                || !matches!(decl.kind, DeclKind::Local | DeclKind::LoopVariable)
                || decl.span.end < from
                || decl.span.start > to
            {
                continue;
            }
            let shown = asterune_luau_lang::display::display(&analysis.store, workspace.env(), workspace.tree(), decl.ty);
            if matches!(shown.as_str(), "any" | "unknown" | "*error-type*" | "nil") || shown.len() > 60 {
                continue;
            }
            hints.push(InlayHint {
                position: text.position(decl.span.end),
                label: InlayHintLabel::String(format!(": {shown}")),
                kind: Some(InlayHintKind::TYPE),
                text_edits: None,
                tooltip: None,
                padding_left: None,
                padding_right: None,
                data: None,
            });
        }
        Ok(serde_json::to_value(hints).unwrap_or_default())
    }

    fn format(&self, uri: &Uri, options: &FormattingOptions) -> Answer {
        let Some((doc, workspace, _)) = self.at(uri, None) else { return not_found() };
        let unit = if options.insert_spaces { " ".repeat(options.tab_size as usize) } else { "\t".to_owned() };
        let edits = self.with_text(workspace, doc, |text| {
            let formatted = edits::reindent(text.source, &unit);
            if formatted == text.source {
                return Vec::new();
            }
            vec![lsp_types::TextEdit::new(text.range(0, text.source.len() as u32), formatted)]
        });
        Ok(serde_json::to_value(edits).unwrap_or_default())
    }

    fn code_actions(&self, params: &CodeActionParams) -> Answer {
        let Some((doc, workspace, _)) = self.at(&params.text_document.uri, None) else { return not_found() };
        let Some(analysis) = workspace.analysis(doc) else { return not_found() };
        let text = Text { source: &analysis.source, lines: &analysis.parsed.lines };
        let uri = params.text_document.uri.clone();
        let (from, to) = (text.offset(params.range.start), text.offset(params.range.end));
        let only = params.context.only.clone();
        let wants = |kind: &CodeActionKind| {
            only.as_ref().is_none_or(|only| only.iter().any(|wanted| kind.as_str().starts_with(wanted.as_str())))
        };
        let mut actions: Vec<CodeActionOrCommand> = Vec::new();
        if wants(&CodeActionKind::QUICKFIX) {
            for diagnostic in &analysis.diagnostics {
                if diagnostic.span.end < from || diagnostic.span.start > to {
                    continue;
                }
                let fixes = edits::quick_fixes(text.source, workspace.env(), diagnostic);
                let attached = params
                    .context
                    .diagnostics
                    .iter()
                    .filter(|candidate| candidate.range == text.range(diagnostic.span.start, diagnostic.span.end))
                    .cloned()
                    .collect::<Vec<_>>();
                for (index, fix) in fixes.into_iter().enumerate() {
                    let edits = fix
                        .edits
                        .iter()
                        .map(|(span, new)| lsp_types::TextEdit::new(text.range(span.start, span.end), new.clone()))
                        .collect();
                    actions.push(CodeActionOrCommand::CodeAction(CodeAction {
                        title: fix.title,
                        kind: Some(CodeActionKind::QUICKFIX),
                        diagnostics: Some(attached.clone()),
                        edit: Some(WorkspaceEdit::new(HashMap::from([(uri.clone(), edits)]))),
                        is_preferred: Some(index == 0),
                        ..CodeAction::default()
                    }));
                }
            }
        }
        if wants(&CodeActionKind::SOURCE_ORGANIZE_IMPORTS)
            && let Some(organized) = edits::organize_imports(text.source)
        {
            let edit = lsp_types::TextEdit::new(text.range(0, text.source.len() as u32), organized);
            actions.push(CodeActionOrCommand::CodeAction(CodeAction {
                title: "Organize imports".to_owned(),
                kind: Some(CodeActionKind::SOURCE_ORGANIZE_IMPORTS),
                edit: Some(WorkspaceEdit::new(HashMap::from([(uri, vec![edit])]))),
                ..CodeAction::default()
            }));
        }
        Ok(serde_json::to_value(actions).unwrap_or_default())
    }
}

fn guarded<T>(work: impl FnOnce() -> T) -> Option<T> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(work)).ok()
}

pub fn environment(extra: &[PathBuf]) -> GlobalEnv {
    if extra.is_empty() {
        return asterune_luau_lang::api::engine_env();
    }
    let mut files: Vec<(String, String)> = asterune_luau_lang::api::definition_files()
        .into_iter()
        .map(|(name, source)| (name.to_owned(), source))
        .collect();
    for path in extra {
        match std::fs::read_to_string(path) {
            Ok(source) => files.push((path.file_name().unwrap_or_default().to_string_lossy().into_owned(), source)),
            Err(error) => eprintln!("astra-ls: definition file {}: {error}", path.display()),
        }
    }
    let borrowed: Vec<(&str, &str)> = files.iter().map(|(name, source)| (name.as_str(), source.as_str())).collect();
    asterune_luau_lang::build_env(&borrowed)
}

pub fn capabilities() -> ServerCapabilities {
    ServerCapabilities {
        text_document_sync: Some(TextDocumentSyncCapability::Kind(TextDocumentSyncKind::FULL)),
        completion_provider: Some(CompletionOptions {
            trigger_characters: Some([".", ":", "\"", "'", "/", "@", "`"].map(str::to_owned).to_vec()),
            resolve_provider: Some(false),
            ..CompletionOptions::default()
        }),
        hover_provider: Some(HoverProviderCapability::Simple(true)),
        signature_help_provider: Some(SignatureHelpOptions {
            trigger_characters: Some(vec!["(".to_owned(), ",".to_owned()]),
            retrigger_characters: Some(vec![" ".to_owned()]),
            work_done_progress_options: WorkDoneProgressOptions::default(),
        }),
        definition_provider: Some(OneOf::Left(true)),
        type_definition_provider: Some(TypeDefinitionProviderCapability::Simple(true)),
        references_provider: Some(OneOf::Left(true)),
        document_highlight_provider: Some(OneOf::Left(true)),
        document_symbol_provider: Some(OneOf::Left(true)),
        workspace_symbol_provider: Some(OneOf::Left(true)),
        rename_provider: Some(OneOf::Right(RenameOptions {
            prepare_provider: Some(true),
            work_done_progress_options: WorkDoneProgressOptions::default(),
        })),
        folding_range_provider: Some(FoldingRangeProviderCapability::Simple(true)),
        document_formatting_provider: Some(OneOf::Left(true)),
        code_action_provider: Some(CodeActionProviderCapability::Options(CodeActionOptions {
            code_action_kinds: Some(vec![CodeActionKind::QUICKFIX, CodeActionKind::SOURCE_ORGANIZE_IMPORTS]),
            ..CodeActionOptions::default()
        })),
        inlay_hint_provider: Some(OneOf::Left(true)),
        semantic_tokens_provider: Some(SemanticTokensServerCapabilities::SemanticTokensOptions(SemanticTokensOptions {
            legend: SemanticTokensLegend {
                token_types: TOKEN_TYPES.iter().map(|name| SemanticTokenType::new(name)).collect(),
                token_modifiers: TOKEN_MODIFIERS.iter().map(|name| SemanticTokenModifier::new(name)).collect(),
            },
            range: Some(true),
            full: Some(SemanticTokensFullOptions::Bool(true)),
            ..SemanticTokensOptions::default()
        })),
        workspace: Some(WorkspaceServerCapabilities {
            workspace_folders: Some(WorkspaceFoldersServerCapabilities {
                supported: Some(true),
                change_notifications: Some(OneOf::Left(true)),
            }),
            file_operations: None,
        }),
        ..ServerCapabilities::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snippet_escapes_all_but_the_caret() {
        assert_eq!(snippet("print($0)"), Some("print($0)".to_owned()));
        assert_eq!(snippet("f(\"$x}\", $0)"), Some("f(\"\\$x\\}\", $0)".to_owned()));
        assert_eq!(snippet("plain"), None);
    }

    #[test]
    fn every_token_type_is_in_the_legend() {
        let kinds = [
            HighlightKind::Keyword,
            HighlightKind::Literal,
            HighlightKind::Operator,
            HighlightKind::Number,
            HighlightKind::String,
            HighlightKind::Comment,
            HighlightKind::DocComment,
            HighlightKind::Local,
            HighlightKind::Parameter,
            HighlightKind::SelfName,
            HighlightKind::Function,
            HighlightKind::Global,
            HighlightKind::Library,
            HighlightKind::Property,
            HighlightKind::Method,
            HighlightKind::Event,
            HighlightKind::Field,
            HighlightKind::Type,
            HighlightKind::Class,
            HighlightKind::EnumItem,
            HighlightKind::Child,
            HighlightKind::Constant,
            HighlightKind::Unresolved,
        ];
        for kind in kinds {
            assert!(token_type(kind).is_some(), "{kind:?}");
        }
    }
}
