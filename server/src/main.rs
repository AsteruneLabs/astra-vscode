mod check;
mod projects;
mod server;
mod text;
mod type_highlights;

use std::path::PathBuf;

use lsp_server::Connection;
use lsp_types::InitializeParams;

fn main() {
    if std::env::args().any(|arg| arg == "--version") {
        println!("astra-ls {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("--check") {
        std::process::exit(check::run(&args[1..]));
    }
    let (connection, io_threads) = Connection::stdio();
    let Ok((id, params)) = connection.initialize_start() else { return };
    let init: InitializeParams = serde_json::from_value(params).unwrap_or_default();
    let options: server::Options = init
        .initialization_options
        .clone()
        .and_then(|options| serde_json::from_value(options).ok())
        .unwrap_or_default();
    let mut roots: Vec<PathBuf> = init
        .workspace_folders
        .iter()
        .flatten()
        .filter_map(|folder| text::uri_to_path(&folder.uri))
        .collect();
    #[allow(deprecated)]
    if roots.is_empty()
        && let Some(root) = init.root_uri.as_ref().and_then(text::uri_to_path)
    {
        roots.push(root);
    }
    let result = serde_json::json!({
        "capabilities": server::capabilities(),
        "serverInfo": { "name": "astra-ls", "version": env!("CARGO_PKG_VERSION") },
    });
    if connection.initialize_finish(id, result).is_err() {
        return;
    }
    server::Server::new(connection, options, roots).run();
    let _ = io_threads.join();
}
