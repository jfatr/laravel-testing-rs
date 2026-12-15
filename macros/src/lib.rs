use proc_macro::TokenStream;
use quote::quote;
use syn::{ItemFn, LitStr, parse_macro_input};

#[proc_macro_attribute]
pub fn laravel_test(attr: TokenStream, item: TokenStream) -> TokenStream {
    let f = parse_macro_input!(item as ItemFn);
    let name = &f.sig.ident;
    let mut only = String::new();
    let parser = syn::meta::parser(|m| {
        if !m.path.is_ident("only") {
            return Err(m.error("expected only"));
        }
        only = m.value()?.parse::<LitStr>()?.value();
        if !matches!(only.as_str(), "php" | "rust") {
            return Err(m.error("expected php or rust"));
        }
        Ok(())
    });
    parse_macro_input!(attr with parser);
    let php = (only != "rust").then(|| {
        quote! {
            #[test]
            fn php() {
                laravel_testing::run_case(module_path!(), None, |app| Box::pin(super::#name(app)));
            }
        }
    });
    let rust = (only != "php").then(|| quote! {
        #[test]
        fn rust() {
            laravel_testing::run_case(module_path!(), Some(crate::application), |app| Box::pin(super::#name(app)));
        }
    });
    quote! {#f mod #name {#php #rust}}.into()
}
