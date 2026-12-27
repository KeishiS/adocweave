//! JSON metadata for the CLI lint rule catalog.

use adocweave_core::output::diagnostics::LINT_RULES;

pub(crate) fn render_lint_rule_catalog_json() -> String {
    let mut rules = LINT_RULES.iter().collect::<Vec<_>>();
    rules.sort_by_key(|descriptor| descriptor.id.as_str());
    serde_json::to_string(&serde_json::json!({
        "schemaVersion": 1,
        "packageVersion": adocweave_core::VERSION,
        "rules": rules
            .into_iter()
            .map(|descriptor| serde_json::json!({
                "code": descriptor.id.as_str(),
                "defaultSeverity": descriptor.default_severity.as_str(),
                "enabledByDefault": descriptor.default_enabled,
                "description": descriptor.description,
                "fixable": descriptor.fixable,
                "userConfigurable": descriptor.user_configurable,
            }))
            .collect::<Vec<_>>(),
    }))
    .expect("lint rule catalog contains only serializable values")
}

#[cfg(test)]
mod tests {
    use adocweave_core::output::diagnostics::lint_rule;

    use super::*;

    #[test]
    fn lint_catalog_is_sorted_and_matches_the_public_catalog() {
        let value: serde_json::Value =
            serde_json::from_str(&render_lint_rule_catalog_json()).expect("lint catalog JSON");
        assert_eq!(value["schemaVersion"], 1);
        assert_eq!(value["packageVersion"], adocweave_core::VERSION);
        let codes = value["rules"]
            .as_array()
            .expect("rules")
            .iter()
            .map(|rule| rule["code"].as_str().expect("code"))
            .collect::<Vec<_>>();
        assert!(codes.is_sorted());
        assert!(codes.iter().all(|code| lint_rule(code).is_some()));
        assert_eq!(codes.len(), LINT_RULES.len());
    }
}
