//! Sub-phase 1.1 parser tests: per-language fixture assertions, signature
//! bounds, robustness (never panic), hash stability/sensitivity, and
//! unresolved-edge assertions.

#![allow(clippy::unwrap_used, clippy::panic)]

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use agent_core::types::{CodeEntity, EdgeType, EntityType, Language};
use chrono::DateTime;
use knowledge::extract::{EdgeSource, ParseContext, UnresolvedEdge};
use knowledge::parser::{ParserKind, ParserRegistry};

fn ctx() -> ParseContext {
    ParseContext {
        git_commit: "test-commit".to_string(),
        indexed_at: DateTime::from_timestamp(1_700_000_000, 0).unwrap(),
    }
}

fn fixture_src(name: &str) -> Vec<u8> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name);
    std::fs::read(&path).unwrap_or_else(|e| panic!("read fixture {name}: {e}"))
}

fn parse(
    fixture: &str,
    language: Language,
    fake_path: &str,
) -> knowledge::extract::ExtractionOutcome {
    let registry = ParserRegistry::new();
    registry.parse_file(
        Path::new(fake_path),
        language,
        &fixture_src(fixture),
        &ctx(),
    )
}

fn by_name<'a>(entities: &'a [CodeEntity], name: &str) -> &'a CodeEntity {
    entities.iter().find(|e| e.name == name).unwrap_or_else(|| {
        panic!(
            "entity {name:?} not found; have: {:?}",
            entities
                .iter()
                .map(|e| (&e.name, e.entity_type))
                .collect::<Vec<_>>()
        )
    })
}

fn source_qualified(edge: &UnresolvedEdge, entities: &[CodeEntity]) -> String {
    match &edge.source {
        EdgeSource::Entity(id) => entities
            .iter()
            .find(|e| &e.entity_id == id)
            .map(|e| e.qualified_name.clone())
            .unwrap_or_else(|| panic!("edge source entity {id:?} missing")),
        EdgeSource::FileModule(m) => m.clone(),
    }
}

fn has_edge(
    edges: &[UnresolvedEdge],
    entities: &[CodeEntity],
    edge_type: EdgeType,
    target: &str,
    source_qualified_name: &str,
) -> bool {
    edges.iter().any(|e| {
        e.edge_type == edge_type
            && e.target_name == target
            && source_qualified(e, entities) == source_qualified_name
    })
}

#[test]
fn registry_has_ten_kinds() {
    let registry = ParserRegistry::new();
    assert_eq!(registry.len(), 10);
    for kind in ParserKind::all() {
        assert!(
            registry.language(kind).is_some(),
            "missing grammar {kind:?}"
        );
    }
    assert_eq!(
        ParserKind::from_language_ext(Language::TypeScript, Path::new("a.tsx")),
        Some(ParserKind::Tsx)
    );
    assert_eq!(
        ParserKind::from_language_ext(Language::C, Path::new("a.h")),
        Some(ParserKind::C)
    );
    assert_eq!(
        ParserKind::from_language_ext(Language::Unknown, Path::new("a.hpp")),
        Some(ParserKind::Cpp)
    );
}

#[test]
fn rust_fixture_entities() {
    let out = parse("test_entities.rs", Language::Rust, "src/lib.rs");
    let e = &out.entities;

    let add = by_name(e, "add");
    assert_eq!(add.entity_type, EntityType::Function);
    assert_eq!(add.qualified_name, "add");
    assert!(add.is_public);
    assert!(!add.is_test);
    assert_eq!(add.doc_comment.as_deref(), Some("Adds two numbers."));
    assert!(
        add.signature.contains("add"),
        "signature: {}",
        add.signature
    );
    assert!(!add.signature.contains("BODY_MARKER_RUST"));
    assert_eq!(add.git_commit, "test-commit");

    assert_eq!(by_name(e, "Point").entity_type, EntityType::Struct);
    assert_eq!(by_name(e, "Color").entity_type, EntityType::Enum);
    assert_eq!(by_name(e, "MAX_POINTS").entity_type, EntityType::Const);
    assert_eq!(by_name(e, "COUNTER").entity_type, EntityType::Static);
    assert!(!by_name(e, "COUNTER").is_public);
    assert_eq!(by_name(e, "ScoreMap").entity_type, EntityType::TypeAlias);

    let trait_e = by_name(e, "Greeter");
    assert_eq!(trait_e.entity_type, EntityType::Trait);
    assert!(
        trait_e.signature.contains("fn greet"),
        "trait signature should carry assoc fn sigs: {}",
        trait_e.signature
    );

    let impls: Vec<&CodeEntity> = e
        .iter()
        .filter(|x| x.entity_type == EntityType::Impl)
        .collect();
    assert_eq!(
        impls.len(),
        2,
        "entities: {:?}",
        e.iter().map(|x| &x.qualified_name).collect::<Vec<_>>()
    );
    assert!(impls
        .iter()
        .any(|i| i.qualified_name == "Greeter::LoudGreeter_impl"));
    assert!(impls.iter().any(|i| i.qualified_name == "LoudGreeter"));

    assert_eq!(by_name(e, "new").qualified_name, "LoudGreeter::new");
    assert!(by_name(e, "new").is_public);

    let test_fn = by_name(e, "adds_numbers");
    assert!(test_fn.is_test, "#[test] fn must be detected");

    let inner = by_name(e, "inner");
    assert_eq!(inner.entity_type, EntityType::Module);
    assert_eq!(
        by_name(e, "nested_helper").qualified_name,
        "inner::nested_helper"
    );

    // Edges: use -> Imports (file scope), call -> Calls from calls_add.
    assert!(
        has_edge(
            &out.edges,
            e,
            EdgeType::Imports,
            "std::collections::HashMap",
            "lib"
        ),
        "edges: {:?}",
        out.edges
    );
    assert!(
        has_edge(&out.edges, e, EdgeType::Calls, "add", "calls_add"),
        "edges: {:?}",
        out.edges
    );
}

#[test]
fn python_fixture_entities() {
    let out = parse("test_entities.py", Language::Python, "src/auth/token.py");
    let e = &out.entities;

    let make = by_name(e, "make_token");
    assert_eq!(make.entity_type, EntityType::Function);
    assert_eq!(make.qualified_name, "src.auth.token.make_token");
    assert!(make.is_public);
    assert_eq!(make.doc_comment.as_deref(), Some("Create a token."));
    assert!(!make.signature.contains("BODY_MARKER_PY"));

    let store = by_name(e, "TokenStore");
    assert_eq!(store.entity_type, EntityType::Class);
    assert_eq!(store.qualified_name, "src.auth.token.TokenStore");
    // Schema v3: "Class" is now an accepted entity_type string.
    assert_eq!(
        serde_json::to_string(&store.entity_type).unwrap(),
        "\"Class\""
    );

    let save = by_name(e, "save");
    assert_eq!(save.qualified_name, "src.auth.token.TokenStore.save");
    assert!(save.is_public);
    assert!(!by_name(e, "_cleanup").is_public);
    assert!(by_name(e, "test_make_token").is_test);

    assert!(
        has_edge(
            &out.edges,
            e,
            EdgeType::Imports,
            "hashlib",
            "src.auth.token"
        ),
        "edges: {:?}",
        out.edges
    );
    assert!(
        out.edges
            .iter()
            .any(|x| { x.edge_type == EdgeType::Imports && x.target_name.contains("session") }),
        "edges: {:?}",
        out.edges
    );
    assert!(
        has_edge(
            &out.edges,
            e,
            EdgeType::Calls,
            "register",
            "src.auth.token.TokenStore.save"
        ),
        "edges: {:?}",
        out.edges
    );
}

#[test]
fn typescript_fixture_entities() {
    let out = parse("test_entities.ts", Language::TypeScript, "src/widget.ts");
    let e = &out.entities;

    let greet = by_name(e, "greet");
    assert_eq!(greet.entity_type, EntityType::Function);
    assert!(greet.is_public, "exported fn is public");
    assert_eq!(greet.doc_comment.as_deref(), Some("Greets someone."));
    assert!(!greet.signature.contains("BODY_MARKER_TS"));

    let widget = by_name(e, "Widget");
    assert_eq!(widget.entity_type, EntityType::Class);
    assert!(widget.is_public);
    assert!(by_name(e, "render").is_public);
    assert!(!by_name(e, "secret").is_public);
    assert_eq!(by_name(e, "render").entity_type, EntityType::Method);
    assert_eq!(by_name(e, "render").qualified_name, "Widget.render");

    assert_eq!(by_name(e, "Drawable").entity_type, EntityType::Interface);
    assert_eq!(by_name(e, "Alias").entity_type, EntityType::TypeAlias);
    assert_eq!(by_name(e, "Mode").entity_type, EntityType::Enum);

    let arrow = by_name(e, "arrowFn");
    assert_eq!(arrow.entity_type, EntityType::Function);
    assert!(!arrow.is_public);
    assert!(
        arrow.signature.contains("arrowFn"),
        "sig: {}",
        arrow.signature
    );

    assert!(!by_name(e, "plain").is_public);
    assert!(
        has_edge(&out.edges, e, EdgeType::Imports, "./helper", "widget"),
        "edges: {:?}",
        out.edges
    );
    assert!(
        has_edge(&out.edges, e, EdgeType::Calls, "helper", "greet"),
        "edges: {:?}",
        out.edges
    );
    assert!(
        has_edge(&out.edges, e, EdgeType::Calls, "greet", "plain"),
        "edges: {:?}",
        out.edges
    );
}

#[test]
fn tsx_fixture_entities() {
    let out = parse("test_entities.tsx", Language::TypeScript, "src/badge.tsx");
    let e = &out.entities;
    let badge = by_name(e, "Badge");
    assert_eq!(badge.entity_type, EntityType::Function);
    assert!(badge.is_public);
    assert!(!badge.signature.contains("BODY_MARKER_TSX"));
    assert_eq!(by_name(e, "Panel").entity_type, EntityType::Class);
    assert_eq!(by_name(e, "render").qualified_name, "Panel.render");
    assert!(
        has_edge(&out.edges, e, EdgeType::Imports, "react", "badge"),
        "edges: {:?}",
        out.edges
    );
}

#[test]
fn javascript_fixture_entities() {
    let out = parse("test_entities.js", Language::JavaScript, "src/main.js");
    let e = &out.entities;
    let run = by_name(e, "run");
    assert_eq!(run.entity_type, EntityType::Function);
    assert!(run.is_public);
    assert!(!run.signature.contains("BODY_MARKER_JS"));
    assert_eq!(by_name(e, "Runner").entity_type, EntityType::Class);
    assert!(!by_name(e, "Runner").is_public);
    assert_eq!(by_name(e, "start").qualified_name, "Runner.start");
    assert_eq!(by_name(e, "go").entity_type, EntityType::Function);
    assert!(
        has_edge(&out.edges, e, EdgeType::Imports, "./util", "main"),
        "edges: {:?}",
        out.edges
    );
    assert!(
        has_edge(&out.edges, e, EdgeType::Calls, "run", "Runner.start"),
        "edges: {:?}",
        out.edges
    );
}

#[test]
fn go_fixture_entities() {
    let out = parse(
        "test_entities.go",
        Language::Go,
        "internal/service/service.go",
    );
    let e = &out.entities;

    let greeter = by_name(e, "Greeter");
    assert_eq!(greeter.entity_type, EntityType::Struct);
    assert_eq!(greeter.qualified_name, "service.Greeter");
    assert!(greeter.is_public);
    assert_eq!(
        greeter.doc_comment.as_deref(),
        Some("Greeter greets people.")
    );

    assert_eq!(by_name(e, "Speaker").entity_type, EntityType::Interface);
    assert_eq!(by_name(e, "Handler").entity_type, EntityType::TypeAlias);
    assert_eq!(by_name(e, "DefaultTimeout").entity_type, EntityType::Const);
    assert_eq!(by_name(e, "cache").entity_type, EntityType::Static);
    assert!(!by_name(e, "cache").is_public);

    assert_eq!(
        by_name(e, "NewGreeter").qualified_name,
        "service.NewGreeter"
    );
    assert!(!by_name(e, "NewGreeter")
        .signature
        .contains("BODY_MARKER_GO"));

    let greet = by_name(e, "Greet");
    assert_eq!(greet.entity_type, EntityType::Method);
    assert_eq!(greet.qualified_name, "service.Greeter.Greet");
    assert!(greet.is_public);
    assert!(!by_name(e, "secret").is_public);

    assert!(by_name(e, "TestNewGreeter").is_test);
    assert!(by_name(e, "BenchmarkGreet").is_test);
    assert!(!by_name(e, "useContext").is_test);

    assert!(
        has_edge(&out.edges, e, EdgeType::Imports, "context", "service"),
        "edges: {:?}",
        out.edges
    );
    assert!(
        has_edge(&out.edges, e, EdgeType::Imports, "testing", "service"),
        "edges: {:?}",
        out.edges
    );
    assert!(
        has_edge(
            &out.edges,
            e,
            EdgeType::Calls,
            "context.Background",
            "service.useContext"
        ),
        "edges: {:?}",
        out.edges
    );
}

#[test]
fn java_fixture_entities() {
    let out = parse("test_entities.java", Language::Java, "com/example/App.java");
    let e = &out.entities;

    let svc = by_name(e, "GreeterService");
    assert_eq!(svc.entity_type, EntityType::Class);
    assert_eq!(svc.qualified_name, "com.example.GreeterService");
    assert!(svc.is_public);
    assert_eq!(svc.doc_comment.as_deref(), Some("Greeter service."));

    let field = by_name(e, "greeting");
    assert_eq!(field.entity_type, EntityType::Property);
    assert!(field.is_public);

    let greet = by_name(e, "greet");
    assert_eq!(greet.entity_type, EntityType::Method);
    assert_eq!(greet.qualified_name, "com.example.GreeterService.greet");
    assert!(greet.is_public);
    assert!(!greet.signature.contains("BODY_MARKER_JAVA"));
    assert!(!by_name(e, "hello").is_public);

    let test_class = by_name(e, "GreeterServiceTest");
    assert!(
        !test_class.is_test,
        "the *Test class itself is a context, not a test"
    );
    assert!(
        by_name(e, "greets").is_test,
        "@Test / *Test class must mark members"
    );

    assert!(
        has_edge(
            &out.edges,
            e,
            EdgeType::Imports,
            "java.util.List",
            "com.example"
        ),
        "edges: {:?}",
        out.edges
    );
    assert!(
        has_edge(
            &out.edges,
            e,
            EdgeType::Calls,
            "hello",
            "com.example.GreeterService.greet"
        ),
        "edges: {:?}",
        out.edges
    );
}

#[test]
fn c_fixture_entities() {
    let out = parse("test_entities.c", Language::C, "src/legacy.c");
    let e = &out.entities;

    assert_eq!(by_name(e, "Point").entity_type, EntityType::Struct);
    assert_eq!(by_name(e, "Color").entity_type, EntityType::Enum);
    assert_eq!(by_name(e, "Score").entity_type, EntityType::TypeAlias);
    assert_eq!(by_name(e, "counter").entity_type, EntityType::Static);
    assert!(!by_name(e, "counter").is_public);
    assert_eq!(by_name(e, "LIMIT").entity_type, EntityType::Const);

    let add = by_name(e, "add");
    assert_eq!(add.entity_type, EntityType::Function);
    assert_eq!(add.qualified_name, "src/legacy.c::add");
    assert!(add.signature.contains("add"), "sig: {}", add.signature);
    assert!(!add.signature.contains("BODY_MARKER_C"));

    assert!(!by_name(e, "helper").is_public);
    assert!(by_name(e, "test_add").is_test);

    assert!(
        has_edge(
            &out.edges,
            e,
            EdgeType::Imports,
            "<stdio.h>",
            "src/legacy.c"
        ),
        "edges: {:?}",
        out.edges
    );
    assert!(
        has_edge(
            &out.edges,
            e,
            EdgeType::Imports,
            "\"local.h\"",
            "src/legacy.c"
        ),
        "edges: {:?}",
        out.edges
    );
    assert!(
        has_edge(
            &out.edges,
            e,
            EdgeType::Calls,
            "add",
            "src/legacy.c::helper"
        ),
        "edges: {:?}",
        out.edges
    );
}

#[test]
fn cpp_fixture_entities() {
    let out = parse("test_entities.cpp", Language::Cpp, "src/widget.cpp");
    let e = &out.entities;

    assert_eq!(by_name(e, "ui").entity_type, EntityType::Module);
    let widget = by_name(e, "Widget");
    assert_eq!(widget.entity_type, EntityType::Class);
    assert_eq!(widget.qualified_name, "ui::Widget");

    let render = by_name(e, "Render");
    assert_eq!(render.entity_type, EntityType::Method);
    assert_eq!(render.qualified_name, "ui::Widget::Render");
    assert!(!render.signature.contains("BODY_MARKER_CPP"));
    assert_eq!(by_name(e, "Secret").qualified_name, "ui::Widget::Secret");

    let identity = by_name(e, "Identity");
    assert_eq!(identity.entity_type, EntityType::Function);
    assert_eq!(identity.qualified_name, "ui::Identity");
    assert!(
        identity.signature.contains("template"),
        "sig: {}",
        identity.signature
    );
    assert!(identity.signature.contains("Identity"));

    assert_eq!(by_name(e, "Point").qualified_name, "ui::Point");

    let test_fn = by_name(e, "WidgetTest.Renders");
    assert_eq!(test_fn.entity_type, EntityType::Function);
    assert!(test_fn.is_test);

    assert!(
        has_edge(
            &out.edges,
            e,
            EdgeType::Imports,
            "\"widget.hpp\"",
            "src/widget.cpp"
        ),
        "edges: {:?}",
        out.edges
    );
    assert!(
        has_edge(
            &out.edges,
            e,
            EdgeType::Calls,
            "Render",
            "ui::Widget::Secret"
        ),
        "edges: {:?}",
        out.edges
    );
}

#[test]
fn ruby_fixture_entities() {
    let out = parse("test_entities.rb", Language::Ruby, "lib/token_store.rb");
    let e = &out.entities;

    let store = by_name(e, "TokenStore");
    assert_eq!(store.entity_type, EntityType::Class);
    assert_eq!(store.doc_comment.as_deref(), Some("Stores tokens."));

    let save = by_name(e, "save");
    assert_eq!(save.entity_type, EntityType::Method);
    assert_eq!(save.qualified_name, "TokenStore::save");
    assert!(save.is_public);
    assert!(!save.signature.contains("BODY_MARKER_RB"));

    assert!(
        !by_name(e, "cleanup").is_public,
        "after `private` must be non-public"
    );

    assert_eq!(by_name(e, "Auth").entity_type, EntityType::Module);
    assert_eq!(by_name(e, "Session").qualified_name, "Auth::Session");
    assert_eq!(
        by_name(e, "current").qualified_name,
        "Auth::Session.current".replace('.', "::")
    );

    assert!(by_name(e, "test_save").is_test);

    assert!(
        has_edge(&out.edges, e, EdgeType::Imports, "digest", "token_store"),
        "edges: {:?}",
        out.edges
    );
    assert!(
        has_edge(&out.edges, e, EdgeType::Imports, "helper", "token_store"),
        "edges: {:?}",
        out.edges
    );
    assert!(
        has_edge(&out.edges, e, EdgeType::Calls, "digest", "TokenStore::save"),
        "edges: {:?}",
        out.edges
    );
}

/// (path, language, fixture, body marker) for the cross-language sweeps.
const SWEEP: &[(&str, Language, &str, &str)] = &[
    (
        "src/lib.rs",
        Language::Rust,
        "test_entities.rs",
        "BODY_MARKER_RUST",
    ),
    (
        "src/auth/token.py",
        Language::Python,
        "test_entities.py",
        "BODY_MARKER_PY",
    ),
    (
        "src/widget.ts",
        Language::TypeScript,
        "test_entities.ts",
        "BODY_MARKER_TS",
    ),
    (
        "src/badge.tsx",
        Language::TypeScript,
        "test_entities.tsx",
        "BODY_MARKER_TSX",
    ),
    (
        "src/main.js",
        Language::JavaScript,
        "test_entities.js",
        "BODY_MARKER_JS",
    ),
    (
        "internal/service/service.go",
        Language::Go,
        "test_entities.go",
        "BODY_MARKER_GO",
    ),
    (
        "com/example/App.java",
        Language::Java,
        "test_entities.java",
        "BODY_MARKER_JAVA",
    ),
    (
        "src/legacy.c",
        Language::C,
        "test_entities.c",
        "BODY_MARKER_C",
    ),
    (
        "src/widget.cpp",
        Language::Cpp,
        "test_entities.cpp",
        "BODY_MARKER_CPP",
    ),
    (
        "lib/token_store.rb",
        Language::Ruby,
        "test_entities.rb",
        "BODY_MARKER_RB",
    ),
];

#[test]
fn all_signatures_bounded_and_body_free() {
    for &(path, language, fixture, marker) in SWEEP {
        let out = parse(fixture, language, path);
        assert!(!out.entities.is_empty(), "{fixture} produced no entities");
        for entity in &out.entities {
            assert!(
                !entity.signature.is_empty(),
                "{fixture}: empty signature for {}",
                entity.qualified_name
            );
            assert!(
                entity.signature.chars().count() <= 500,
                "{fixture}: signature over 500 chars for {}",
                entity.qualified_name
            );
            assert!(
                !entity.signature.contains(marker),
                "{fixture}: signature leaks body marker for {}: {}",
                entity.qualified_name,
                entity.signature
            );
            // C++ TEST signature is source text `TEST(Suite, Name)` while the
            // synthesized entity name is `Suite.Name`; accept the comma form.
            let comma_name = entity.name.replace('.', ",");
            let sig_nospace: String = entity
                .signature
                .chars()
                .filter(|c| !c.is_whitespace())
                .collect();
            let name_ok = entity.signature.contains(&entity.name)
                || sig_nospace.contains(&comma_name)
                || (entity.entity_type == EntityType::Impl
                    && entity.name.rsplit("::").next().is_some_and(|tail| {
                        entity.signature.contains(tail.trim_end_matches("_impl"))
                    }));
            assert!(
                name_ok,
                "{fixture}: signature misses name for {} (name {:?}): {}",
                entity.qualified_name, entity.name, entity.signature
            );
            assert_eq!(entity.git_commit, "test-commit");
            assert!(entity.body.is_none());
            assert!(!entity.is_derived);
            assert_eq!(
                entity.body_hash.len(),
                64,
                "sha256 hex for {}",
                entity.qualified_name
            );
        }
    }
}

#[test]
fn robustness_never_panics() {
    let registry = ParserRegistry::new();
    let cases: &[(&str, Language)] = &[
        ("a.rs", Language::Rust),
        ("a.py", Language::Python),
        ("a.ts", Language::TypeScript),
        ("a.tsx", Language::TypeScript),
        ("a.js", Language::JavaScript),
        ("a.go", Language::Go),
        ("a.java", Language::Java),
        ("a.c", Language::C),
        ("a.cpp", Language::Cpp),
        ("a.rb", Language::Ruby),
    ];
    let garbage: Vec<u8> = (0u32..4096).map(|i| ((i * 37 + 11) % 251) as u8).collect();
    let rust_fixture = fixture_src("test_entities.rs");
    let truncated = &rust_fixture[..37.min(rust_fixture.len())];

    for &(path, language) in cases {
        for (label, bytes) in [
            ("empty", Vec::new()),
            ("garbage", garbage.clone()),
            ("truncated37", truncated.to_vec()),
        ] {
            let out = registry.parse_file(Path::new(path), language, &bytes, &ctx());
            // Must simply not panic; garbage/truncated may yield anything.
            let _ = (label, out.entities.len());
        }
        // >10MB -> empty outcome.
        let huge = vec![b'a'; 10 * 1024 * 1024 + 1];
        let out = registry.parse_file(Path::new(path), language, &huge, &ctx());
        assert!(
            out.entities.is_empty(),
            "{path}: >10MB must yield empty outcome"
        );
        assert!(out.edges.is_empty(), "{path}: >10MB must yield no edges");
    }

    // Unsupported language -> empty, no panic.
    let out = registry.parse_file(Path::new("a.toml"), Language::Toml, b"x = 1", &ctx());
    assert!(out.entities.is_empty());
}

#[test]
fn hash_stability_and_sensitivity() {
    let registry = ParserRegistry::new();
    let src = fixture_src("test_entities.rs");
    let first = registry.parse_file(Path::new("src/lib.rs"), Language::Rust, &src, &ctx());
    let second = registry.parse_file(Path::new("src/lib.rs"), Language::Rust, &src, &ctx());
    let hashes = |out: &knowledge::extract::ExtractionOutcome| -> HashMap<String, String> {
        out.entities
            .iter()
            .map(|e| (e.qualified_name.clone(), e.body_hash.clone()))
            .collect()
    };
    assert_eq!(
        hashes(&first),
        hashes(&second),
        "same bytes -> identical hash sets"
    );

    // One-char change inside `add`'s body only.
    let text = String::from_utf8(src).unwrap();
    let mutated = text.replacen("a + b", "a - b", 1);
    assert_ne!(mutated, text);
    let third = registry.parse_file(
        Path::new("src/lib.rs"),
        Language::Rust,
        mutated.as_bytes(),
        &ctx(),
    );
    let (h1, h2, h3) = (hashes(&first), hashes(&second), hashes(&third));
    assert_ne!(
        h1["add"], h3["add"],
        "1-char body flip must change that entity's hash"
    );
    assert_eq!(h2["add"], h1["add"]);
    for (name, hash) in &h1 {
        if name != "add" {
            assert_eq!(h3.get(name), Some(hash), "{name} hash must be unchanged");
        }
    }
}
