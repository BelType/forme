//! An appended document (*an appended document is grafted by the writer from the list*, `codeberg.org/BelType/decisions`, 2026-12-16): the list's two members read, and refused in `validateList`'s sentences. Each list is Caster's committed `paper` with sources added by hand, as Caster's `test/appended.test.ts` makes them; the graft is written from `paper` with Caster's `fixtures/appended/form.pdf` appended.

use std::path::PathBuf;

use forme::list::{self, Blobs};
use forme::{Refusal, read_blobs, validate::validate};
use serde_json::{Value, json};

fn lists() -> PathBuf {
    let caster = std::env::var_os("CASTER").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../caster"));
    caster.join("fixtures/lists")
}

/// The `paper` list as JSON with `count` one-page sources appended, and its blobs with theirs.
fn appended(count: usize) -> (Value, Blobs) {
    let mut v: Value = serde_json::from_str(&std::fs::read_to_string(lists().join("paper.json")).unwrap()).unwrap();
    let mut blobs = read_blobs(&list::parse(&v.to_string()).unwrap(), &lists().join("blobs")).unwrap();
    let mut sources = vec![];
    for n in 0..count {
        let blob = n.to_string().repeat(64);
        blobs.insert(blob.clone(), b"%".to_vec());
        sources.push(json!({ "blob": blob, "url": format!("https://example.test/form-{n}.pdf"), "pages": 1 }));
        let elements = v["structure"]["elements"].as_array_mut().unwrap();
        elements.push(json!({ "type": "DocumentFragment", "path": format!("Document/DocumentFragment[{n}]"), "children": [], "appended": n }));
        let index = elements.len() - 1;
        elements[0]["children"].as_array_mut().unwrap().push(json!(index));
    }
    v["resources"]["appended"] = json!(sources);
    v["info"]["pageCount"] = json!(v["pages"].as_array().unwrap().len() + count);
    (v, blobs)
}

fn checked(v: &Value, blobs: &Blobs) -> Result<(), Refusal> {
    validate(&list::parse(&v.to_string()).unwrap(), blobs)
}

#[test]
fn a_list_that_appends_documents_reads_and_passes() {
    let (v, blobs) = appended(2);
    let read = list::parse(&v.to_string()).unwrap();
    assert_eq!(read.resources.appended.as_ref().map(Vec::len), Some(2));
    assert_eq!(read.structure.elements.last().unwrap().appended, Some(list::Num(1.0)));
    checked(&v, &blobs).unwrap();
}

#[test]
fn the_validator_refuses_a_list_whose_appended_documents_it_could_not_graft_in_the_oracles_sentences() {
    let fragment = |v: &mut Value, n: u64| -> usize { v["structure"]["elements"].as_array().unwrap().iter().position(|e| e["appended"] == json!(n)).unwrap() };
    let refused = |count: usize, change: &dyn Fn(&mut Value), message: &str| {
        let (mut v, blobs) = appended(count);
        change(&mut v);
        assert_eq!(checked(&v, &blobs), Err(Refusal { message: message.to_string(), list_item: None }));
    };
    refused(1, &|v| v["resources"]["appended"][0]["blob"] = json!("f".repeat(64)), "caster: appended document 0 (https://example.test/form-0.pdf) names the blob ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff, and the display list holds no bytes under that key");
    refused(1, &|v| { let i = fragment(v, 0); v["structure"]["elements"][i]["appended"] = json!(1); }, "caster: structure element 101 (Document/DocumentFragment[0]) stands for appended document 1, and the display list appends 1");
    refused(1, &|v| {
        let elements = v["structure"]["elements"].as_array_mut().unwrap();
        elements.push(json!({ "type": "DocumentFragment", "path": "Document/DocumentFragment[1]", "children": [], "appended": 0 }));
        let index = elements.len() - 1;
        elements[0]["children"].as_array_mut().unwrap().push(json!(index));
    }, "caster: structure element 102 (Document/DocumentFragment[1]) stands for appended document 0, which structure element 101 stands for too; one element stands for each");
    refused(1, &|v| { let i = fragment(v, 0); v["structure"]["elements"][i]["type"] = json!("Part"); }, "caster: structure element 101 (Document/DocumentFragment[0]) stands for an appended document and is a Part; in a PDF 2.0 file it is a DocumentFragment");
    refused(1, &|v| {
        let kid = v["structure"]["elements"][0]["children"].as_array_mut().unwrap().remove(0);
        let i = fragment(v, 0);
        v["structure"]["elements"][i]["children"].as_array_mut().unwrap().push(kid);
    }, "caster: structure element 101 (Document/DocumentFragment[0]) stands for an appended document and has children of its own; its kids are the source's, which the writer grafts");
    refused(2, &|v| { let i = fragment(v, 1); let e = v["structure"]["elements"][i].as_object_mut().unwrap(); e.remove("appended"); e.insert("type".into(), json!("Div")); }, "caster: appended document 1 (https://example.test/form-1.pdf) is no structure element's; a grafted tree hangs from the element that stands for it");
    refused(1, &|v| { v["resources"]["appended"][0]["pages"] = json!(0); v["info"]["pageCount"] = json!(v["info"]["pageCount"].as_u64().unwrap() - 1); }, "caster: appended document 0 (https://example.test/form-0.pdf) has 0 pages; a PDF has one or more");
    refused(2, &|v| { let kids = v["structure"]["elements"][0]["children"].as_array_mut().unwrap(); let n = kids.len(); kids.swap(n - 1, n - 2); }, "caster: the root's last 2 children are not the elements of the appended documents in their order (101, 102); the grafted documents follow the body, in the order they are appended");
    refused(1, &|v| v["info"]["pageCount"] = json!(5), "caster: info.pageCount is 5, and the display list has 3 pages of its own and appends 1");
    refused(1, &|v| v["outline"].as_array_mut().unwrap().push(json!({ "element": 0, "title": "Beyond", "level": 1, "page": 4, "topPt": 0 })), "caster: the bookmark \"Beyond\" is on page 4, and the file has 4 pages, counted from 0");
    refused(1, &|v| v["pageLabels"].as_array_mut().unwrap().push(json!({ "page": 4, "label": { "style": "D", "prefix": "", "start": 1 } })), "caster: a page-label run opens on page 4, and the file has 4 pages, counted from 0");
    refused(1, &|v| v["info"]["archival"] = json!("pdfa4"), "caster: the display list appends https://example.test/form-0.pdf, another PDF, which Caster copies as it is and does not read, so it cannot stand behind it under PDF/A-4; print without `a-4` in `standard`");
}

/// The files of `sources` appended to `paper`, in their order.
fn with_sources(sources: &[Vec<u8>]) -> (Value, Blobs) {
    use sha2::{Digest, Sha256};
    let (mut v, mut blobs) = appended(sources.len());
    for (n, source) in sources.iter().enumerate() {
        let hash: String = Sha256::digest(source).iter().map(|b| format!("{b:02x}")).collect();
        blobs.remove(&n.to_string().repeat(64));
        blobs.insert(hash.clone(), source.clone());
        v["resources"]["appended"][n]["blob"] = json!(hash);
    }
    (v, blobs)
}

/// A file of Caster's `fixtures/appended`.
fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(lists().join("../appended").join(name)).unwrap()
}

/// `paper` with a form of Caster's appended, its fragment's bookmark after the headings, as Caster's builder makes them.
fn with_form(name: &str) -> (list::DisplayList, Blobs) {
    let (mut v, blobs) = with_sources(&[fixture(name)]);
    let element = v["structure"]["elements"].as_array().unwrap().len() - 1;
    let page = v["pages"].as_array().unwrap().len();
    v["outline"].as_array_mut().unwrap().push(json!({ "element": element, "title": "Modulo di prova", "level": 1, "page": page, "topPt": 595 }));
    (list::parse(&v.to_string()).unwrap(), blobs)
}

#[test]
fn the_form_is_grafted_after_the_body_with_its_pages_tree_and_live_fields() {
    use hayro_syntax::object::{Array, Dict, Name, Object, String as PdfString};
    let (list, blobs) = with_form("form.pdf");
    let written = forme::write(&list, &blobs).unwrap();
    assert_eq!(forme::write(&list, &blobs).unwrap().bytes, written.bytes, "the same list, the same bytes");
    let pdf = hayro_syntax::Pdf::new(written.bytes.clone()).unwrap();
    let body = list.pages.len();
    assert_eq!(pdf.pages().len(), body + 1);
    let catalog: Dict = pdf.xref().get(pdf.xref().root_id()).unwrap();
    let name = |d: &Dict, k: &[u8]| d.get::<Name>(k).map(|n| n.to_vec());
    // A text string, PDFDocEncoding's ASCII or UTF-16BE behind its mark, as pdf-lib writes either.
    let text = |d: &Dict, k: &[u8]| d.get::<PdfString>(k).map(|s| match s.as_bytes() {
        [0xFE, 0xFF, rest @ ..] => String::from_utf16(&rest.chunks(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect::<Vec<_>>()).unwrap(),
        ascii => String::from_utf8(ascii.to_vec()).unwrap(),
    });

    // The fragment, last under Document, holds the form's tree.
    let root = catalog.get::<Dict>(b"StructTreeRoot").unwrap();
    let document = root.get::<Array>(b"K").unwrap().iter::<Dict>().next().unwrap();
    let fragment = document.get::<Array>(b"K").unwrap().iter::<Dict>().last().unwrap();
    assert_eq!(name(&fragment, b"S").as_deref(), Some(&b"DocumentFragment"[..]));
    assert_eq!(text(&fragment, b"Lang").as_deref(), Some("it"));
    let kids: Vec<Dict> = fragment.get::<Array>(b"K").unwrap().iter::<Dict>().collect();
    let types: Vec<Vec<u8>> = kids.iter().map(|k| name(k, b"S").unwrap()).collect();
    assert_eq!(types, [&b"H1"[..], b"P", b"Form", b"Form", b"Form", b"Form"].map(<[u8]>::to_vec));
    for kid in &kids {
        assert_eq!(kid.get_ref(b"P").map(|r| r.obj_number), fragment.obj_id().map(|o| o.obj_number), "a kid's /P is the fragment");
    }

    // Every key resolves through the flat ParentTree: the page's to its marked content, each widget's to the Form element that holds its OBJR.
    let nums: Vec<Object> = root.get::<Dict>(b"ParentTree").unwrap().get::<Array>(b"Nums").unwrap().iter::<Object>().collect();
    let entry = |key: i32| nums.chunks(2).find(|p| matches!(&p[0], Object::Number(n) if n.as_f64() as i32 == key)).map(|p| p[1].clone());
    let page = pdf.pages().get(body).unwrap().raw().clone();
    let key = page.get::<i32>(b"StructParents").unwrap();
    let marked = entry(key).and_then(Object::into_array).unwrap();
    assert_eq!(marked.iter::<Dict>().map(|d| name(&d, b"S").unwrap()).collect::<Vec<_>>(), [b"H1".to_vec(), b"P".to_vec()]);
    let widgets: Vec<Dict> = page.get::<Array>(b"Annots").unwrap().iter::<Dict>().collect();
    assert_eq!(widgets.len(), 4);
    for widget in &widgets {
        let owner = entry(widget.get::<i32>(b"StructParent").unwrap()).and_then(Object::into_dict).unwrap();
        assert_eq!(name(&owner, b"S").as_deref(), Some(&b"Form"[..]));
        let objr = owner.get::<Dict>(b"K").unwrap();
        assert_eq!(objr.get_ref(b"Obj").map(|r| r.obj_number), widget.obj_id().map(|o| o.obj_number));
        assert_eq!(widget.get_ref(b"P").map(|r| r.obj_number), page.obj_id().map(|o| o.obj_number), "a widget's /P is the grafted page");
    }
    assert_eq!(root.get::<i32>(b"ParentTreeNextKey"), Some(key + 5));

    // The fields, with their values; /TU copied into the widget's /Contents.
    let acro = catalog.get::<Dict>(b"AcroForm").unwrap();
    let fields: Vec<Dict> = acro.get::<Array>(b"Fields").unwrap().iter::<Dict>().collect();
    let named = |t: &str| fields.iter().find(|f| text(f, b"T").as_deref() == Some(t)).cloned();
    let contribuente = named("contribuente").unwrap();
    let nome = contribuente.get::<Array>(b"Kids").unwrap().iter::<Dict>().find(|f| text(f, b"T").as_deref() == Some("nome")).unwrap();
    assert_eq!(text(&nome, b"V").as_deref(), Some("Mario Rossi"));
    let widget = nome.get::<Array>(b"Kids").unwrap().iter::<Dict>().next().unwrap();
    assert_eq!(text(&widget, b"Contents").as_deref(), Some("Nome e cognome"));
    assert_eq!(name(&named("consenso").unwrap(), b"V").as_deref(), Some(&b"Yes"[..]));
    assert!(named("firma").is_some());
    assert!(acro.get::<Dict>(b"DR").and_then(|d| d.get::<Dict>(b"Font")).is_some_and(|f| f.contains_key(b"LiberationSans")));

    // The bookmark, after the headings, opens the form at its top.
    let last = catalog.get::<Dict>(b"Outlines").unwrap().get::<Dict>(b"Last").unwrap();
    assert_eq!(text(&last, b"Title").as_deref(), Some("Modulo di prova"));
}

/// The grafted form, and the one with a `/Ref` and an `/AF`, held to qpdf and to veraPDF's PDF/UA-2. A release runs it (`cargo test -- --include-ignored`); where a tool is not on the path it fails and names it.
#[test]
#[ignore = "needs qpdf and verapdf"]
fn the_grafted_file_passes_qpdf_and_verapdf() {
    for name in ["form.pdf", "refs.pdf"] {
        let (list, blobs) = with_form(name);
        let out = std::env::temp_dir().join(format!("forme-appended-{name}"));
        std::fs::write(&out, forme::write(&list, &blobs).unwrap().bytes).unwrap();
        let o = std::process::Command::new("qpdf").arg("--check").arg(&out).output().expect("qpdf could not be run; it must be on the path");
        assert!(o.status.success(), "qpdf, {name}: {}", String::from_utf8_lossy(&o.stdout));
        let o = std::process::Command::new("verapdf").args(["--flavour", "ua2", "--format", "text"]).arg(&out).output().expect("verapdf could not be run; it must be on the path");
        let report = String::from_utf8_lossy(&o.stdout);
        assert!(report.starts_with("PASS"), "veraPDF ua2, {name}: {report}");
    }
}

#[test]
fn a_graft_keeps_an_elements_ref_and_its_associated_file() {
    use hayro_syntax::object::{Array, Dict, Name, String as PdfString};
    let (list, blobs) = with_form("refs.pdf");
    let pdf = hayro_syntax::Pdf::new(forme::write(&list, &blobs).unwrap().bytes).unwrap();
    let catalog: Dict = pdf.xref().get(pdf.xref().root_id()).unwrap();
    let document = catalog.get::<Dict>(b"StructTreeRoot").unwrap().get::<Array>(b"K").unwrap().iter::<Dict>().next().unwrap();
    let fragment = document.get::<Array>(b"K").unwrap().iter::<Dict>().last().unwrap();
    let kids: Vec<Dict> = fragment.get::<Array>(b"K").unwrap().iter::<Dict>().collect();
    let (heading, paragraph) = (&kids[0], &kids[1]);
    assert_eq!(heading.get::<Name>(b"S").as_deref().map(|s| &s[..]), Some(&b"H1"[..]));
    let referred = paragraph.get::<Array>(b"Ref").expect("the P's /Ref").iter::<Dict>().next().unwrap();
    assert_eq!(referred.obj_id(), heading.obj_id(), "the /Ref is the heading");
    let file = heading.get::<Array>(b"AF").expect("the H1's /AF").iter::<Dict>().next().unwrap();
    assert_eq!(file.get::<PdfString>(b"Desc").unwrap().as_bytes(), b"The heading as MathML");
}

/// A one-page PDF whose form's `/DR /Encoding` holds `names`.
fn with_encodings(names: &[&str]) -> Vec<u8> {
    let dr: String = names.iter().map(|n| format!("/{n} << /Type /Encoding >> ")).collect();
    let objects = [format!("<< /Type /Catalog /Pages 2 0 R /AcroForm << /Fields [] /DR << /Encoding << {dr}>> >> >> >>"), "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".into(), "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 100 100] >>".into()];
    let mut pdf = "%PDF-1.7\n".to_string();
    let mut xref = "xref\n0 4\n0000000000 65535 f \n".to_string();
    for (n, object) in objects.iter().enumerate() {
        xref += &format!("{:010} 00000 n \n", pdf.len());
        pdf += &format!("{} 0 obj\n{object}\nendobj\n", n + 1);
    }
    let at = pdf.len();
    (pdf + &xref + &format!("trailer\n<< /Size 4 /Root 1 0 R >>\nstartxref\n{at}\n%%EOF\n")).into_bytes()
}

#[test]
fn two_sources_that_use_one_name_in_dr_each_keep_their_own() {
    let (v, blobs) = with_sources(&[with_encodings(&["PDFDocEncoding", "PDFDocEncoding_1"]), with_encodings(&["PDFDocEncoding"])]);
    let written = forme::write(&list::parse(&v.to_string()).unwrap(), &blobs).unwrap().bytes;
    let text = String::from_utf8_lossy(&written);
    for key in ["/PDFDocEncoding ", "/PDFDocEncoding_1 ", "/PDFDocEncoding_1_1 "] {
        assert_eq!(text.matches(key).count(), 1, "{key}once");
    }
}
