//! forme: a PDF 2.0 writer that reads Caster's display list and nothing else, held to the files Caster's TypeScript writer prints from the same lists (*the same list prints the same bytes*, Caster's DESIGN.md S102).
//!
//! The whole API is [`write`]: a list and its blobs in, the file out, or a [`Refusal`] in a sentence; [`write_trusting`] is the same write for a caller that keeps blobs it has already hashed. The list's schema is [`list`], its refusals before a byte are [`validate`], the content-stream writer is [`content`], the fonts are [`fonts`], the image XObjects are [`images`], the facsimiles' Form XObjects are [`facsimile`], the colour story is [`colour`], the vector items are [`vectors`], the page's marked content, text, images, rectangles and print marks are [`text`], and the structure tree and what points into it are [`tree`]. The writer writes the document's scaffolding (the header, the catalog with `/Version /2.0`, `/Lang`, `/DisplayDocTitle`, `/StructTreeRoot`, `/MarkInfo`, `/Outlines` and `/PageLabels`, every page with its boxes, `/Tabs /S`, `/StructParents` and its link annotations, every font instance as `F0`, `F1`, … in its resources and its content stream, the Info dictionary, the XMP packet and the trailer `/ID`), every font instance's objects, every image XObject the list's images and raster fallbacks make and every facsimile's Form XObject (each page naming those it paints), each page's marked content, text, images, rectangles, print marks and vector items (paths, shadings, patterns, graphics states, groups, forms and raster fallbacks), the colour story (the output intent, `/DefaultRGB`, the separations and the overprint states), and the tree; it returns the `mcids`, `pens`, `kernAdjustments`, `actualTextSpans`, `faces`, `images`, `xobjects`, `paint`, `vectorResources` and `colour` records beside the bytes. It writes every item kind of the list but the dormant colour cluster, which it refuses by name.

pub mod appended;
pub mod colour;
pub mod content;
pub mod facsimile;
pub mod fonts;
pub mod images;
pub mod json;
pub mod list;
pub mod read;
pub mod text;
pub mod tree;
pub mod validate;
pub mod vectors;

use std::collections::BTreeMap;
use std::fmt;

use pdf_writer::{Finish, Name, Pdf, Rect, Ref, Str, TextStr};
use sha2::{Digest, Sha256};

use list::{Archival, Blobs, Conformance, DisplayList, Num, Utf16};

/// What the file names as its producer and creator: the printer, as the oracle names it, so the Info dictionary and the packet say what they always said.
pub const PRODUCER: &str = "BelType Caster";

/// A list the writer will not write, in a sentence; one that concerns an item carries the page and the item.
#[derive(Clone, Debug, PartialEq)]
pub struct Refusal {
    pub message: String,
    /// `[page, item]`, both counted from 0, as Caster's `listItem` is.
    pub list_item: Option<[f64; 2]>,
}

impl Refusal {
    /// A refusal that concerns the list as a whole.
    pub fn new(message: String) -> Self {
        Self { message, list_item: None }
    }

    /// A refusal that concerns item `item` of page `page`.
    pub fn at(message: String, page: usize, item: usize) -> Self {
        Self { message, list_item: Some([page as f64, item as f64]) }
    }
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for Refusal {}

/// The file a list makes, and the records of what the writer chose, as Caster's `WriterRecords` (`src/displayList/contract.ts`) names them.
#[derive(Clone, Debug, PartialEq)]
pub struct Written {
    pub bytes: Vec<u8>,
    pub records: Records,
}

/// The writer's records, serialised as Caster's `WriterRecords` JSON by [`json::records`].
#[derive(Clone, Debug, PartialEq)]
pub struct Records {
    /// Per page, the index of the content start each MCID opens, by MCID: 0, 1, 2 … in item order.
    pub mcids: Vec<Vec<usize>>,
    /// One entry per text item, in painting order.
    pub pens: Vec<text::Pen>,
    /// The glyphs whose shaped advance was written as its own adjustment.
    pub kern_adjustments: usize,
    /// The glyph occurrences wrapped in `/ActualText`.
    pub actual_text_spans: usize,
    /// What each font instance became, one per instance in the order of `resources.fonts`.
    pub faces: Vec<fonts::FaceRecord>,
    /// One entry per image item painted, in painting order.
    pub images: Vec<images::ImageUse>,
    /// How many distinct image XObjects the file holds, the raster fallbacks' included, by the dedupe rule.
    pub xobjects: usize,
    /// One row per vector node painted, in painting order: Caster's `ReportPaint`, as JSON text.
    pub paint: String,
    /// How many shadings, patterns, graphics states and transparency-group forms the vectors made, as JSON text.
    pub vector_resources: String,
    /// The colour record, when the list has a colour story.
    pub colour: Option<colour::Record>,
}

/// The file a list makes.
///
/// # Errors
/// Every refusal of [`validate::validate`], first; then a blob whose bytes are not its name, an `info.created` that is not an instant in UTC, every refusal of [`fonts::write_fonts`], of [`images::write`] and of [`colour::Colour`], and a colour-cluster item, by name.
pub fn write(list: &DisplayList, blobs: &Blobs) -> Result<Written, Refusal> {
    write_trusting(list, blobs, &|_| false)
}

/// The file a list makes, as [`write`] makes it, with the blobs `verified` names taken as named by their bytes and not hashed again: a writer that keeps blobs between writes (`src/wasm.rs`'s `writeKept`) hashed each once, on arrival.
///
/// # Errors
/// Every refusal of [`write`], in the same order; a blob `verified` names is never refused for its bytes.
pub fn write_trusting(list: &DisplayList, blobs: &Blobs, verified: &dyn Fn(&str) -> bool) -> Result<Written, Refusal> {
    validate::validate(list, blobs)?;
    for (name, bytes) in blobs.iter().filter(|(name, _)| !verified(name)) {
        let hash = hex(&Sha256::digest(bytes));
        if &hash != name {
            return Err(Refusal::new(format!("forme: the blob {name} holds bytes whose SHA-256 is {hash}; a blob is named by its bytes")));
        }
    }
    let date = pdf_date(&list.info.created)?;

    let mut pdf = Pdf::new();
    // A 1.7 list asks for the `%PDF-1.7` header and no catalog `/Version` (*the PDF 1.7 family joins the list*, Caster's DESIGN.md S111).
    let pdf17 = list.info.pdf.is_some();
    if pdf17 {
        pdf.set_version(1, 7);
    } else {
        pdf.set_version(2, 0);
    }
    let mut next = Ref::new(1);
    let catalog_id = next.bump();
    let pages_id = next.bump();
    let page_ids: Vec<(Ref, Ref)> = list.pages.iter().map(|_| (next.bump(), next.bump())).collect();
    let info_id = next.bump();
    let xmp_id = next.bump();
    let (embedded, faces) = fonts::write_fonts(&mut pdf, &mut next, list, blobs)?;
    let mut colour = colour::Colour::new(list, blobs)?;
    let images = images::write(&mut pdf, &mut next, list, blobs)?;
    let font_names = text::font_names(&embedded);
    let mut vectors = vectors::Vectors::new(&mut pdf, &mut next, list, &images);
    let (contents, fades, counts) = text::pages(list, blobs, &embedded, &images, colour.as_mut(), &mut vectors)?;
    // A page holding a blend no group isolates is the blend's group, in the document's sRGB profile (Egildo's ruling 15a), as Chromium's page is an RGB stacking context.
    let page_groups: Vec<Option<Ref>> = list.pages.iter().map(|page| {
        // A blend inside a faded pair is isolated by the pair.
        let mut depth = 0i32;
        let open = page.items.iter().any(|item| {
            depth += match item {
                list::Item::FadeStart(_) => 1,
                list::Item::FadeEnd(_) => -1,
                _ => 0,
            };
            depth == 0 && vectors::node_of(item).is_some_and(vectors::holds_open_blend)
        });
        if open { vectors.blending_space() } else { None }
    }).collect();
    let srgb = vectors.srgb;
    let (paint, vector_resources) = (format!("[{}]", vectors.paint.join(",")), vectors.counts());

    // The appended documents grafted after the body (`appended`): nothing is allocated for a list that appends none.
    let (grafts, form) = appended::write(&mut pdf, &mut next, list, blobs, pages_id, fades.iter().filter(|f| f.key.is_some()).count())?;
    let page_refs: Vec<Ref> = page_ids.iter().map(|&(page, _)| page).chain(grafts.iter().flat_map(|g| g.pages.iter().copied())).collect();
    let tree = tree::write(&mut pdf, &mut next, list, &page_refs, &counts.mcids, &fades, &grafts)?;
    // The colour objects go on last, as the oracle's `finish`: a name is allocated on first use, so the set is known only once every page is written.
    let colour = colour.map(|k| k.finish(&mut pdf, &mut next, srgb));

    let mut catalog = pdf.catalog(catalog_id);
    catalog.pages(pages_id);
    catalog.lang(TextStr(&list.info.lang));
    catalog.viewer_preferences().display_doc_title(true);
    catalog.metadata(xmp_id);
    if !pdf17 {
        catalog.pair(Name(b"Version"), Name(b"2.0"));
    }
    catalog.pair(Name(b"StructTreeRoot"), tree.root);
    catalog.mark_info().marked(true);
    if let Some(outlines) = tree.outlines {
        catalog.pair(Name(b"Outlines"), outlines);
    }
    if let Some(labels) = tree.page_labels {
        catalog.pair(Name(b"PageLabels"), labels);
    }
    if let Some((_, intents, _)) = &colour {
        catalog.insert(Name(b"OutputIntents")).array().items(intents.iter().copied());
    }
    if form.any {
        let mut acro = catalog.insert(Name(b"AcroForm")).dict();
        acro.insert(Name(b"Fields")).array().items(form.fields.iter().copied());
        if !form.co.is_empty() {
            acro.insert(Name(b"CO")).array().items(form.co.iter().copied());
        }
        if form.sig_flags != 0 {
            acro.pair(Name(b"SigFlags"), form.sig_flags);
        }
        if !form.dr.is_empty() {
            let mut dr = acro.insert(Name(b"DR")).dict();
            for (category, entries) in &form.dr {
                let mut sub = dr.insert(Name(category)).dict();
                for (name, id) in entries {
                    sub.pair(Name(name), *id);
                }
            }
        }
    }
    // A signed source's original, in the name tree a reader lists attachments from, keyed by its file name, sorted, a repeated name given its source's number.
    let mut files: Vec<(String, Ref)> = grafts.iter().enumerate().filter_map(|(n, g)| g.attachment.as_ref().map(|(name, spec)| (if grafts[..n].iter().any(|h| h.attachment.as_ref().is_some_and(|a| &a.0 == name)) { format!("{n} {name}") } else { name.clone() }, *spec))).collect();
    files.sort();
    if !form.dests.is_empty() || !files.is_empty() {
        let mut names = catalog.insert(Name(b"Names")).dict();
        for (key, entries) in [(b"Dests".as_slice(), form.dests.iter().map(|(k, r)| (k.as_slice(), *r)).collect::<Vec<_>>()), (b"EmbeddedFiles".as_slice(), files.iter().map(|(k, r)| (k.as_bytes(), *r)).collect())] {
            if entries.is_empty() {
                continue;
            }
            let mut tree = names.insert(Name(key)).dict();
            let mut array = tree.insert(Name(b"Names")).array();
            for (name, id) in entries {
                array.item(Str(name)).item(id);
            }
        }
    }
    catalog.finish();

    pdf.pages(pages_id).kids(page_refs.iter().copied()).count(page_refs.len() as i32);
    for (index, ((page, &(page_id, content_id)), content)) in list.pages.iter().zip(&page_ids).zip(&contents).enumerate() {
        let mut writer = pdf.page(page_id);
        writer.parent(pages_id).media_box(rect(&page.boxes.media));
        if let Some(space) = page_groups[index] {
            writer.insert(Name(b"Group")).dict().pair(Name(b"Type"), Name(b"Group")).pair(Name(b"S"), Name(b"Transparency")).insert(Name(b"CS")).array().item(Name(b"ICCBased")).item(space);
        }
        if let Some(trim) = &page.boxes.trim {
            writer.trim_box(rect(trim));
        }
        if let Some(bleed) = &page.boxes.bleed {
            writer.bleed_box(rect(bleed));
        }
        // Every colour story's state stands on every page.
        let states = colour.as_ref().map_or(&[][..], |(names, _, _)| &names.states[..]);
        resources(writer.resources(), &font_names, content, colour.as_ref().map(|(names, _, _)| names), states.iter());
        writer.contents(content_id);
        // `/Tabs /S` on every page, as the oracle's `setupPages` sets it: tab order follows the structure tree. `/StructParents` is the page's key in the ParentTree.
        writer.pair(Name(b"Tabs"), Name(b"S"));
        writer.pair(Name(b"StructParents"), index as i32);
        if !tree.annots[index].is_empty() {
            writer.insert(Name(b"Annots")).array().items(tree.annots[index].iter().copied());
        }
        writer.finish();
        pdf.stream(content_id, &fonts::deflate(&content.bytes)).filter(pdf_writer::Filter::FlateDecode);
    }

    // The faded pairs' groups, written now that the colour objects are: the page's fonts and colour spaces, and only the states and XObjects each one's content names.
    for fade in &fades {
        let data = fonts::deflate(&fade.content.bytes);
        let mut stream = pdf.stream(fade.id, &data);
        stream.filter(pdf_writer::Filter::FlateDecode);
        stream.pair(Name(b"Type"), Name(b"XObject")).pair(Name(b"Subtype"), Name(b"Form")).pair(Name(b"FormType"), 1);
        stream.pair(Name(b"BBox"), rect(&list.pages[fade.page].boxes.media));
        {
            let mut group = stream.insert(Name(b"Group")).dict();
            group.pair(Name(b"S"), Name(b"Transparency")).pair(Name(b"I"), true).pair(Name(b"K"), false);
            match fade.space {
                Some(Some(srgb)) => {
                    group.insert(Name(b"CS")).array().item(Name(b"ICCBased")).item(srgb);
                }
                Some(None) => {
                    group.pair(Name(b"CS"), Name(b"DeviceRGB"));
                }
                None => {}
            }
        }
        if let Some(key) = fade.key {
            stream.pair(Name(b"StructParents"), key);
        }
        let states = colour.as_ref().map_or(&[][..], |(names, _, _)| &names.states[..]);
        let named = states.iter().filter(|(name, _)| fade.content.bytes.windows(name.len() + 5).any(|w| w == format!("/{name} gs").as_bytes()));
        resources(stream.insert(Name(b"Resources")).start(), &font_names, &fade.content, colour.as_ref().map(|(names, _, _)| names), named);
    }

    // Under the PDF/A-4 claim the file carries no document information dictionary (PDF/A-4 6.1.3, veraPDF's 6.1.3-4): the title is the XMP's, and the identifier its object would have had stays a free entry. PDF/A-2 allows one the XMP matches, and the file keeps it (S111).
    if list.info.archival != Some(Archival::Pdfa4) {
        let mut info = pdf.document_info(info_id);
        text_pair(&mut info, b"Title", &list.info.title);
        info.producer(TextStr(PRODUCER));
        info.creator(TextStr(PRODUCER));
        info.pair(Name(b"CreationDate"), Str(date.as_bytes()));
        info.pair(Name(b"ModDate"), Str(date.as_bytes()));
        info.finish();
    }

    // Metadata streams stay uncompressed so they remain readable without the document, which is the whole point of the packet.
    pdf.metadata(xmp_id, xmp(list).as_bytes());

    // ISO 32000-2 §7.5.5 requires an `/ID` of every PDF 2.0 file, and the oracle writes none: both entries are the first 16 bytes of a SHA-256 over the file as written up to the cross-reference table, so the identifier is a function of the list.
    let id = Sha256::digest(pdf.as_bytes())[..16].to_vec();
    pdf.set_file_id((id.clone(), id));
    // pdf-writer ends the file on a bare `%%EOF`, which §7.5.5 allows; a signer that appends its revision straight after the last byte glues its first object to the marker, and PDF/A-4 refuses that (veraPDF's 6.1.8-1). Caster's TypeScript writer ends on the same line feed (its `FINAL_EOL`; measured 2026-11-20 with poppler's `pdfsig`).
    let mut bytes = pdf.finish();
    bytes.push(b'\n');
    Ok(Written { bytes, records: Records { mcids: counts.mcids, pens: counts.pens, kern_adjustments: counts.kern_adjustments, actual_text_spans: counts.actual_text_spans, faces, images: counts.images, xobjects: images.xobjects.len(), paint, vector_resources, colour: colour.map(|(_, _, record)| record) } })
}

/// The `/Resources` of a page, or of a faded group over it.
fn resources<'a>(mut resources: pdf_writer::writers::Resources<'_>, font_names: &[(String, Ref)], content: &'a text::PageContent, colour: Option<&colour::PageResources>, colour_states: impl Iterator<Item = &'a (String, Ref)>) {
    // Every page names every instance, `F0`, `F1`, … in the order of `resources.fonts`, as the oracle's `setupPages` does.
    let mut fonts = resources.fonts();
    for (name, id) in font_names {
        fonts.pair(Name(name.as_bytes()), *id);
    }
    fonts.finish();
    // The image items' XObjects and the vector items' in one dictionary, as the oracle's `applyToPage` merges them.
    let xobjects: Vec<_> = content.xobjects.iter().chain(content.scope.xobjects.iter().filter(|(n, _)| !content.xobjects.iter().any(|(m, _)| m == n))).collect();
    if !xobjects.is_empty() {
        let mut dict = resources.x_objects();
        for (name, id) in xobjects {
            dict.pair(Name(name.as_bytes()), *id);
        }
        dict.finish();
    }
    if !content.scope.shadings.is_empty() {
        let mut dict = resources.shadings();
        for (name, id) in &content.scope.shadings {
            dict.pair(Name(name.as_bytes()), *id);
        }
        dict.finish();
    }
    if !content.scope.patterns.is_empty() {
        let mut dict = resources.patterns();
        for (name, id) in &content.scope.patterns {
            dict.pair(Name(name.as_bytes()), *id);
        }
        dict.finish();
    }
    // `/DefaultRGB` on every page, and every separation and overprint state the document allocated, as the oracle's `ensurePageResources`.
    if let Some(names) = colour {
        let mut spaces = resources.color_spaces();
        spaces.insert(Name(b"DefaultRGB")).array().item(Name(b"ICCBased")).item(names.srgb);
        for (name, id) in &names.spaces {
            spaces.pair(Name(name.as_bytes()), *id);
        }
        spaces.finish();
    }
    // One `/ExtGState`: the colour story's overprint states given, and the vector items' `GT<n>` where the content uses them.
    let mut colour_states = colour_states.peekable();
    if colour_states.peek().is_some() || !content.scope.ext_g_states.is_empty() {
        let mut states = resources.ext_g_states();
        for (name, id) in colour_states.chain(&content.scope.ext_g_states) {
            states.pair(Name(name.as_bytes()), *id);
        }
        states.finish();
    }
}

/// A box of the list as pdf-writer's rectangle, whose reals are `f32`.
fn rect(b: &[Num; 4]) -> Rect {
    Rect::new(b[0].0 as f32, b[1].0 as f32, b[2].0 as f32, b[3].0 as f32)
}

/// A text string under `key`: pdf-writer's `TextStr` where the text is Unicode, and UTF-16BE with its byte-order mark where it holds a lone surrogate, which `TextStr` cannot carry.
fn text_pair(dict: &mut pdf_writer::Dict, key: &[u8], text: &Utf16) {
    match String::from_utf16(&text.0) {
        Ok(s) => {
            dict.pair(Name(key), TextStr(&s));
        }
        Err(_) => {
            let bytes: Vec<u8> = [0xFE, 0xFF].into_iter().chain(text.0.iter().flat_map(|u| u.to_be_bytes())).collect();
            dict.pair(Name(key), Str(&bytes));
        }
    }
}

/// Lowercase hex.
pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// An ISO 8601 instant in UTC as a PDF date string (ISO 32000-2 §7.9.4) at whole seconds, `D:YYYYMMDDHHmmssZ`, made from the text alone, with no clock.
///
/// # Errors
/// A value that is not `YYYY-MM-DDTHH:mm:ss`, optional fractional seconds, `Z`, in the oracle's sentence.
pub fn pdf_date(iso: &str) -> Result<String, Refusal> {
    let b = iso.as_bytes();
    let digits = |range: std::ops::Range<usize>| b.get(range).is_some_and(|d| d.iter().all(u8::is_ascii_digit));
    let fraction = b.get(19..b.len().saturating_sub(1)).unwrap_or(&[]);
    let fraction_ok = fraction.is_empty() || (fraction.len() > 1 && fraction[0] == b'.' && fraction[1..].iter().all(u8::is_ascii_digit));
    let ok = b.len() >= 20 && digits(0..4) && b[4] == b'-' && digits(5..7) && b[7] == b'-' && digits(8..10) && b[10] == b'T' && digits(11..13) && b[13] == b':' && digits(14..16) && b[16] == b':' && digits(17..19) && fraction_ok && b[b.len() - 1] == b'Z';
    if !ok {
        return Err(Refusal::new(format!("caster: the display list's info.created is {}, which is not an ISO 8601 instant in UTC (YYYY-MM-DDTHH:mm:ssZ)", list::json_string(&iso.encode_utf16().collect::<Vec<_>>()))));
    }
    Ok(format!("D:{}{}{}{}{}{}Z", &iso[0..4], &iso[5..7], &iso[8..10], &iso[11..13], &iso[14..16], &iso[17..19]))
}

/// `&`, `<` and `>` escaped for XML text content.
fn escape_xml(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// The XMP packet as Caster's `addXmpMetadata` builds it: dc:title, the producing tool twice, the PDF/UA-2 identification when the file claims it, the language; UTF-8, its title through `TextEncoder`'s rule (a lone surrogate becomes U+FFFD). Past the oracle, Well-Tagged PDF's two PDF Declarations, accessibility and reuse (WTPDF 1.0 §6.1.2 and §6.1.3, in the `pdfd` schema of PDF Declarations §8), are written with the PDF/UA-2 claim and withdrawn with it, as Egildo ruled on 2026-11-02. Each is written in two spellings, four `conformsTo` entries, as Egildo ruled on 2026-11-03: `wtpdf#…`, as veraPDF 1.30's `wt1a` and `wt1r` test them (`declarations.contains(…)`, so the other entries do no harm), and `wtpdf/#…`, as the WTPDF 1.0.0 text (2024-02) prints them. The README records the three spellings found and the evidence. Under a list claiming nothing (`tagged`, Caster's `standard: 'none'` or a guess) none is written. Under the archival claim (`info.archival`, `pdfa4`) the PDF/A-4 identification follows, part 4 and rev 2020 with no conformance level (ISO 19005-4 6.7.3, as veraPDF's rules 6.7.3-1 to -6 read it), whatever the PDF/UA-2 claim. In a 1.7 file (S111) `pdfua1` writes part 1 with no rev and no declaration, a PDF/A-2 claim part 2 with its conformance level, the extension schema of `pdfuaid` where PDF/UA-1 is claimed, and the two dates beside `xmp:CreatorTool`.
fn xmp(list: &DisplayList) -> String {
    let language = &list.info.lang;
    let title = escape_xml(&list.info.title.lossy());
    let tool = escape_xml(PRODUCER);
    let ua = if list.info.conformance == Conformance::Pdfua2 {
        "\n    <rdf:Description rdf:about=\"\" xmlns:pdfuaid=\"http://www.aiim.org/pdfua/ns/id/\">\n      <pdfuaid:part>2</pdfuaid:part>\n      <pdfuaid:rev>2024</pdfuaid:rev>\n    </rdf:Description>\n    <rdf:Description rdf:about=\"\" xmlns:pdfd=\"http://pdfa.org/declarations/\">\n      <pdfd:declarations>\n        <rdf:Bag>\n          <rdf:li rdf:parseType=\"Resource\">\n            <pdfd:conformsTo>http://pdfa.org/declarations/wtpdf#accessibility1.0</pdfd:conformsTo>\n          </rdf:li>\n          <rdf:li rdf:parseType=\"Resource\">\n            <pdfd:conformsTo>http://pdfa.org/declarations/wtpdf#reuse1.0</pdfd:conformsTo>\n          </rdf:li>\n          <rdf:li rdf:parseType=\"Resource\">\n            <pdfd:conformsTo>http://pdfa.org/declarations/wtpdf/#accessibility1.0</pdfd:conformsTo>\n          </rdf:li>\n          <rdf:li rdf:parseType=\"Resource\">\n            <pdfd:conformsTo>http://pdfa.org/declarations/wtpdf/#reuse1.0</pdfd:conformsTo>\n          </rdf:li>\n        </rdf:Bag>\n      </pdfd:declarations>\n    </rdf:Description>"
    } else {
        ""
    };
    let ua1 = if list.info.conformance == Conformance::Pdfua1 { "\n    <rdf:Description rdf:about=\"\" xmlns:pdfuaid=\"http://www.aiim.org/pdfua/ns/id/\">\n      <pdfuaid:part>1</pdfuaid:part>\n    </rdf:Description>" } else { "" };
    let level = list.info.archival.and_then(Archival::level);
    let archival = match (list.info.archival, level) {
        (Some(Archival::Pdfa4), _) => "\n    <rdf:Description rdf:about=\"\" xmlns:pdfaid=\"http://www.aiim.org/pdfa/ns/id/\">\n      <pdfaid:part>4</pdfaid:part>\n      <pdfaid:rev>2020</pdfaid:rev>\n    </rdf:Description>".to_string(),
        (_, Some(level)) => format!("\n    <rdf:Description rdf:about=\"\" xmlns:pdfaid=\"http://www.aiim.org/pdfa/ns/id/\">\n      <pdfaid:part>2</pdfaid:part>\n      <pdfaid:conformance>{level}</pdfaid:conformance>\n    </rdf:Description>{}", if list.info.conformance == Conformance::Pdfua1 { PDFUAID_EXTENSION } else { "" }),
        _ => String::new(),
    };
    // PDF/A-2 asks the packet to match the information dictionary's dates (veraPDF's 6.6.3-1): the two, at whole seconds, under a PDF/A-2 claim alone, so no other file moves.
    let dates = if level.is_some() { let at = format!("{}Z", &list.info.created[..19]); format!("\n    <rdf:Description rdf:about=\"\" xmlns:xmp=\"http://ns.adobe.com/xap/1.0/\">\n      <xmp:CreateDate>{at}</xmp:CreateDate>\n      <xmp:ModifyDate>{at}</xmp:ModifyDate>\n    </rdf:Description>") } else { String::new() };
    format!(
        "<?xpacket begin=\"\u{FEFF}\" id=\"W5M0MpCehiHzreSzNTczkc9d\"?>
<x:xmpmeta xmlns:x=\"adobe:ns:meta/\">
  <rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">
    <rdf:Description rdf:about=\"\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\">
      <dc:title>
        <rdf:Alt>
          <rdf:li xml:lang=\"{language}\">{title}</rdf:li>
        </rdf:Alt>
      </dc:title>
    </rdf:Description>
    <rdf:Description rdf:about=\"\" xmlns:xmp=\"http://ns.adobe.com/xap/1.0/\">
      <xmp:CreatorTool>{tool}</xmp:CreatorTool>
    </rdf:Description>{dates}
    <rdf:Description rdf:about=\"\" xmlns:pdf=\"http://ns.adobe.com/pdf/1.3/\">
      <pdf:Producer>{tool}</pdf:Producer>
    </rdf:Description>{ua}{ua1}{archival}
  </rdf:RDF>
</x:xmpmeta>
<?xpacket end=\"w\"?>"
    )
}

/// The PDF/A extension schema that declares `pdfuaid:part` to a PDF/A-2 reader, which does not predefine the namespace (S111), as Caster's `PDFUAID_EXTENSION` writes it.
const PDFUAID_EXTENSION: &str = "
    <rdf:Description rdf:about=\"\" xmlns:pdfaExtension=\"http://www.aiim.org/pdfa/ns/extension/\" xmlns:pdfaSchema=\"http://www.aiim.org/pdfa/ns/schema#\" xmlns:pdfaProperty=\"http://www.aiim.org/pdfa/ns/property#\">
      <pdfaExtension:schemas>
        <rdf:Bag>
          <rdf:li rdf:parseType=\"Resource\">
            <pdfaSchema:schema>PDF/UA Universal Accessibility Schema</pdfaSchema:schema>
            <pdfaSchema:namespaceURI>http://www.aiim.org/pdfua/ns/id/</pdfaSchema:namespaceURI>
            <pdfaSchema:prefix>pdfuaid</pdfaSchema:prefix>
            <pdfaSchema:property>
              <rdf:Seq>
                <rdf:li rdf:parseType=\"Resource\">
                  <pdfaProperty:name>part</pdfaProperty:name>
                  <pdfaProperty:valueType>Integer</pdfaProperty:valueType>
                  <pdfaProperty:category>internal</pdfaProperty:category>
                  <pdfaProperty:description>Indicates, which part of ISO 14289 standard is followed</pdfaProperty:description>
                </rdf:li>
              </rdf:Seq>
            </pdfaSchema:property>
          </rdf:li>
        </rdf:Bag>
      </pdfaExtension:schemas>
    </rdf:Description>";

/// The blobs a list names, read from a folder of files named by their SHA-256: each name the list gives that is a SHA-256 in lowercase hex and names a file there. A name that is not, or names no file, is left out, and the validator refuses the list for it in its own sentence.
///
/// # Errors
/// A file that is there and cannot be read.
pub fn read_blobs(list: &DisplayList, dir: &std::path::Path) -> std::io::Result<Blobs> {
    let mut blobs = BTreeMap::new();
    for key in list.blob_keys() {
        let named = key.len() == 64 && key.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
        let path = dir.join(key);
        if named && !blobs.contains_key(key) && path.is_file() {
            blobs.insert(key.to_string(), std::fs::read(path)?);
        }
    }
    Ok(blobs)
}

#[cfg(target_arch = "wasm32")]
pub mod wasm;
