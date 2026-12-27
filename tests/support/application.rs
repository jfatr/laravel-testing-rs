use axum::response::Html;
use laravel::{
    Application,
    mail::{self, Message},
    queue,
    routing::Router,
};
use laravel_browser::BrowserServiceProvider;
use laravel_testing::{TestApp, laravel_test};

#[derive(laravel::queue::Queueable)]
struct GeneratePdf {
    id: u64,
}
#[queue::job]
impl GeneratePdf {
    async fn handle(self) {}
}

// A test that runs only on PHP does not use the Rust application.
#[allow(dead_code)]
async fn issue() -> laravel::Result<Html<&'static str>> {
    mail::to("demo@example.org")
        .send(Message::new().subject("Receipt").text("Issued"))
        .await?;
    mail::to("demo@example.org")
        .queue(Message::new().subject("Receipt").text("Issued"))
        .await?;
    GeneratePdf { id: 1 }.dispatch().await?;
    Ok(Html("Issued"))
}
#[allow(dead_code)]
fn application() -> Application {
    Application::configure().for_testing(env!("CARGO_MANIFEST_DIR"))
 .with_providers(|providers|{providers.add(BrowserServiceProvider);})
 .with_routing(|routing,_|{
 routing.web(|route:&mut Router|{
 route.get("/",||async{Html(r#"<button onclick="document.getElementById('result').textContent='Button Pressed'">Submit</button>
 <div id="result"></div><a href="/about">About Us</a>
 <form method="post" action="/api/issue"><button>Issue</button></form>"#)});
 route.get("/about",||async{Html("About Page")});
 });
 routing.api(|route:&mut Router|{route.post("/issue",issue);});
 }).create()
}
