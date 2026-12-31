    mod sleep {
        /// There is none: nobody can fake the sleeps of a laravel-rust before 0.7.
        pub enum SleepFake {}

        impl SleepFake {
            pub fn slept(&self) -> Vec<std::time::Duration> {
                match *self {}
            }
        }

        pub fn fake(_travels: bool) -> super::Result<SleepFake> {
            Err("needs PHP (Sleep::fake(): laravel-rust fakes it since 0.7)".into())
        }
    }
