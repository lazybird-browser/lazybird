//! Compares `src/lib.rs`, which is written by hand, with the bindings that bindgen makes from the header. Two structs with
//! the same fields and types in the same order have the same size, alignment and offsets.

use std::collections::BTreeMap;

use quote::ToTokens as _;
use syn::{
    Expr, Fields, FnArg, ForeignItem, GenericArgument, Item, Lit, Pat, PathArguments,
    PointerMutability, ReturnType, Signature, Type, UnOp,
};

#[derive(Default)]
struct Interface {
    structs: BTreeMap<String, Vec<String>>,
    functions: BTreeMap<String, String>,
    constants: BTreeMap<String, i64>,
}

impl Interface {
    fn parse(source: &str) -> Self {
        let mut interface = Self::default();
        for item in syn::parse_file(source).expect("Rust source").items {
            match item {
                Item::Struct(item) => {
                    let is_repr_c = item.attrs.iter().any(|attribute| {
                        attribute.path().is_ident("repr")
                            && attribute.to_token_stream().to_string().contains("(C)")
                    });
                    assert!(is_repr_c, "{} is not repr(C)", item.ident);
                    let Fields::Named(fields) = item.fields else {
                        panic!("{} has no named fields", item.ident);
                    };
                    let fields = fields
                        .named
                        .iter()
                        .map(|field| {
                            let name = field.ident.as_ref().expect("a named field").to_string();
                            format!("{}: {}", plain_name(&name), type_text(&field.ty))
                        })
                        .collect();
                    interface.structs.insert(item.ident.to_string(), fields);
                }
                Item::ForeignMod(module) => {
                    for item in module.items {
                        let ForeignItem::Fn(function) = item else {
                            panic!("the interface has only functions");
                        };
                        if is_for_this_system(&function.attrs) {
                            interface.functions.insert(
                                function.sig.ident.to_string(),
                                signature_text(&function.sig),
                            );
                        }
                    }
                }
                Item::Const(item) => {
                    if let Some(value) = constant_value(&item.expr) {
                        interface.constants.insert(item.ident.to_string(), value);
                    }
                }
                _ => {}
            }
        }
        interface
    }
}

fn is_for_this_system(attributes: &[syn::Attribute]) -> bool {
    attributes
        .iter()
        .filter(|attribute| attribute.path().is_ident("cfg"))
        .all(|attribute| {
            let condition = attribute.to_token_stream().to_string();
            assert!(
                condition.contains("target_os = \"macos\""),
                "this test doesn't know {condition}"
            );
            cfg!(target_os = "macos")
        })
}

/// bindgen writes a name that is a keyword of Rust as `type_`, and `lib.rs` writes it as `r#type`.
fn plain_name(name: &str) -> &str {
    name.trim_start_matches("r#").trim_end_matches('_')
}

fn signature_text(signature: &Signature) -> String {
    let parameters = signature.inputs.iter().map(|parameter| match parameter {
        FnArg::Typed(parameter) => match &*parameter.pat {
            Pat::Ident(name) => (name.ident.to_string(), &*parameter.ty),
            _ => panic!("a parameter without a name"),
        },
        FnArg::Receiver(_) => panic!("a function of C has no receiver"),
    });
    function_text(parameters, &signature.output)
}

fn function_text<'a>(
    parameters: impl Iterator<Item = (String, &'a Type)>,
    output: &ReturnType,
) -> String {
    let parameters: Vec<String> = parameters
        .map(|(name, ty)| format!("{}: {}", plain_name(&name), type_text(ty)))
        .collect();
    let output = match output {
        ReturnType::Default => "()".to_owned(),
        ReturnType::Type(_, ty) => type_text(ty),
    };
    format!("fn({}) -> {output}", parameters.join(", "))
}

fn type_text(ty: &Type) -> String {
    match ty {
        Type::Ptr(pointer) => {
            let kind = if matches!(pointer.mutability, PointerMutability::Mut(_)) {
                "mut"
            } else {
                "const"
            };
            format!("*{kind} {}", type_text(&pointer.elem))
        }
        Type::FnPtr(function) => {
            let parameters = function.inputs.iter().map(|parameter| {
                let name = parameter
                    .name
                    .as_ref()
                    .map(|(name, _)| name.to_string())
                    .unwrap_or_default();
                (name, &parameter.ty)
            });
            function_text(parameters, &function.output)
        }
        Type::Path(path) => {
            let last = path.path.segments.last().expect("a type has a name");
            // bindgen lets every function pointer be null. The bridge never gets a null one from `lib.rs`.
            if last.ident == "Option"
                && let PathArguments::AngleBracketed(arguments) = &last.arguments
                && let Some(GenericArgument::Type(ty)) = arguments.args.first()
            {
                return type_text(ty);
            }
            last.ident.to_string()
        }
        other => other.to_token_stream().to_string(),
    }
}

fn constant_value(value: &Expr) -> Option<i64> {
    match value {
        Expr::Lit(literal) => match &literal.lit {
            Lit::Int(number) => number.base10_parse().ok(),
            _ => None,
        },
        Expr::Unary(unary) if matches!(unary.op, UnOp::Neg(_)) => {
            constant_value(&unary.expr).map(|value| -value)
        }
        Expr::Binary(binary) if matches!(binary.op, syn::BinOp::Shl(_)) => {
            Some(constant_value(&binary.left)? << constant_value(&binary.right)?)
        }
        _ => None,
    }
}

fn differences<T: PartialEq + std::fmt::Debug>(
    kind: &str,
    header: &BTreeMap<String, T>,
    declared: &BTreeMap<String, T>,
) -> Vec<String> {
    let mut differences = Vec::new();
    for (name, in_header) in header {
        match declared.get(name) {
            Some(in_rust) if in_rust == in_header => {}
            Some(in_rust) => differences.push(format!(
                "{kind} {name}\n  header: {in_header:?}\n  lib.rs: {in_rust:?}"
            )),
            None => differences.push(format!("{kind} {name} is not in lib.rs")),
        }
    }
    for name in declared.keys() {
        if !header.contains_key(name) {
            differences.push(format!("{kind} {name} is not in the header"));
        }
    }
    differences
}

#[test]
fn the_declarations_match_the_header() {
    let bindings = bindgen::Builder::default()
        .header(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../bridge/lazybird_bridge.h"
        ))
        .allowlist_item("(lb_|Lb|LB_).*")
        .prepend_enum_name(false)
        .layout_tests(false)
        .generate()
        .expect("bindgen reads the header");
    let header = Interface::parse(&bindings.to_string());
    let declared = Interface::parse(include_str!("../src/lib.rs"));
    assert!(header.structs.len() > 30 && header.functions.len() > 100);

    let mut found = differences("struct", &header.structs, &declared.structs);
    found.extend(differences(
        "function",
        &header.functions,
        &declared.functions,
    ));
    found.extend(differences(
        "constant",
        &header.constants,
        &declared.constants,
    ));
    assert!(found.is_empty(), "{}", found.join("\n"));
}
