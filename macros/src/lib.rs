use proc_macro::TokenStream;
use quote::quote;
use syn::{ItemFn, LitStr, parse_macro_input};

/// Generate a Laravel integration test or an isolated Unit test with an injected session.
#[proc_macro_attribute]
pub fn laravel_test(attr: TokenStream, item: TokenStream) -> TokenStream {
    let mut f = parse_macro_input!(item as ItemFn);
    let mut unit = false;
    let mut only = String::new();
    let parser = syn::meta::parser(|m| {
        if m.path.is_ident("unit") {
            if unit {
                return Err(m.error("duplicate unit option"));
            }
            unit = true;
            return Ok(());
        }
        if !m.path.is_ident("only") {
            return Err(m.error("expected unit or only"));
        }
        only = m.value()?.parse::<LitStr>()?.value();
        if !matches!(only.as_str(), "php" | "rust" | "case") {
            return Err(m.error("expected php, rust or case"));
        }
        Ok(())
    });
    parse_macro_input!(attr with parser);
    let name = f.sig.ident.clone();
    if unit {
        if !only.is_empty() || f.sig.asyncness.is_none() || f.sig.inputs.len() != 1 {
            return syn::Error::new_spanned(&f.sig, "use #[laravel_test(unit)] on an async function taking one unit::TestApp without only")
                .to_compile_error().into();
        }
        let mut body = f.clone();
        let attributes = std::mem::take(&mut body.attrs);
        return quote! {
            #(#attributes)*
            #[test]
            fn #name() -> ::laravel_testing::unit::Result<()> {
                #body
                ::laravel_testing::unit::run(#name)
            }
        }
        .into();
    }
    // The tests are the functions made below: `#[ignore]` does nothing on this one.
    let ignored: Vec<_> = f
        .attrs
        .extract_if(.., |attribute| attribute.path().is_ident("ignore"))
        .collect();
    let php = (only != "rust").then(|| {
        let run = if only == "case" {
            quote!(laravel_testing::run_served(module_path!(), |app| Box::pin(super::#name(app))))
        } else {
            quote!(laravel_testing::run_case(module_path!(), None, |app| Box::pin(super::#name(app))))
        };
        quote! {
            #[test]
            #(#ignored)*
            fn php() {
                #run;
            }
        }
    });
    let rust = matches!(only.as_str(), "" | "rust").then(|| quote! {
        #[test]
        #(#ignored)*
        fn rust() {
            laravel_testing::run_case(module_path!(), Some(crate::application), |app| Box::pin(super::#name(app)));
        }
    });
    quote! {#f mod #name {#php #rust}}.into()
}
