fn move_memory(slug, to, dry_run, project) {
    // The browser UI's "Move": a project memory becomes global (to "global", `project` the
    // project it is in) or a global memory becomes one of `project` (to "project"). The project
    // is part of a memory's id, so the memory is written again under its new id (properties and
    // edges copied, as merge_project does) and the old vertex dropped. Links that cannot hold in
    // the new scope are left out and named: narrows (project -> global) of a memory that becomes
    // global, a conflict between scopes (conflicts exist within one scope), a narrows that would
    // join two memories of one project, and anything of another project for a memory that
    // becomes a project's. An imported memory is detached from its file (edited_from), as an edit
    // here detaches it: a later import of that file keeps the moved memory (remember).
    // dry_run: only what would happen.
    if project == "" { return #{error: "a move needs the project: the one the memory is in, or the one it moves to"}; }
    if to != "global" && to != "project" { return #{error: "to is global or project"}; }
    let from = if to == "global" { "memory:" + slug + "@" + project } else { "memory:" + slug };
    let target = if to == "global" { "memory:" + slug } else { "memory:" + slug + "@" + project };
    if g.v(from).has_label("memory").count().next() == 0 {
        return #{error: if to == "global" { "no memory " + slug + " in this project" } else { "no global memory " + slug }};
    }
    if g.v(target).count().next() > 0 {
        return #{error: (if to == "global" { "a global memory " + slug + " exists already" } else { "this project has a memory " + slug + " already" })
                 + ": edit or forget one of the two first; nothing was moved"};
    }
    let keys = ["name", "kind", "summary", "body", "embed_text", "origin", "visibility", "source",
                "updated_at", "why", "how_to_apply", "title", "hook", "index_order", "pinned", "order",
                "imported_at", "unchecked", "edited_from"];
    let ekeys = ["origin", "source", "visibility", "at", "decision", "actions", "last_at", "count"];
    // Every edge of the memory, both ways; one that cannot hold in the new scope is left out.
    // (Edge properties in two parts: a projection takes a few keys only.)
    let props = __.project("origin", "source", "visibility", "at", "decision")
        .by(__.values("origin").fold()).by(__.values("source").fold()).by(__.values("visibility").fold())
        .by(__.values("at").fold()).by(__.values("decision").fold());
    let wrote = __.project("actions", "last_at", "count")
        .by(__.values("actions").fold()).by(__.values("last_at").fold()).by(__.values("count").fold());
    let all = [];
    for e in g.v(from).out_e().project("l", "other", "p", "w").by(T.label).by(__.in_v().id()).by(props).by(wrote)
        .to_list() { e.out = true; all.push(e); }
    for e in g.v(from).in_e().project("l", "other", "p", "w").by(T.label).by(__.out_v().id()).by(props).by(wrote)
        .to_list() { e.out = false; all.push(e); }
    let edges = [];
    let dropped = [];
    for e in all {
        let theirs = g.v(e.other).values("project").to_list();
        let other_project = if theirs.len() > 0 { theirs[0] } else { "" };
        let reason = "";
        if to == "project" && other_project != "" && other_project != project { reason = "it belongs to another project"; }
        else if e.l == "narrows" && to == "global" { reason = "only a project memory narrows a global one"; }
        else if e.l == "narrows" && !e.out && other_project != "" { reason = "both are memories of this project now"; }
        else if e.l == "conflicts_with" && (if other_project == "" { "global" } else { "project" }) != to { reason = "a project memory and a global one do not conflict"; }
        if reason == "" { edges.push(e); }
        else { dropped.push(#{label: e.l, other: g.v(e.other).coalesce(__.values("name"), __.id().as_string()).next(), why: reason}); }
    }
    let file = "";
    if g.v(from).has("imported_at").count().next() > 0 { file = g.v(from).values("source").next(); }
    let out = #{slug: slug, from: if to == "global" { "project" } else { "global" }, to: to, links_kept: edges.len(), links_dropped: dropped};
    if file != "" {
        out.detached_from = file;
        out.note = "It was imported from " + file + ": it is detached from that file, which keeps its text; a later change of the file no longer changes this memory.";
    }
    if dry_run { out.dry_run = true; return out; }
    let p = #{};
    for k in keys {
        let v = g.v(from).values(k).to_list();
        if v.len() > 0 { p[k] = v[0]; }
    }
    if to == "project" { p.project = project; }
    if file != "" {
        p.edited_from = file;
        p.source = "ui";
        p.remove("imported_at");
        p.remove("unchecked");
    }
    g.merge_v(#{"T.id": target, "T.label": "memory"}).option(Merge.onCreate, p).iterate();
    for e in edges {
        let ep = #{};
        for k in ekeys {
            let v = if e.p.contains(k) { e.p[k] } else { e.w[k] };
            if v.len() > 0 { ep[k] = v[0]; }
        }
        if e.out {
            g.merge_e(#{"T.label": e.l, "Direction.OUT": target, "Direction.IN": e.other}).option(Merge.onCreate, ep).iterate();
        } else {
            g.merge_e(#{"T.label": e.l, "Direction.OUT": e.other, "Direction.IN": target}).option(Merge.onCreate, ep).iterate();
        }
    }
    g.v(from).drop().iterate();
    out
}
