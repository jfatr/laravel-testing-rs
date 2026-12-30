// Use the same axe distribution as the installed Pest Browser plugin.
// Loading it on the active document also covers a navigation between checks.
async fn browser_accessibility(page: &laravel_browser::Page, level: u8) -> Result<()> {
    use std::path::PathBuf;
    let relative = "vendor/pestphp/pest-plugin-browser/resources/js/axe.min.js";
    let path = std::env::var_os("PEST_BROWSER_AXE_PATH")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            let local = PathBuf::from(relative);
            if local.is_file() {
                local
            } else {
                PathBuf::from("baseline").join(relative)
            }
        });
    let axe = std::fs::read_to_string(&path).map_err(|error| {
        format!(
            "Cannot load Pest Browser axe at {}: {error}",
            path.display()
        )
    })?;
    let tab = page.playwright().clone();
    let violations = laravel_browser::run(async move {
        tab.wait_for_load_state(Some(pw::WaitUntil::NetworkIdle))
            .await?;
        tab.wait_for_function(
            "() => document.readyState === 'complete'",
            pw::WaitForFunctionOptions::default().timeout(laravel_testing::wait_limit().as_secs_f64() * 1000.0),
        )
        .await?;
        // Return rule metadata and selectors only. HTML and form values
        // should not be copied into the runner's failure reports.
        let source = format!(
            r#"async () => {{
            {axe}
            const result = await window.axe.run();
            return result.violations.map(v => ({{
                id: v.id, help: v.help, impact: v.impact,
                targets: v.nodes.map(n => n.target.flat(Infinity).join(' '))
            }}));
        }}"#
        );
        let evaluation = tab.evaluate::<(), Vec<serde_json::Value>>(&source, None);
        let issues = tokio::time::timeout(laravel_testing::wait_limit(), evaluation)
            .await
            .map_err(|_| "Accessibility check timed out")??;
        Ok::<_, Box<dyn std::error::Error + Send + Sync>>(issues)
    })
    .await
    .map_err(|error| error as Box<dyn std::error::Error>)?;
    let mut issues = Vec::new();
    for violation in violations {
        let impact = violation["impact"].as_str().unwrap_or("unknown");
        let rank = match impact {
            "critical" => 0,
            "serious" => 1,
            "moderate" => 2,
            "minor" => 3,
            _ => 0,
        };
        if rank <= level {
            let id = violation["id"].as_str().unwrap_or("unknown");
            let help = violation["help"].as_str().unwrap_or("");
            issues.push(format!("[{impact}] {id} {} {help}", violation["targets"]));
        }
    }
    if !issues.is_empty() {
        return Err(format!(
            "{} Accessibility issues found\n{}",
            issues.len(),
            issues.join("\n")
        )
        .into());
    }
    Ok(())
}
