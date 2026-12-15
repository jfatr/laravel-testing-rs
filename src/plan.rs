use anyhow::{Context, Result, ensure};
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
    process::Command,
};

pub fn prepare(suite: &str, lab: bool) -> Result<Value> {
    let mut cmd = Command::new("cargo");
    cmd.args([
        "laravel-tia",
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
    let out = cmd.stderr(std::process::Stdio::inherit()).output()?;
    ensure!(
        out.status.success(),
        "TIA failed, install a release supporting --plan-json"
    );
    let plan: Value = serde_json::from_slice(&out.stdout)?;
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
    Ok(target)
}

pub fn validate(plan: &Value, suite: &str, listed: &BTreeSet<&str>) -> Result<BTreeSet<String>> {
    let target = target(plan, suite)?;
    let entries: Vec<String> = serde_json::from_value(target["listed"].clone())?;
    let names = entries.iter().map(String::as_str).collect::<BTreeSet<_>>();
    ensure!(&names == listed, "TIA and libtest inventories differ");
    let selected: BTreeSet<String> = serde_json::from_value(target["selected"].clone())?;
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
