#![no_main]
libfuzzer_sys::fuzz_target!(|bytes: &[u8]| bitmotor_fuzz::text_markup(bytes));
