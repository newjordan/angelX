use super::*;

#[test]
fn clean_registry_reports_nothing() {
    let names: Vec<String> = core_catalog::baseline_names().into_iter().take(3).collect();
    assert!(structural_report(&names).is_empty());
}

#[test]
fn unknown_tool_is_a_finding() {
    let findings = structural_report(&["definitely-not-a-tool".to_string()]);
    assert_eq!(findings.len(), 1);
    assert!(findings[0].contains("definitely-not-a-tool"));
}

#[test]
fn duplicate_name_is_a_finding() {
    let name = core_catalog::baseline_names().into_iter().next().unwrap();
    let findings = structural_report(&[name.clone(), name]);
    assert!(findings.iter().any(|f| f.contains("duplicate tool name")));
}

#[test]
fn all_baseline_definitions_have_non_empty_descriptions() {
    let names = core_catalog::baseline_names();
    assert!(!names.is_empty());
    assert!(structural_report(&names).is_empty());
}
