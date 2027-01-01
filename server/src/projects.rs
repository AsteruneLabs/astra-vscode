use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use asterune_astra_project::discover::{self, Registry};
use asterune_astra_project::manifest::{GAME_FILE, PACKAGE_FILE};
use asterune_astra_project::package::Package;
use asterune_astra_project::program::{self, Docs, Program, ProgramKind};
use asterune_luau_lang::{DocId, GlobalEnv, Workspace};

pub const NATIVE_LIST: &str = ".asterune/native/modules.json";

pub struct Project {
    pub kind: ProgramKind,
    pub name: String,
    pub root: PathBuf,
    pub group: PathBuf,
    pub workspace: Workspace,
    pub inputs: Vec<PathBuf>,
    pub derived: HashSet<DocId>,
    /// Suppresses background diagnostics; only open files report diagnostics.
    pub quiet: bool,
    pub documents: Vec<DocId>,
}

impl Project {
    pub fn holds(&self, doc: DocId) -> bool {
        self.workspace.document(doc).is_some()
    }

    fn owns(&self, doc: DocId) -> bool {
        self.holds(doc) && !self.derived.contains(&doc)
    }
}

pub fn kind_name(kind: ProgramKind) -> &'static str {
    match kind {
        ProgramKind::Game => "game",
        ProgramKind::Package => "package",
        ProgramKind::Plugin => "plugin",
        ProgramKind::Folder => "folder",
    }
}

#[derive(Default)]
struct Paths {
    by_path: HashMap<PathBuf, DocId>,
    by_doc: HashMap<DocId, PathBuf>,
    next: u32,
}

impl Docs for Paths {
    fn doc(&mut self, path: &Path) -> DocId {
        if let Some(doc) = self.by_path.get(path) {
            return *doc;
        }
        self.next += 1;
        let doc = DocId(self.next);
        self.by_path.insert(path.to_path_buf(), doc);
        self.by_doc.insert(doc, path.to_path_buf());
        doc
    }
}

pub struct Projects {
    pub env: Arc<GlobalEnv>,
    pub projects: Vec<Project>,
    paths: Paths,
    open: HashMap<DocId, String>,
    pub roots: Vec<PathBuf>,
    pub engine: Option<PathBuf>,
    engine_packages: Vec<Package>,
    loose: Workspace,
}

pub fn is_engine_checkout(root: &Path) -> bool {
    root.join("engine/assets/scripts/runtime").join(PACKAGE_FILE).is_file()
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_default()
}

impl Projects {
    pub fn new(env: Arc<GlobalEnv>) -> Self {
        let loose = Workspace::new(env.clone());
        Projects {
            env,
            projects: Vec::new(),
            paths: Paths::default(),
            open: HashMap::new(),
            roots: Vec::new(),
            engine: None,
            engine_packages: Vec::new(),
            loose,
        }
    }

    pub fn path(&self, doc: DocId) -> Option<&Path> {
        self.paths.by_doc.get(&doc).map(PathBuf::as_path)
    }

    pub fn doc_of(&self, path: &Path) -> Option<DocId> {
        self.paths.by_path.get(path).copied()
    }

    pub fn load(&mut self, roots: &[PathBuf]) {
        let mut roots: Vec<PathBuf> = roots.iter().filter(|root| root.is_dir()).cloned().collect();
        // Load engine checkouts first so dependent games/plugins resolve engine packages.
        roots.sort_by_key(|root| !is_engine_checkout(root));
        roots.dedup();
        for root in roots {
            if self.engine.is_none() && is_engine_checkout(&root) {
                self.engine = Some(root.clone());
                self.engine_packages = discover::discover(&root.join("engine")).packages;
            }
            if !self.roots.contains(&root) {
                self.roots.push(root.clone());
            }
            self.load_root(&root);
        }
    }

    pub fn reload_root(&mut self, root: &Path) {
        self.projects.retain(|project| project.group != root);
        if self.engine.as_deref() == Some(root) {
            self.engine_packages = discover::discover(&root.join("engine")).packages;
        }
        self.load_root(root);
    }

    fn registry(&self, package: &Package, found: &[Package]) -> Registry {
        Registry::new(
            discover::derived_packages(package.dir())
                .into_iter()
                .chain(found.iter().cloned())
                .chain(self.engine_packages.iter().cloned()),
        )
    }

    fn load_root(&mut self, root: &Path) {
        let engine = is_engine_checkout(root);
        let found = discover::discover(root);
        let mut programs = Vec::new();
        for package in &found.packages {
            let registry = self.registry(package, &found.packages);
            programs.push((program::program(package, &registry, &mut self.paths), false));
        }
        if !found.loose.is_empty() || found.packages.is_empty() && !engine {
            let registry = Registry::new(found.packages.iter().chain(&self.engine_packages).cloned());
            let mut loose = program::folder(root, &found.loose, &registry, &mut self.paths);
            if engine {
                loose.name = "Engine checkout (other files)".to_owned();
            }
            programs.push((loose, engine));
        }
        for (program, quiet) in programs {
            let mut project = self.build(program, root);
            project.quiet = quiet;
            self.projects.push(project);
        }
    }

    fn build(&mut self, program: Program, group: &Path) -> Project {
        let open = &self.open;
        let paths = &self.paths;
        let mut workspace = program.workspace(self.env.clone(), &|path| {
            paths
                .by_path
                .get(path)
                .and_then(|doc| open.get(doc).cloned())
                .unwrap_or_else(|| read(path))
        });
        let mut derived: HashSet<DocId> = program
            .documents
            .iter()
            .filter(|document| !document.own)
            .map(|document| document.doc)
            .collect();
        let mut documents: Vec<DocId> = program.documents.iter().map(|document| document.doc).collect();
        let mut inputs = program.inputs.clone();
        if program.kind == ProgramKind::Game {
            inputs.push(program.root.join("sourcemap.json"));
            inputs.push(program.root.join(NATIVE_LIST));
            for (doc, name, text) in native_modules(&program.root, &mut self.paths) {
                workspace.set_package(doc, &name, &text);
                derived.insert(doc);
                documents.push(doc);
            }
        }
        Project {
            kind: program.kind,
            name: program.name,
            root: program.root,
            group: group.to_path_buf(),
            workspace,
            inputs,
            derived,
            documents,
            quiet: false,
        }
    }

    pub fn owner(&self, doc: DocId) -> Option<usize> {
        self.projects
            .iter()
            .position(|project| project.owns(doc))
            .or_else(|| self.projects.iter().position(|project| project.holds(doc)))
    }

    pub fn workspace(&self, doc: DocId) -> Option<&Workspace> {
        match self.owner(doc) {
            Some(index) => Some(&self.projects[index].workspace),
            None => self.loose.document(doc).is_some().then_some(&self.loose),
        }
    }

    pub fn set_open(&mut self, path: &Path, text: &str) -> DocId {
        let doc = self.paths.doc(path);
        self.open.insert(doc, text.to_owned());
        self.set_text(doc, text);
        if self.owner(doc).is_none() {
            let name = path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
            self.loose.set_document(doc, name, text);
        }
        doc
    }

    pub fn close(&mut self, path: &Path) {
        let Some(doc) = self.doc_of(path) else { return };
        self.open.remove(&doc);
        if self.owner(doc).is_none() {
            self.loose.remove_document(doc);
        } else {
            self.set_text(doc, &read(path));
        }
    }

    pub fn is_open(&self, doc: DocId) -> bool {
        self.open.contains_key(&doc)
    }

    pub fn open_documents(&self) -> Vec<DocId> {
        self.open.keys().copied().collect()
    }

    fn set_text(&mut self, doc: DocId, text: &str) {
        for project in &mut self.projects {
            let Some(name) = project.workspace.document(doc).map(|document| document.name.clone()) else { continue };
            project.workspace.set_document(doc, name, text);
        }
    }

    pub fn file_changed(&mut self, path: &Path) {
        let Some(doc) = self.doc_of(path) else { return };
        if !self.open.contains_key(&doc) {
            self.set_text(doc, &read(path));
        }
    }

    pub fn root_of(&self, path: &Path) -> Option<PathBuf> {
        self.roots
            .iter()
            .filter(|root| path.starts_with(root))
            .max_by_key(|root| root.components().count())
            .cloned()
    }

    pub fn is_input(&self, path: &Path) -> bool {
        let name = path.file_name().and_then(|name| name.to_str()).unwrap_or("");
        matches!(name, GAME_FILE | PACKAGE_FILE | "sourcemap.json")
            || path.ends_with(NATIVE_LIST)
            || self.projects.iter().any(|project| project.inputs.iter().any(|input| input == path))
    }

    pub fn quiet(&self, doc: DocId) -> bool {
        self.owner(doc).is_some_and(|index| self.projects[index].quiet)
    }
}

fn native_modules(root: &Path, docs: &mut dyn Docs) -> Vec<(DocId, String, String)> {
    #[derive(serde::Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Module {
        name: String,
        astra_type: Option<String>,
    }
    #[derive(serde::Deserialize)]
    struct List {
        #[serde(default)]
        modules: Vec<Module>,
    }
    let list: List = std::fs::read_to_string(root.join(NATIVE_LIST))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or(List { modules: Vec::new() });
    list.modules
        .into_iter()
        .filter_map(|module| {
            let astra_type = module.astra_type?;
            let path = root.join(".asterune/native").join(format!("{}.d.astra", module.name));
            Some((
                docs.doc(&path),
                format!("@native/{}", module.name),
                format!(
                    "--!strict\n-- The native module {name} (native/{name}/), as its last build exported it.\n\
                     local module: {astra_type} = nil :: any\nreturn module\n",
                    name = module.name
                ),
            ))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(root: &Path, files: &[(&str, &str)]) {
        for (path, text) in files {
            let path = root.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("astra-ls-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn env() -> Arc<GlobalEnv> {
        Arc::new(asterune_luau_lang::api::engine_env())
    }

    fn problems(projects: &Projects, path: &Path) -> Vec<String> {
        let doc = projects.doc_of(path).expect("a document");
        let workspace = projects.workspace(doc).expect("a project");
        workspace
            .analysis(doc)
            .expect("checked")
            .diagnostics
            .iter()
            .filter(|diagnostic| diagnostic.severity != asterune_luau_lang::Severity::Hint)
            .map(|diagnostic| format!("{}: {}", diagnostic.code, diagnostic.message))
            .collect()
    }

    #[test]
    fn checkout_packages_are_programs_and_leftovers_are_quiet() {
        let root = scratch("checkout");
        write(
            &root,
            &[
                (
                    "engine/assets/scripts/runtime/package.json",
                    r#"{ "name": "@asterune/runtime", "asterune": "*", "astra": { "implicit": true, "roots": { ".": "Shared/Asterune/Runtime" } } }"#,
                ),
                ("engine/assets/scripts/runtime/init.astra", "return { version = 1 }\n"),
                (
                    "engine/assets/scripts/core/package.json",
                    r#"{ "name": "@asterune/core", "asterune": "*", "astra": { "mode": "strict", "roots": { "CoreScripts": "EngineUI/CoreScripts", "AstGui": "EngineUI/AstGui:ScreenGui" } } }"#,
                ),
                ("engine/assets/scripts/core/CoreScripts/Chat.astra", "return { open = true }\n"),
                (
                    "engine/assets/scripts/core/AstGui/StarterScript.client.astra",
                    "--!strict\nlocal EngineUI = game:GetService(\"EngineUI\")\nlocal Chat = require(EngineUI.CoreScripts.Chat)\nlocal s: string = Chat.open\n",
                ),
                ("engine/dev/places/old.astra", "print(Debris)\n"),
            ],
        );
        let mut projects = Projects::new(env());
        projects.load(&[root.clone()]);
        assert_eq!(projects.engine.as_deref(), Some(root.as_path()));
        let starter = root.join("engine/assets/scripts/core/AstGui/StarterScript.client.astra");
        let owner = projects.owner(projects.doc_of(&starter).unwrap()).unwrap();
        assert_eq!(projects.projects[owner].name, "@asterune/core");
        assert_eq!(problems(&projects, &starter), ["type-mismatch: Type 'boolean' could not be converted into 'string'"]);
        let runtime = projects.doc_of(&root.join("engine/assets/scripts/runtime/init.astra")).unwrap();
        let runtime_owner = projects.owner(runtime).unwrap();
        assert_eq!(projects.projects[runtime_owner].name, "@asterune/runtime", "a package answers for its own files");
        let old = projects.doc_of(&root.join("engine/dev/places/old.astra")).unwrap();
        assert!(projects.quiet(old));
        assert!(!projects.quiet(projects.doc_of(&starter).unwrap()));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn game_links_roots_scenes_and_packages() {
        let root = scratch("game");
        write(
            &root,
            &[
                ("asterune.json", r#"{ "name": "Demo", "start": "main" }"#),
                ("Shared/Combat/init.astra", "local Damage = require(script.Damage)\nreturn { hit = Damage.amount }\n"),
                ("Shared/Combat/Damage.astra", "return { amount = 5 }\n"),
                (
                    "Server/Boot.server.astra",
                    "--!strict\nlocal Combat = require(game:GetService(\"Shared\").Combat)\nlocal Runtime = require(\"@asterune/runtime\")\nlocal n: number = Combat.hit\nlocal s: string = Combat.hit\nlocal v: number = Runtime.version\nprint(n, s, v)\n",
                ),
                ("scenes/main/Door.client.astra", "local World = script.Parent\nprint(World)\n"),
                (
                    ".asterune/astra/packages/@asterune/runtime/package.json",
                    r#"{ "name": "@asterune/runtime", "asterune": "*", "astra": { "implicit": true, "roots": { ".": "Shared/Asterune/Runtime" } } }"#,
                ),
                (".asterune/astra/packages/@asterune/runtime/init.astra", "return { version = 1 }\n"),
                (
                    NATIVE_LIST,
                    r#"{ "modules": [{ "name": "noise", "library": "x.so", "sha256": "0", "astraType": "{ perlin: (x: number) -> number }" }] }"#,
                ),
                ("Shared/Noise.astra", "--!strict\nlocal Noise = require(\"@native/noise\")\nlocal v: number = Noise.perlin(1)\nlocal s: string = Noise.perlin(2)\nreturn v\n"),
            ],
        );
        let mut projects = Projects::new(env());
        projects.load(&[root.clone()]);
        assert_eq!(projects.projects.len(), 1);
        let project = &projects.projects[0];
        assert_eq!((project.kind, project.name.as_str()), (ProgramKind::Game, "Demo"));
        let found = problems(&projects, &root.join("Server/Boot.server.astra"));
        assert_eq!(found, ["type-mismatch: Type 'number' could not be converted into 'string'"]);

        let noise = problems(&projects, &root.join("Shared/Noise.astra"));
        assert_eq!(noise, ["type-mismatch: Type 'number' could not be converted into 'string'"]);

        let door = projects.doc_of(&root.join("scenes/main/Door.client.astra")).unwrap();
        let tree = project.workspace.tree();
        let node = tree.node_of_document(door).unwrap();
        assert!(tree.path(node).ends_with("World.Door"), "{}", tree.path(node));
        assert_eq!(tree.get(node).unwrap().class, "Script");
        let package = projects.doc_of(&root.join(".asterune/astra/packages/@asterune/runtime/init.astra")).unwrap();
        assert!(project.derived.contains(&package));
        assert!(tree.path(tree.node_of_document(package).unwrap()).ends_with("Shared.Asterune.Runtime"));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn plugin_has_the_api_and_requires_by_path() {
        let root = scratch("plugin");
        write(
            &root,
            &[
                (
                    "package.json",
                    r#"{ "name": "@me/palette", "version": "1.0.0", "asterune": "*", "roles": ["editor"] }"#,
                ),
                (
                    ".asterune/astra/packages/@asterune/studio-api/package.json",
                    r#"{ "name": "@asterune/studio-api", "asterune": "*", "astra": { "alias": "@studio", "roots": { ".": "EngineUI/StudioApi" } } }"#,
                ),
                (".asterune/astra/packages/@asterune/studio-api/init.astra", "local UI = require(\"@self/ui\")\nreturn { ui = UI, version = 2 }\n"),
                (".asterune/astra/packages/@asterune/studio-api/ui.astra", "return { gap = 8 }\n"),
                ("editor/Util.astra", "return { twice = function(x: number): number return x * 2 end }\n"),
                (
                    "editor/init.astra",
                    "--!strict\nlocal Studio = require(\"@studio\")\nlocal Util = require(\"@self/Util\")\nlocal v: number = Studio.version + Studio.ui.gap + Util.twice(2)\nlocal bad: string = Util.twice(1)\nreturn v\n",
                ),
            ],
        );
        let mut projects = Projects::new(env());
        projects.load(&[root.clone()]);
        let found = problems(&projects, &root.join("editor/init.astra"));
        assert_eq!(found, ["type-mismatch: Type 'number' could not be converted into 'string'"]);
        let init = projects.doc_of(&root.join("editor/init.astra")).unwrap();
        let project = &projects.projects[projects.owner(init).unwrap()];
        assert_eq!(project.kind, ProgramKind::Plugin);
        let resolved = |spec: &str| project.workspace.resolve_require(init, spec).and_then(|doc| projects.path(doc).map(Path::to_path_buf));
        let api = root.join(".asterune/astra/packages/@asterune/studio-api");
        assert_eq!(resolved("@self/Util"), Some(root.join("editor/Util.astra")));
        assert_eq!(resolved("@studio/ui"), Some(api.join("ui.astra")));
        assert_eq!(resolved("@studio"), Some(api.join("init.astra")));
        assert_eq!(resolved("./Nope"), None);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn open_text_overrides_file_until_closed() {
        let root = scratch("open");
        write(&root, &[("A.astra", "--!strict\nlocal x: number = 1\nreturn x\n")]);
        let mut projects = Projects::new(env());
        projects.load(&[root.clone()]);
        let path = root.join("A.astra");
        assert!(problems(&projects, &path).is_empty());
        projects.set_open(&path, "--!strict\nlocal x: number = \"no\"\nreturn x\n");
        assert_eq!(problems(&projects, &path).len(), 1);
        projects.close(&path);
        assert!(problems(&projects, &path).is_empty());
        std::fs::remove_dir_all(root).unwrap();
    }
}
