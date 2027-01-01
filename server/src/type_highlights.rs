//! AST overlay for semantic highlighting inside type expressions.
//!
//! `asterune-luau-lang`'s highlighter currently leaves type references in alias bodies,
//! table type fields, and `read`/`write` access modifiers unclassified. This pass
//! walks `TypeExpr` nodes to fill in those spans until handled upstream.

use std::collections::HashMap;

use asterune_luau_lang::GlobalEnv;
use asterune_luau_lang::ast::{self, Access, TypeExpr, TypeExprKind, Visitor};
use asterune_luau_lang::features::highlight::{DECLARATION, Highlight, HighlightKind};
use asterune_luau_lang::lexer::{Token, TokenKind};
use asterune_luau_lang::parser::Parsed;

struct Types<'a> {
    env: &'a GlobalEnv,
    tokens: &'a [Token],
    found: HashMap<u32, (HighlightKind, u8)>,
}

impl Types<'_> {
    fn token_before(&self, start: u32) -> Option<Token> {
        let index = self.tokens.partition_point(|token| token.span.start < start);
        index.checked_sub(1).map(|index| self.tokens[index])
    }
}

impl Visitor for Types<'_> {
    fn type_expr(&mut self, ty: &TypeExpr) -> bool {
        match &ty.kind {
            TypeExprKind::Reference { prefix, name, .. } => {
                if let Some(prefix) = prefix {
                    self.found.insert(prefix.span.start, (HighlightKind::Local, 0));
                }
                if !name.text.is_empty() {
                    let kind = match prefix.is_none() && self.env.class_named(&name.text).is_some() {
                        true => HighlightKind::Class,
                        false => HighlightKind::Type,
                    };
                    self.found.insert(name.span.start, (kind, 0));
                }
            }
            TypeExprKind::Table { props, .. } => {
                for prop in props {
                    if prop.name.text.is_empty() {
                        continue;
                    }
                    self.found.insert(prop.name.span.start, (HighlightKind::Field, DECLARATION));
                    if prop.access != Access::ReadWrite
                        && let Some(token) = self.token_before(prop.name.span.start)
                        && token.kind == TokenKind::Name
                    {
                        self.found.insert(token.span.start, (HighlightKind::Keyword, 0));
                    }
                }
            }
            TypeExprKind::Function { params, generics, packs, .. } => {
                for param in params {
                    if let Some(name) = &param.name {
                        self.found.insert(name.span.start, (HighlightKind::Parameter, DECLARATION));
                    }
                }
                for generic in generics.iter().chain(packs) {
                    self.found.insert(generic.name.span.start, (HighlightKind::Type, DECLARATION));
                }
            }
            _ => {}
        }
        true
    }
}

pub fn type_names(parsed: &Parsed, env: &GlobalEnv) -> HashMap<u32, (HighlightKind, u8)> {
    let mut types = Types { env, tokens: &parsed.tokens, found: HashMap::new() };
    ast::walk_block(&mut types, &parsed.chunk.block);
    types.found
}

pub fn apply(highlights: &mut [Highlight], names: &HashMap<u32, (HighlightKind, u8)>) {
    for highlight in highlights {
        let Some((kind, modifiers)) = names.get(&highlight.start) else { continue };
        if matches!(highlight.kind, HighlightKind::Type | HighlightKind::Class) && *kind != HighlightKind::Keyword {
            continue;
        }
        highlight.kind = *kind;
        highlight.modifiers |= modifiers;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    use asterune_luau_lang::{DocId, Workspace, api, features::highlight};

    fn kinds(source: &str) -> Vec<(String, HighlightKind)> {
        let env = Arc::new(api::engine_env());
        let mut workspace = Workspace::new(env.clone());
        workspace.set_document(DocId(1), "a", source);
        let mut found = highlight::highlights(&workspace, DocId(1));
        let parsed = workspace.parsed(DocId(1)).unwrap();
        apply(&mut found, &type_names(&parsed, &env));
        found
            .iter()
            .map(|highlight| (source[highlight.start as usize..highlight.end as usize].to_owned(), highlight.kind))
            .collect()
    }

    fn kind_of(found: &[(String, HighlightKind)], text: &str, nth: usize) -> HighlightKind {
        found.iter().filter(|(candidate, _)| candidate == text).nth(nth).unwrap_or_else(|| panic!("no {text}")).1
    }

    #[test]
    fn alias_bodies_name_their_types_fields_and_access() {
        let found = kinds(
            "export type Service = {\n\tread seed: (notice: string?) -> (),\n\twrite toast: (string, { [string]: number }) -> Instance,\n}\n",
        );
        assert_eq!(kind_of(&found, "read", 0), HighlightKind::Keyword);
        assert_eq!(kind_of(&found, "write", 0), HighlightKind::Keyword);
        assert_eq!(kind_of(&found, "seed", 0), HighlightKind::Field);
        assert_eq!(kind_of(&found, "toast", 0), HighlightKind::Field);
        assert_eq!(kind_of(&found, "notice", 0), HighlightKind::Parameter);
        for nth in 0..3 {
            assert_eq!(kind_of(&found, "string", nth), HighlightKind::Type, "string #{nth}");
        }
        assert_eq!(kind_of(&found, "number", 0), HighlightKind::Type);
        assert_eq!(kind_of(&found, "Instance", 0), HighlightKind::Class);
    }

    #[test]
    fn a_module_prefix_is_a_name_and_values_are_untouched() {
        let found = kinds("local Errors = {}\nlocal e: Errors.Failure? = nil\nlocal read = 1\nprint(read)\n");
        assert_eq!(kind_of(&found, "Errors", 1), HighlightKind::Local);
        assert_eq!(kind_of(&found, "Failure", 0), HighlightKind::Type);
        assert_eq!(kind_of(&found, "read", 1), HighlightKind::Local);
    }
}
