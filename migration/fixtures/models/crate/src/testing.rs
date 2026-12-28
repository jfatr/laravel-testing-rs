use laravel::Application;

pub fn create() -> Application {
    crate::configure().for_testing(env!("CARGO_MANIFEST_DIR")).create()
}
