use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use asterune_luau_lang::Severity;

use crate::projects::Projects;

pub fn run(args: &[String]) -> i32 {
    let fingerprints = args.iter().any(|arg| arg == "--fingerprints");
    let hints = args.iter().any(|arg| arg == "--hints");
    let roots: Vec<PathBuf> = args
        .iter()
        .filter(|arg| !arg.starts_with("--"))
        .map(|arg| std::fs::canonicalize(arg).unwrap_or_else(|_| PathBuf::from(arg)))
        .collect();
    let started = Instant::now();
    let mut projects = Projects::new(Arc::new(asterune_luau_lang::api::engine_env()));
    projects.load(&roots);
    let loaded = started.elapsed();
    let mut errors = 0;
    for project in &projects.projects {
        let checking = Instant::now();
        let mut counts = [0usize; 4];
        for doc in &project.documents {
            if project.derived.contains(doc) || projects.owner(*doc) != projects.projects.iter().position(|other| std::ptr::eq(other, project)) {
                continue;
            }
            let Some(analysis) = project.workspace.analysis(*doc) else { continue };
            let path = projects.path(*doc).map(|path| path.display().to_string()).unwrap_or_default();
            let name = project.workspace.document(*doc).map(|document| document.name.clone()).unwrap_or_default();
            for diagnostic in &analysis.diagnostics {
                let index = diagnostic.severity as usize;
                counts[index] += 1;
                if diagnostic.severity == Severity::Hint && !hints {
                    continue;
                }
                let at = analysis.parsed.lines.position(diagnostic.span.start);
                if fingerprints {
                    let module = name.rsplit('/').next().unwrap_or(&name).trim_end_matches(".astra");
                    let start = analysis.parsed.lines.line_start(at.line) as usize;
                    let end = analysis.parsed.lines.line_end(at.line) as usize;
                    let line = analysis.source.get(start..end).unwrap_or_default().trim();
                    let message = diagnostic.message.replace(['\t', '\n'], " ");
                    println!("{module}\t{}\t{message}\t{line}", diagnostic.code);
                } else {
                    println!(
                        "{path}:{}:{}: {} {}: {}",
                        at.line + 1,
                        at.column + 1,
                        diagnostic.severity.name(),
                        diagnostic.code,
                        diagnostic.message
                    );
                }
            }
        }
        errors += counts[0];
        eprintln!(
            "{} ({}, {}): {} scripts, {} errors, {} warnings, {} infos, {} hints, checked in {:?}",
            project.name,
            crate::projects::kind_name(project.kind),
            project.root.display(),
            project.documents.len(),
            counts[0],
            counts[1],
            counts[2],
            counts[3],
            checking.elapsed()
        );
    }
    eprintln!("loaded in {loaded:?}, total {:?}", started.elapsed());
    i32::from(errors > 0)
}
