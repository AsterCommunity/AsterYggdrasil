//! Keep the shipped Grafana dashboard in sync with the actual registered metric schema.
#![cfg(feature = "prometheus")]
#![expect(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    clippy::string_slice,
    reason = "The test reads the checked-in dashboard JSON with known shapes and parses ASCII PromQL."
)]

use std::collections::{BTreeMap, BTreeSet};

use aster_forge_metrics::{MetricKind, MetricsProvider};
use serde_json::Value;

fn dashboard() -> Value {
    serde_json::from_str(include_str!(
        "../../../docs/public/grafana/asteryggdrasil-overview.json"
    ))
    .unwrap()
}

fn expressions(dashboard: &Value) -> Vec<(&str, &str)> {
    dashboard["panels"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|panel| {
            panel["targets"]
                .as_array()
                .into_iter()
                .flatten()
                .map(move |target| {
                    (
                        panel["title"].as_str().unwrap(),
                        target["expr"].as_str().unwrap(),
                    )
                })
        })
        .collect()
}

// Every shipped query uses explicit selectors. This small extractor checks their
// names and label contract; it deliberately does not claim to parse PromQL.
fn selectors(expression: &str) -> Vec<(&str, Vec<&str>, &str)> {
    expression
        .match_indices('{')
        .map(|(index, _)| {
            let prefix = &expression[..index];
            let name = prefix
                .rsplit(|character: char| !character.is_ascii_alphanumeric() && character != '_')
                .next()
                .unwrap();
            let end = expression[index + 1..].find('}').unwrap() + index + 1;
            let matchers = &expression[index + 1..end];
            let labels = matchers
                .split(',')
                .map(|matcher| matcher.trim().split(['=', '!']).next().unwrap().trim())
                .collect();
            (name, labels, matchers)
        })
        .collect()
}

fn aggregate_labels(expression: &str) -> BTreeSet<&str> {
    expression
        .match_indices(" by (")
        .filter_map(|(index, _)| {
            let start = index + 5;
            let end = expression[start..].find(')')? + start;
            Some(expression[start..end].split(',').map(str::trim))
        })
        .flatten()
        .collect()
}

fn legend_labels(legend: &str) -> Vec<&str> {
    legend
        .match_indices("{{")
        .filter_map(|(index, _)| {
            let start = index + 2;
            let end = legend[start..].find("}}")? + start;
            Some(legend[start..end].trim())
        })
        .collect()
}

fn schema() -> (BTreeMap<String, BTreeSet<String>>, BTreeSet<String>) {
    let provider = MetricsProvider::builder()
        .with_prometheus()
        .unwrap()
        .build()
        .unwrap();
    let _recorder = aster_yggdrasil_metrics::create_metrics_recorder(provider.clone()).unwrap();
    let _db = aster_forge_metrics::DbClientMetrics::new(&provider).unwrap();
    let _cache = aster_forge_metrics::CacheClientMetrics::new(&provider).unwrap();
    let _rate = aster_forge_middleware::rate_limit::RateLimitClientMetrics::new(&provider).unwrap();
    let mut schema = BTreeMap::new();
    let mut namespace_present = BTreeSet::new();
    for descriptor in provider.descriptors() {
        let name = descriptor.prometheus_name();
        if name.starts_with("aster_yggdrasil_") {
            namespace_present.insert(name.clone());
        }
        let mut labels: BTreeSet<String> = descriptor
            .labels
            .iter()
            .map(|label| label.replace('.', "_"))
            .collect();
        schema.insert(name.clone(), labels.clone());
        if descriptor.kind == MetricKind::Histogram {
            schema.insert(format!("{name}_count"), labels.clone());
            schema.insert(format!("{name}_sum"), labels.clone());
            labels.insert("le".to_string());
            schema.insert(format!("{name}_bucket"), labels);
        }
    }
    (schema, namespace_present)
}

const COMMON_FILTERS: [&str; 7] = [
    "job=~\"$job\"",
    "instance=~\"$instance\"",
    "service_name=\"asteryggdrasil\"",
    "aster_metrics_schema_version=\"astercosm-metrics/v1\"",
    "deployment_environment_name=~\"$environment\"",
    "aster_role=~\"$role\"",
    "service_instance_id=~\"$runtime_instance\"",
];

const COMMON_LABELS: [&str; 7] = [
    "job",
    "instance",
    "service_name",
    "deployment_environment_name",
    "aster_role",
    "service_instance_id",
    "aster_metrics_schema_version",
];

#[test]
fn dashboard_selectors_use_registered_names_and_supported_labels() {
    let (schema, namespace_present) = schema();
    assert!(
        namespace_present.len() > 10,
        "the product metrics namespace must be registered"
    );
    let common_labels: BTreeSet<&str> = COMMON_LABELS.into_iter().collect();
    let dashboard = dashboard();
    for (title, expression) in expressions(&dashboard) {
        let found = selectors(expression);
        assert!(!found.is_empty(), "{title}");
        for (name, labels, matchers) in found {
            if name == "up" {
                assert!(
                    labels
                        .iter()
                        .all(|label| ["job", "instance"].contains(label))
                );
                continue;
            }
            let supported = schema
                .get(name)
                .unwrap_or_else(|| panic!("{title} queries unregistered metric {name}"));
            for label in labels {
                assert!(
                    supported.contains(label) || common_labels.contains(label),
                    "{title}: {name} has no {label} label"
                );
            }
            for filter in COMMON_FILTERS {
                assert!(
                    matchers.contains(filter),
                    "{title}: selector {name} missing {filter}"
                );
            }
        }
    }
}

#[test]
fn dashboard_legends_reference_labels_present_in_their_target() {
    let (schema, _) = schema();
    let common_labels: BTreeSet<&str> = COMMON_LABELS.into_iter().collect();
    let dashboard = dashboard();
    for panel in dashboard["panels"].as_array().unwrap() {
        let title = panel["title"].as_str().unwrap();
        for target in panel["targets"].as_array().into_iter().flatten() {
            let legend = target["legendFormat"].as_str().unwrap_or_default();
            let labels = legend_labels(legend);
            if labels.is_empty() {
                continue;
            }
            let expression = target["expr"].as_str().unwrap();
            let aggregates = aggregate_labels(expression);
            let aggregated = expression.contains(" by (")
                || ["sum(", "min(", "max(", "histogram_quantile(", "clamp_min("]
                    .iter()
                    .any(|form| expression.contains(form));
            let mut available: BTreeSet<String> = BTreeSet::new();
            if aggregated {
                // Aggregations keep only their explicit `by` labels; raw labels are dropped.
                available.extend(aggregates.iter().map(|label| (*label).to_string()));
            } else {
                available.extend(common_labels.iter().map(|label| (*label).to_string()));
                for (name, _, _) in selectors(expression) {
                    if let Some(metric_labels) = schema.get(name) {
                        available.extend(metric_labels.iter().cloned());
                    }
                }
            }
            for label in labels {
                assert!(
                    available.contains(label),
                    "{title}: legend references {label}, absent from its target expression"
                );
            }
        }
    }
}

#[test]
fn dashboard_variables_and_layout_are_well_formed() {
    let dashboard = dashboard();
    let variables: BTreeSet<_> = dashboard["templating"]["list"]
        .as_array()
        .unwrap()
        .iter()
        .map(|variable| variable["name"].as_str().unwrap())
        .chain(["__rate_interval"])
        .collect();
    let mut ids = BTreeSet::new();
    let mut rectangles = Vec::new();
    for panel in dashboard["panels"].as_array().unwrap() {
        assert!(ids.insert(panel["id"].as_u64().unwrap()));
        let grid = &panel["gridPos"];
        let (x, y, w, h) = (
            grid["x"].as_u64().unwrap(),
            grid["y"].as_u64().unwrap(),
            grid["w"].as_u64().unwrap(),
            grid["h"].as_u64().unwrap(),
        );
        assert!(w > 0 && h > 0 && x + w <= 24);
        for &(other_x, other_y, other_w, other_h) in &rectangles {
            assert!(
                x + w <= other_x
                    || other_x + other_w <= x
                    || y + h <= other_y
                    || other_y + other_h <= y,
                "panel {} overlaps another panel",
                panel["title"]
            );
        }
        rectangles.push((x, y, w, h));
    }
    for (title, expression) in expressions(&dashboard) {
        for (index, _) in expression.match_indices('$') {
            let suffix = &expression[index + 1..];
            let variable = suffix
                .split(|character: char| !character.is_ascii_alphanumeric() && character != '_')
                .next()
                .unwrap();
            assert!(variables.contains(variable), "{title}: unknown ${variable}");
        }
    }
    assert_eq!(
        dashboard["refresh"].as_str(),
        Some("10s"),
        "dashboard refresh must stay aligned with the sampler cadence"
    );
    for (title, expression) in expressions(&dashboard) {
        assert!(
            !expression.contains("or vector(0)"),
            "{title}: no data is not zero"
        );
    }
}

#[test]
fn dashboard_filters_only_real_yggdrasil_resources_and_omits_drive_node_mode() {
    let dashboard = dashboard();
    for panel in dashboard["panels"].as_array().unwrap() {
        if let Some(title) = panel["title"].as_str() {
            assert!(
                !title.contains("node"),
                "unexpected Drive node panel: {title}"
            );
        }
    }
    let template = &dashboard["templating"]["list"];
    let names: Vec<_> = template
        .as_array()
        .unwrap()
        .iter()
        .map(|variable| variable["name"].as_str().unwrap())
        .collect();
    assert!(!names.contains(&"node_mode"));
    assert!(names.contains(&"runtime_instance"));
    for variable in template.as_array().unwrap() {
        let definition = variable["definition"].as_str().unwrap_or_default();
        if definition.contains("service_name=") {
            assert!(
                definition.contains("service_name=\"asteryggdrasil\""),
                "variable {} must scope to asteryggdrasil",
                variable["name"]
            );
        }
    }
    let job = template
        .as_array()
        .unwrap()
        .iter()
        .find(|variable| variable["name"] == "job")
        .unwrap();
    assert_eq!(job["includeAll"], true);
    assert!(
        job.get("allValue").is_none(),
        "custom wildcard bypasses the asteryggdrasil job candidates"
    );
    assert!(
        job["query"]["query"]
            .as_str()
            .unwrap()
            .contains("service_name=\"asteryggdrasil\"")
    );
    let (_, target_health) = expressions(&dashboard)
        .into_iter()
        .find(|(title, _)| *title == "Target Health")
        .unwrap();
    assert!(target_health.contains("job=~\"$job\""));
    assert!(target_health.contains("instance=~\"$instance\""));
}

#[tokio::test]
async fn dashboard_resource_filters_exist_in_actual_prometheus_output() {
    let provider = MetricsProvider::builder()
        .with_resource(aster_forge_metrics::MetricsResource {
            service_name: "asteryggdrasil".into(),
            service_version: "test".into(),
            environment: "dashboard-test".into(),
            node_mode: String::new(),
            role: "all".into(),
            instance_id: "test-boot-id".into(),
        })
        .unwrap()
        .with_profile(
            &aster_forge_utils::reverse_dns::ReverseDns::new("com.astercosm.yggdrasil"),
            aster_forge_metrics::METRICS_PROFILE_VERSION,
        )
        .unwrap()
        .with_prometheus()
        .unwrap()
        .build()
        .unwrap();
    let recorder = aster_yggdrasil_metrics::create_metrics_recorder(provider.clone()).unwrap();
    recorder.record_protocol_event("authenticate", "success");
    let body = provider
        .export_prometheus(std::time::Duration::from_secs(1))
        .await
        .unwrap();
    let sample = body
        .lines()
        .find(|line| line.starts_with("aster_yggdrasil_protocol_events_total{"))
        .unwrap();
    for label in [
        "service_name=\"asteryggdrasil\"",
        "deployment_environment_name=\"dashboard-test\"",
        "aster_role=\"all\"",
        "service_instance_id=\"test-boot-id\"",
        "aster_metrics_schema_version=\"",
    ] {
        assert!(sample.contains(label), "missing {label}: {sample}");
    }
}
