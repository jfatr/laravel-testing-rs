//! The data a translated mobile test makes, asked to each backend without a phone.
use laravel::{Application, routing::Router};
use laravel_browser::BrowserServiceProvider;
use laravel_testing::mobile::{Value, answer_data, attempt, data, given, json};
use laravel_testing::{TestApp, laravel_test};
use std::sync::{Arc, Mutex};

// A test that runs only on PHP does not use the Rust application.
#[allow(dead_code)]
fn application() -> Application {
    // In a project each method uses its factories and its models.
    let articles: Arc<Mutex<Vec<Value>>> = Arc::default();
    Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_providers(|providers| {
            providers.add(BrowserServiceProvider);
        })
        .with_routing(move |routing, _| {
            let articles = articles.clone();
            routing.api(move |route: &mut Router| {
                let articles = articles.clone();
                answer_data(route, move |method, args| {
                    let answer = answer(&articles, &method, &args);
                    async move { answer }
                });
            });
        })
        .create()
}

#[allow(dead_code)]
fn answer(
    articles: &Mutex<Vec<Value>>,
    method: &str,
    args: &[Value],
) -> laravel::Result<Option<Value>> {
    let mut articles = articles.lock().unwrap();
    let mut create = |name: &Value, price: &Value, tags: Value| {
        let id = (articles.len() + 1).to_string();
        let attributes = json!({"name": name, "price": price, "tags": tags});
        articles.push(json!({"id": id, "attributes": attributes}));
        id
    };
    Ok(Some(match method {
        "createArticle" => {
            let tags = if args[2].is_null() {
                json!(["new"])
            } else {
                args[2].clone()
            };
            json!(create(&args[0], &args[1], tags))
        }
        "chair" => {
            create(&json!("Silla"), &json!(12.5), json!(["new"]));
            Value::Null
        }
        "findArticles" => {
            let search = args[0].as_str().unwrap_or_default();
            let found = |article: &&Value| {
                article["attributes"]["name"]
                    .as_str()
                    .is_some_and(|name| name.contains(search))
            };
            articles.iter().filter(found).cloned().collect()
        }
        "fails" => return Err(std::io::Error::other("no factory for it").into()),
        _ => return Ok(None),
    }))
}

#[laravel_test]
async fn makes_and_reads_what_a_test_needs(_app: TestApp) {
    given("chair").await;
    let id: String = data()
        .call("createArticle", json!(["Mesa", 40.0, null]))
        .await;
    assert_eq!(id, "2");
    let found: Vec<Value> = data().call("findArticles", json!(["Mesa"])).await;
    assert_eq!(found.len(), 1);
    assert_eq!(found[0]["attributes"]["price"].as_f64(), Some(40.));
    assert_eq!(found[0]["attributes"]["tags"], json!(["new"]));
    let chairs: Vec<Value> = data().call("findArticles", json!(["Silla"])).await;
    assert_eq!(chairs.len(), 1);
}

#[laravel_test]
async fn each_test_starts_without_the_data_of_another(_app: TestApp) {
    let id: String = data()
        .call("createArticle", json!(["Banco", 1.0, ["old"]]))
        .await;
    assert_eq!(id, "1");
}

#[laravel_test]
async fn says_what_the_project_lacks(_app: TestApp) {
    let missing = attempt(data().call::<Value>("createShift", json!([]))).await;
    let missing = missing.unwrap_err();
    assert!(
        missing.message().contains("has no createShift"),
        "{missing}"
    );
    let failed = attempt(data().call::<Value>("fails", json!([])))
        .await
        .unwrap_err();
    assert!(failed.message().contains("no factory for it"), "{failed}");
    let other = attempt(data().call::<f64>("createArticle", json!(["Mesa", 1.0, null]))).await;
    let other = other.unwrap_err();
    assert!(
        other.message().contains("createArticle gave another kind"),
        "{other}"
    );
}
