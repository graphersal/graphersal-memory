fn set_link(slug, other, label, remove, instead, scope, other_scope, project) {
    // The browser UI's link editing (the Graph tab): add (or with remove: true take away) the
    // link `label` from the memory `slug` to `other`: relates_to, supersedes (slug replaces
    // other), narrows (a project memory narrows a global one) or conflicts_with (within one
    // scope). `instead`: a label whose links between the two (either way) go first, so a link
    // changes its kind or turns around in one unit. scope / other_scope ("project" | "global";
    // "" = this project's memory first, then the global one) say which memory a slug names when
    // both exist. The decisions write what settle writes: a replaced memory's open conflicts end,
    // a decision between two ends their conflict, the memory counts as checked.
    let labels = ["relates_to", "supersedes", "narrows", "conflicts_with"];
    if !labels.contains(label) { return #{error: "label is one of relates_to, supersedes, narrows, conflicts_with"}; }
    if instead != "" && !labels.contains(instead) { return #{error: "instead is one of relates_to, supersedes, narrows, conflicts_with"}; }
    let ids = [];
    for pair in [[slug, scope], [other, other_scope]] {
        let s = pair[0];
        let sc = pair[1];
        let id = "";
        if sc != "global" && project != "" && g.v("memory:" + s + "@" + project).has_label("memory").count().next() > 0 { id = "memory:" + s + "@" + project; }
        else if sc != "project" && g.v("memory:" + s).has_label("memory").count().next() > 0 { id = "memory:" + s; }
        if id == "" {
            return #{error: "no " + (if sc == "global" { "global " } else if sc == "project" { "project " } else { "" }) + "memory " + s
                     + (if sc == "global" { "" } else { " in this project" + (if sc == "" { " or the global memory" } else { "" }) }) + "; nothing was linked"};
        }
        ids.push(id);
    }
    let a = ids[0];
    let b = ids[1];
    if a == b { return #{error: "link a memory to another one, not itself"}; }
    let a_scope = if a.contains("@") { "project" } else { "global" };
    let b_scope = if b.contains("@") { "project" } else { "global" };
    let out = #{slug: slug, other: other, label: label};
    if remove {
        let gone = g.v(a).out_e(label).filter(__.in_v().has_id(b)).count().next();
        if label == "conflicts_with" { gone += g.v(b).out_e(label).filter(__.in_v().has_id(a)).count().next(); }
        if gone == 0 { return #{error: "there is no " + label + " link from " + slug + " to " + other}; }
        g.v(a).out_e(label).filter(__.in_v().has_id(b)).drop().iterate();
        if label == "conflicts_with" { g.v(b).out_e(label).filter(__.in_v().has_id(a)).drop().iterate(); }
        out.removed = gone;
        return out;
    }
    // The rules settle keeps, checked before anything is written.
    if label == "narrows" && (a_scope != "project" || b_scope != "global") {
        return #{error: "narrows links a project memory to the global memory it narrows"};
    }
    if label == "conflicts_with" && a_scope != b_scope {
        return #{error: "a project memory and a global one do not conflict: the project's holds in its project; link them with narrows"};
    }
    if label == "supersedes" && instead != "supersedes" && g.v(b).out_e("supersedes").filter(__.in_v().has_id(a)).count().next() > 0 {
        return #{error: other + " replaces " + slug + " already: turn that link around instead"};
    }
    if instead != "" {
        g.v(a).out_e(instead).filter(__.in_v().has_id(b)).drop().iterate();
        g.v(b).out_e(instead).filter(__.in_v().has_id(a)).drop().iterate();
        out.instead = instead;
    }
    let now = g.gql("RETURN CURRENT_TIMESTAMP AS t").next()["t"];
    let e = #{origin: "curated", source: "derived", visibility: "private"};
    if label != "relates_to" { e.at = now; }
    if label == "conflicts_with" {
        if g.v(b).out_e(label).filter(__.in_v().has_id(a)).count().next() == 0 {
            g.merge_e(#{"T.label": label, "Direction.OUT": a, "Direction.IN": b}).option(Merge.onCreate, e).iterate();
        }
    } else {
        g.merge_e(#{"T.label": label, "Direction.OUT": a, "Direction.IN": b}).option(Merge.onCreate, e).iterate();
    }
    if label == "supersedes" || label == "narrows" {
        // A decision between the two ends their open conflict.
        g.v(a).out_e("conflicts_with").filter(__.in_v().has_id(b)).drop().iterate();
        g.v(b).out_e("conflicts_with").filter(__.in_v().has_id(a)).drop().iterate();
    }
    if label == "supersedes" {
        // A replaced memory is settled: its open conflicts end with it.
        g.v(b).both_e("conflicts_with").drop().iterate();
        g.v(b).properties("unchecked").drop().iterate();
        if g.v(b).has("imported_at").count().next() > 0 {
            out.edit_files = [#{slug: other, file: g.v(b).values("source").next()}];
            out.note = "The replaced memory came from this file: edit or delete it too, or the old rule stays in what the harness loads from there.";
        }
    }
    if label != "relates_to" { g.v(a).properties("unchecked").drop().iterate(); }
    out
}
