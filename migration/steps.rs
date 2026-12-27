//! Execute the steps in one generated hybrid test. PHP owns the Laravel objects.
use std::io::{self, BufRead, Write};

fn compare(op: &str, a: &str, b: &str) -> Result<bool, &'static str> {
    if let Some(inner) = op.strip_prefix('!') {
        return compare(inner, a, b).map(|result| !result);
    }
    let int = |s: &str| {
        s.strip_prefix('i')
            .ok_or("integer")?
            .parse::<i64>()
            .map_err(|_| "integer")
    };
    Ok(match op {
        "toBe" | "toEqual" => a == b,
        "toBeNull" => a == "null",
        "toBeTrue" => a == "true",
        "toBeFalse" => a == "false",
        "toBeString" => a.starts_with('s'),
        "toBeInt" => a.starts_with('i'),
        "toBeArray" => a.starts_with('a'),
        "toBeBool" => matches!(a, "true" | "false"),
        "toBeEmpty" => matches!(a, "null" | "false" | "s" | "s30" | "i0" | "a0"),
        "toHaveCount" => {
            a.strip_prefix('a').ok_or("array")? == b.strip_prefix('i').ok_or("count")?
        }
        "toBeGreaterThan" => int(a)? > int(b)?,
        "toBeLessThan" => int(a)? < int(b)?,
        "toBeGreaterThanOrEqual" => int(a)? >= int(b)?,
        "toBeLessThanOrEqual" => int(a)? <= int(b)?,
        "toHaveKey" | "toThrow" | "toBeInstanceOf" => a
            .strip_prefix('a')
            .ok_or("list")?
            .split(',')
            .any(|item| item == b),
        "toContain" if a.starts_with('a') => a[1..].split(',').any(|item| item == b),
        "toContain" | "toStartWith" | "toEndWith" => {
            let text = a.strip_prefix('s').ok_or("text")?;
            let part = b.strip_prefix('s').ok_or("substring")?;
            match op {
                "toStartWith" => text.starts_with(part),
                "toEndWith" => text.ends_with(part),
                _ => {
                    part.is_empty()
                        || text
                            .as_bytes()
                            .windows(part.len())
                            .step_by(2)
                            .any(|p| p == part.as_bytes())
                }
            }
        }
        "eq" => a == b,
        "ne" => a != b,
        "success" => (200..300).contains(
            &a.strip_prefix('i')
                .ok_or("status")?
                .parse::<u16>()
                .map_err(|_| "status")?,
        ),
        _ => return Err("unknown comparison"),
    })
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let index = std::env::args()
        .nth(1)
        .ok_or("missing index")?
        .parse::<usize>()?;
    let plan = include_str!("plans.txt")
        .lines()
        .nth(index)
        .ok_or("unknown test")?;
    let mut replies = io::stdin().lock().lines();
    for (step, ops) in plan.split_ascii_whitespace().enumerate() {
        println!("{step}");
        io::stdout().flush()?;
        let dynamic = ops.starts_with('*');
        let allowed = ops.trim_start_matches('*');
        let mut expected = allowed.split(',').filter(|op| *op != "php");
        loop {
            let Some(reply) = replies.next() else {
                return Ok(());
            };
            let reply = reply?;
            if reply == "done" {
                if !dynamic && expected.next().is_some() {
                    return Err("missing check".into());
                }
                break;
            }
            let planned = expected.next();
            if reply == "fallback" {
                if !dynamic && planned.is_none() {
                    return Err("unexpected fallback".into());
                }
                continue;
            }
            let (op, pair) = reply.split_once(' ').ok_or("invalid operation")?;
            if !(if dynamic {
                allowed.split(',').any(|item| item == op)
            } else {
                planned == Some(op)
            }) {
                return Err("unexpected operation".into());
            }
            let (left, right) = pair.split_once(' ').ok_or("invalid operands")?;
            println!(
                "{}",
                if compare(op, left, right)? {
                    "ok"
                } else {
                    "failed"
                }
            );
            io::stdout().flush()?;
        }
    }
    println!("complete");
    Ok(())
}

#[test]
fn strict_checks() {
    assert_eq!(compare("toContain", "s1234", "s23"), Ok(false));
    assert_eq!(compare("!toContain", "ai10,i2", "i1"), Ok(true));
    assert_eq!(compare("toBeEmpty", "s30", "null"), Ok(true));
    assert_eq!(compare("eq", "i1", "s31"), Ok(false));
    assert_eq!(compare("ne", "null", "false"), Ok(true));
    assert_eq!(compare("success", "i299", "_"), Ok(true));
    assert_eq!(compare("success", "i300", "_"), Ok(false));
}
