//! Faded pairs and an image's `clips`, on a list written here over the fonts and the colour story of Caster's committed `roads` and a picture of its `cast`.

use std::path::PathBuf;

use forme::list::{self, Blobs};
use forme::{read_blobs, write};
use hayro_syntax::Pdf;
use hayro_syntax::object::{Array, Dict, Name, Object, Stream};
use serde_json::{Value, json};

fn lists() -> PathBuf {
    let caster = std::env::var_os("CASTER").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../caster"));
    caster.join("fixtures/lists")
}

fn committed(name: &str) -> Value {
    serde_json::from_str(&std::fs::read_to_string(lists().join(name)).unwrap()).unwrap()
}

/// One page: a tagged run; a pair at a half holding a tagged run, a rectangle, a clipped picture and a pair of its own; a pair with a CMYK run; a link.
fn faded() -> Value {
    let mut v = committed("roads.json");
    let run = v["pages"][0]["items"].as_array().unwrap().iter().find(|i| i["kind"] == "text").unwrap().clone();
    // Not black, which this list's `blackText: "100k"` turns to K.
    let mut run = run;
    run["fill"]["rgb"] = json!([0.2, 0, 0]);
    let cast = committed("cast.json");
    let (key, image) = cast["resources"]["images"].as_object().unwrap().iter().next().unwrap();
    v["resources"]["images"] = json!({ key.as_str(): image });
    let mut items = vec![];
    let mut elements = vec![json!({ "type": "Document", "path": "Document", "children": [] })];
    let mut tagged = |items: &mut Vec<Value>, kind: &str, content: Value| {
        let n = elements.len();
        items.push(json!({ "kind": "tag", "start": { "element": n } }));
        items.push(content);
        items.push(json!({ "kind": "tag", "end": true }));
        let mut element = json!({ "type": kind, "path": format!("Document/{kind}[{n}]"), "children": [{ "page": 0, "item": items.len() - 3 }] });
        if kind == "Figure" {
            element["alt"] = json!("A block of colour");
        }
        elements.push(element);
        elements[0]["children"].as_array_mut().unwrap().push(json!(n));
    };
    let fade = |opacity: f64| json!({ "kind": "fade", "start": { "opacity": opacity, "path": "div[0]" } });
    let end = json!({ "kind": "fade", "end": true });
    tagged(&mut items, "P", run.clone());
    items.push(fade(0.5));
    tagged(&mut items, "P", run.clone());
    items.push(json!({ "kind": "tag", "start": { "artifact": { "type": "Layout" } } }));
    items.push(json!({ "kind": "shape", "owner": "Document", "rect": [10, 10, 50, 50], "fill": { "rgb": [0, 0, 1] } }));
    items.push(json!({ "kind": "tag", "end": true }));
    tagged(&mut items, "Figure", json!({ "kind": "image", "owner": "Document", "source": key.parse::<u32>().unwrap(), "transform": [100, 0, 0, 50, 20, 100], "interpolate": true,
        "clips": [{ "path": [{ "op": "m", "to": [20, 100] }, { "op": "l", "to": [120, 100] }, { "op": "l", "to": [120, 120] }, { "op": "h" }], "rule": "nonzero" }] }));
    items.push(fade(0.25));
    tagged(&mut items, "P", run.clone());
    items.push(end.clone());
    items.push(end.clone());
    items.push(fade(0.0));
    let mut inked = run.clone();
    inked["fill"]["ink"] = json!({ "cmyk": [0, 1, 1, 0] });
    tagged(&mut items, "P", inked);
    items.push(end.clone());
    tagged(&mut items, "Link", run);
    let link = items.len() - 1;
    items.insert(link, json!({ "kind": "link", "element": 6, "order": 0, "rects": [[10, 10, 60, 30]], "target": { "href": "https://example.test/", "kind": "external", "uri": "https://example.test/" }, "contents": "A road" }));
    elements[6]["children"].as_array_mut().unwrap().push(json!({ "link": 0 }));
    v["pages"] = json!([{ "size": v["pages"][0]["size"], "boxes": v["pages"][0]["boxes"], "items": items }]);
    v["structure"] = json!({ "elements": elements });
    v["outline"] = json!([]);
    v["pageLabels"] = json!([]);
    v["info"]["pageCount"] = json!(1);
    v
}

fn blobs_of(v: &Value) -> Blobs {
    read_blobs(&list::parse(&v.to_string()).unwrap(), &lists().join("blobs")).unwrap()
}

fn written(v: &Value, blobs: &Blobs) -> Pdf {
    Pdf::new(write(&list::parse(&v.to_string()).unwrap(), blobs).unwrap().bytes).unwrap()
}

fn tree(pdf: &Pdf) -> Dict<'_> {
    pdf.xref().get::<Dict>(pdf.xref().root_id()).unwrap().get::<Dict>(b"StructTreeRoot").unwrap()
}

/// The ParentTree: each key with its entry.
fn parents<'a>(pdf: &'a Pdf) -> Vec<(i32, Object<'a>)> {
    let nums = tree(pdf).get::<Dict>(b"ParentTree").unwrap().get::<Array>(b"Nums").unwrap();
    let mut it = nums.iter::<Object>();
    std::iter::from_fn(|| match (it.next()?, it.next()?) {
        (Object::Number(key), value) => Some((key.as_f64() as i32, value)),
        _ => panic!("a key is a number"),
    }).collect()
}

/// Which entries of a ParentTree array are null.
fn nulls(entry: &Object) -> Vec<bool> {
    let Object::Array(array) = entry else { panic!("an array") };
    array.iter::<Object>().map(|o| matches!(o, Object::Null(_))).collect()
}

fn text(stream: &Stream) -> String {
    String::from_utf8(stream.decoded().unwrap().to_vec()).unwrap()
}

fn form<'a>(resources: &Dict<'a>, name: &str) -> Stream<'a> {
    resources.get::<Dict>(b"XObject").unwrap().get::<Stream>(name.as_bytes()).unwrap_or_else(|| panic!("no XObject {name}"))
}

#[test]
fn a_picture_is_cut_by_its_clips_before_its_own_clip() {
    let mut v = faded();
    let items = v["pages"][0]["items"].as_array_mut().unwrap();
    let image = items.iter_mut().find(|i| i["kind"] == "image").unwrap();
    image["clip"] = json!([{ "op": "m", "to": [1, 2] }, { "op": "l", "to": [3, 4] }, { "op": "h" }]);
    items.retain(|i| i["kind"] != "fade");
    for element in v["structure"]["elements"].as_array_mut().unwrap() {
        for child in element["children"].as_array_mut().unwrap() {
            if let Some(item) = child.get("item").and_then(Value::as_u64) {
                // The pairs taken out moved the items after them.
                let before = faded()["pages"][0]["items"].as_array().unwrap()[..item as usize].iter().filter(|i| i["kind"] == "fade").count();
                child["item"] = json!(item - before as u64);
            }
        }
    }
    let pdf = written(&v, &blobs_of(&v));
    let content = String::from_utf8(pdf.pages()[0].page_stream().unwrap().to_vec()).unwrap();
    assert!(content.contains("q\n20 100 m\n120 100 l\n120 120 l\nh\nW\nn\n1 2 m\n3 4 l\nh\nW\nn\n100 0 0 50 20 100 cm\n"), "{content}");
}
