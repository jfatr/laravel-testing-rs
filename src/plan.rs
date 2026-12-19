use anyhow::{Context, Result, ensure};
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
    process::Command,
};

fn command(suite: &str, lab: bool) -> Command {
    let exe = std::env::current_exe().unwrap_or_else(|_| "cargo-laravel-test".into());
    let mut cmd = Command::new(exe);
    cmd.args([
        "tia",
        "run",
        "--plan-json",
        "--cargo-arg",
        "--locked",
        "--cargo-arg",
        "--test",
        "--cargo-arg",
        suite,
    ]);
    if lab {
        cmd.args(["--cargo-arg", "--features", "--cargo-arg", "octane-lab"]);
    }
    cmd
}

pub fn prepare(suite: &str, lab: bool) -> Result<Value> {
    let out = command(suite, lab)
        .stderr(std::process::Stdio::inherit())
        .output()
        .context("starting the tia selection")?;
    ensure!(
        out.status.success(),
        "the tia selection failed"
    );
    let plan: Value = serde_json::from_slice(&out.stdout).context("invalid TIA JSON plan")?;
    Ok(plan)
}

pub fn target<'a>(plan: &'a Value, suite: &str) -> Result<&'a Value> {
    ensure!(plan["version"] == 1, "unsupported selection format");
    let mut targets = plan["targets"]
        .as_object()
        .context("missing targets")?
        .iter()
        .filter(|(id, _)| id.ends_with(&format!("::{suite}")));
    let (_, target) = targets.next().context("missing TIA suite")?;
    ensure!(targets.next().is_none(), "ambiguous TIA suite");
    if let Some(executable) = target.get("executable") {
        ensure!(
            executable.as_str().is_some_and(|s| !s.is_empty()),
            "invalid TIA executable field"
        );
    }
    if let Some(duration) = plan.get("build_s") {
        ensure!(
            duration.as_f64().is_some_and(|s| s >= 0.0 && s.is_finite()),
            "invalid TIA build duration"
        );
    }
    Ok(target)
}

pub fn validate(plan: &Value, suite: &str, listed: &BTreeSet<&str>) -> Result<BTreeSet<String>> {
    let target = target(plan, suite)?;
    let entries: Vec<String> = serde_json::from_value(target["listed"].clone())?;
    let names = entries.iter().map(String::as_str).collect::<BTreeSet<_>>();
    ensure!(
        names.len() == entries.len(),
        "duplicate TIA inventory entry"
    );
    ensure!(&names == listed, "TIA and libtest inventories differ");
    let choices: Vec<String> = serde_json::from_value(target["selected"].clone())?;
    let count = choices.len();
    let selected: BTreeSet<String> = choices.into_iter().collect();
    ensure!(selected.len() == count, "duplicate TIA selection");
    ensure!(
        selected.iter().all(|n| listed.contains(n.as_str())),
        "unknown test in TIA selection"
    );
    let all = target["all"]
        .as_bool()
        .context("missing full selection flag")?;
    ensure!(
        !(all || !plan["full_reason"].is_null()) || selected.len() == listed.len(),
        "incomplete full selection"
    );
    Ok(selected)
}

pub fn shard(names: &mut Vec<&str>, spec: &str, history: Option<&Path>) -> Result<()> {
    let (a, b) = spec
        .split_once('/')
        .context("expected --shard index/count")?;
    let (i, n) = (a.parse::<usize>()?, b.parse::<usize>()?);
    ensure!(
        i > 0 && i <= n && n <= names.len(),
        "invalid shard or fewer tests than shards"
    );
    let weights: BTreeMap<String, f64> = if let Some(path) = history {
        let v: Value = serde_json::from_slice(&std::fs::read(path)?)?;
        serde_json::from_value(v["case_seconds"].clone())?
    } else {
        BTreeMap::new()
    };
    ensure!(
        weights.values().all(|v| v.is_finite() && *v >= 0.),
        "invalid history"
    );
    let weight = |name: &str| weights.get(name).copied().unwrap_or(1.).max(0.000001);
    names.sort_by(|a, b| weight(b).total_cmp(&weight(a)).then(a.cmp(b)));
    let mut loads = vec![0.0_f64; n];
    names.retain(|name| {
        let index = (0..n)
            .min_by(|&a, &b| loads[a].total_cmp(&loads[b]))
            .unwrap();
        loads[index] += weight(name);
        index + 1 == i
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tia_command_preserves_the_suite_and_feature() {
        let cmd = command("contract", true);
        assert_eq!(
            cmd.get_args().collect::<Vec<_>>(),
            [
                "tia",
                "run",
                "--plan-json",
                "--cargo-arg",
                "--locked",
                "--cargo-arg",
                "--test",
                "--cargo-arg",
                "contract",
                "--cargo-arg",
                "--features",
                "--cargo-arg",
                "octane-lab"
            ]
        );
        assert!(
            !command("parity", false)
                .get_args()
                .any(|arg| arg == "--features")
        );
    }

    #[test]
    fn partial_plans_reject_duplicates_and_incomplete_fallbacks() {
        let listed = BTreeSet::from(["a", "b"]);
        let mut plan = serde_json::json!({"version":1,"build_s":0.2,"full_reason":null,
            "targets":{"app::suite":{"listed":["a","b"],"selected":["b"],"all":false,
            "executable":"/tmp/suite"}}});
        assert_eq!(
            validate(&plan, "suite", &listed).unwrap(),
            BTreeSet::from(["b".to_string()])
        );
        plan["full_reason"] = "missing map".into();
        assert!(validate(&plan, "suite", &listed).is_err());
        plan["full_reason"] = Value::Null;
        plan["targets"]["app::suite"]["selected"] = serde_json::json!(["b", "b"]);
        assert!(validate(&plan, "suite", &listed).is_err());
        plan["targets"]["app::suite"]["selected"] = serde_json::json!(["a", "b"]);
        plan["targets"]["app::suite"]["listed"] = serde_json::json!(["a", "a", "b"]);
        assert!(validate(&plan, "suite", &listed).is_err());
        plan["targets"]["app::suite"]["executable"] = false.into();
        assert!(target(&plan, "suite").is_err());
    }
    #[test]
    fn shards_are_disjoint_and_complete() {
        let mut a = vec!["a", "b", "c", "d", "e"];
        let mut b = a.clone();
        shard(&mut a, "1/2", None).unwrap();
        shard(&mut b, "2/2", None).unwrap();
        assert_eq!(a, ["a", "c", "e"]);
        assert_eq!(b, ["b", "d"]);
    }
    #[test]
    fn empty_impact_requires_a_matching_inventory() {
        let plan = serde_json::json!({"version":1,"targets":{"app::suite":{"listed":["a"],"selected":[],"all":false}}});
        assert!(
            validate(&plan, "suite", &BTreeSet::from(["a"]))
                .unwrap()
                .is_empty()
        );
        assert!(validate(&plan, "suite", &BTreeSet::from(["b"])).is_err());
    }
}
