//! Ten copies of the three example scenarios, in one test process.
include!("parity.rs");
macro_rules! copy_cases {
    ($($group:ident),*) => {$(
        mod $group {
            use super::*;
            #[laravel_test]
            async fn click_link(app: TestApp) { super::click_link(app).await }
            #[laravel_test]
            async fn issue_receipt(app: TestApp) { super::issue_receipt(app).await }
            #[laravel_test]
            async fn press_button(app: TestApp) { super::press_button(app).await }
        }
    )*};
}
copy_cases!(r02, r03, r04, r05, r06, r07, r08, r09, r10);
