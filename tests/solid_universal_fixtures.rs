#![cfg(feature = "jsx-compiler")]

use std::path::Path;

use oxc_allocator::Allocator;
use oxc_parser::Parser;
use oxc_span::SourceType;

const FIXTURES: &[&str] = &[
    "attributeExpressions",
    "components",
    "conditionalExpressions",
    "fragments",
    "insertChildren",
    "simpleElements",
    "textInterpolation",
];

#[test]
fn solid_universal_fixtures_compile_to_plain_js() {
    let root = Path::new("tests/fixtures/solid_universal");
    for name in FIXTURES {
        let path = root.join(name).join("code.js");
        let source = std::fs::read_to_string(&path).expect("read JSX fixture source");
        let compile_path = path.with_extension("jsx");
        let output = solite::compile_component_source(&compile_path, &source)
            .unwrap_or_else(|err| panic!("{name} failed to compile: {err}"));
        let allocator = Allocator::default();
        let parsed = Parser::new(&allocator, &output, SourceType::mjs()).parse();
        assert!(
            parsed.errors.is_empty(),
            "{name} generated invalid JavaScript: {:?}\n{output}",
            parsed.errors
        );
    }
}
