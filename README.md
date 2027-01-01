# Astra for VS Code

VS Code extension and LSP server (`astra-ls`) for Astra, Asterune's Luau-based scripting language. Built on the same `asterune-luau-lang` and `asterune-astra-project` crates used by Asterune Studio.

- `server/`: `astra-ls`, a Rust language server wrapping `asterune-luau-lang`.
- `editors/vscode/`: VS Code extension containing the TextMate grammar, Asterune Dark/Light color themes, snippets, and LSP client.

## Features

| Area | Capabilities |
|---|---|
| Diagnostics | `strict`, `nonstrict`, and `nocheck` analysis for open files and background workspace scripts |
| Completion | Members, globals, services, scene instances, enum items, `require` paths, types, keywords, snippets, and auto-inserted `GetService` calls |
| Hover & Signatures | Type info, docs, tags (`read-only`, `deprecated`, `server only`), and instance paths |
| Navigation | Go to definition (scripts, `require` paths, engine API definitions), references, document highlights, cross-module rename, document/workspace symbols |
| Highlighting | TextMate grammar (`\|>`, `try`, `opaque type`, `const`, attributes, string interpolation, `---` docs) overlaid with semantic tokens |
| Editing | Document formatting, organize imports, quick fixes (import service, typo fix, mark unused), inlay type hints, folding ranges |

## Project Discovery

`astra-ls` discovers projects in workspace folders and any paths configured in `astra.projects` using `asterune-astra-project`:

- **Games (`asterune.json`)**: Maps `Shared/`, `Server/`, and `Client/` to services, mounts the start scene's scripts under `World`, and resolves `.server`/`.client`/`.script` and `init` modules. Uses `sourcemap.json` for instance classes, `.asterune/astra/packages/@asterune/*` (or a configured engine checkout) for engine packages, and `.asterune/native/modules.json` for `@native/<name>` types.
- **Packages (`package.json` with an `"asterune"` field)**: Resolves dependencies via `astra.roots`. Packages with the `editor` role load as Studio plugins from `editor/` with `@asterune/studio-api` (`@studio`).
- **Engine checkout ([`asterune`](https://github.com/AsteruneLabs/asterune))**: Loads every package under `engine/` as a program. Loose `.astra` files outside any package only report diagnostics while open.
- **Plain folders**: Resolves `require("./x")`, `@self/`, and `..` by filesystem path.

To work on Studio's Astra source, open the engine repository or add it via `astra.projects` (**Astra: Add Project Folder...**).

CLI typechecking:

```sh
astra-ls --check path/to/asterune                  # path:line:col: severity code: message
astra-ls --check path/to/asterune --fingerprints   # module\tcode\tmessage\tline format
```

## Build & Test

```sh
cargo build --release                 # builds target/release/astra-ls
cargo test                            # server unit tests
cd editors/vscode
npm install
npm run check && npm test             # TypeScript typecheck + grammar tests
npm run package                       # builds astra-<version>.vsix with bundled server
code --install-extension astra-0.1.0.vsix
```

Run `npm run grammar` to regenerate the TextMate grammar and themes from `scripts/grammar.py` and `scripts/themes.py`. When Studio's palette (`EditorTheme.astra`, `Tokens.astra`) changes, update `scripts/themes.py` and regenerate.

`server/Cargo.toml` takes the engine crates from the [engine repository](https://github.com/AsteruneLabs/asterune), and `Cargo.lock` pins their commit. Run `cargo update -p asterune-luau-lang` to move to the latest `main`. To build against a local engine checkout:

```sh
cargo build --release \
  --config 'patch."https://github.com/AsteruneLabs/asterune".asterune-luau-lang.path="../asterune/crates/luau-lang"' \
  --config 'patch."https://github.com/AsteruneLabs/asterune".asterune-astra-project.path="../asterune/crates/astra-project"'
```

In development, the extension falls back to `../../target/release/astra-ls` (then `debug`) if no server is bundled. `astra.server.path` overrides this lookup.

## Release Checklist

- **Engine version**: Update the engine crates in `Cargo.lock` to the commit of the matching engine release.
- **Marketplace metadata**: Replace the placeholder `publisher` (`asterune`) in `editors/vscode/package.json`. Build platform-specific VSIX packages in CI (`vsce package --target <target>`).
- **Type-position highlighting**: `server/src/type_highlights.rs` works around missing type-reference and `read`/`write` highlighting in `crates/luau-lang/src/features/highlight.rs`. Remove it once handled upstream in `asterune-luau-lang`.
