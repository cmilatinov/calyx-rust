use super::*;
use serde_json::json;

#[test]
fn each_form_samples_its_value() {
    let no_random = || panic!("no random value is needed");
    assert_eq!(ScalarValue::Constant(2.0).sample(0.7, no_random), 2.0);
    let range = ScalarValue::RandomBetween { min: 1.0, max: 3.0 };
    assert_eq!(range.sample(0.7, || 0.25), 1.5);
    let empty = ScalarValue::RandomBetween { min: 0.5, max: 0.5 };
    assert_eq!(empty.sample(0.7, no_random), 0.5);
    let curve = ScalarValue::Curve(Curve::linear(0.0, 4.0));
    assert_eq!(curve.sample(0.25, no_random), 1.0);
    assert_eq!(curve.sample(9.0, no_random), 4.0);
}

/// Each form saves as the plain number, range or curve it replaces, and the
/// same JSON loads back.
#[test]
fn each_form_shares_its_json_with_the_plain_type() {
    let curve = Curve::linear(0.2, 0.8);
    for (value, json) in [
        (ScalarValue::Constant(50.5), json!(50.5)),
        (
            ScalarValue::RandomBetween { min: 0.5, max: 2.0 },
            json!({ "min": 0.5, "max": 2.0 }),
        ),
        (
            ScalarValue::Curve(curve.clone()),
            serde_json::to_value(&curve).unwrap(),
        ),
    ] {
        assert_eq!(serde_json::to_value(&value).unwrap(), json);
        assert_eq!(
            serde_json::from_str::<ScalarValue>(&json.to_string()).unwrap(),
            value
        );
    }
}

#[test]
fn hand_written_values_load() {
    let load = serde_json::from_value::<ScalarValue>;
    assert_eq!(load(json!(50)).unwrap(), ScalarValue::Constant(50.0));
    assert_eq!(
        load(json!({ "max": 2.0 })).unwrap(),
        ScalarValue::RandomBetween { min: 1.0, max: 2.0 }
    );
    assert_eq!(
        load(json!({ "keys": [] })).unwrap(),
        ScalarValue::Curve(Curve::new(Vec::new()))
    );
    assert!(load(json!("fast")).is_err());
}
