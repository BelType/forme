//! An appended document: another PDF grafted after the body whole, its pages, its structure tree and its fields (*an appended document is grafted by the writer from the list*, `codeberg.org/BelType/decisions`, 2026-12-16).
//!
//! - **Pages whole**: each page copied by forme's copy of `hayro-write` (`Graft`) under the host's page tree, its streams raw under their own filters, its `/Annots` kept, its `/StructParents` and every annotation's `/StructParent` moved past the keys the ParentTree already holds, an element's `/Ref` and every `/AF` kept.
//! - **The tree**: the source's root element, a `Document`, or its `StructTreeRoot` where there is none, becomes the list's fragment element (`DocumentFragment`, `Part` in a 1.7 file): every reference to either is the fragment, so the source's elements hang from it as they hung from their root. The ParentTree's entries, flattened, the IDTree's, the RoleMap's, the ClassMap's and the namespaces join the host's.
//! - **The form**: the `/Fields` and `/CO` join the host's `/AcroForm`, `/SigFlags` is or-ed, the form's `/DA` and `/Q` are written on its top-level fields, which no longer inherit them, a `/DR` name another source already holds is renamed, a font's in this source's `/DA` strings too, a widget with a `/TU` and no `/Contents` gets one (PDF/UA-2 8.9.4.2), and a field with no `/TU` gets one from its widget's `/Contents` (PDF/UA-1 7.18.1).
//! - **A signed source**: its signature fields arrive unsigned, their `/V` dropped and their widgets drawn empty, and the original is carried whole as the fragment's associated file, relationship `Source`, and in the catalog's `/EmbeddedFiles` (second round, 2026-12-17).
//! - **Dropped**: the source's catalog, Info, Metadata, OpenAction, ViewerPreferences, OutputIntents and PageLabels, which nothing copied reaches.

use std::collections::BTreeMap;

use hayro_syntax::object::{Array, Dict, MaybeRef, Name, ObjRef, Object, String as PdfString};
use hayro_syntax::{LoadPdfError, Pdf as Source};
use hayro_write::{Graft, GraftHooks};
use pdf_writer::types::AssociationKind;
use pdf_writer::{Pdf, Ref, Str, TextStr};

use crate::Refusal;
use crate::list::{Blobs, DisplayList, Item};

/// A grafted source's bookmark: its index in `list.outline`, its object, and the source's outline under it (first, last, `/Count`).
pub type Bookmark = (usize, Ref, Option<(Ref, Ref, i32)>);

/// One source grafted: what the tree writes of it.
pub struct Grafted {
    /// The list's element that stands for it.
    pub element: usize,
    /// That element's object, which the source's root became.
    pub fragment: Ref,
    pub pages: Vec<Ref>,
    /// The fragment's `/K`: the source root's kids.
    pub kids: Vec<Ref>,
    /// The source root's `/Lang`, or its catalog's.
    pub lang: Option<Vec<u8>>,
    /// The ParentTree's entries, their keys moved.
    pub parent_tree: Vec<(i32, Ref)>,
    /// The ParentTree key after this source's.
    pub next_key: i32,
    pub ids: Vec<(Vec<u8>, Ref)>,
    pub role_map: Vec<(Vec<u8>, Vec<u8>)>,
    pub class_map: Vec<(Vec<u8>, Ref)>,
    pub namespaces: Vec<Ref>,
    /// The bookmark the list gives the source.
    pub bookmark: Option<Bookmark>,
    /// A signed source's original, attached: its file name and its file specification.
    pub attachment: Option<(String, Ref)>,
}

/// The sources' forms and destinations merged: what the catalog writes.
#[derive(Default)]
pub struct Form {
    pub fields: Vec<Ref>,
    pub co: Vec<Ref>,
    pub sig_flags: i32,
    /// `/DR`, by category, each name with its object.
    pub dr: BTreeMap<Vec<u8>, Vec<(Vec<u8>, Ref)>>,
    pub any: bool,
    /// The named destinations, sorted by name.
    pub dests: Vec<(Vec<u8>, Ref)>,
}

/// Graft every source the list appends, in order.
///
/// # Errors
/// A source that is encrypted or cannot be read as a PDF, or whose root element marks content of its own.
pub fn write(pdf: &mut Pdf, next: &mut Ref, list: &DisplayList, blobs: &Blobs, pages_id: Ref, forms: usize) -> Result<(Vec<Grafted>, Form), Refusal> {
    let sources = list.resources.appended.as_deref().unwrap_or_default();
    let links = list.pages.iter().flat_map(|p| &p.items).filter(|i| matches!(i, Item::Link(_))).count();
    let mut offset = (list.pages.len() + links + forms) as i32;
    let mut grafted = Vec::new();
    let mut form = Form::default();
    for (n, source) in sources.iter().enumerate() {
        let url = &source.url;
        let file = Source::new(blobs[&source.blob].clone()).map_err(|e| match e {
            LoadPdfError::Decryption(_) => Refusal::new(format!("caster: the appended document {url} is encrypted; an encrypted file cannot be grafted, and the printer asks for no password")),
            LoadPdfError::Invalid => Refusal::new(format!("caster: the appended document {url} cannot be read as a PDF: no cross-reference table and no page tree could be read")),
        })?;
        let element = list.structure.elements.iter().position(|e| e.appended.is_some_and(|a| a.0 as usize == n)).expect("the validator holds one element per source");
        let catalog: Dict<'_> = file.xref().get(file.xref().root_id()).ok_or_else(|| Refusal::new(format!("caster: the appended document {url} cannot be read as a PDF: it has no catalog")))?;
        let acro = catalog.get::<Dict<'_>>(b"AcroForm");
        let dr = acro.as_ref().and_then(|a| a.get::<Dict<'_>>(b"DR"));
        // A `/DR` name an earlier source holds takes `_<n>`, in every category, until neither side holds it: (category, old, new).
        let mut clashes: Vec<(Vec<u8>, Vec<u8>, Vec<u8>)> = Vec::new();
        for (category, sub) in dr.iter().flat_map(|d| d.entries()) {
            let (Some(sub), Some(held)) = (resolve(&file, &sub), form.dr.get(&category[..])) else { continue };
            let held = |name: &[u8]| held.iter().any(|(h, _)| h == name);
            for name in sub.keys().filter(|k| held(&k[..])) {
                let mut new = name.to_vec();
                while held(&new) || sub.contains_key(&new[..]) {
                    new.extend_from_slice(format!("_{n}").as_bytes());
                }
                clashes.push((category.to_vec(), name.to_vec(), new));
            }
        }
        // A `/DA` string names fonts alone.
        let renames = clashes.iter().filter(|(category, ..)| category == b"Font").map(|(_, old, new)| (old.clone(), new.clone())).collect();
        let hooks = GraftHooks {
            struct_parent_offset: offset,
            da: acro.as_ref().and_then(|a| a.get::<PdfString<'_>>(b"DA")).map(|s| s.as_bytes().to_vec()),
            q: acro.as_ref().and_then(|a| a.get::<i32>(b"Q")),
            renames,
            unsigned: Default::default(),
        };
        let mut graft = Graft::new(&file, Box::new(|| next.bump()), pages_id, hooks.clone());

        // The root: the fragment stands for the StructTreeRoot and for its one `Document`, whose kids become the fragment's.
        let fragment = graft.fresh();
        let root = catalog.get::<Dict<'_>>(b"StructTreeRoot");
        let mut kids_of = None;
        let mut lang = None;
        if let Some(root) = &root {
            if let Some(r) = catalog.get_ref(b"StructTreeRoot") {
                graft.preset(r, fragment);
            }
            let top = items(&file, root, b"K");
            let document = match top.as_slice() {
                [MaybeRef::Ref(r)] => file.xref().get::<Dict<'_>>((*r).into()).filter(|d| d.get::<Name<'_>>(b"S").is_some_and(|s| &s[..] == b"Document")).map(|d| (*r, d)),
                _ => None,
            };
            kids_of = Some(match document {
                Some((r, d)) => {
                    graft.preset(r, fragment);
                    lang = d.get::<PdfString<'_>>(b"Lang").map(|s| s.as_bytes().to_vec());
                    items(&file, &d, b"K")
                }
                None => top,
            });
        }
        lang = lang.or_else(|| catalog.get::<PdfString<'_>>(b"Lang").map(|s| s.as_bytes().to_vec()));

        // The bookmark's object, so the source's outline hangs from it.
        let entry = list.outline.iter().position(|o| o.element.0 as usize == element);
        let mut bookmark = entry.map(|e| (e, graft.fresh(), None));
        if let (Some((_, host, nested)), Some(outlines)) = (&mut bookmark, catalog.get::<Dict<'_>>(b"Outlines"))
            && let (Some(first), Some(last)) = (outlines.get_ref(b"First"), outlines.get_ref(b"Last"))
        {
            if let Some(r) = catalog.get_ref(b"Outlines") {
                graft.preset(r, *host);
            }
            let count = outlines.get::<i32>(b"Count").filter(|&c| c > 0).unwrap_or_else(|| -top_level(&file, first));
            *nested = Some((graft.map(first), graft.map(last), count));
        }

        // The pages, mapped before any is written, so every reference to one is the host's page.
        let pages = file.pages();
        let mut refs = Vec::with_capacity(pages.len());
        for page in pages.iter() {
            let id = graft.fresh();
            if let Some(o) = page.raw().obj_id() {
                graft.preset(ObjRef::new(o.obj_number, o.gen_number), id);
            }
            refs.push(id);
        }
        for (page, &id) in pages.iter().zip(&refs) {
            graft.page(page, id);
        }

        let mut kids = Vec::new();
        for kid in kids_of.unwrap_or_default() {
            match kid {
                MaybeRef::Ref(r) => kids.push(graft.map(r)),
                MaybeRef::NotRef(Object::Dict(_)) => kids.push(graft.indirect(&kid)),
                MaybeRef::NotRef(_) => return Err(Refusal::new(format!("caster: the structure tree of the appended document {url} marks content on its root element; a grafted tree hangs from its elements"))),
            }
        }

        let mut parent_tree = Vec::new();
        let mut ids = Vec::new();
        let mut role_map = Vec::new();
        let mut class_map = Vec::new();
        let mut namespaces = Vec::new();
        let mut next_key = 0;
        if let Some(root) = &root {
            let mut entries = Vec::new();
            if let Some(tree) = root.get::<Dict<'_>>(b"ParentTree") {
                nums(&tree, &mut entries, 0);
            }
            entries.sort_by_key(|(k, _)| *k);
            next_key = root.get::<i32>(b"ParentTreeNextKey").unwrap_or(0).max(entries.last().map_or(0, |(k, _)| k + 1));
            for (key, value) in &entries {
                parent_tree.push((key + offset, graft.indirect(value)));
            }
            let mut named = Vec::new();
            if let Some(tree) = root.get::<Dict<'_>>(b"IDTree") {
                names(&tree, &mut named, 0);
            }
            ids = named.iter().map(|(k, v)| (k.clone(), graft.indirect(v))).collect();
            if let Some(map) = root.get::<Dict<'_>>(b"RoleMap") {
                role_map = map.entries().filter_map(|(k, v)| match v {
                    MaybeRef::NotRef(Object::Name(m)) => Some((k.to_vec(), m.to_vec())),
                    _ => None,
                }).collect();
            }
            if let Some(map) = root.get::<Dict<'_>>(b"ClassMap") {
                class_map = map.entries().map(|(k, v)| (k.to_vec(), graft.indirect(&v))).collect();
            }
            if let Some(array) = root.get::<Array<'_>>(b"Namespaces") {
                namespaces = array.raw_iter().map(|v| graft.indirect(&v)).collect();
            }
        }

        if let Some(acro) = &acro {
            form.any = true;
            for (key, into) in [(b"Fields".as_slice(), &mut form.fields), (b"CO".as_slice(), &mut form.co)] {
                if let Some(array) = acro.get::<Array<'_>>(key) {
                    into.extend(array.raw_iter().map(|v| graft.indirect(&v)));
                }
            }
            form.sig_flags |= acro.get::<i32>(b"SigFlags").unwrap_or(0);
            if let Some(dr) = &dr {
                for (category, sub) in dr.entries() {
                    let Some(sub) = resolve(&file, &sub) else { continue };
                    let into = form.dr.entry(category.to_vec()).or_default();
                    for (name, value) in sub.entries() {
                        let name = clashes.iter().find(|(c, old, _)| c[..] == category[..] && old[..] == name[..]).map_or_else(|| name.to_vec(), |(.., new)| new.clone());
                        into.push((name, graft.indirect(&value)));
                    }
                }
            }
        }
        let mut dests = Vec::new();
        if let Some(tree) = catalog.get::<Dict<'_>>(b"Names").and_then(|n| n.get::<Dict<'_>>(b"Dests")) {
            names(&tree, &mut dests, 0);
        }
        if let Some(old) = catalog.get::<Dict<'_>>(b"Dests") {
            dests.extend(old.entries().map(|(k, v)| (k.to_vec(), v)));
        }
        for (key, value) in &dests {
            let id = graft.indirect(value);
            form.dests.push((key.clone(), id));
        }

        pdf.extend(&graft.finish());
        // A signed source, its signatures unsigned in the copy: the original carried whole, where they still verify, as the fragment's associated file, its relationship `Source` (second round, 2026-12-17).
        let attachment = (hooks.unsigned.get() > 0).then(|| {
            let name = url.split(['?', '#']).next().unwrap_or_default().rsplit('/').next().filter(|n| !n.is_empty()).unwrap_or("appended.pdf").to_owned();
            let (spec, file) = (next.bump(), next.bump());
            let bytes = &blobs[&source.blob];
            pdf.embedded_file(file, bytes).subtype(pdf_writer::Name(b"application/pdf")).params().size(bytes.len() as i32);
            // Its `/Desc`, which PDF/UA-2 8.14.1 asks of an attachment, in the author's words: the object's alt, its bookmark's title, which a PDF/UA claim requires; the file name where there is none.
            let desc = entry.map_or_else(|| name.clone(), |e| list.outline[e].title.lossy());
            pdf.file_spec(spec).path(Str(name.as_bytes())).unic_file(TextStr(&name)).description(TextStr(&desc)).embedded_file_with_unicode(file).association_kind(AssociationKind::Source);
            (name, spec)
        });
        grafted.push(Grafted { element, fragment, pages: refs, kids, lang, parent_tree, next_key: offset + next_key, ids, role_map, class_map, namespaces, bookmark, attachment });
        offset += next_key;
    }
    form.dests.sort_by(|a, b| a.0.cmp(&b.0));
    form.dests.dedup_by(|a, b| a.0 == b.0);
    Ok((grafted, form))
}

/// A dictionary entry as a list: an array's items, or the one value.
fn items<'a>(file: &'a Source, dict: &Dict<'a>, key: &[u8]) -> Vec<MaybeRef<Object<'a>>> {
    match dict.get_raw::<Object<'_>>(key) {
        Some(MaybeRef::NotRef(Object::Array(a))) => a.raw_iter().collect(),
        Some(MaybeRef::Ref(r)) => match file.xref().get::<Object<'_>>(r.into()) {
            Some(Object::Array(a)) => a.raw_iter().collect(),
            _ => vec![MaybeRef::Ref(r)],
        },
        Some(other) => vec![other],
        None => vec![],
    }
}

/// A value as a dictionary, through its reference.
fn resolve<'a>(file: &'a Source, value: &MaybeRef<Object<'a>>) -> Option<Dict<'a>> {
    match value {
        MaybeRef::NotRef(Object::Dict(d)) => Some(d.clone()),
        MaybeRef::Ref(r) => file.xref().get::<Dict<'_>>((*r).into()),
        _ => None,
    }
}

/// The outline items at the top of a source's outline, counted along `/Next`.
fn top_level(file: &Source, first: ObjRef) -> i32 {
    let mut at = file.xref().get::<Dict<'_>>(first.into());
    let mut n = 0;
    // ponytail: 10 000 siblings, a cycle's guard; no real outline is longer.
    while let Some(item) = at.filter(|_| n < 10_000) {
        n += 1;
        at = item.get::<Dict<'_>>(b"Next");
    }
    n
}

/// A number tree's entries, its `/Kids` flattened (ISO 32000-2 §7.9.7).
fn nums<'a>(tree: &Dict<'a>, out: &mut Vec<(i32, MaybeRef<Object<'a>>)>, depth: usize) {
    if let Some(array) = tree.get::<Array<'_>>(b"Nums") {
        let mut it = array.raw_iter();
        while let (Some(k), Some(v)) = (it.next(), it.next()) {
            if let MaybeRef::NotRef(Object::Number(k)) = k {
                out.push((k.as_f64() as i32, v));
            }
        }
    }
    // ponytail: 32 levels, a cycle's guard; no real tree is deeper.
    if depth < 32 && let Some(kids) = tree.get::<Array<'_>>(b"Kids") {
        for kid in kids.iter::<Dict<'_>>() {
            nums(&kid, out, depth + 1);
        }
    }
}

/// A name tree's entries, its `/Kids` flattened (ISO 32000-2 §7.9.6).
fn names<'a>(tree: &Dict<'a>, out: &mut Vec<(Vec<u8>, MaybeRef<Object<'a>>)>, depth: usize) {
    if let Some(array) = tree.get::<Array<'_>>(b"Names") {
        let mut it = array.raw_iter();
        while let (Some(k), Some(v)) = (it.next(), it.next()) {
            if let MaybeRef::NotRef(Object::String(k)) = k {
                out.push((k.as_bytes().to_vec(), v));
            }
        }
    }
    if depth < 32 && let Some(kids) = tree.get::<Array<'_>>(b"Kids") {
        for kid in kids.iter::<Dict<'_>>() {
            names(&kid, out, depth + 1);
        }
    }
}
