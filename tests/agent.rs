include!("support/application.rs");
#[laravel_test]
async fn issue_receipt(app: TestApp) {
    let page = app.visit("/").await;
    page.act("emite el recibo").await;
    page.assert("el recibo está emitido").await;
    page.assert_see("Issued").await;
    app.assert_sent::<Message>("Receipt", 1);
    app.assert_pushed::<GeneratePdf>("GeneratePdf", 1);
}
