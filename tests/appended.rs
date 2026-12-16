//! An appended document (*an appended document is grafted by the writer from the list*, `codeberg.org/BelType/decisions`, 2026-12-16): the list's two members read, and refused in `validateList`'s sentences. Each list is Caster's committed `paper` with sources added by hand, as Caster's `test/appended.test.ts` makes them; the graft itself is a later step.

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
