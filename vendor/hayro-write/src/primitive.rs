use crate::ExtractionContext;
use hayro_syntax::object;
use hayro_syntax::object::dict::keys::{
    AF, LAST_MODIFIED, LENGTH, METADATA, OC, OPI, PIECE_INFO, PT_DATA, REF, STRUCT_PARENT,
    STRUCT_PARENTS,
};
use hayro_syntax::object::{MaybeRef, Null, Number, ObjectIdentifier, Stream};
use hayro_syntax::object::{Object, array, dict};
use pdf_writer::{Chunk, Dict, Obj, Ref};
use std::collections::HashSet;
use std::ops::Deref;
use std::ops::DerefMut;
use std::sync::LazyLock;

static IGNORE_KEYS: LazyLock<HashSet<&'static [u8]>> = LazyLock::new(|| {
    let mut m = HashSet::new();

    m.insert(METADATA);
    m.insert(STRUCT_PARENT);
    m.insert(OC);
    m.insert(AF);
    m.insert(PT_DATA);
    m.insert(REF);
    m.insert(LAST_MODIFIED);
    m.insert(PIECE_INFO);
    m.insert(STRUCT_PARENTS);
    m.insert(OPI);

    m
});

pub(crate) trait WriteDirect {
    fn write_direct(&self, obj: Obj<'_>, _: &mut ExtractionContext<'_>);
}

impl WriteDirect for object::ObjRef {
    fn write_direct(&self, obj: Obj<'_>, ctx: &mut ExtractionContext<'_>) {
        // Check whether the object is actually valid/exists. Otherwise, we need to write a null
        // object instead. If we don't, we might end up with dangling object references that
        // don't actually exist in the PDF chunk, which will lead to a panic in krilla when renumbering.
        let valid = *ctx.valid_ref_cache.entry(*self).or_insert_with(|| {
            let id = ObjectIdentifier::new(self.obj_number, self.gen_number);
            ctx.pdf.xref().get::<Object<'_>>(id).is_some()
        });

        if valid {
            ctx.to_visit_refs.push(*self);
            let mapped_ref = ctx.map_ref(*self);
            obj.primitive(mapped_ref);
        } else {
            obj.primitive(pdf_writer::Null);
        }
    }
}

impl WriteDirect for Number {
    fn write_direct(&self, obj: Obj<'_>, _: &mut ExtractionContext<'_>) {
        let float_num = self.as_f64();

        if float_num.fract() == 0.0 {
            obj.primitive(float_num as i32);
        } else {
            obj.primitive(float_num as f32);
        }
    }
}

impl WriteDirect for bool {
    fn write_direct(&self, obj: Obj<'_>, _: &mut ExtractionContext<'_>) {
        obj.primitive(self);
    }
}

impl WriteDirect for Null {
    fn write_direct(&self, obj: Obj<'_>, _: &mut ExtractionContext<'_>) {
        obj.primitive(pdf_writer::Null);
    }
}

impl WriteDirect for object::String<'_> {
    fn write_direct(&self, obj: Obj<'_>, _: &mut ExtractionContext<'_>) {
        obj.primitive(pdf_writer::Str(self.as_ref()));
    }
}

impl WriteDirect for object::Name<'_> {
    fn write_direct(&self, obj: Obj<'_>, _: &mut ExtractionContext<'_>) {
        obj.primitive(pdf_writer::Name(self.deref()));
    }
}

impl WriteDirect for object::Array<'_> {
    fn write_direct(&self, obj: Obj<'_>, ctx: &mut ExtractionContext<'_>) {
        let mut arr = obj.array();
        for item in self.raw_iter() {
            let obj = arr.push();
            item.write_direct(obj, ctx);
        }
    }
}

impl<T: WriteDirect> WriteDirect for MaybeRef<T> {
    fn write_direct(&self, obj: Obj<'_>, ctx: &mut ExtractionContext<'_>) {
        match self {
            Self::Ref(r) => r.write_direct(obj, ctx),
            Self::NotRef(o) => o.write_direct(obj, ctx),
        }
    }
}

fn write_dict(
    hayro_dict: &dict::Dict<'_>,
    pdf_dict: &mut Dict<'_>,
    ctx: &mut ExtractionContext<'_>,
    is_stream: bool,
) {
    // forme: a stream's `/Ref` is a reference XObject's and not a structure element's, so a graft drops it too.
    write_dict_except(hayro_dict, pdf_dict, ctx, if is_stream { &[LENGTH, REF] } else { &[] });
}

/// forme: `write_dict` with the keys `skip` left out, and, under a graft, `/StructParent(s)` moved rather than dropped, `/Ref` and `/AF` kept, a widget given a `/Contents` from its `/TU` and a field a `/TU` from its widget's `/Contents`, a signed signature field unsigned, and a top-level field the form's `/DA` and `/Q`.
pub(crate) fn write_dict_except(
    hayro_dict: &dict::Dict<'_>,
    pdf_dict: &mut Dict<'_>,
    ctx: &mut ExtractionContext<'_>,
    skip: &[&[u8]],
) {
    let graft = ctx.graft.clone();
    let widget = hayro_dict.get::<object::Name<'_>>(b"Subtype".as_slice()).is_some_and(|s| s.deref() == b"Widget");
    // A signature field's /FT and /V, looked up its /Parent chain: a signed one arrives unsigned (second round, 2026-12-17), since its /V is a hash over the source's bytes that cannot survive the copy, and its widget drawn empty; the signed original travels whole as the fragment's attachment.
    let (mut sig, mut signed) = (false, false);
    if graft.is_some() && (widget || hayro_dict.contains_key(b"V".as_slice())) {
        let mut field = Some(hayro_dict.clone());
        // ponytail: 32 levels of field tree, a cycle's guard; no real form is deeper.
        for _ in 0..32 {
            let Some(at) = field else { break };
            sig |= at.get::<object::Name<'_>>(b"FT".as_slice()).is_some_and(|n| n.deref() == b"Sig");
            signed |= at.contains_key(b"V".as_slice());
            field = at.get::<dict::Dict<'_>>(b"Parent".as_slice());
        }
    }
    let unsign = sig && signed;
    if let Some(hooks) = graft.as_ref().filter(|_| unsign && hayro_dict.contains_key(b"V".as_slice())) {
        hooks.unsigned.set(hooks.unsigned.get() + 1);
    }
    for (name, val) in hayro_dict.entries() {
        if skip.contains(&name.deref()) || (unsign && (name.deref() == b"V" || (widget && name.deref() == b"AP"))) {
            continue;
        }
        if let Some(hooks) = &graft
            && (name.deref() == STRUCT_PARENT || name.deref() == STRUCT_PARENTS)
        {
            if let Some(key) = hayro_dict.get::<i32>(name.deref()) {
                pdf_dict.pair(pdf_writer::Name(name.deref()), key + hooks.struct_parent_offset);
            }
            continue;
        }

        if let Some(hooks) = graft.as_ref().filter(|h| !h.renames.is_empty())
            && name.deref() == b"DA"
            && let Some(da) = hayro_dict.get::<object::String<'_>>(b"DA".as_slice())
        {
            pdf_dict.pair(pdf_writer::Name(b"DA"), pdf_writer::Str(&hooks.renamed(da.as_bytes())));
            continue;
        }

        // A graft keeps what ties its tree together: an element's `/Ref` and an object's associated files.
        let kept = graft.is_some() && (name.deref() == REF || name.deref() == AF);
        if kept || !IGNORE_KEYS.contains(name.deref()) {
            val.write_direct(pdf_dict.insert(pdf_writer::Name(name.deref())), ctx);
        }
    }
    let Some(hooks) = graft else { return };
    // A field's /TU from its widget's /Contents, its own or its first widget kid's (second round, 2026-12-17): PDF/UA-1 asks a field for a /TU (veraPDF `ua1` 7.18.1-3) where PDF/UA-2 takes either.
    if hayro_dict.contains_key(b"T".as_slice()) && !hayro_dict.contains_key(b"TU".as_slice()) {
        let kid = || hayro_dict.get::<object::Array<'_>>(b"Kids".as_slice())?.iter::<dict::Dict<'_>>().filter(|d| !d.contains_key(b"T".as_slice())).find_map(|d| d.get::<object::String<'_>>(b"Contents".as_slice()));
        if let Some(contents) = hayro_dict.get::<object::String<'_>>(b"Contents".as_slice()).or_else(kid) {
            pdf_dict.pair(pdf_writer::Name(b"TU"), pdf_writer::Str(contents.as_bytes()));
        }
    }
    // A widget's /Contents from its field's /TU (ISO 14289-2, 8.9.4.2 asks a widget for one or the other), the nearest /TU up its /Parent chain.
    if widget && !hayro_dict.contains_key(b"Contents".as_slice()) {
        let mut field = Some(hayro_dict.clone());
        // ponytail: 32 levels of field tree, a cycle's guard; no real form is deeper.
        for _ in 0..32 {
            let Some(at) = field else { break };
            if let Some(tu) = at.get::<object::String<'_>>(b"TU".as_slice()) {
                pdf_dict.pair(pdf_writer::Name(b"Contents"), pdf_writer::Str(tu.as_bytes()));
                break;
            }
            field = at.get::<dict::Dict<'_>>(b"Parent".as_slice());
        }
    }
    // An unsigned signature widget with no appearance gets an empty one the size of its /Rect (ruled 2026-12-17): the normal state of a form filled to be signed, and PDF 2.0 asks every widget for an /AP. A signed one, unsigned above, likewise (second round).
    if widget && sig && (unsign || !hayro_dict.contains_key(b"AP".as_slice())) {
        let rect: Vec<f32> = hayro_dict.get::<object::Array<'_>>(b"Rect".as_slice()).map(|a| a.iter::<f32>().collect()).unwrap_or_default();
        if rect.len() == 4 {
            let id = ctx.new_ref();
            let mut chunk = Chunk::with_settings(ctx.chunk_settings);
            chunk.form_xobject(id, &[]).bbox(pdf_writer::Rect::new(0.0, 0.0, (rect[2] - rect[0]).abs(), (rect[3] - rect[1]).abs()));
            ctx.chunks.push(chunk);
            pdf_dict.insert(pdf_writer::Name(b"AP")).dict().pair(pdf_writer::Name(b"N"), id);
        }
    }
    // A top-level field: a widget or a field (`/FT`, or `/T` over `/Kids`) with no `/Parent`; its own `/DA` and `/Q` are the inherited ones' last stop.
    let field = widget || hayro_dict.contains_key(b"FT".as_slice()) || (hayro_dict.contains_key(b"T".as_slice()) && hayro_dict.contains_key(b"Kids".as_slice()));
    let top_field = field && !hayro_dict.contains_key(b"Parent".as_slice());
    if top_field {
        if let Some(da) = hooks.da.as_ref().filter(|_| !hayro_dict.contains_key(b"DA".as_slice())) {
            pdf_dict.pair(pdf_writer::Name(b"DA"), pdf_writer::Str(&hooks.renamed(da)));
        }
        if let Some(q) = hooks.q.filter(|_| !hayro_dict.contains_key(b"Q".as_slice())) {
            pdf_dict.pair(pdf_writer::Name(b"Q"), q);
        }
    }
}

impl WriteDirect for object::Dict<'_> {
    fn write_direct(&self, obj: Obj<'_>, ctx: &mut ExtractionContext<'_>) {
        let mut dict = obj.dict();

        write_dict(self, &mut dict, ctx, false);
    }
}

impl WriteDirect for Object<'_> {
    fn write_direct(&self, obj: Obj<'_>, ctx: &mut ExtractionContext<'_>) {
        match self {
            Object::Null(n) => n.write_direct(obj, ctx),
            Object::Boolean(b) => b.write_direct(obj, ctx),
            Object::Number(n) => n.write_direct(obj, ctx),
            Object::String(s) => s.write_direct(obj, ctx),
            Object::Name(n) => n.write_direct(obj, ctx),
            Object::Dict(d) => d.write_direct(obj, ctx),
            Object::Array(a) => a.write_direct(obj, ctx),
            Object::Stream(_) => unreachable!(),
        }
    }
}

pub(crate) trait WriteIndirect {
    fn write_indirect(&self, chunk: &mut Chunk, id: Ref, ctx: &mut ExtractionContext<'_>);
}

macro_rules! write_indirect {
    ($name:ty) => {
        impl WriteIndirect for $name {
            fn write_indirect(&self, chunk: &mut Chunk, id: Ref, ctx: &mut ExtractionContext<'_>) {
                self.write_direct(chunk.indirect(id), ctx);
            }
        }
    };
}

write_indirect!(Null);
write_indirect!(bool);
write_indirect!(Number);
write_indirect!(object::String<'_>);
write_indirect!(object::Name<'_>);
write_indirect!(dict::Dict<'_>);
write_indirect!(array::Array<'_>);

impl WriteIndirect for Stream<'_> {
    fn write_indirect(&self, chunk: &mut Chunk, id: Ref, ctx: &mut ExtractionContext<'_>) {
        // TODO: Handle `Crypt` filter
        let data = self.raw_data();
        let mut obj = chunk.stream(id, &data);
        write_dict(self.dict(), obj.deref_mut(), ctx, true);
    }
}

impl WriteIndirect for Object<'_> {
    fn write_indirect(&self, chunk: &mut Chunk, id: Ref, ctx: &mut ExtractionContext<'_>) {
        match self {
            Object::Null(n) => n.write_indirect(chunk, id, ctx),
            Object::Boolean(b) => b.write_indirect(chunk, id, ctx),
            Object::Number(n) => n.write_indirect(chunk, id, ctx),
            Object::String(s) => s.write_indirect(chunk, id, ctx),
            Object::Name(n) => n.write_indirect(chunk, id, ctx),
            Object::Dict(d) => d.write_indirect(chunk, id, ctx),
            Object::Array(a) => a.write_indirect(chunk, id, ctx),
            Object::Stream(s) => s.write_indirect(chunk, id, ctx),
        }
    }
}
