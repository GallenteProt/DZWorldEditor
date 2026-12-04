//! Merging generated roads: each road and each junction on its own.
//!
//! The three networks are first brought to the same parts: a road one person put a junction on
//! is cut there in the others too. Then the parts merge field by field, so a new road type and a
//! new arrow both stay, and two people can join side roads to one road. What both changed
//! differently is asked once for a whole road, from junction to junction, or for a junction.
use super::{Choice, ConflictKind};
use crate::road_net::{NetEdge, NetNode, RoadNet};
use serde::{de::DeserializeOwned, Serialize};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

/// The network as it is compared and sent: in one order, without the counter of new ids, which
/// everyone has their own of.
pub fn plain(net: &RoadNet) -> RoadNet {
    let mut n = RoadNet {
        nodes: net.nodes.clone(),
        edges: net.edges.clone(),
        next_id: 0,
        custom_markings: net.custom_markings.clone(),
        custom_entry_lines: net.custom_entry_lines.clone(),
        custom_signs: net.custom_signs.clone(),
    };
    n.nodes.sort_by_key(|n| n.id);
    n.edges.sort_by_key(|e| e.id);
    n
}

/// The name of a road where it is listed: what people work on at the same time has long ids.
pub fn name(family: &str, id: u64) -> String {
    format!("{family} {}", if id < 10_000 { id } else { id % 10_000 })
}

/// The road each part belongs to, by the lowest id of its parts: from junction to junction.
fn groups(net: &RoadNet) -> HashMap<u64, u64> {
    let at = at_nodes(net);
    let ends: HashMap<u64, [u64; 2]> = net.edges.iter().map(|e| (e.id, [e.a, e.b])).collect();
    let mut out: HashMap<u64, u64> = HashMap::new();
    for &first in ends.keys().collect::<BTreeSet<_>>() {
        if out.contains_key(&first) {
            continue;
        }
        let mut todo = vec![first];
        while let Some(e) = todo.pop() {
            if out.insert(e, first).is_none() {
                todo.extend(ends[&e].iter().filter(|n| at[n].len() == 2).flat_map(|n| &at[n]));
            }
        }
    }
    out
}

/// The roads at each node.
fn at_nodes(net: &RoadNet) -> HashMap<u64, Vec<u64>> {
    let mut at: HashMap<u64, Vec<u64>> = HashMap::new();
    for e in &net.edges {
        at.entry(e.a).or_default().push(e.id);
        at.entry(e.b).or_default().push(e.id);
    }
    at
}

/// Cuts the roads of the networks where any of them has a new node on a road of the first.
fn align(nets: &mut [RoadNet]) {
    /// The new nodes on a road, each with the id of the part that starts there.
    type Chain = Vec<(NetNode, u64)>;
    let base_nodes: HashMap<u64, [f32; 2]> = nets[0].nodes.iter().map(|n| (n.id, n.pos)).collect();
    let base_edges: HashSet<u64> = nets[0].edges.iter().map(|e| e.id).collect();
    let mut cuts: Vec<(NetEdge, Vec<Option<Chain>>)> = nets[0].edges.iter().map(|e| (e.clone(), vec![Some(Vec::new())])).collect();
    for net in &nets[1..] {
        let edges: HashMap<u64, &NetEdge> = net.edges.iter().map(|e| (e.id, e)).collect();
        let nodes: HashMap<u64, &NetNode> = net.nodes.iter().map(|n| (n.id, n)).collect();
        // New parts by the node they start at and the road they were cut from.
        let parts: HashMap<(u64, u64), &NetEdge> = net.edges.iter().filter(|e| !base_edges.contains(&e.id)).filter_map(|e| Some(((e.a, e.part_of?), e))).collect();
        for (e, chains) in &mut cuts {
            let follow = || {
                let mut at = edges.get(&e.id).filter(|x| x.a == e.a)?.b;
                let mut chain = Chain::new();
                while at != e.b {
                    if base_nodes.contains_key(&at) || chain.len() > parts.len() {
                        return None;
                    }
                    let next = parts.get(&(at, e.part_of.unwrap_or(e.id)))?;
                    chain.push(((*nodes.get(&at)?).clone(), next.id));
                    at = next.b;
                }
                Some(chain)
            };
            chains.push(follow());
        }
    }
    for (e, chains) in cuts {
        let (Some(a), Some(b)) = (base_nodes.get(&e.a), base_nodes.get(&e.b)) else { continue };
        let d = [b[0] - a[0], b[1] - a[1]];
        let along = |n: &NetNode| (n.pos[0] - a[0]) * d[0] + (n.pos[1] - a[1]) * d[1];
        // All the cuts in the order they lie in, each person's kept in theirs.
        let mut all = Chain::new();
        for c in chains.iter().flatten() {
            let mut from = 0;
            for (n, out) in c {
                let k = (from..all.len()).find(|&k| along(&all[k].0) > along(n)).unwrap_or(all.len());
                all.insert(k, (n.clone(), *out));
                from = k + 1;
            }
        }
        for (net, chain) in nets.iter_mut().zip(&chains) {
            let Some(chain) = chain else { continue };
            let mut part = e.id;
            for (n, out) in &all {
                if !chain.iter().any(|c| c.0.id == n.id) {
                    net.nodes.push(n.clone());
                    net.cut_edge(part, n.id, *out);
                }
                part = *out;
            }
        }
    }
}

/// Whether part `e` is not in `net` as it was, or a point that is only its road's was changed.
fn differs(e: &NetEdge, own: &HashMap<u64, &NetNode>, edges: &HashMap<u64, &NetEdge>, nodes: &HashMap<u64, &NetNode>) -> bool {
    edges.get(&e.id).is_none_or(|x| *x != e) || [e.a, e.b].iter().any(|n| matches!((own.get(n), nodes.get(n)), (Some(a), Some(b)) if a != b))
}

fn by_id(net: &RoadNet) -> (HashMap<u64, &NetEdge>, HashMap<u64, &NetNode>) {
    (net.edges.iter().map(|e| (e.id, e)).collect(), net.nodes.iter().map(|n| (n.id, n)).collect())
}

/// A road that changed between two networks.
pub struct ChangedRoad {
    pub id: u64,
    /// The parts of it that changed.
    pub parts: Vec<u64>,
    pub name: String,
    pub at: [f32; 2],
    pub removed: bool,
}

/// The roads of `before` that `now` changed or took away. A side road joined to one does not
/// change it. With `new`, also the ones that were not there.
pub fn changed(before: &RoadNet, now: &RoadNet, new: bool) -> Vec<ChangedRoad> {
    let mut nets = [before.clone(), now.clone()];
    align(&mut nets);
    let [before, now] = &nets;
    let mut out = BTreeMap::new();
    let mut find = |from: &RoadNet, to: &RoadNet, only_new: bool| {
        let ((_, from_nodes), (edges, nodes)) = (by_id(from), by_id(to));
        let groups = groups(from);
        for e in from.edges.iter().filter(|e| if only_new { !edges.contains_key(&e.id) } else { differs(e, &from_nodes, &edges, &nodes) }) {
            let id = groups[&e.id];
            let r = out.entry(id).or_insert_with(|| ChangedRoad { id, parts: Vec::new(), name: name(&e.family, id), at: middle(e, &from_nodes), removed: !only_new });
            r.parts.push(e.id);
            r.removed &= !edges.contains_key(&e.id);
        }
    };
    find(before, now, false);
    if new {
        find(now, before, true);
    }
    out.into_values().collect()
}

fn middle(e: &NetEdge, nodes: &HashMap<u64, &NetNode>) -> [f32; 2] {
    let p = |id| nodes.get(&id).map_or([0.0; 2], |n| n.pos);
    let (a, b) = (p(e.a), p(e.b));
    [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5]
}

/// Something both people changed: the road or junction `id`.
pub struct Question {
    pub id: u64,
    pub kind: ConflictKind,
    /// The name of the road; nothing for a junction.
    pub road: Option<String>,
    pub at: [f32; 2],
}

/// Each question asked once, and what was answered.
struct Asking<'a> {
    ask: &'a mut dyn FnMut(Question) -> Choice,
    answers: HashMap<u64, bool>,
}

impl Asking<'_> {
    fn theirs(&mut self, q: Question) -> bool {
        let id = q.id;
        *self.answers.entry(id).or_insert_with(|| (self.ask)(q) == Choice::Theirs)
    }
}

/// What `theirs` changed since `base`, taken into `mine`. `ask` gives whose version stays.
pub fn merge(base: &RoadNet, mine: &RoadNet, theirs: &RoadNet, ask: &mut dyn FnMut(Question) -> Choice) -> RoadNet {
    let mut nets = [plain(base), plain(mine), plain(theirs)];
    align(&mut nets);
    let [base, my, their] = &nets;
    let ((be, bn), (me, mn), (te, tn)) = (by_id(base), by_id(my), by_id(their));
    let groups = groups(base);
    let at = at_nodes(base);
    let own: HashMap<u64, &NetNode> = bn.iter().filter(|(id, _)| at.get(id).is_none_or(|l| l.len() <= 2)).map(|(id, n)| (*id, *n)).collect();
    let mut asking = Asking { ask, answers: HashMap::new() };
    let about = |e: &NetEdge, kind| {
        let id = groups.get(&e.id).copied().unwrap_or(e.id);
        let nodes = if bn.contains_key(&e.a) && bn.contains_key(&e.b) { &bn } else if mn.contains_key(&e.a) && mn.contains_key(&e.b) { &mn } else { &tn };
        Question { id, kind, road: Some(name(&e.family, id)), at: middle(e, nodes) }
    };

    // Roads one deleted and the other changed: asked first, as the answer goes for all of it.
    let mut answered: HashMap<u64, bool> = HashMap::new();
    for e in &base.edges {
        let (here, there) = (me.contains_key(&e.id), te.contains_key(&e.id));
        if here != there {
            let (edges, nodes, kind) = if here { (&me, &mn, ConflictKind::DeletedThere) } else { (&te, &tn, ConflictKind::DeletedHere) };
            if differs(e, &own, edges, nodes) {
                let theirs = asking.theirs(about(e, kind));
                answered.insert(groups[&e.id], theirs);
            }
        }
    }
    let mut out = RoadNet {
        next_id: mine.next_id,
        custom_markings: mine.custom_markings.clone(),
        custom_entry_lines: mine.custom_entry_lines.clone(),
        custom_signs: mine.custom_signs.clone(),
        ..Default::default()
    };
    for m in &theirs.custom_markings {
        if !out.custom_markings.iter().any(|x| x.source == m.source && x.name == m.name) {
            out.custom_markings.push(m.clone());
        }
    }
    for l in &theirs.custom_entry_lines {
        if !out.custom_entry_lines.iter().any(|x| x.id == l.id) {
            out.custom_entry_lines.push(l.clone());
        }
    }
    for s in &theirs.custom_signs {
        if !out.custom_signs.iter().any(|x| x.model.eq_ignore_ascii_case(&s.model)) {
            out.custom_signs.push(s.clone());
        }
    }
    let ids: BTreeSet<u64> = me.keys().chain(te.keys()).copied().collect();
    for id in ids {
        let was = be.get(&id).copied();
        match (me.get(&id).copied(), te.get(&id).copied()) {
            (Some(m), Some(t)) => out.edges.push(merge_one(was, m, t, || asking.theirs(about(m, ConflictKind::Changed)))),
            (m, t) => out.edges.extend(m.or(t).filter(|_| was.is_none() || answered.get(&groups[&id]) == Some(&t.is_some())).cloned()),
        }
    }
    // Both drew a road between the same two points: one of them.
    let mut pairs: HashMap<(u64, u64), usize> = HashMap::new();
    let mut edges: Vec<NetEdge> = Vec::new();
    for e in std::mem::take(&mut out.edges).into_iter().filter(|e| e.a != e.b) {
        let Some(&k) = pairs.get(&(e.a.min(e.b), e.a.max(e.b))) else {
            pairs.insert((e.a.min(e.b), e.a.max(e.b)), edges.len());
            edges.push(e);
            continue;
        };
        let first = &edges[k];
        let same = NetEdge { id: first.id, a: first.a, b: first.b, part_of: first.part_of, ..e.clone() } == *first;
        if !same && asking.theirs(about(first, ConflictKind::Changed)) == me.contains_key(&first.id) {
            edges[k] = e;
        }
    }
    out.edges = edges;
    // The points and junctions the roads need, also where the other person deleted them.
    let used: BTreeSet<u64> = out.edges.iter().flat_map(|e| [e.a, e.b]).collect();
    let alive: HashSet<u64> = out.edges.iter().map(|e| e.id).collect();
    for id in used {
        let mut n = match (mn.get(&id).copied(), tn.get(&id).copied()) {
            (Some(m), Some(t)) => merge_one(bn.get(&id).copied(), m, t, || {
                let road = at.get(&id).filter(|l| l.len() <= 2).and_then(|l| be.get(&l[0]));
                asking.theirs(match road {
                    Some(e) => Question { at: m.pos, ..about(e, ConflictKind::Changed) },
                    None => Question { id, kind: ConflictKind::Changed, road: None, at: m.pos },
                })
            }),
            (m, t) => match m.or(t) {
                Some(n) => n.clone(),
                None => continue,
            },
        };
        n.corners.retain(|c| alive.contains(&c.a) && alive.contains(&c.b));
        out.nodes.push(n);
    }
    out
}

/// One road part or node, field by field; `theirs` says whose fields stay when both changed them.
fn merge_one<T: Clone + PartialEq + Serialize + DeserializeOwned>(base: Option<&T>, m: &T, t: &T, theirs: impl FnOnce() -> bool) -> T {
    if m == t || base == Some(t) {
        return m.clone();
    }
    if base == Some(m) {
        return t.clone();
    }
    let map = |v: Option<&T>| match v.map(serde_json::to_value) {
        Some(Ok(Value::Object(o))) => o,
        _ => Map::new(),
    };
    let (b, mut out, t_map) = (map(base), map(Some(m)), map(Some(t)));
    let mut clash = Vec::new();
    // What is as usual is not written, so a field may be missing on any side.
    for k in b.keys().chain(out.keys()).chain(t_map.keys()).cloned().collect::<BTreeSet<String>>() {
        let (bv, mv, tv) = (b.get(&k), out.get(&k), t_map.get(&k));
        if tv == bv || tv == mv {
            continue;
        }
        if mv == bv {
            put(&mut out, k, tv.cloned());
        } else if let Some(l) = merge_items(&k, bv, mv, tv) {
            put(&mut out, k, (!l.is_empty()).then_some(Value::Array(l)));
        } else {
            clash.push(k);
        }
    }
    if !clash.is_empty() && theirs() {
        for k in clash {
            let v = t_map.get(&k).cloned();
            put(&mut out, k, v);
        }
    }
    serde_json::from_value(Value::Object(out)).unwrap_or_else(|_| m.clone())
}

fn put(o: &mut Map<String, Value>, k: String, v: Option<Value>) {
    match v {
        Some(v) => o.insert(k, v),
        None => o.remove(&k),
    };
}

/// Markings, signs and corners, of which both may add their own. Nothing when both changed
/// the same one.
fn merge_items(field: &str, b: Option<&Value>, m: Option<&Value>, t: Option<&Value>) -> Option<Vec<Value>> {
    if !matches!(field, "marks" | "signs_a" | "signs_b" | "corners") {
        return None;
    }
    let list = |v: Option<&Value>| v.and_then(Value::as_array).cloned().unwrap_or_default();
    let (b, m, t) = (list(b), list(m), list(t));
    let new = |l: &[Value]| l.iter().filter(|v| !b.contains(v)).cloned().collect::<Vec<_>>();
    let (added_m, added_t) = (new(&m), new(&t));
    let both = b.iter().any(|v| !m.contains(v) && !t.contains(v));
    let corner = |v: &Value| (v["a"].as_u64().min(v["b"].as_u64()), v["a"].as_u64().max(v["b"].as_u64()));
    if both && !(added_m.is_empty() && added_t.is_empty()) || field == "corners" && added_t.iter().any(|t| added_m.iter().any(|m| corner(m) == corner(t))) {
        return None;
    }
    let mut out: Vec<Value> = m.into_iter().filter(|v| !b.contains(v) || t.contains(v)).collect();
    out.extend(added_t.into_iter().filter(|v| !added_m.contains(v)));
    Some(out)
}
