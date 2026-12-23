// What a translated mobile suite needs from its project: the Rust application for `--backend rust`,
// the app under test, and the accounts its seeder creates.
use laravel::Application;
use laravel_browser::BrowserServiceProvider;
use laravel_testing::mobile::{Credentials, MobileApp, Platform};

#[allow(dead_code)]
fn application() -> Application {
    Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_providers(|providers| {
            providers.add(BrowserServiceProvider);
        })
        .create()
}

fn read(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| panic!("{name} is not set"))
}

/// The app in `MOBILE_APP` tells it: an `.apk` is for Android and a `.app` for iOS.
#[allow(dead_code)]
fn platform() -> Platform {
    if read("MOBILE_APP").ends_with(".apk") {
        Platform::Android
    } else {
        Platform::Ios
    }
}

#[allow(dead_code)]
fn mobile_app() -> MobileApp {
    let app = read("MOBILE_APP");
    match platform() {
        Platform::Ios => MobileApp::ios(app, read("LARAVEL_BROWSER_SIMULATOR")),
        Platform::Android => MobileApp::android(app, read("LARAVEL_BROWSER_EMULATOR")),
    }
}

#[allow(dead_code)]
fn credentials(account: &str) -> Credentials {
    let field = |name: &str| read(&format!("MOBILE_{}_{name}", account.to_uppercase()));
    Credentials::new(field("USERNAME"), field("PASSWORD"))
}
