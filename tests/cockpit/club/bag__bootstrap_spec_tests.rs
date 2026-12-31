use super::*;

fn slot_rows(spec: &BootstrapBoxSpec) -> Vec<(&str, &str, u16, bool, Option<&str>)> {
    spec.slots
        .iter()
        .map(|slot| {
            (
                slot.label.as_str(),
                slot.env_key,
                slot.port,
                slot.is_swarm,
                slot.url.as_deref(),
            )
        })
        .collect()
}

#[test]
fn default_bootstrap_is_one_generic_local_box() {
    let specs = Bag::bootstrap_specs(|_| None);
    assert_eq!(specs.len(), 1);
    assert_eq!(specs[0].name, "local");
    assert!(specs[0].host.is_empty());
    assert_eq!(specs[0].fallback_ip, "127.0.0.1");
    assert_eq!(
        slot_rows(&specs[0]),
        vec![
            ("local", "LOCAL", 8080, false, None),
            ("swarm", "LOCAL", 8080, true, None),
        ]
    );
}

#[test]
fn local_urls_expand_the_one_local_box() {
    let specs = Bag::bootstrap_specs(|key| {
        (key == "ANGEL_LOCAL_URLS").then(|| {
            " http://10.0.0.5:8000/v1 , coder=http://10.0.0.6:9000/v1,, =http://x/v1?k=v, empty= "
                .to_string()
        })
    });
    assert_eq!(specs.len(), 1, "extras are modes of `local`, not new boxes");
    assert_eq!(
        slot_rows(&specs[0])[2..],
        [
            (
                "local-2",
                "LOCAL",
                0,
                false,
                Some("http://10.0.0.5:8000/v1")
            ),
            ("coder", "LOCAL", 0, false, Some("http://10.0.0.6:9000/v1")),
            ("local-4", "LOCAL", 0, false, Some("http://x/v1?k=v")),
        ]
    );
}

#[test]
fn blank_model_list_preserves_the_local_pin_or_follow_slots() {
    let blank = Bag::bootstrap_specs(|k| (k == "ANGEL_LOCAL_MODELS").then(|| " , , ".into()));
    assert_eq!(blank, Bag::bootstrap_specs(|_| None));
}

#[test]
fn local_model_list_leaves_swarm_and_extra_endpoints_in_place() {
    let boxes = Bag::bootstrap_specs(|k| match k {
        "ANGEL_LOCAL_MODELS" => Some(" b, a,b, ".into()),
        "ANGEL_LOCAL_URLS" => Some("more=http://elsewhere/v1".into()),
        _ => None,
    });
    let slots = &boxes[0].slots;
    let layout: Vec<_> = slots
        .iter()
        .map(|s| (s.label.as_str(), s.model.as_deref()))
        .collect();
    assert_eq!(
        layout,
        [
            ("b", Some("b")),
            ("a", Some("a")),
            ("swarm", None),
            ("more", None)
        ]
    );
    assert!(slots[2].is_swarm);
    assert_eq!(slots[3].url.as_deref(), Some("http://elsewhere/v1"));
}
