use crate::media::pdf_password::*;
use std::sync::Arc;

#[test]
fn a_value_that_is_only_a_delimiter_ends_the_read() {
    for value in ["[>]", "[)]", "[(a) >]", "[[)]]"] {
        let dict = format!("<< /Filter /Standard /V 1 /R 2 /O {value} /U (x) >>");
        let file = with_encrypt(&dict);
        assert!(
            within_ten_seconds(move || Security::read(&file).is_none()),
            "{value}"
        );
    }
    // The file prompts of PDFATTACH and PDFIMPORT read every file so.
    let path = "pdf-password-stray-delimiter.pdf";
    let file = with_encrypt("<< /Filter /Standard /O [>] >>");
    crate::scene::model::pdf_raster::register_source(path, Arc::new(file));
    assert_eq!(within_ten_seconds(move || gate(path, true)), Gate::Open);
    assert_eq!(within_ten_seconds(move || reopened_notice(path)), None);
}

/// `f`'s result, run on its own thread, so that a read that never ends
/// fails the test instead of stopping the run.
fn within_ten_seconds<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || tx.send(f()));
    rx.recv_timeout(std::time::Duration::from_secs(10))
        .expect("the read did not end")
}

/// A file whose trailer holds the encryption dictionary `dict`.
fn with_encrypt(dict: &str) -> Vec<u8> {
    format!("%PDF-1.4\ntrailer\n<< /Encrypt {dict} >>\n%%EOF\n").into_bytes()
}
