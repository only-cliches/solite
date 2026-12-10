use std::fmt;
use std::fs;
use std::io;
use std::path::Path;

use oxc_allocator::Allocator;
use oxc_ast::ast::Statement;
use oxc_codegen::{Codegen, CodegenOptions, IndentChar};
use oxc_parser::Parser;
use oxc_semantic::SemanticBuilder;
use oxc_span::SourceType;
use oxc_transformer::{TransformOptions, Transformer};

#[derive(Debug)]
pub enum CompileError {
    Io(io::Error),
    Parse(String),
    Transform(String),
    Jsx(String),
}

impl fmt::Display for CompileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(err) => write!(f, "{err}"),
            Self::Parse(err) => write!(f, "{err}"),
            Self::Transform(err) => write!(f, "{err}"),
            Self::Jsx(err) => write!(f, "{err}"),
        }
    }
}

impl std::error::Error for CompileError {}

impl From<io::Error> for CompileError {
    fn from(value: io::Error) -> Self {
        Self::Io(value)
    }
}

pub fn compile_component_file(path: &Path) -> Result<String, CompileError> {
    let source = fs::read_to_string(path)?;
    compile_component_source(path, &source)
}

pub fn compile_component_source(path: &Path, source: &str) -> Result<String, CompileError> {
    compile_module_source(path, source)
}

pub fn compile_module_source(path: &Path, source: &str) -> Result<String, CompileError> {
    if !needs_compile(path) {
        return Ok(source.to_string());
    }

    let source_type = source_type_for_path(path);
    let lowered = if source_type.is_jsx() || source.contains("</") || source.contains("/>") {
        transform_jsx_source(path, source)?
    } else {
        source.to_string()
    };

    if source_type.is_typescript() {
        strip_typescript(path, &lowered, source_type)
    } else {
        Ok(lowered)
    }
}

pub fn is_compilable_module(path: &Path) -> bool {
    needs_compile(path)
}

/// A module specifier referenced by a static `import`/`export … from`/`export *`
/// statement, paired with the byte range of its source-string literal (quotes
/// included).
struct SpecifierSpan {
    value: String,
    start: usize,
    end: usize,
}

/// Parse `js_source` as an ES module, rewrite each static import/export
/// specifier through `rewrite`, and return the rewritten source alongside every
/// original specifier in source order.
///
/// `rewrite` is called once per specifier in source order; returning `Some(new)`
/// replaces the specifier (re-quoted), and `None` leaves it untouched. The
/// returned specifier list is useful for walking a module graph — the `solite`
/// CLI uses it to discover relative imports while rewriting `.tsx`/`.ts`/`.jsx`
/// extensions to the `.js` keys it emits.
pub fn map_module_specifiers(
    js_source: &str,
    mut rewrite: impl FnMut(&str) -> Option<String>,
) -> Result<(String, Vec<String>), CompileError> {
    let allocator = Allocator::default();
    let parsed = Parser::new(&allocator, js_source, SourceType::mjs()).parse();
    if !parsed.errors.is_empty() {
        return Err(CompileError::Parse(
            parsed
                .errors
                .iter()
                .map(|err| err.to_string())
                .collect::<Vec<_>>()
                .join("; "),
        ));
    }

    let mut specs: Vec<SpecifierSpan> = Vec::new();
    for stmt in &parsed.program.body {
        let source = match stmt {
            Statement::ImportDeclaration(decl) => Some(&decl.source),
            Statement::ExportAllDeclaration(decl) => Some(&decl.source),
            Statement::ExportNamedDeclaration(decl) => decl.source.as_ref(),
            _ => None,
        };
        if let Some(lit) = source {
            specs.push(SpecifierSpan {
                value: lit.value.as_str().to_string(),
                start: lit.span.start as usize,
                end: lit.span.end as usize,
            });
        }
    }

    let specifiers: Vec<String> = specs.iter().map(|spec| spec.value.clone()).collect();
    let replacements: Vec<Option<String>> = specs.iter().map(|spec| rewrite(&spec.value)).collect();

    // Apply replacements back-to-front so earlier byte offsets stay valid.
    let mut output = js_source.to_string();
    for (spec, replacement) in specs.iter().zip(replacements.iter()).rev() {
        if let Some(replacement) = replacement {
            output.replace_range(spec.start..spec.end, &format!("\"{replacement}\""));
        }
    }

    Ok((output, specifiers))
}

fn needs_compile(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| matches!(ext, "jsx" | "tsx" | "ts"))
}

fn source_type_for_path(path: &Path) -> SourceType {
    SourceType::from_path(path).unwrap_or_else(|_| {
        match path.extension().and_then(|ext| ext.to_str()) {
            Some("tsx") => SourceType::tsx(),
            Some("ts") => SourceType::ts(),
            Some("jsx") => SourceType::jsx(),
            _ => SourceType::mjs(),
        }
    })
}

fn strip_typescript(
    path: &Path,
    source: &str,
    original_source_type: SourceType,
) -> Result<String, CompileError> {
    let allocator = Allocator::default();
    let parse_source_type = if original_source_type.is_typescript() {
        original_source_type.with_jsx(false)
    } else {
        SourceType::mjs()
    };

    let parsed = Parser::new(&allocator, source, parse_source_type).parse();
    if !parsed.errors.is_empty() {
        return Err(CompileError::Parse(format_diagnostics(
            "parse",
            parsed.errors,
        )));
    }

    let mut program = parsed.program;
    let semantic = SemanticBuilder::new()
        .with_excess_capacity(2.0)
        .with_enum_eval(true)
        .build(&program);
    if !semantic.errors.is_empty() {
        return Err(CompileError::Parse(format_diagnostics(
            "semantic",
            semantic.errors,
        )));
    }

    let options = TransformOptions::default();
    let transformed = Transformer::new(&allocator, path, &options)
        .build_with_scoping(semantic.semantic.into_scoping(), &mut program);
    if !transformed.errors.is_empty() {
        return Err(CompileError::Transform(format_diagnostics(
            "transform",
            transformed.errors,
        )));
    }

    let options = CodegenOptions {
        indent_char: IndentChar::Space,
        indent_width: 2,
        ..CodegenOptions::default()
    };
    Ok(Codegen::new().with_options(options).build(&program).code)
}

fn format_diagnostics(label: &str, diagnostics: Vec<oxc_diagnostics::OxcDiagnostic>) -> String {
    diagnostics
        .into_iter()
        .map(|diagnostic| format!("{label} error: {diagnostic:?}"))
        .collect::<Vec<_>>()
        .join("\n")
}

fn transform_jsx_source(path: &Path, source: &str) -> Result<String, CompileError> {
    use crate::solidjs_compiler::{CompileOptions, Generate, compile};

    let options = CompileOptions {
        filename: Some(path.to_string_lossy().into_owned()),
        module_name: "solite-runtime".into(),
        generate: Generate::Universal,
        built_ins: [
            "For", "Show", "Switch", "Match", "Loading", "Reveal", "Repeat", "Errored",
        ]
        .into_iter()
        .map(str::to_owned)
        .collect(),
        ..CompileOptions::default()
    };
    compile(source, &options)
        .map(|output| output.code)
        .map_err(|err| CompileError::Jsx(err.to_string()))
}
