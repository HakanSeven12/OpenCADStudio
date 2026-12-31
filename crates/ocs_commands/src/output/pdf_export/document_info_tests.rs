use super::{embedded_font_name, set_document_info};
use crate::io::pdf_compact::pdf_date;

#[test]
fn a_plot_says_what_it_is() {
    let bytes = super::render_pdf_bytes(&[], None).unwrap();
    assert!(bytes.starts_with(b"%PDF-1.7"), "transparency and layers need 1.5");
    let doc = lopdf::Document::load_mem(&bytes).unwrap();
    let id = doc.trailer.get(b"Info").unwrap().as_reference().unwrap();
    let info = doc.get_dictionary(id).unwrap();
    assert!(info.get(b"GTS_PDFXVersion").is_err(), "a plot is not PDF/X");
    for key in [&b"Creator"[..], b"Producer"] {
        assert_eq!(info.get(key).unwrap().as_str().unwrap(), b"Open CAD Studio");
    }
}

#[test]
fn an_embedded_font_keeps_its_name() {
    let Some((data, index)) = ["DejaVu Sans", "Liberation Sans", "Arial"]
        .iter()
        .find_map(|family| {
            crate::scene::text::sysfont::with_face_data(family, |data, index| {
                (data.to_vec(), index)
            })
        })
    else {
        eprintln!("no TrueType system font: skipped");
        return;
    };
    let whole = embedded_font_name(&data, index, None).unwrap();
    assert!(["DejaVuSans", "LiberationSans", "ArialMT"].contains(&whole.as_str()), "{whole}");
    let subset = embedded_font_name(&data, index, Some(&[0, 5])).unwrap();
    let (tag, name) = subset.split_once('+').unwrap();
    assert_eq!(name, whole);
    assert!(tag.len() == 6 && tag.bytes().all(|b| b.is_ascii_uppercase()), "{tag}");
    assert_ne!(subset, embedded_font_name(&data, index, Some(&[0, 6])).unwrap());
}

fn at(secs: u64) -> std::time::SystemTime {
    std::time::UNIX_EPOCH + std::time::Duration::from_secs(secs)
}

#[test]
fn pdf_date_is_utc_calendar_time() {
    assert_eq!(pdf_date(at(1_796_300_000)), "D:20261203121320Z");
    assert_eq!(pdf_date(at(951_782_400)), "D:20000229000000Z");
    assert_eq!(pdf_date(std::time::UNIX_EPOCH), "D:19700101000000Z");
}

#[test]
fn info_gets_title_and_dates() {
    let mut doc = lopdf::Document::with_version("1.7");
    set_document_info(&mut doc, Some("OS 12 - Drzwi wejściowe"), at(1_796_300_000));
    let id = doc.trailer.get(b"Info").unwrap().as_reference().unwrap();
    let info = doc.get_dictionary(id).unwrap();
    let title = info.get(b"Title").unwrap().as_str().unwrap();
    assert_eq!(&title[..2], &[0xFE, 0xFF]);
    let units: Vec<u16> = title[2..]
        .chunks(2)
        .map(|pair| u16::from_be_bytes([pair[0], pair[1]]))
        .collect();
    assert_eq!(String::from_utf16(&units).unwrap(), "OS 12 - Drzwi wejściowe");
    assert_eq!(
        info.get(b"CreationDate").unwrap().as_str().unwrap(),
        b"D:20261203121320Z"
    );
    // Without a title the existing one stays; only the dates are written.
    set_document_info(&mut doc, None, at(1_796_300_000));
    assert!(doc.get_dictionary(id).unwrap().get(b"Title").is_ok());
}
