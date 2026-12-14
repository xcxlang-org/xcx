use std::sync::Arc;
use parking_lot::RwLock;
use xcx::mail::contract::*;
use xcx::runtime::builtin::mail::{evaluate, TemplateOperation};
use xcx::runtime::builtin::mail::resources::{MailResources, Usage};
use xcx::runtime::builtin::mail::template::{escape, render};
use xcx::vm::object::{JsonObj, JsonVal, StringObj};
use xcx::vm::value::Value;

fn data(value: serde_json::Value) -> JsonVal {
    JsonVal::from_serde(value)
}

fn text(source: &str, value: &JsonVal, html: bool) -> String {
    let resources = MailResources::default();
    let output = render(source, value, html, &resources).unwrap();
    assert_eq!(resources.usage(), Usage::default());
    String::from_utf8(output).unwrap()
}

fn rejected(source: &str, value: &JsonVal) {
    let resources = MailResources::default();
    assert!(matches!(render(source, value, true, &resources), Err(MailError::Template(_))), "{source:?}");
    assert_eq!(resources.usage(), Usage::default());
}

#[test]
fn escaping_is_exact_for_html_text_and_preserves_unicode_and_nul() {
    let resources = MailResources::default();
    assert_eq!(escape("&<>\"' Zażółć 🦀\0", &resources).unwrap(), "&amp;&lt;&gt;&quot;&#39; Zażółć 🦀\0".as_bytes());
    assert_eq!(escape("&amp;", &resources).unwrap(), b"&amp;amp;");
    assert!(escape("", &resources).unwrap().is_empty());
    assert_eq!(resources.usage(), Usage::default());
}

#[test]
fn html_raw_and_text_operations_share_scalar_and_path_semantics() {
    let value = data(serde_json::json!({"user":{"name":"<Alice & Bob>"},"items":[{"name":"Book"}],"nil":null,"yes":true,"no":false,"integer":-9223372036854775808_i64,"decimal":2.5}));
    assert_eq!(text("{{user.name}}|{{{user.name}}}", &value, true), "&lt;Alice &amp; Bob&gt;|<Alice & Bob>");
    assert_eq!(text("{{user.name}}|{{{user.name}}}", &value, false), "<Alice & Bob>|<Alice & Bob>");
    assert_eq!(text("{{items[0].name}}/{{/items/0/name}}/{{nil}}/{{yes}}/{{no}}/{{integer}}/{{decimal}}", &value, true), "Book/Book/null/true/false/-9223372036854775808/2.5");
    rejected("{{missing}}", &value);
    rejected("{{user}}", &value);
    rejected("{{items}}", &value);
}

#[test]
fn each_is_element_local_and_handles_empty_arrays_and_scalars() {
    let value = data(serde_json::json!({"name":"outer","items":[{"name":"<A>"},{"name":"B"}],"scalars":[null,true,42,"<&"],"empty":[]}));
    assert_eq!(text("X{{#each items}}[{{name}}]{{/each}}Y", &value, true), "X[&lt;A&gt;][B]Y");
    assert_eq!(text("{{#each scalars}}{{this}};{{/each}}", &value, true), "null;true;42;&lt;&amp;;");
    assert_eq!(text("A{{#each empty}}{{absent}}{{/each}}B", &value, true), "AB");
    rejected("{{#each scalars}}{{name}}{{/each}}", &value);
    rejected("{{#each name}}{{this}}{{/each}}", &value);
    rejected("{{#each absent}}{{this}}{{/each}}", &value);
}

#[test]
fn malformed_and_unsupported_structures_are_rejected_even_in_empty_loops() {
    let value = data(serde_json::json!({"items":[],"name":"Alice"}));
    for source in ["{{", "{{name", "{{{name}}", "{{}}", "{{/each}}", "{{#each items}}", "{{#each items}}{{#each items}}{{/each}}{{/each}}", "{{#each items}}{{bad(1)}}{{/each}}", "{{#if name}}{{/if}}", "{{name + name}}", "{{> partial}}", "{{{{name}}}}"] {
        rejected(source, &value);
    }
}

#[test]
fn input_and_tag_limits_are_inclusive() {
    let value = data(serde_json::json!({"x":""}));
    let source = "a".repeat(TEMPLATE_INPUT_LIMIT);
    assert_eq!(text(&source, &value, true).len(), TEMPLATE_INPUT_LIMIT);
    rejected(&(source + "a"), &value);
    let source = "{{x}}".repeat(TEMPLATE_TAG_LIMIT);
    assert_eq!(text(&source, &value, true), "");
    rejected(&(source + "{{x}}"), &value);
}

#[test]
fn every_path_segment_counts_toward_the_inclusive_limit() {
    let mut value = serde_json::json!("leaf");
    for _ in 0..TEMPLATE_PATH_LIMIT { value = serde_json::json!({"a":value}); }
    let value = data(value);
    let path = std::iter::repeat_n("a", TEMPLATE_PATH_LIMIT).collect::<Vec<_>>().join(".");
    assert_eq!(text(&format!("{{{{{path}}}}}"), &value, true), "leaf");
    rejected(&format!("{{{{{path}.a}}}}"), &value);
}

#[test]
fn iteration_limit_is_shared_by_all_blocks_and_counts_empty_bodies() {
    let value = data(serde_json::json!({"items":vec![0; TEMPLATE_ITERATION_LIMIT]}));
    assert_eq!(text("{{#each items}}x{{/each}}", &value, true).len(), TEMPLATE_ITERATION_LIMIT);
    rejected("{{#each items}}{{/each}}{{#each items}}{{/each}}", &value);
    let value = data(serde_json::json!({"items":vec![0; TEMPLATE_ITERATION_LIMIT + 1]}));
    rejected("{{#each items}}{{/each}}", &value);
}

#[test]
fn output_and_escaping_limits_are_enforced_before_growth() {
    let value = data(serde_json::json!({"large":"x".repeat(TEMPLATE_OUTPUT_LIMIT)}));
    assert_eq!(text("{{large}}", &value, true).len(), TEMPLATE_OUTPUT_LIMIT);
    rejected("{{large}}x", &value);
    let resources = MailResources::default();
    let source = "&".repeat(TEMPLATE_OUTPUT_LIMIT / 5);
    assert_eq!(escape(&source, &resources).unwrap().len(), TEMPLATE_OUTPUT_LIMIT);
    assert!(matches!(escape(&(source + "&"), &resources), Err(MailError::Template(_))));
    assert_eq!(resources.usage(), Usage::default());
}

#[test]
fn irrelevant_json_branches_are_not_traversed_or_copied() {
    let unrelated = Arc::new(RwLock::new(vec![JsonVal::Int(1)]));
    let value = JsonVal::Object(Arc::new(RwLock::new(vec![
        (Arc::new("wanted".into()), JsonVal::Int(7)),
        (Arc::new("unrelated".into()), JsonVal::Array(unrelated.clone())),
    ])));
    let _guard = unrelated.write();
    assert_eq!(text("{{wanted}}", &value, true), "7");
    assert_eq!(Arc::strong_count(&unrelated), 2);
}

#[test]
fn invalid_utf8_and_nonfinite_numbers_never_use_lossy_conversion() {
    let resources = MailResources::default();
    let source = Value::from_string(Arc::new(StringObj::new(vec![0x89])));
    assert!(matches!(evaluate(TemplateOperation::Escape, source, Value::from_bool(false), &resources), Err(MailError::Template(_))));
    unsafe { source.dec_ref(); }
    let value = JsonVal::Object(Arc::new(RwLock::new(vec![
        (Arc::new("bad".into()), JsonVal::String(Arc::new(StringObj::new(vec![0xff])))),
        (Arc::new("number".into()), JsonVal::Float(f64::NAN)),
    ])));
    rejected("{{bad}}", &value);
    rejected("{{number}}", &value);
    let source = Value::from_string(Arc::new(StringObj::new(b"{{x}}".to_vec())));
    let json = Value::from_json(Arc::new(JsonObj::new(value)));
    assert!(matches!(evaluate(TemplateOperation::Render, source, json, &resources), Err(MailError::Template(_))));
    unsafe { source.dec_ref(); json.dec_ref(); }
}

#[test]
fn concurrent_array_growth_cannot_bypass_iteration_or_output_budgets() {
    let array = Arc::new(RwLock::new(vec![JsonVal::Int(1); TEMPLATE_ITERATION_LIMIT]));
    let value = JsonVal::Object(Arc::new(RwLock::new(vec![(Arc::new("items".into()), JsonVal::Array(array.clone()))])));
    let writer = std::thread::spawn(move || {
        for _ in 0..1000 {
            array.write().push(JsonVal::Int(2));
            array.write().pop();
        }
    });
    let resources = MailResources::default();
    for _ in 0..100 {
        match render("{{#each items}}x{{/each}}", &value, true, &resources) {
            Ok(output) => assert_eq!(output.len(), TEMPLATE_ITERATION_LIMIT),
            Err(error) => assert_eq!(error, MailError::Template("exceeds the iteration limit")),
        }
        assert_eq!(resources.usage(), Usage::default());
    }
    writer.join().unwrap();
}

#[test]
fn short_arbitrary_delimiters_terminate_without_panicking() {
    let value = data(serde_json::json!({"x":"ok"}));
    let resources = MailResources::default();
    let alphabet = [b'{', b'}', b'x', b'#', b'/', b' '];
    for mut index in 0..6_usize.pow(6) {
        let mut bytes = [0; 6];
        for byte in &mut bytes { *byte = alphabet[index % 6]; index /= 6; }
        let source = std::str::from_utf8(&bytes).unwrap();
        let _ = render(source, &value, true, &resources);
        assert_eq!(resources.usage(), Usage::default());
    }
}
