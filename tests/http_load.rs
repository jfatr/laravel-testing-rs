//! 30 isolated scenarios, each sending three POSTs to the same backend.
include!("http.rs");
macro_rules! repeat_api {
    ($($group:ident),*) => {$(
        mod $group {
            use super::*;
            #[laravel_test]
            async fn api_receipt(app: TestApp) { super::api_receipt(app).await }
        }
    )*};
}
repeat_api!(
    r02, r03, r04, r05, r06, r07, r08, r09, r10, r11, r12, r13, r14, r15, r16, r17, r18, r19, r20,
    r21, r22, r23, r24, r25, r26, r27, r28, r29, r30
);
