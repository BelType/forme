//! The committed corpus, read from a Caster checkout (`CASTER`, the sibling `../caster` by default): every list Caster's fixtures hold, its blobs beside it, held to the schema, the validator and the writer.

use std::path::PathBuf;

use forme::list::{self, Conformance, DisplayList, Item, StructChild, TagEndItem, TagStart};
use forme::{Refusal, read_blobs, validate::validate, write, write_trusting};
use serde_json::Value;

fn lists() -> PathBuf {
    let caster = std::env::var_os("CASTER").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../caster"));
    caster.join("fixtures/lists")
}

/// Every committed list by name, as `corpus.json` names them, with whether the oracle refused it.
fn corpus() -> Vec<(String, bool)> {
    let corpus: Value = serde_json::from_str(&std::fs::read_to_string(lists().join("corpus.json")).expect("corpus.json")).unwrap();
    corpus["documents"].as_array().unwrap().iter().map(|d| (d["name"].as_str().unwrap().to_string(), d.get("refused").is_some())).collect()
}

fn text_of(name: &str) -> String {
    std::fs::read_to_string(lists().join(format!("{name}.json"))).unwrap()
}

fn list_of(name: &str) -> (DisplayList, list::Blobs) {
    let list = list::parse(&text_of(name)).unwrap_or_else(|r| panic!("{name}: {r}"));
    let blobs = read_blobs(&list, &lists().join("blobs")).unwrap();
    (list, blobs)
}

/// A JSON value written again with every object's keys in ascending or descending order.
fn reordered(value: &Value, descending: bool) -> String {
    match value {
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            if descending {
                keys.reverse();
            }
            let entries: Vec<String> = keys.iter().map(|k| format!("{}:{}", serde_json::to_string(k).unwrap(), reordered(&map[*k], descending))).collect();
            format!("{{{}}}", entries.join(","))
        }
        Value::Array(items) => format!("[{}]", items.iter().map(|v| reordered(v, descending)).collect::<Vec<_>>().join(",")),
        other => serde_json::to_string(other).unwrap(),
    }
}

#[test]
fn every_committed_list_reads_and_writes_back_to_the_same_json_value() {
    let corpus = corpus();
    assert_eq!(corpus.len(), 21, "the twenty-one lists");
    for (name, _) in &corpus {
        let text = text_of(name);
        let original: Value = serde_json::from_str(&text).unwrap();
        let back = serde_json::to_value(list::parse(&text).unwrap_or_else(|r| panic!("{name}: {r}"))).unwrap();
        assert!(back == original, "{name}: the list written back is another JSON value");
    }
}

#[test]
fn the_validator_passes_every_committed_list_the_cff2_list_among_them() {
    for (name, refused) in corpus() {
        let (list, blobs) = list_of(&name);
        assert_eq!(validate(&list, &blobs), Ok(()), "{name} (refused by the oracle's writer: {refused})");
    }
}

/// The twenty-one broken lists of Caster's `test/displayList.test.ts`, each changed as that test changes it, and each refused with the sentence and the item `validateList` gives, as Caster's validator printed them on 2026-11-02 (the last two on 2026-11-03, version 6).
#[test]
fn the_validator_refuses_the_twenty_one_broken_lists_with_the_oracles_sentences() {
    let refused = |name: &str, change: &dyn Fn(&mut DisplayList), message: &str, item: Option<[f64; 2]>| {
        let (mut list, blobs) = list_of(name);
        change(&mut list);
        assert_eq!(validate(&list, &blobs), Err(Refusal { message: message.to_string(), list_item: item }));
    };
    let first_text = |list: &mut DisplayList| -> usize { list.pages[0].items.iter().position(|i| matches!(i, Item::Text(_))).unwrap() };
    let tags = |list: &DisplayList| -> Vec<usize> { list.pages[0].items.iter().enumerate().filter(|(_, i)| i.kind() == "tag").map(|(at, _)| at).collect() };
    let ends = |list: &DisplayList| -> Vec<usize> { tags(list).into_iter().filter(|&at| matches!(list.pages[0].items[at], Item::TagEnd(_))).collect() };
    let links = |list: &mut DisplayList| -> Vec<(usize, usize)> {
        list.pages.iter().enumerate().flat_map(|(p, page)| page.items.iter().enumerate().filter(|(_, i)| matches!(i, Item::Link(_))).map(move |(at, _)| (p, at))).collect()
    };
    macro_rules! text_at {
        ($list:expr) => {{
            let at = first_text($list);
            match &mut $list.pages[0].items[at] {
                Item::Text(text) => text,
                _ => unreachable!(),
            }
        }};
    }
    macro_rules! link_at {
        ($list:expr, $place:expr) => {{
            let (p, at) = $place;
            match &mut $list.pages[p].items[at] {
                Item::Link(link) => link,
                _ => unreachable!(),
            }
        }};
    }

    refused("cast", &|l| l.version = list::Num(4.0), "caster: the writer reads a display list of version 8, and this one is version 4; a list is written again by print(), never upgraded", None);
    refused("cast", &|l| l.resources.fonts[0].blob = "0".repeat(64), "caster: the font instance Source Sans 3#1|wght=700 names the blob 0000000000000000000000000000000000000000000000000000000000000000, and the display list holds no bytes under that key", None);
    refused("cast", &|l| l.resources.images.values_mut().next().unwrap().jpeg = Some("f".repeat(64)), "caster: image 0's photo JPEG names the blob ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff, and the display list holds no bytes under that key", None);
    refused("cast", &|l| { let copy = l.resources.fonts[0].clone(); l.resources.fonts.push(copy); }, "caster: the display list holds two font instances under the key Source Sans 3#1|wght=700", None);
    refused("cast", &|l| text_at!(l).font = "nowhere".into(), "caster: a text item names the font nowhere, and the display list holds no instance under that key", Some([0.0, 1.0]));
    refused("cast", &|l| text_at!(l).glyphs.ids[0] = list::Num(99999.0), "caster: the display list holds no width for glyph 99999 of Source Sans 3#1|wght=700; the builder writes one for every glyph a text item shows and every space glyph it names", Some([0.0, 1.0]));
    refused("cast", &|l| l.resources.fonts.iter_mut().find(|f| f.widths.gids.len() > 1).unwrap().widths.gids.reverse(), "caster: the widths of Source Sans 3#1|wght=700 are not one unit per glyph id in ascending order (14 ids, 14 units)", None);
    refused("cast", &|l| {
        let image = l.pages.iter_mut().flat_map(|p| p.items.iter_mut()).find_map(|i| match i { Item::Image(image) => Some(image), _ => None }).unwrap();
        image.source = list::Num(77.0);
    }, "caster: the image at item 1 of page 2 names source 77, which resources.images does not hold", Some([1.0, 1.0]));
    refused("cast", &|l| { let first = tags(l)[0]; l.pages[0].items[first] = Item::TagEnd(TagEndItem { kind: list::KindTag, end: true }); }, "caster: the marked content end at item 0 of page 1 closes nothing", Some([0.0, 0.0]));
    refused("cast", &|l| { let first = ends(l)[0]; l.pages[0].items.remove(first); }, "caster: the marked content at item 2 of page 1 opens inside the one opened at item 0, which is not yet closed", Some([0.0, 2.0]));
    refused("cast", &|l| { let last = *ends(l).last().unwrap(); l.pages[0].items.remove(last); }, "caster: the marked content opened at item 30 of page 1 is never closed", Some([0.0, 30.0]));
    refused("cast", &|l| {
        let at = tags(l).into_iter().find(|&at| matches!(&l.pages[0].items[at], Item::TagStart(t) if matches!(t.start, TagStart::Content(_)))).unwrap();
        if let Item::TagStart(tag) = &mut l.pages[0].items[at] && let TagStart::Content(start) = &mut tag.start { start.element = list::Num(999.0); }
    }, "caster: the marked content at item 0 of page 1 names structure element 999, and the list's tree has 32", None);
    refused("paper", &|l| l.outline[0].element = list::Num(-3.0), "caster: the bookmark \"Leaf litter decomposition along an altitudinal gradient\" names structure element -3, and the list's tree has 101", None);
    refused("cast", &|l| { let n = l.structure.elements.len(); l.structure.elements[0].children.push(StructChild::Element(list::Num(n as f64))); }, "caster: structure element 0 (Document) lists child 32, which is not an element below the root", None);
    refused("cast", &|l| {
        let item = first_text(l) as f64;
        let e = l.structure.elements.iter_mut().find(|x| x.children.iter().any(|c| !matches!(c, StructChild::Element(_)))).unwrap();
        let at = e.children.iter().position(|c| !matches!(c, StructChild::Element(_))).unwrap();
        e.children[at] = StructChild::Content(list::ContentChild { page: list::Num(0.0), item: list::Num(item) });
    }, "caster: structure element 1 (Document/H1[0]) lists item 1 of page 0, which is not a content start", Some([0.0, 1.0]));
    refused("cast", &|l| {
        let e = l.structure.elements.iter_mut().find(|x| x.children.iter().any(|c| matches!(c, StructChild::Content(_)))).unwrap();
        e.children.retain(|c| !matches!(c, StructChild::Content(_)));
    }, "caster: the content start at item 0 of page 1 is in no element's children", Some([0.0, 0.0]));
    refused("paper", &|l| {
        let e = l.structure.elements.iter_mut().find(|x| x.attributes.is_some()).unwrap();
        e.attributes.as_mut().unwrap()[0].0.push(("Placement".into(), forme::read::Value::Str("Block".into())));
    }, "caster: structure element 22 (Document/P[4]/Span[4]) carries an attribute object with the key Placement, which the schema does not name", None);
    refused("paper", &|l| { let last = *links(l).last().unwrap(); let link = link_at!(l, last); link.order = list::Num(link.order.0 + 1.0); }, "caster: the link at place 4 among the document's links has order 5; the orders run 0, 1, 2 …, and the /StructParent numbering follows them", None);
    refused("roads", &|l| {
        let place = links(l).into_iter().find(|&(p, at)| matches!(&l.pages[p].items[at], Item::Link(link) if link.target.dest.is_none())).unwrap();
        link_at!(l, place).target.uri = None;
    }, "caster: the link of order 0 has neither a destination in the file nor a URI; the builder resolves one for every link without a destination", None);
    // Version 6's two: a palette's samples at 16 bits, and samples holding twice the bytes their shape says.
    fn indexed(l: &mut DisplayList) -> &mut list::ImageSamples {
        l.resources.images.values_mut().find_map(|i| i.samples.as_mut().filter(|s| s.color_space == "Indexed")).unwrap()
    }
    refused("images", &|l| indexed(l).bits_per_component = list::Num(16.0), "caster: image 4's samples are Indexed at 16 bits with a palette of 6 bytes, a shape the schema does not name", None);
    refused("images", &|l| indexed(l).alpha = false, "caster: image 4's samples hold 3072 bytes, and 48 by 32 Indexed at 8 bits is 1536", None);
}

#[test]
fn the_same_list_writes_the_same_bytes_twice_and_whatever_its_keys_order() {
    for (name, _) in corpus() {
        let (list, blobs) = list_of(&name);
        let once = write(&list, &blobs).unwrap_or_else(|r| panic!("{name}: {r}")).bytes;
        assert_eq!(write(&list, &blobs).unwrap().bytes, once, "{name}: twice");
        assert!(once.ends_with(b"\n%%EOF\n"), "{name}: the file ends on a line feed after the marker, so a signer's appended revision starts on its own line");
        let value: Value = serde_json::from_str(&text_of(&name)).unwrap();
        for descending in [false, true] {
            let other = list::parse(&reordered(&value, descending)).unwrap();
            assert_eq!(write(&other, &blobs).unwrap().bytes, once, "{name}: keys {}", if descending { "descending" } else { "ascending" });
        }
    }
}

#[test]
fn the_writer_refuses_a_blob_that_is_not_its_name_and_a_date_that_is_not_an_instant() {
    let (mut list, mut blobs) = list_of("cast");
    let font = list.resources.fonts[0].blob.clone();
    blobs.get_mut(&font).unwrap()[0] ^= 1;
    assert!(write(&list, &blobs).unwrap_err().message.starts_with(&format!("forme: the blob {font} holds bytes whose SHA-256 is ")));
    blobs.get_mut(&font).unwrap()[0] ^= 1;
    list.info.created = "2026-11-02T10:20:30.456Z".into();
    let text = String::from_utf8_lossy(&write(&list, &blobs).unwrap().bytes).into_owned();
    assert!(text.contains("/CreationDate (D:20261102102030Z)") && text.contains("/ModDate (D:20261102102030Z)"), "both dates, at whole seconds");
    list.info.created = "2026-11-02 10:20".into();
    assert_eq!(write(&list, &blobs).unwrap_err().message, "caster: the display list's info.created is \"2026-11-02 10:20\", which is not an ISO 8601 instant in UTC (YYYY-MM-DDTHH:mm:ssZ)");
}

#[test]
fn a_trusting_write_hashes_only_the_blobs_it_is_not_told_were_hashed_and_writes_the_same_bytes() {
    let (list, mut blobs) = list_of("cast");
    let once = write(&list, &blobs).unwrap().bytes;
    assert_eq!(write_trusting(&list, &blobs, &|_| true).unwrap().bytes, once, "every blob trusted");
    let font = list.resources.fonts[0].blob.clone();
    blobs.get_mut(&font).unwrap()[0] ^= 1;
    let refused = write_trusting(&list, &blobs, &|key| key != font).unwrap_err().message;
    assert!(refused.starts_with(&format!("forme: the blob {font} holds bytes whose SHA-256 is ")), "a blob not trusted is hashed: {refused}");
    assert_eq!(refused, write(&list, &blobs).unwrap_err().message, "with the sentence write refuses it with");
}

#[test]
fn the_wtpdf_declarations_are_written_with_the_pdfua2_claim_and_withdrawn_with_it() {
    let (mut list, blobs) = list_of("cast");
    let declared = |list: &DisplayList| {
        let text = String::from_utf8_lossy(&write(list, &blobs).unwrap().bytes).into_owned();
        ["<pdfuaid:part>2</pdfuaid:part>", "<pdfd:conformsTo>http://pdfa.org/declarations/wtpdf#accessibility1.0</pdfd:conformsTo>", "<pdfd:conformsTo>http://pdfa.org/declarations/wtpdf#reuse1.0</pdfd:conformsTo>", "<pdfd:conformsTo>http://pdfa.org/declarations/wtpdf/#accessibility1.0</pdfd:conformsTo>", "<pdfd:conformsTo>http://pdfa.org/declarations/wtpdf/#reuse1.0</pdfd:conformsTo>", "xmlns:pdfd=\"http://pdfa.org/declarations/\""].map(|s| text.contains(s))
    };
    assert_eq!(list.info.conformance, Conformance::Pdfua2);
    assert_eq!(declared(&list), [true; 6], "claimed: the identification and both declarations, each in veraPDF's spelling and the text's");
    list.info.conformance = Conformance::Tagged;
    assert_eq!(declared(&list), [false; 6], "withdrawn: none of them");
}

#[test]
fn a_list_with_a_lone_surrogate_in_a_run_reads_and_writes() {
    let text = text_of("cast").replacen("\"text\":\"A Note", "\"text\":\"\\ud800 Note", 1);
    assert_ne!(text, text_of("cast"), "the run was found");
    let list = list::parse(&text).unwrap();
    let units = list.pages.iter().flat_map(|p| p.items.iter()).find_map(|i| match i { Item::Text(t) => Some(t.text.0.clone()), _ => None }).unwrap();
    assert_eq!(units[0], 0xD800);
    assert!(serde_json::to_string(&list).unwrap().contains("\"text\":\"\\ud800 Note"), "written back as JSON.stringify writes it");
}

/// The four broken trees of Caster's `the writer refuses a tree that is not one` that the nineteen do not already hold: two parents, an orphan, a cycle, and content claimed by the wrong element.
#[test]
fn the_validator_refuses_the_four_other_broken_trees_with_the_oracles_sentences() {
    let refused = |change: &dyn Fn(&mut DisplayList), message: &str, item: Option<[f64; 2]>| {
        let (mut list, blobs) = list_of("cast");
        change(&mut list);
        assert_eq!(validate(&list, &blobs), Err(Refusal { message: message.to_string(), list_item: item }));
    };
    let one = StructChild::Element(list::Num(1.0));
    let unparent_one = |l: &mut DisplayList| {
        let p = l.structure.elements.iter().position(|e| e.children.contains(&one)).unwrap();
        l.structure.elements[p].children.retain(|c| *c != one);
    };
    refused(&|l| l.structure.elements[0].children.push(one.clone()), "caster: structure element 0 (Document) lists element 1, which it already lists; an element has one parent", None);
    refused(&|l| unparent_one(l), "caster: structure element 1 (Document/H1[0]) is no element's child, so the tree does not reach it", None);
    refused(&|l| {
        // Element 1 moves under its own last descendant: every element keeps one parent, and the tree has a cycle.
        unparent_one(l);
        let mut leaf = 1;
        while let Some(StructChild::Element(n)) = l.structure.elements[leaf].children.iter().rev().find(|c| matches!(c, StructChild::Element(_))) {
            leaf = n.index().unwrap();
        }
        l.structure.elements[leaf].children.push(one.clone());
    }, "caster: structure element 1 (Document/H1[0]) is its own ancestor; the tree has a cycle", None);
    refused(&|l| {
        let owners: Vec<usize> = l.structure.elements.iter().enumerate().filter(|(_, e)| e.children.iter().any(|c| matches!(c, StructChild::Content(_)))).map(|(i, _)| i).collect();
        let (a, b) = (owners[0], owners[1]);
        let at = l.structure.elements[b].children.iter().position(|c| !matches!(c, StructChild::Element(_))).unwrap();
        let moved = l.structure.elements[b].children.remove(at);
        l.structure.elements[a].children.push(moved);
    }, "caster: structure element 1 (Document/H1[0]) lists item 3 of page 1, which opens content for element 2", Some([0.0, 3.0]));
}

/// The page loop's records against the list they come from: one pen per text item with one adjustment per segment, the first none; the MCIDs of each page its content starts in item order. The records against the oracle's are Caster's `npm run identity -- compare`.
#[test]
fn the_page_loop_records_every_run_and_content_start() {
    for (name, _) in corpus() {
        let (list, blobs) = list_of(&name);
        let records = write(&list, &blobs).unwrap_or_else(|r| panic!("{name}: {r}")).records;
        let texts: Vec<(usize, usize, usize)> = list.pages.iter().enumerate().flat_map(|(p, page)| page.items.iter().enumerate().filter_map(move |(at, i)| match i { Item::Text(t) => Some((p, at, t.segments.x.len())), _ => None })).collect();
        assert_eq!(records.pens.len(), texts.len(), "{name}: one pen per text item");
        for (pen, &(p, at, segments)) in records.pens.iter().zip(&texts) {
            assert_eq!((pen.page, pen.item, pen.adjustments.len()), (p, at, segments), "{name}: the pen of item {at} of page {p}");
            assert!(pen.adjustments[0].is_none() && pen.adjustments[1..].iter().all(Option::is_some), "{name}: none before the first segment only");
        }
        for (page, mcids) in list.pages.iter().zip(&records.mcids) {
            let starts: Vec<usize> = page.items.iter().enumerate().filter(|(_, i)| matches!(i, Item::TagStart(t) if matches!(t.start, TagStart::Content(_)))).map(|(at, _)| at).collect();
            assert_eq!(mcids, &starts, "{name}: the MCIDs are the content starts in item order");
        }
    }
}

/// The tree's page entries on every list, read back by hayro-syntax: `/Tabs /S` and `/StructParents` on every page, and as many link annotations on each as the list has link items; and two elements with one `/ID` refused in the oracle's sentence. The tree element by element against the oracle's is Caster's `npm run identity -- compare`.
#[test]
fn every_page_points_into_the_tree_and_two_elements_with_one_id_are_refused() {
    use hayro_syntax::object::{Array, Name};
    for (name, _) in corpus() {
        let (list, blobs) = list_of(&name);
        let bytes = write(&list, &blobs).unwrap_or_else(|r| panic!("{name}: {r}")).bytes;
        let pdf = hayro_syntax::Pdf::new(bytes).unwrap_or_else(|e| panic!("{name}: {e:?}"));
        for (index, (page, listed)) in pdf.pages().iter().zip(&list.pages).enumerate() {
            let raw = page.raw();
            assert_eq!(raw.get::<Name>(b"Tabs").as_deref(), Some(b"S".as_slice()), "{name}: /Tabs /S on page {index}");
            assert_eq!(raw.get::<i64>(b"StructParents"), Some(index as i64), "{name}: /StructParents of page {index}");
            let links = listed.items.iter().filter(|i| matches!(i, Item::Link(_))).count();
            assert_eq!(raw.get::<Array>(b"Annots").map_or(0, |a| a.iter::<hayro_syntax::object::Dict>().count()), links, "{name}: the link annotations of page {index}");
        }
    }
    let (mut list, blobs) = list_of("paper");
    let ids: Vec<usize> = list.structure.elements.iter().enumerate().filter(|(_, e)| e.id.is_some()).map(|(i, _)| i).collect();
    list.structure.elements[ids[1]].id = list.structure.elements[ids[0]].id.clone();
    let id = list.structure.elements[ids[0]].id.clone().unwrap();
    assert_eq!(write(&list, &blobs).unwrap_err().message, format!("caster: two elements carry the /ID {}", serde_json::to_string(&id).unwrap()));
}

/// Every image the lists paint, read back by hayro-syntax from the page that names it: a file passed through is the file (a JPEG's bytes, a PNG's `IDAT`), the photo rule's JPEG is the list's, and samples inflate to the list's colour plane, with an `/SMask` that inflates to its alpha exactly where some pixel is not opaque. The XObjects against the oracle's are Caster's `npm run identity -- compare --only text,tags,images`.
#[test]
fn every_painted_image_is_the_lists_bytes_in_the_file() {
    use hayro_syntax::object::{Dict, Stream};
    // A picture in a faded pair is named by the pair's group, which the page names.
    fn named<'a>(owner: &Dict<'a>, name: &str) -> Option<Stream<'a>> {
        let xobjects = owner.get::<Dict>(b"Resources")?.get::<Dict>(b"XObject")?;
        xobjects.get::<Stream>(name.as_bytes()).or_else(|| xobjects.keys().find_map(|k| named(xobjects.get::<Stream>(&k[..])?.dict(), name)))
    }
    let mut seen = 0;
    for (name, _) in corpus() {
        let (list, blobs) = list_of(&name);
        let written = write(&list, &blobs).unwrap_or_else(|r| panic!("{name}: {r}"));
        let pdf = hayro_syntax::Pdf::new(written.bytes).unwrap();
        let pages = pdf.pages();
        // A facsimile's Form XObject is the facsimile test's.
        for used in written.records.images.iter().filter(|u| u.info.path != "form") {
            let xobject: Stream = named(pages[used.page].raw(), &used.name).unwrap_or_else(|| panic!("{name}: {} on page {}", used.name, used.page));
            let source = &list.resources.images[&used.source];
            let what = format!("{name}: image {} ({})", used.source, used.info.path);
            match (used.info.path, used.info.filter) {
                ("passthrough", "DCTDecode") => assert_eq!(&*xobject.raw_data(), blobs[source.blob.as_ref().unwrap()].as_slice(), "{what}"),
                ("passthrough", _) => assert_eq!(*xobject.raw_data(), forme::images::parse_png(&blobs[source.blob.as_ref().unwrap()]).unwrap().idat, "{what}"),
                ("decode-jpeg", _) => assert_eq!(&*xobject.raw_data(), blobs[source.jpeg.as_ref().unwrap()].as_slice(), "{what}"),
                _ => {
                    let samples = source.samples.as_ref().unwrap();
                    let bytes = (samples.bits_per_component.0 / 8.0) as usize;
                    let stride = (match samples.color_space.as_str() { "DeviceRGB" => 3, "DeviceCMYK" => 4, _ => 1 } + usize::from(samples.alpha)) * bytes;
                    let colour_bytes = stride - if samples.alpha { bytes } else { 0 };
                    let data = &blobs[&samples.blob];
                    let colour: Vec<u8> = data.chunks_exact(stride).flat_map(|p| p[..colour_bytes].to_vec()).collect();
                    let alpha: Vec<u8> = if samples.alpha { data.chunks_exact(stride).flat_map(|p| p[colour_bytes..].to_vec()).collect() } else { Vec::new() };
                    assert_eq!(*xobject.decoded().unwrap(), colour, "{what}: the colour plane");
                    let mask = xobject.dict().get::<Stream>(b"SMask");
                    assert_eq!(mask.is_some(), alpha.iter().any(|&a| a != 0xff), "{what}: an /SMask exactly where a pixel is not opaque");
                    if let Some(mask) = mask {
                        assert_eq!(*mask.decoded().unwrap(), alpha, "{what}: the alpha plane");
                    }
                }
            }
            seen += 1;
        }
    }
    assert_eq!(seen, 25, "the images the corpus paints, but the facsimiles");
}

/// The colour story on roads, read back by hayro-syntax: the output intent on the catalog with its CMYK profile, `/DefaultRGB` and the `/All` separation on every page, the black-text runs counted; and the oracle's refusals of a profile that is not CMYK, of print marks with no colour story, and of one colourant with two alternates. The record and the content against the oracle's are Caster's `npm run identity -- compare`.
#[test]
fn the_colour_story_is_written_and_its_refusals_are_the_oracles() {
    use hayro_syntax::object::{Array, Dict, Name, Stream};
    let (list, blobs) = list_of("roads");
    let written = write(&list, &blobs).unwrap();
    let record = written.records.colour.as_ref().expect("a colour record");
    assert!(record.black_text_runs > 0 && record.color_spaces.iter().any(|s| s.colorant.as_deref() == Some("All")));
    let pdf = hayro_syntax::Pdf::new(written.bytes).unwrap();
    let catalog = pdf.xref().get::<Dict>(pdf.xref().root_id()).unwrap();
    let intent: Dict = catalog.get::<Array>(b"OutputIntents").unwrap().iter::<Dict>().next().unwrap();
    assert_eq!(intent.get::<Name>(b"S").as_deref(), Some(b"GTS_PDFX".as_slice()));
    assert_eq!(&*intent.get::<Stream>(b"DestOutputProfile").unwrap().decoded().unwrap(), blobs[&list.writing.colour.as_ref().unwrap().profiles.cmyk].as_slice());
    for page in pdf.pages().iter() {
        let spaces = page.raw().get::<Dict>(b"Resources").and_then(|r| r.get::<Dict>(b"ColorSpace")).unwrap();
        assert!(spaces.get::<Array>(b"DefaultRGB").is_some() && record.color_spaces[1..].iter().all(|s| spaces.get::<Array>(s.name.as_bytes()).is_some()));
    }

    let mut rgb = list.clone();
    rgb.writing.colour.as_mut().unwrap().profiles.cmyk = rgb.writing.colour.as_ref().unwrap().profiles.srgb.clone();
    let rgb_intent = hayro_syntax::Pdf::new(write(&rgb, &blobs).unwrap().bytes).unwrap();
    let rgb_catalog = rgb_intent.xref().get::<Dict>(rgb_intent.xref().root_id()).unwrap();
    let rgb_profile = rgb_catalog.get::<Array>(b"OutputIntents").unwrap().iter::<Dict>().next().unwrap().get::<Stream>(b"DestOutputProfile").unwrap();
    assert_eq!(rgb_profile.dict().get::<i32>(b"N"), Some(3), "an RGB output profile is written, as the oracle writes it, with /N 3");
    let mut grey = list.clone();
    grey.writing.colour.as_mut().unwrap().profiles.cmyk = list.resources.fonts[0].blob.clone();
    assert!(write(&grey, &blobs).unwrap_err().message.ends_with(", not CMYK or RGB"), "a profile that is neither is refused in the oracle's sentence");
    let mut bare = list.clone();
    bare.writing.colour = None;
    assert_eq!(write(&bare, &blobs).unwrap_err().message, "caster: print marks are stroked in the /All separation, which needs the colour options");
    let mut twice = list.clone();
    let spot = twice.pages.iter_mut().flat_map(|p| &mut p.items).find_map(|i| match i { Item::Text(t) => match &mut t.fill.ink { Some(list::Ink::Spot(s)) => Some(s), _ => None }, _ => None }).unwrap();
    spot.spot = "All".into();
    assert_eq!(write(&twice, &blobs).unwrap_err().message, "colorResources: the spot \"All\" is declared with two alternates, device-cmyk(0 1 0.65 0.15) and device-cmyk(1 1 1 1)");
}

#[test]
fn the_vectors_are_counted_as_the_oracle_counts_them_and_their_refusals_are_its_own() {
    let (list, blobs) = list_of("vectors");
    let records = write(&list, &blobs).unwrap().records;
    // The blend's stacking context is one more isolated group (Egildo's ruling 15a): the stage and the box blended over it.
    assert_eq!(serde_json::from_str::<Value>(&records.vector_resources).unwrap(), serde_json::json!({ "shadings": 1, "patterns": 0, "extGStates": 2, "forms": 4 }));
    let paint: Vec<Value> = serde_json::from_str(&records.paint).unwrap();
    assert_eq!(paint.len(), 21);
    assert!(paint.iter().any(|r| r["kind"] == "form" && r["params"]["reused"] == true), "the marker's form is drawn more than once and written once");

    let (roads, blobs) = list_of("roads");
    let mut bare = roads.clone();
    let raster = bare.resources.rasters.values_mut().next().unwrap();
    raster.blob = None;
    let feature = raster.feature.clone();
    let refused = write(&bare, &blobs).unwrap_err().message;
    assert!(refused.starts_with("vectorEmit: the raster for ") && refused.ends_with(&format!(" ({feature}) was never embedded")), "{refused}");
    let mut one = roads.clone();
    let gradient = one.pages.iter_mut().flat_map(|p| &mut p.items).find_map(|i| match i { Item::Path(p) => match &mut p.fill { Some(list::Paint::Gradient(g)) => Some(&mut g.gradient), _ => None }, _ => None }).unwrap();
    gradient.stops.truncate(1);
    assert_eq!(write(&one, &blobs).unwrap_err().message, "shading: a gradient needs at least two stops");
}

/// The blending space of a blend (Egildo's ruling 15a), read back by hayro-syntax: under the colour story, the page whose blend no group isolates has a `/Group` whose `/CS` is the sRGB stream `/DefaultRGB` names, and the other page none; with no colour story, no page has one.
#[test]
fn a_blend_mixes_in_the_documents_srgb() {
    use hayro_syntax::object::{Array, Dict, Name, Stream};
    let (list, blobs) = list_of("vector-roads");
    let pdf = hayro_syntax::Pdf::new(write(&list, &blobs).unwrap().bytes).unwrap();
    let groups: Vec<bool> = pdf.pages().iter().map(|page| {
        let Some(group) = page.raw().get::<Dict>(b"Group") else { return false };
        let space = group.get::<Array>(b"CS").unwrap();
        assert_eq!(space.iter::<Name>().next().as_deref(), Some(b"ICCBased".as_slice()));
        let default = page.raw().get::<Dict>(b"Resources").and_then(|r| r.get::<Dict>(b"ColorSpace")).and_then(|c| c.get::<Array>(b"DefaultRGB")).unwrap();
        assert_eq!({ let mut s = space.flex_iter(); s.next::<Name>(); s.next::<Stream>().unwrap().decoded().unwrap() }, { let mut d = default.flex_iter(); d.next::<Name>(); d.next::<Stream>().unwrap().decoded().unwrap() }, "the page's blending space is the sRGB of /DefaultRGB");
        true
    }).collect();
    assert_eq!(groups, [true, false], "blend-difference mixes with the page; box-blend with its stage, a group of its own");
    let (bare, blobs) = list_of("vectors");
    let pdf = hayro_syntax::Pdf::new(write(&bare, &blobs).unwrap().bytes).unwrap();
    assert!(pdf.pages().iter().all(|page| page.raw().get::<Dict>(b"Group").is_none()));
}

/// The facsimiles, read back by hayro-syntax: each painted facsimile is a Form XObject whose content is the source page's inside pdf-lib's two `q … Q` pairs, with `/FormType 1`, the source's box as `/BBox`, no `/Group`, and its font resolving to a program equal to the source's; two pages of one file share one copy of the font; and the refusals of an encrypted file, a file that is not a PDF and a page past the file's end, in the oracle's sentences. The forms against the oracle's are Caster's `npm run identity -- compare`.
#[test]
fn every_facsimile_is_its_source_page_as_a_form() {
    use hayro_syntax::object::{Array, Dict, Stream};
    for name in ["facsimile", "facsimile-pages"] {
        let (list, blobs) = list_of(name);
        let written = write(&list, &blobs).unwrap_or_else(|r| panic!("{name}: {r}"));
        let pdf = hayro_syntax::Pdf::new(written.bytes).unwrap();
        let mut fonts = Vec::new();
        for used in written.records.images.iter().filter(|u| u.info.path == "form") {
            let source_list = &list.resources.images[&used.source];
            let source = hayro_syntax::Pdf::new(blobs[source_list.blob.as_ref().unwrap()].clone()).unwrap();
            let page = &source.pages()[source_list.facsimile.as_ref().unwrap().page.0 as usize - 1];
            let form: Stream = pdf.pages()[used.page].raw().get::<Dict>(b"Resources").and_then(|r| r.get::<Dict>(b"XObject")).and_then(|x| x.get::<Stream>(used.name.as_bytes())).unwrap();
            let what = format!("{name}: {} on page {}", used.name, used.page);
            assert!(used.name.starts_with("Fc"), "{what}: named as the oracle names a facsimile");
            let mut content = b"q\n\nq\n\n".to_vec();
            content.extend_from_slice(&page.raw().get::<Stream>(b"Contents").or_else(|| page.raw().get::<Array>(b"Contents").and_then(|a| a.iter::<Stream>().next())).unwrap().decoded().unwrap());
            content.extend_from_slice(b"\nQ\n\nQ\n\n");
            assert_eq!(*form.decoded().unwrap(), content, "{what}: the content");
            let dict = form.dict();
            assert_eq!(dict.get::<i32>(b"FormType"), Some(1), "{what}: /FormType");
            assert!(dict.get::<Dict>(b"Group").is_none(), "{what}: no /Group");
            let bbox: Vec<f64> = dict.get::<Array>(b"BBox").unwrap().iter::<f64>().collect();
            assert_eq!((bbox[2] - bbox[0], bbox[3] - bbox[1]), (used.info.width, used.info.height), "{what}: the box");
            let font_dict = dict.get::<Dict>(b"Resources").and_then(|r| r.get::<Dict>(b"Font")).unwrap();
            let (key, font) = font_dict.entries().next().unwrap();
            let source_font = page.resources().fonts.get::<Dict>(key.as_ref()).unwrap();
            assert_eq!(program(&font_dict.get::<Dict>(key.as_ref()).unwrap()), program(&source_font), "{what}: the font program");
            fonts.push(format!("{font:?}"));
        }
        assert_eq!(fonts.len(), list.resources.images.len(), "{name}: every facsimile painted");
        fonts.dedup();
        assert_eq!(fonts.len(), 1, "{name}: one copy of the font the pages share");
    }
    let (mut list, mut blobs) = list_of("facsimile");
    let mut refused = |bytes: Vec<u8>, page: f64| {
        let key = forme_hex(&bytes);
        let source = list.resources.images.get_mut(&0).unwrap();
        source.blob = Some(key.clone());
        source.facsimile.as_mut().unwrap().page = list::Num(page);
        blobs.insert(key, bytes);
        write(&list, &blobs).unwrap_err().message
    };
    let fixtures = lists().join("../facsimile");
    let url = "https://print.invalid/facsimile/fixture.pdf";
    assert_eq!(refused(std::fs::read(fixtures.join("encrypted.pdf")).unwrap(), 1.0), format!("caster: the facsimile at object[0] names {url}, which is encrypted; an encrypted file cannot be carried into a PDF/UA-2 file, and the printer asks for no password. Ship the page from an unencrypted copy"));
    assert_eq!(refused(std::fs::read(fixtures.join("fixture.pdf")).unwrap(), 3.0), format!("caster: the facsimile at object[0] asks for page 3 of {url}, which has 2 pages"));
    assert!(refused(b"not a PDF".to_vec(), 1.0).starts_with(&format!("caster: the facsimile at object[0] names {url}, which cannot be read as a PDF: ")));
}

/// A font's program, decoded, through its descendant where it has one.
fn program(font: &hayro_syntax::object::Dict<'_>) -> Vec<u8> {
    use hayro_syntax::object::{Array, Dict, Stream};
    let font = font.get::<Array>(b"DescendantFonts").and_then(|a| a.iter::<Dict>().next()).unwrap_or_else(|| font.clone());
    font.get::<Dict>(b"FontDescriptor").and_then(|f| f.get::<Stream>(b"FontFile2")).unwrap().decoded().unwrap().to_vec()
}

fn forme_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

/// A PNG passed through with an `iCCP` chunk, which no corpus file has: its profile, inflated by hayro-syntax's inflater, is the `/ICCBased` stream of the image, byte for byte. Made from cast's PNG with the sRGB profile of roads' colour story put in an `iCCP` after its `IHDR`.
#[test]
fn a_passed_through_pngs_iccp_profile_is_inflated_into_its_iccbased_stream() {
    use hayro_syntax::object::{Array, Dict, Stream};
    use std::io::Write;
    let (roads, roads_blobs) = list_of("roads");
    let profile = roads_blobs[&roads.writing.colour.as_ref().unwrap().profiles.srgb].clone();
    let (mut list, mut blobs) = list_of("cast");
    let png = blobs[list.resources.images[&0].blob.as_ref().unwrap()].clone();
    let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::new(9));
    z.write_all(&profile).unwrap();
    let mut payload = b"sRGB\0\0".to_vec();
    payload.extend(z.finish().unwrap());
    let mut chunk = (payload.len() as u32).to_be_bytes().to_vec();
    chunk.extend(b"iCCP");
    chunk.extend(&payload);
    chunk.extend([0; 4]);
    let ihdr_end = 8 + 12 + 13;
    let with = [&png[..ihdr_end], &chunk, &png[ihdr_end..]].concat();
    let key = forme_hex(&with);
    list.resources.images.get_mut(&0).unwrap().blob = Some(key.clone());
    blobs.insert(key, with);
    let written = write(&list, &blobs).unwrap();
    assert_eq!(written.records.images[0].info.icc, "embedded");
    let pdf = hayro_syntax::Pdf::new(written.bytes).unwrap();
    let used = &written.records.images[0];
    let image: Stream = pdf.pages()[used.page].raw().get::<Dict>(b"Resources").and_then(|r| r.get::<Dict>(b"XObject")).and_then(|x| x.get::<Stream>(used.name.as_bytes())).unwrap();
    let icc = image.dict().get::<Array>(b"ColorSpace").and_then(|a| {
        let mut items = a.flex_iter();
        items.next::<hayro_syntax::object::Name>()?;
        items.next::<Stream>()
    }).unwrap();
    assert_eq!(*icc.decoded().unwrap(), profile);
}

/// The hand reader against serde_json with `float_roundtrip` on every committed list: the same tree, every string equal and every number the same double, bit for bit.
#[test]
fn the_reader_reads_every_number_of_the_corpus_as_serde_json_with_float_roundtrip_does() {
    use forme::read::{self, Value as Ours};
    fn same(theirs: &Value, ours: &Ours, at: &str, numbers: &mut usize) {
        match (theirs, ours) {
            (Value::Null, Ours::Null) => {}
            (Value::Bool(a), Ours::Bool(b)) => assert_eq!(a, b, "{at}"),
            (Value::Number(a), Ours::Num(b)) => {
                assert_eq!(a.as_f64().unwrap().to_bits(), b.to_bits(), "{at}: {a} read as {b:?}");
                *numbers += 1;
            }
            (Value::String(a), Ours::Str(b)) => assert_eq!(a, b, "{at}"),
            (Value::Array(a), Ours::Array(b)) => {
                assert_eq!(a.len(), b.len(), "{at}");
                for (i, (x, y)) in a.iter().zip(b).enumerate() {
                    same(x, y, &format!("{at}/{i}"), numbers);
                }
            }
            (Value::Object(a), Ours::Object(b)) => {
                assert_eq!(a.len(), b.len(), "{at}");
                for (k, y) in b {
                    same(&a[k], y, &format!("{at}/{k}"), numbers);
                }
            }
            _ => panic!("{at}: {theirs} read as {ours:?}"),
        }
    }
    let mut numbers = 0;
    for (name, _) in corpus() {
        let text = text_of(&name);
        same(&serde_json::from_str(&text).unwrap(), &read::parse(&text).unwrap(), &name, &mut numbers);
    }
    assert!(numbers > 50_000, "every number of the corpus: {numbers}");
}

/// Every committed list cut short, and every struct key of it renamed in turn at its first place, is refused by `parse` with a sentence, and nothing panics.
#[test]
fn every_list_cut_short_or_with_a_field_renamed_is_refused() {
    /// The object keys that name a struct's field, at their first place, as the path of keys and indices that reaches each; the members of the list's maps (`coords`, `forms`, the integer-keyed tables, an attribute object) are data, not fields.
    fn fields(value: &Value, path: &mut Vec<String>, seen: &mut Vec<String>, out: &mut Vec<Vec<String>>) {
        let map = matches!(path.last().map(String::as_str), Some("coords" | "forms" | "images" | "rasters" | "emoji")) || (path.len() >= 2 && path[path.len() - 2] == "attributes");
        match value {
            Value::Object(members) => {
                for (k, v) in members {
                    if !map && !seen.contains(k) {
                        seen.push(k.clone());
                        out.push([path.as_slice(), std::slice::from_ref(k)].concat());
                    }
                    path.push(k.clone());
                    fields(v, path, seen, out);
                    path.pop();
                }
            }
            Value::Array(items) => {
                for (i, v) in items.iter().enumerate() {
                    path.push(i.to_string());
                    fields(v, path, seen, out);
                    path.pop();
                }
            }
            _ => {}
        }
    }
    fn rename(value: &mut Value, path: &[String]) {
        match (value, path) {
            (Value::Object(members), [last]) => {
                let v = members.remove(last).unwrap();
                members.insert(format!("{last}X"), v);
            }
            (Value::Object(members), [first, rest @ ..]) => rename(members.get_mut(first).unwrap(), rest),
            (Value::Array(items), [first, rest @ ..]) => rename(&mut items[first.parse::<usize>().unwrap()], rest),
            _ => unreachable!(),
        }
    }
    let mut refused = 0;
    for (name, _) in corpus() {
        let text = text_of(&name);
        let text = text.trim_end();
        let cuts = (0..256).map(|k| k * text.len() / 256).chain(text.len().saturating_sub(64)..text.len());
        for cut in cuts.filter(|&c| text.is_char_boundary(c)) {
            assert!(list::parse(&text[..cut]).is_err(), "{name}: cut at byte {cut} of {}", text.len());
            refused += 1;
        }
        let value: Value = serde_json::from_str(text).unwrap();
        let mut paths = Vec::new();
        fields(&value, &mut Vec::new(), &mut Vec::new(), &mut paths);
        for path in paths {
            let mut renamed = value.clone();
            rename(&mut renamed, &path);
            let error = list::parse(&serde_json::to_string(&renamed).unwrap()).map(|_| ()).unwrap_err().message;
            assert!(error.starts_with("forme: the display list is not the schema of version 8: at ") || (path == ["version"] && error.contains("this one is version undefined")), "{name}: {} renamed: {error}", path.join("/"));
            refused += 1;
        }
    }
    assert!(refused > 5_000, "{refused} refused");
}

/// Caster's hand-made list of `test/textLine.test.ts`, made the same way: the photo list with an image and a rectangle between two runs of line 0, and a run after the page's last tag end. No committed list reaches either case.
fn interrupted() -> (DisplayList, list::Blobs) {
    let mut value: Value = serde_json::from_str(&text_of("photo")).unwrap();
    let items = value["pages"][0]["items"].as_array_mut().unwrap();
    let (run, mut image, mut last) = (items[1].clone(), items[6].clone(), items[10].clone());
    image["transform"] = serde_json::json!([20, 0, 0, 20, 300, 265]);
    let rect = serde_json::json!({ "kind": "shape", "owner": run["owner"], "rect": [34, 262, 120, 1.5], "fill": { "rgb": [0.8, 0, 0.2] } });
    items.splice(2..2, [image, rect, run]);
    last["lineIndex"] = serde_json::json!(last["lineIndex"].as_f64().unwrap() + 1.0);
    last["baseline"] = serde_json::json!(last["baseline"].as_f64().unwrap() - 16.5);
    items.push(last);
    for element in value["structure"]["elements"].as_array_mut().unwrap() {
        for child in element["children"].as_array_mut().unwrap() {
            if let Some(item) = child.get("item").and_then(Value::as_u64).filter(|&i| i >= 2) {
                child["item"] = serde_json::json!(item + 3);
            }
        }
    }
    let list = list::parse(&value.to_string()).unwrap();
    let blobs = read_blobs(&list, &lists().join("blobs")).unwrap();
    (list, blobs)
}

/// A line's text object holds text and nothing else (ISO 32000-2, 9.4 and figure 9): an image and a rectangle between two runs of one line close it, the next run reopens it, and a page end closes it. The file against the oracle's is Caster's comparator.
#[test]
fn a_non_text_item_and_a_page_end_close_the_open_line() {
    const IN_TEXT: &[&str] = &["w", "J", "j", "M", "d", "ri", "i", "gs", "CS", "cs", "SC", "SCN", "sc", "scn", "G", "g", "RG", "rg", "K", "k", "Tc", "Tw", "Tz", "TL", "Tf", "Tr", "Ts", "Td", "TD", "Tm", "T*", "Tj", "TJ", "'", "\"", "BDC", "BMC", "EMC", "MP", "DP"];
    let (list, blobs) = interrupted();
    let written = write(&list, &blobs).unwrap();
    let pdf = hayro_syntax::Pdf::new(written.bytes).unwrap();
    let mut ops: Vec<String> = Vec::new();
    let mut iter = pdf.pages()[0].operations();
    while let Some(i) = iter.next() {
        ops.push(String::from_utf8_lossy(i.operator).into_owned());
    }
    let mut in_text = false;
    for (at, op) in ops.iter().enumerate() {
        match op.as_str() {
            "BT" => { assert!(!in_text, "BT inside BT at {at}"); in_text = true; }
            "ET" => { assert!(in_text, "ET outside BT at {at}"); in_text = false; }
            other => assert!(!in_text || IN_TEXT.contains(&other), "{other} inside BT … ET at {at}"),
        }
    }
    assert!(!in_text, "the page ends inside BT … ET");
    assert_eq!(ops.iter().filter(|o| *o == "BT").count(), 7);
    let et = ops.iter().position(|o| o == "ET").unwrap();
    let bt = et + ops[et..].iter().position(|o| o == "BT").unwrap();
    assert_eq!(&ops[et..=bt], ["ET", "q", "cm", "Do", "Q", "q", "rg", "re", "f", "Q", "BT"]);
    assert_eq!(written.records.pens.len(), 7);
}

/// Caster's hand-made list of `test/standard.test.ts`, made the same way: the photo list with every text item's space glyph 0, as the builder writes it for a face with no space, and a width for glyph 0, which the builder asks for every space glyph it names.
fn spaceless(conformance: &str) -> (DisplayList, list::Blobs) {
    let mut value: Value = serde_json::from_str(&text_of("photo")).unwrap();
    value["info"]["conformance"] = serde_json::json!(conformance);
    for item in value["pages"].as_array_mut().unwrap().iter_mut().flat_map(|page| page["items"].as_array_mut().unwrap().iter_mut()) {
        if item["kind"] == "text" {
            item["space"] = serde_json::json!(0);
        }
    }
    for font in value["resources"]["fonts"].as_array_mut().unwrap() {
        font["widths"]["gids"].as_array_mut().unwrap().insert(0, serde_json::json!(0));
        font["widths"]["units"].as_array_mut().unwrap().insert(0, serde_json::json!(500));
    }
    let list = list::parse(&value.to_string()).unwrap();
    let blobs = read_blobs(&list, &lists().join("blobs")).unwrap();
    (list, blobs)
}

/// The glyphs every `TJ` of the first page shows.
fn shown(bytes: Vec<u8>) -> usize {
    let pdf = hayro_syntax::Pdf::new(bytes).unwrap();
    let content = String::from_utf8_lossy(pdf.pages()[0].page_stream().unwrap()).into_owned();
    content.split("TJ").filter_map(|part| part.rfind('[').map(|at| &part[at..])).flat_map(|array| array.split('<').skip(1).map(|hex| hex.split('>').next().unwrap().len() / 4)).sum()
}

/// *PDF/UA-2 is a flag, not a given* (Caster's DESIGN.md S103): a word gap in a face with no space glyph is refused by name under a list claiming PDF/UA-2, and written as positioning with no glyph, in an XMP claiming nothing, under a list claiming nothing.
#[test]
fn a_gap_with_no_space_glyph_is_refused_under_the_claim_and_positioning_without_it() {
    let (list, blobs) = spaceless("pdfua2");
    let refusal = write(&list, &blobs).map(|_| ()).unwrap_err();
    assert!(refusal.message.starts_with("caster: the face ") && refusal.message.contains(") has no space glyph, so the word gap in text item ") && refusal.message.ends_with("or print with `standard: 'none'`, or `'a-4'` alone, which do not claim PDF/UA-2 and write the gap as positioning with no glyph"), "{}", refusal.message);
    assert_eq!(refusal.list_item.map(|at| at[0]), Some(0.0));

    let (claimed, blobs) = list_of("photo");
    let texts: Vec<_> = claimed.pages[0].items.iter().filter_map(|item| if let Item::Text(text) = item { Some(text) } else { None }).collect();
    let glyphs: usize = texts.iter().map(|t| t.glyphs.ids.len()).sum();
    let gaps: usize = texts.iter().map(|t| usize::from(t.leading_space) + t.segments.space_before.iter().skip(1).filter(|&&g| g).count()).sum();
    assert!(gaps > 0);
    let bytes = write(&claimed, &blobs).unwrap().bytes;
    assert!(String::from_utf8_lossy(&bytes).contains("pdfd:declarations"), "the XMP claims PDF/UA-2 and declares Well-Tagged PDF");
    assert_eq!(shown(bytes), glyphs + gaps, "with a space glyph, every gap is one glyph");

    let (none, blobs) = spaceless("tagged");
    let bytes = write(&none, &blobs).unwrap().bytes;
    let text = String::from_utf8_lossy(&bytes).into_owned();
    assert!(!text.contains("pdfuaid") && !text.contains("pdfd:declarations"), "the XMP claims nothing");
    assert_eq!(shown(bytes), glyphs, "with no space glyph, no gap shows a glyph");
}

/// A list made from a committed one with its JSON changed by `edit`, and its blobs.
fn edited(name: &str, edit: impl Fn(&mut Value)) -> (DisplayList, list::Blobs) {
    let mut value: Value = serde_json::from_str(&text_of(name)).unwrap();
    edit(&mut value);
    let list = list::parse(&value.to_string()).unwrap_or_else(|r| panic!("{name}: {r}"));
    let blobs = read_blobs(&list, &lists().join("blobs")).unwrap();
    (list, blobs)
}

/// *An archival claim is kept or refused* (Caster's DESIGN.md S109): under `info.archival` the file carries the PDF/A-4 identification, no document information dictionary and both output intents on one profile, and a list the file could not keep the claim for is refused by name; with no claim the file is what it was.
#[test]
fn the_archival_claim_is_written_or_refused() {
    let claim = |v: &mut Value| v["info"]["archival"] = serde_json::json!("pdfa4");
    let (plain, blobs) = list_of("roads");
    let was = String::from_utf8_lossy(&write(&plain, &blobs).unwrap().bytes).into_owned();
    assert!(!was.contains("pdfaid") && !was.contains("GTS_PDFA1") && was.contains("/CreationDate"), "no claim: no identification, one intent, the Info dictionary");
    let (claimed, blobs) = edited("roads", claim);
    let text = String::from_utf8_lossy(&write(&claimed, &blobs).unwrap().bytes).into_owned();
    assert!(text.contains("<pdfaid:part>4</pdfaid:part>") && text.contains("<pdfaid:rev>2020</pdfaid:rev>") && !text.contains("pdfaid:conformance"), "the identification: part 4, rev 2020, no conformance");
    assert!(!text.contains("/CreationDate") && !text.rsplit("trailer").next().unwrap().contains("/Info"), "no document information dictionary, and none in the trailer");
    let profile = |subtype: &str| text.split(&format!("/S /{subtype}")).nth(1).and_then(|rest| rest.split("/DestOutputProfile ").nth(1)).map(|r| r.split(" R").next().unwrap().to_string());
    assert!(profile("GTS_PDFX").is_some() && profile("GTS_PDFX") == profile("GTS_PDFA1"), "both intents name one profile object");

    let refused = |list: &DisplayList, blobs: &list::Blobs| write(list, blobs).map(|_| ()).unwrap_err().message;
    let (none, blobs) = edited("photo", claim);
    assert_eq!(refused(&none, &blobs), "caster: the display list claims PDF/A-4 and carries no colour story, so no output intent would say what its colours mean (ISO 19005-4, 6.2.4.3)");
    let story: Value = serde_json::from_str::<Value>(&text_of("roads")).unwrap()["writing"]["colour"].clone();
    let (facsimile, blobs) = edited("facsimile", |v| {
        claim(v);
        v["writing"]["colour"] = story.clone();
    });
    assert_eq!(refused(&facsimile, &blobs), "caster: the facsimile at object[0] is page 2 of https://print.invalid/facsimile/fixture.pdf, a page of another PDF, which Caster copies as it is and does not read, so it cannot stand behind it under PDF/A-4; print without `a-4` in `standard`, or place the page as an image");
    let (rgb, blobs) = edited("roads", |v| {
        claim(v);
        v["writing"]["colour"]["profiles"]["cmyk"] = v["writing"]["colour"]["profiles"]["srgb"].clone();
    });
    let refusal = write(&rgb, &blobs).map(|_| ()).unwrap_err();
    assert!(refusal.message.contains(" is painted in CMYK") && refusal.message.ends_with("and no CMYK profile stands behind it: the output intent is an RGB profile, so the file could not say what the ink means, which PDF/A-4 asks of every colour (ISO 19005-4, 6.2.4.3); pass a CMYK profile as the `profile` option, or print without `a-4` in `standard`"), "{}", refusal.message);
    assert!(refusal.list_item.is_some(), "the refusal names the item");
}

/// *Transparent text is invisible text* (Caster's DESIGN.md S110): a run at alpha 0 is written in text render mode 3 with every glyph it shows, a run at 0.5 under the shared `/ca 0.5` state and put back under `/ca 1`, the run after both is opaque and visible, a rectangle at 0.25 sets its state inside its own `q … Q`, and an alpha of 1 is refused in the oracle's sentence.
#[test]
fn a_run_at_alpha_0_is_invisible_text_and_one_below_1_is_painted_under_ca() {
    let alpha = |v: &mut Value| {
        let items = v["pages"][0]["items"].as_array_mut().unwrap();
        let texts: Vec<usize> = items.iter().enumerate().filter(|(_, i)| i["kind"] == "text").map(|(at, _)| at).collect();
        items[texts[0]]["fill"]["alpha"] = serde_json::json!(0);
        items[texts[1]]["fill"]["alpha"] = serde_json::json!(0.5);
        let owner = items[texts[0]]["owner"].clone();
        items.insert(texts[2], serde_json::json!({ "kind": "shape", "owner": owner, "rect": [34, 262, 120, 1.5], "fill": { "rgb": [0.8, 0, 0.2], "alpha": 0.25 } }));
        for element in v["structure"]["elements"].as_array_mut().unwrap() {
            for child in element["children"].as_array_mut().unwrap() {
                if let Some(item) = child.get("item").and_then(Value::as_u64).filter(|&i| i >= texts[2] as u64) {
                    child["item"] = serde_json::json!(item + 1);
                }
            }
        }
    };
    let (plain, blobs) = list_of("photo");
    let opaque = write(&plain, &blobs).unwrap().bytes;
    let (list, blobs) = edited("photo", alpha);
    let bytes = write(&list, &blobs).unwrap().bytes;
    assert_eq!(shown(bytes.clone()), shown(opaque), "the invisible run shows every glyph it showed");
    let pdf = hayro_syntax::Pdf::new(bytes.clone()).unwrap();
    let content = String::from_utf8_lossy(pdf.pages()[0].page_stream().unwrap()).into_owned();
    let ops: Vec<&str> = content.lines().collect();
    let at = |line: &str| ops.iter().position(|l| *l == line).unwrap_or_else(|| panic!("no {line:?} in the content"));
    let tj_after = |from: usize| from + ops[from..].iter().position(|l| l.ends_with("TJ")).unwrap();
    let (three, zero) = (at("3 Tr"), at("0 Tr"));
    assert!(three < tj_after(three) && tj_after(three) < zero, "3 Tr before the invisible run's TJ, 0 Tr after it");
    assert_eq!(ops.iter().filter(|l| l.ends_with(" Tr")).count(), 2, "one 3 Tr and one 0 Tr, and no run after inherits the mode");
    let (set, reset) = (at("/GT0 gs"), at("/GT1 gs"));
    assert!(zero < set && set < tj_after(set) && tj_after(set) < reset, "the translucent run's state is set before its TJ and put back after it");
    let rect = at("/GT2 gs");
    assert_eq!(&ops[rect - 1..rect + 5], ["q", "/GT2 gs", "0.8 0 0.2 rg", "34 262 120 1.5 re", "f", "Q"], "the rectangle's state inside its own q … Q");
    let text = String::from_utf8_lossy(&bytes).into_owned();
    for ca in ["/ca 0.5", "/ca 1", "/ca 0.25"] {
        assert!(text.contains(&format!("{ca}\n")), "an /ExtGState with {ca}");
    }

    let (bad, blobs) = edited("photo", |v| {
        let items = v["pages"][0]["items"].as_array_mut().unwrap();
        let first = items.iter().position(|i| i["kind"] == "text").unwrap();
        items[first]["fill"]["alpha"] = serde_json::json!(1);
    });
    let first = bad.pages[0].items.iter().position(|i| matches!(i, Item::Text(_))).unwrap();
    assert_eq!(validate(&bad, &blobs), Err(Refusal { message: format!("caster: the fill at item {first} of page 1 has alpha 1; an alpha is a number from 0 up to but not including 1, and absent where the paint is opaque"), list_item: Some([0.0, first as f64]) }));
}

/// *The PDF 1.7 family joins the list* and *a PDF 1.7 file reads the tag table backwards* (Caster's DESIGN.md S111): a 1.7 list writes the `%PDF-1.7` header and no catalog `/Version`, no namespace and no `/Ref`, its role map as the root's `/RoleMap`, every destination on a page, the PDF/UA-1 identification with no Well-Tagged PDF declaration, and under a PDF/A-2 claim its identification and level, the extension schema of `pdfuaid`, the dates beside the information dictionary it keeps and both output intents; a claim on the other version, a namespace in a 1.7 list and a role map in a 2.0 one are refused in the oracle's sentences.
#[test]
fn a_pdf_1_7_list_writes_a_pdf_1_7_file_and_its_refusals_are_the_oracles() {
    // What only PDF 2.0 has, off the list's elements.
    let strip = |v: &mut Value| {
        for element in v["structure"]["elements"].as_array_mut().unwrap() {
            let element = element.as_object_mut().unwrap();
            element.remove("namespace");
            element.remove("refs");
        }
    };
    let older = |v: &mut Value| {
        strip(v);
        v["info"]["pdf"] = serde_json::json!("1.7");
        v["info"]["conformance"] = serde_json::json!("pdfua1");
        v["info"]["archival"] = serde_json::json!("pdfa2a");
        v["structure"]["roleMap"] = serde_json::json!([{ "type": "Em", "mapped": "Span" }, { "type": "Strong", "mapped": "Span" }]);
    };
    let (list, blobs) = edited("roads", older);
    let text = String::from_utf8_lossy(&write(&list, &blobs).unwrap().bytes).into_owned();
    assert!(text.starts_with("%PDF-1.7") && !text.contains("/Version"), "the 1.7 header and no catalog /Version");
    assert!(!text.contains("/Namespace") && !text.contains("/NS ") && !text.contains("/Ref ["), "no namespace and no /Ref");
    let role_map = text.split("/RoleMap <<").nth(1).and_then(|rest| rest.split(">>").next()).expect("a /RoleMap");
    assert!(role_map.contains("/Em /Span") && role_map.contains("/Strong /Span"), "the role map: {role_map}");
    assert!(text.contains("<pdfuaid:part>1</pdfuaid:part>") && !text.contains("pdfuaid:rev") && !text.contains("wtpdf") && !text.contains("pdfd:"), "PDF/UA-1, and no Well-Tagged PDF declaration");
    assert!(text.contains("<pdfaid:part>2</pdfaid:part>\n      <pdfaid:conformance>A</pdfaid:conformance>") && text.contains("<pdfaSchema:prefix>pdfuaid</pdfaSchema:prefix>"), "PDF/A-2a, and the extension schema of pdfuaid");
    assert!(text.contains("/CreationDate") && text.rsplit("trailer").next().unwrap().contains("/Info") && text.contains("<xmp:CreateDate>2000-01-01T00:00:00Z</xmp:CreateDate>"), "the information dictionary kept, and the packet's dates beside it");
    assert!(text.contains("/S /GTS_PDFA1") && text.contains("/S /GTS_PDFX") && !text.contains("/Interpolate true"), "both intents, nothing smoothed");
    let pages: Vec<&str> = text.split(" 0 obj\n").zip(text.split(" 0 obj\n").skip(1)).filter(|(_, body)| body.trim_start_matches(['<', '\n', ' ']).starts_with("/Type /Page\n")).map(|(head, _)| head.rsplit('\n').next().unwrap()).collect();
    let dests: Vec<&str> = text.split(" 0 R /XYZ").map(|before| before.rsplit('[').next().unwrap()).collect();
    let dests = &dests[..dests.len() - 1];
    assert!(!pages.is_empty() && !dests.is_empty() && dests.iter().all(|d| pages.contains(d)), "every destination names a page: {dests:?} of {pages:?}");

    let (plain, blobs) = edited("roads", |v| {
        strip(v);
        v["info"]["pdf"] = serde_json::json!("1.7");
        v["info"]["conformance"] = serde_json::json!("tagged");
    });
    let bare = String::from_utf8_lossy(&write(&plain, &blobs).unwrap().bytes).into_owned();
    assert!(bare.starts_with("%PDF-1.7") && !bare.contains("pdfuaid") && !bare.contains("pdfaid") && !bare.contains("/RoleMap"), "a bare 1.7 list claims nothing and maps no role it does not carry");

    let refused = |name: &str, edit: &dyn Fn(&mut Value)| {
        let (list, blobs) = edited(name, edit);
        validate(&list, &blobs).unwrap_err().message
    };
    assert_eq!(refused("roads", &|v| v["info"]["pdf"] = serde_json::json!("1.7")), "caster: the display list claims pdfua2, a claim on PDF 2.0, and its file is PDF 1.7; a claim fixes the version");
    assert_eq!(refused("roads", &|v| v["info"]["conformance"] = serde_json::json!("pdfua1")), "caster: the display list claims pdfua1, a claim on PDF 1.7, and its file is PDF 2.0; a claim fixes the version");
    assert_eq!(refused("roads", &|v| v["structure"]["roleMap"] = serde_json::json!([{ "type": "Em", "mapped": "Span" }])), "caster: the display list carries a role map and its file is PDF 2.0; only a PDF 1.7 file writes the custom types a role map names");
    assert!(refused("pages", &|v| { v["info"]["pdf"] = serde_json::json!("1.7"); v["info"]["conformance"] = serde_json::json!("tagged"); }).ends_with("names a namespace in a PDF 1.7 list, and a PDF 1.7 file has neither namespaces nor the /Ref key"));
    assert_eq!(refused("photo", &|v| { v["info"]["pdf"] = serde_json::json!("1.7"); v["info"]["conformance"] = serde_json::json!("tagged"); v["info"]["archival"] = serde_json::json!("pdfa2b"); }), "caster: the display list claims PDF/A-2 and carries no colour story, so no output intent would say what its colours mean (ISO 19005-2, 6.2.4.3)");
}

/// What a vector item carries whatever its kind.
fn origin() -> Value {
    serde_json::json!({ "domPath": "svg[0]", "label": "svg" })
}

fn group(items: Value) -> Value {
    serde_json::json!({ "kind": "group", "items": items, "bbox": [0, 0, 10, 10], "origin": origin() })
}

fn form(key: &str) -> Value {
    serde_json::json!({ "kind": "form", "form": key, "matrix": [1, 0, 0, 1, 0, 0], "origin": origin() })
}

/// Append a vector item to the first page, after every item, so no item moves.
fn drawn(v: &mut Value, item: Value) {
    v["pages"][0]["items"].as_array_mut().unwrap().push(item);
}

/// The lists no writer could write (spec 004), each with the sentence `validateList` gives it.
#[test]
fn a_list_that_cannot_be_written_is_refused_by_name() {
    let (cast, _) = list_of("cast");
    let at = cast.pages[0].items.iter().position(|i| matches!(i, Item::Text(_))).unwrap();
    let Item::Text(text) = &cast.pages[0].items[at] else { unreachable!() };
    let (segments, glyphs, font) = (text.segments.x.len(), text.glyphs.ids.len(), text.font.clone());
    let end = cast.pages[0].items.len();
    let place = format!("item {at} of page 1");
    let refused = |name: &str, edit: &dyn Fn(&mut Value), message: String, item: Option<usize>| {
        let (list, blobs) = edited(name, edit);
        assert_eq!(validate(&list, &blobs), Err(Refusal { message: format!("caster: {message}"), list_item: item.map(|i| [0.0, i as f64]) }));
    };
    refused("cast", &|v| { v["pages"][0]["items"][at]["segments"]["x"].as_array_mut().unwrap().pop(); }, format!("the text at {place} has segments of unequal or no length ({segments} first glyphs, {segments} starts, {} positions, {segments} spaces)", segments - 1), Some(at));
    refused("cast", &|v| v["pages"][0]["items"][at]["segments"] = serde_json::json!({ "firstGlyph": [], "start": [], "x": [], "spaceBefore": [] }), format!("the text at {place} has segments of unequal or no length (0 first glyphs, 0 starts, 0 positions, 0 spaces)"), Some(at));
    refused("cast", &|v| { v["pages"][0]["items"][at]["glyphs"]["advances"].as_array_mut().unwrap().pop(); }, format!("the text at {place} has {glyphs} glyph ids, {} advances and {glyphs} clusters", glyphs - 1), Some(at));
    refused("cast", &|v| v["pages"][0]["items"][at]["segments"]["firstGlyph"][0] = serde_json::json!(1), format!("the text at {place} starts segment 0 at glyph 1; the first starts at 0, none starts before the one before it, and none past its {glyphs} glyphs"), Some(at));
    refused("cast", &|v| v["pages"][0]["items"][at]["segments"] = serde_json::json!({ "firstGlyph": [0, glyphs + 1], "start": [0, 0], "x": [0, 0], "spaceBefore": [false, false] }), format!("the text at {place} starts segment 1 at glyph {}; the first starts at 0, none starts before the one before it, and none past its {glyphs} glyphs", glyphs + 1), Some(at));
    for upem in [None, Some(0)] {
        refused("cast", &|v| {
            for f in v["resources"]["fonts"].as_array_mut().unwrap() {
                match upem {
                    None => { f.as_object_mut().unwrap().remove("upem"); }
                    Some(n) => f["upem"] = serde_json::json!(n),
                }
            }
        }, format!("the text at {place} is in the font {font}, whose instance holds no units per em"), Some(at));
    }
    let here = format!("item {end} of page 1");
    refused("cast", &|v| drawn(v, form("gone")), format!("the drawing at {here} names the form gone, which resources.forms does not hold"), Some(end));
    refused("cast", &|v| {
        let mut masked = group(serde_json::json!([]));
        masked["softMask"] = serde_json::json!({ "type": "alpha", "items": [group(serde_json::json!([form("gone")]))], "bbox": [0, 0, 1, 1] });
        drawn(v, group(serde_json::json!([masked])));
    }, format!("the drawing at {here} names the form gone, which resources.forms does not hold"), Some(end));
    refused("cast", &|v| {
        v["resources"]["forms"]["a"] = serde_json::json!({ "bbox": [0, 0, 1, 1], "items": [form("b")] });
        v["resources"]["forms"]["b"] = serde_json::json!({ "bbox": [0, 0, 1, 1], "items": [group(serde_json::json!([form("a")]))] });
        drawn(v, form("a"));
    }, "the form a is drawn inside itself".into(), Some(end));
    refused("cast", &|v| {
        v["resources"]["forms"]["a"] = serde_json::json!({ "bbox": [0, 0, 1, 1], "items": [{ "kind": "raster", "table": "rasters", "source": 9, "origin": origin() }] });
        drawn(v, group(serde_json::json!([form("a")])));
    }, format!("the raster at {here} names rasters 9, which the resources do not hold"), Some(end));
    let (facsimile, _) = list_of("facsimile");
    let image = facsimile.pages[0].items.iter().position(|i| matches!(i, Item::Image(_))).unwrap();
    refused("facsimile", &|v| { v["resources"]["images"]["0"].as_object_mut().unwrap().remove("blob"); }, "the facsimile 0 (object[0]) names no file".into(), Some(image));
}

/// A list from a committed one with its JSON changed by `edit`, each `LONE` in it then half a surrogate pair.
fn halved(name: &str, edit: impl Fn(&mut Value)) -> Result<DisplayList, Refusal> {
    let mut value: Value = serde_json::from_str(&text_of(name)).unwrap();
    edit(&mut value);
    list::parse(&value.to_string().replace("LONE", "\\ud800"))
}

#[test]
fn half_a_surrogate_pair_in_any_text_reads_as_the_replacement_character() {
    let list = halved("facsimile", |v| v["resources"]["images"]["0"]["alt"] = serde_json::json!("aLONE")).unwrap();
    assert_eq!(serde_json::to_value(&list).unwrap()["resources"]["images"]["0"]["alt"], "a\u{FFFD}");
    let list = halved("roads", |v| {
        for page in v["pages"].as_array_mut().unwrap() {
            for item in page["items"].as_array_mut().unwrap() {
                if item["target"].get("uri").is_some() {
                    item["target"]["uri"] = serde_json::json!("https://LONE");
                }
            }
        }
    }).unwrap();
    assert!(serde_json::to_string(&list).unwrap().contains("\"uri\":\"https://\u{FFFD}\""));
    let list = halved("cast", |v| {
        v["resources"]["forms"]["#mLONE"] = serde_json::json!({ "bbox": [0, 0, 1, 1], "items": [] });
        drawn(v, form("#mLONE"));
    }).unwrap();
    assert!(list.resources.forms.contains_key("#m\u{FFFD}"));
    assert_eq!(validate(&list, &read_blobs(&list, &lists().join("blobs")).unwrap()), Ok(()));
    let list = halved("cast", |v| {
        v["structure"]["elements"][1]["id"] = serde_json::json!("hLONE");
        v["structure"]["elements"][2]["attributes"] = serde_json::json!([{ "O": "Table", "Headers": ["hLONE"] }]);
    }).unwrap();
    let headers = list.structure.elements[2].attributes.as_ref().unwrap()[0].get("Headers").unwrap();
    assert_eq!(*headers, forme::read::Value::Array(vec![forme::read::Value::Str(list.structure.elements[1].id.clone().unwrap())]));
    assert_eq!(list.structure.elements[1].id.as_deref(), Some("h\u{FFFD}"));
    // The members that take a fixed word stay strict.
    assert!(halved("cast", |v| v["pages"][0]["items"][0]["kind"] = serde_json::json!("tagLONE")).is_err());
    assert!(halved("cast", |v| v["structure"]["elements"][2]["attributes"] = serde_json::json!([{ "O": "Table", "Scope": "RowLONE" }])).is_err());
}

/// A drawing as deep as Chromium's HTML parser builds one (512 elements) is written; one past the reader's limit is refused as too deep. On a thread with the stack `forme write` gives itself.
#[test]
fn a_deep_drawing_is_read_and_a_deeper_one_is_refused_as_too_deep() {
    let nested = |levels: usize| {
        let open = r#"{"kind":"group","bbox":[0,0,10,10],"origin":{"domPath":"svg[0]","label":"svg"},"items":["#;
        let item = format!("{}{}", open.repeat(levels), "]}".repeat(levels));
        let mut value: Value = serde_json::from_str(&text_of("cast")).unwrap();
        drawn(&mut value, Value::String("DEEP".into()));
        value.to_string().replace("\"DEEP\"", &item)
    };
    std::thread::Builder::new().stack_size(64 << 20).spawn(move || {
        let list = list::parse(&nested(500)).unwrap();
        let blobs = read_blobs(&list, &lists().join("blobs")).unwrap();
        write(&list, &blobs).unwrap();
        assert_eq!(list::parse(&nested(1300)).unwrap_err().message, "forme: the display list nests deeper than 1200 levels; a drawing's groups stand too deep inside one another, and it must be flattened");
    }).unwrap().join().unwrap();
}

/// A one-page PDF whose content stream has the dictionary entries `entries` over the bytes `data`.
fn one_page(entries: &str, data: &[u8], resources: &str) -> Vec<u8> {
    let page = format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 100 100] /Contents 4 0 R /Resources << {resources} >> >>");
    let mut pdf = b"%PDF-1.7\n".to_vec();
    let mut offsets = vec![];
    let stream = [format!("<< /Length {} {entries} >>\nstream\n", data.len()).as_bytes(), data, b"\nendstream"].concat();
    for (n, object) in [&b"<< /Type /Catalog /Pages 2 0 R >>"[..], b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>", page.as_bytes(), &stream].into_iter().enumerate() {
        offsets.push(pdf.len());
        pdf.extend([format!("{} 0 obj\n", n + 1).as_bytes(), object, b"\nendobj\n"].concat());
    }
    let xref = pdf.len();
    pdf.extend(b"xref\n0 5\n0000000000 65535 f \n");
    for at in offsets {
        pdf.extend(format!("{at:010} 00000 n \n").as_bytes());
    }
    pdf.extend(format!("trailer\n<< /Size 5 /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n").as_bytes());
    pdf
}

/// The `facsimile` list with a source and a painted image for each of `files`, each a URL and its bytes.
fn facsimiles(files: &[(&str, &[u8])]) -> (DisplayList, list::Blobs) {
    let (mut list, mut blobs) = list_of("facsimile");
    let image = list.pages[0].items.iter().find(|i| matches!(i, Item::Image(_))).unwrap().clone();
    let source = list.resources.images[&0].clone();
    for (n, (url, bytes)) in files.iter().enumerate() {
        let (n, key) = (n as u32 + 1, forme_hex(bytes));
        let mut source = source.clone();
        source.blob = Some(key.clone());
        source.facsimile = Some(list::FacsimileRef { url: url.to_string(), page: list::Num(1.0) });
        list.resources.images.insert(n, source);
        blobs.insert(key, bytes.to_vec());
        let Item::Image(mut image) = image.clone() else { unreachable!() };
        image.source = list::Num(f64::from(n));
        list.pages[0].items.push(Item::Image(image));
    }
    (list, blobs)
}

#[test]
fn one_file_under_two_urls_is_one_form_and_the_next_file_another() {
    let red = one_page("", b"1 0 0 rg 0 0 100 100 re f", "");
    let blue = one_page("", b"0 0 1 rg 0 0 100 100 re f", "");
    let (list, blobs) = facsimiles(&[("https://a.test/red.pdf", &red), ("https://b.test/red.pdf", &red), ("https://c.test/blue.pdf", &blue)]);
    let written = write(&list, &blobs).unwrap();
    let name = |source: u32| written.records.images.iter().find(|u| u.source == source).unwrap().name.clone();
    assert_eq!(name(1), name(2), "the same bytes, one form");
    assert_ne!(name(1), name(3), "another file, another form");
    let pdf = hayro_syntax::Pdf::new(written.bytes.clone()).unwrap();
    for (source, colour) in [(1, "1 0 0 rg"), (2, "1 0 0 rg"), (3, "0 0 1 rg")] {
        use hayro_syntax::object::{Dict, Stream};
        let form: Stream = pdf.pages()[0].raw().get::<Dict>(b"Resources").and_then(|r| r.get::<Dict>(b"XObject")).and_then(|x| x.get::<Stream>(name(source).as_bytes())).unwrap();
        assert!(String::from_utf8_lossy(&form.decoded().unwrap()).contains(colour), "source {source} draws its own page");
    }
}

#[test]
fn a_facsimile_page_whose_content_cannot_be_decoded_is_refused() {
    for entries in ["/Filter /ASCII85Decode", "/Filter /Bogus", "/Filter [/FlateDecode /Bogus]"] {
        let broken = one_page(entries, b"garbage", "");
        let (list, blobs) = facsimiles(&[("https://a.test/broken.pdf", &broken)]);
        assert_eq!(write(&list, &blobs).unwrap_err().message, "caster: the facsimile at object[0] names https://a.test/broken.pdf, whose page 1 carries content that cannot be decoded; save the file again", "{entries}");
    }
}

/// A copied page is not a graft: it still leaves `/Ref` and `/AF` behind.
#[test]
fn a_facsimile_drops_ref_and_af() {
    let source = one_page("", b"0 g", "/Properties << /P0 << /Kept true /Ref [1 0 R] /AF [1 0 R] >> >>");
    let (list, blobs) = facsimiles(&[("https://a.test/tagged.pdf", &source)]);
    let text = String::from_utf8_lossy(&write(&list, &blobs).unwrap().bytes).into_owned();
    let properties = text.split("/P0 <<").nth(1).and_then(|rest| rest.split(">>").next()).expect("the copied properties");
    assert!(properties.contains("/Kept") && !properties.contains("/Ref") && !properties.contains("/AF"), "{properties}");
}
