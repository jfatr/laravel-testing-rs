use laravel::{mail::Message, queue};
use laravel_testing::{TestApp, run_php};
use std::time::Instant;
#[derive(laravel::queue::Queueable)]
struct GeneratePdf {
    id: u64,
}
#[queue::job]
impl GeneratePdf {
    async fn handle(self) {}
}
async fn http(app: TestApp) {
    let r = app
        .request(reqwest::Method::GET, "/about")
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 200);
    assert_eq!(r.text().await.unwrap(), "About Page");
}
async fn effects(app: TestApp) {
    for n in 1..=2 {
        let r = app
            .request(reqwest::Method::POST, "/api/issue")
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 200);
        assert_eq!(r.text().await.unwrap(), "Issued");
        app.assert_sent::<Message>("Receipt", n);
        app.assert_queued::<Message>("Receipt", n);
        app.assert_pushed::<GeneratePdf>("GeneratePdf", n);
    }
}
async fn browser(app: TestApp) {
    let page = app.visit("/").await;
    page.assert_see("Issue").await;
    app.assert_sent::<Message>("Receipt", 0);
    app.assert_pushed::<GeneratePdf>("GeneratePdf", 0);
    page.press("Issue").await;
    page.assert_see("Issued").await;
    app.assert_sent::<Message>("Receipt", 1);
    app.assert_queued::<Message>("Receipt", 1);
    app.assert_pushed::<GeneratePdf>("GeneratePdf", 1);
}
fn check(app: &TestApp, n: usize) {
    app.assert_sent::<Message>("Receipt", n);
    app.assert_queued::<Message>("Receipt", n);
    app.assert_pushed::<GeneratePdf>("GeneratePdf", n);
    app.assert_php_dispatched("ReceiptIssued", n);
}
async fn step(app: &TestApp, path: &str, status: u16, body: &str) {
    let r = app
        .request(reqwest::Method::POST, path)
        .send()
        .await
        .unwrap();
    let code = r.status();
    let text = r.text().await.unwrap();
    assert_eq!(
        code,
        status,
        "{path} {}",
        text.chars().take(180).collect::<String>()
    );
    assert_eq!(text, body, "{path}");
}
async fn isolation(app: TestApp) {
    step(&app, "/lab/A/read", 200, "A:0").await;
    check(&app, 0);
    step(&app, "/lab/A/write", 200, "A:1").await;
    check(&app, 1);
    step(&app, "/lab/B/read", 200, "B:0").await;
    step(&app, "/lab/B/fail", 422, "rolled back").await;
    step(&app, "/lab/B/read", 200, "B:0").await;
    check(&app, 1);
    step(&app, "/lab/B/write", 200, "B:1").await;
    step(&app, "/lab/A/read", 200, "A:1").await;
    check(&app, 2);
}
async fn interrupted(app: TestApp) {
    step(&app, "/lab/A/write", 200, "A:1").await;
    check(&app, 1);
    panic!("deliberate interruption after write");
}
async fn lab_browser(app: TestApp) {
    let page = app.visit("/lab/A/form").await;
    page.assert_see("Issue").await;
    check(&app, 0);
    page.press("Issue").await;
    page.assert_see("A:1").await;
    check(&app, 1);
    step(&app, "/lab/B/read", 200, "B:0").await;
    step(&app, "/lab/A/read", 200, "A:1").await;
    check(&app, 1);
}
fn main() {
    assert!(std::env::var_os("LARAVEL_TEST_POOL_DIR").is_some());
    let args = std::env::args().collect::<Vec<_>>();
    let jobs: usize = args[2].parse().unwrap();
    let total: usize = args[3].parse().unwrap();
    let threads = (0..jobs)
        .map(|id| {
            let mode = args[1].clone();
            std::thread::spawn(move || {
                let rt = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .unwrap();
                let mut samples = Vec::new();
                for _ in (id..total).step_by(jobs) {
                    let t = Instant::now();
                    match mode.as_str() {
                        "isolation" => rt.block_on(run_php(isolation)),
                        "interrupted" => rt.block_on(run_php(interrupted)),
                        "lab_browser" => rt.block_on(run_php(lab_browser)),
                        "http" => rt.block_on(run_php(http)),
                        "effects" => rt.block_on(run_php(effects)),
                        "browser" => rt.block_on(run_php(browser)),
                        _ => panic!("invalid suite"),
                    }
                    samples.push(t.elapsed().as_secs_f64() * 1000.);
                }
                samples
            })
        })
        .collect::<Vec<_>>();
    let times = threads
        .into_iter()
        .flat_map(|h| h.join().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(times.len(), total);
    println!("{}", serde_json::to_string(&times).unwrap());
}
