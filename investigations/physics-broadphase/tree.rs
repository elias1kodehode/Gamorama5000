use std::mem::size_of;

use crate::contract::{
    Candidate, Change, ColliderId, Counts, Deadline, Error, MAX_LIVE, MAX_RAW, Memory, Output,
    Proxy, reserve_bounded,
};
use crate::math::Vec2;
use crate::shapes::Aabb;
use crate::state::State;
use crate::store::{Store, filter};

#[path = "tree_checks.rs"]
mod checks;

#[path = "tree_spatial.rs"]
mod spatial;

#[cfg(test)]
#[path = "tree_tests.rs"]
mod tests;

const NONE: u32 = u32::MAX;
const MAX_NODES: usize = 2 * MAX_LIVE - 1;
const MAX_HEIGHT: u32 = 32;
const MAX_VISITS: u64 = 20_000_000;
const MAX_STACK: usize = 4 * MAX_HEIGHT as usize + 8;
const WORLD_BOUND: f64 = 1_100_000.0;
const SHRINK_FACTOR: f64 = 4.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BuildPolicy {
    #[default]
    Baseline,
    Spatial,
}

impl BuildPolicy {
    pub fn name(self) -> &'static str {
        match self {
            Self::Baseline => "baseline",
            Self::Spatial => "spatial",
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct TreeSettings {
    pub margin: f64,
    pub relative: f64,
    pub build: BuildPolicy,
}

impl Default for TreeSettings {
    fn default() -> Self {
        Self {
            margin: 0.10,
            relative: 0.05,
            build: BuildPolicy::Baseline,
        }
    }
}

impl TreeSettings {
    pub fn validate(self) -> Result<(), Error> {
        if !(0.0..=32.0).contains(&self.margin) {
            return Err(Error::BadConfig("tree margin must be finite in 0..=32 m"));
        }
        if !(0.0..=1.0).contains(&self.relative) {
            return Err(Error::BadConfig(
                "tree relative margin must be finite in 0..=1",
            ));
        }
        Ok(())
    }

    fn padding(self, width: f64) -> f64 {
        self.relative.mul_add(width, self.margin)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Bounds {
    min: Vec2,
    max: Vec2,
}

impl From<Aabb> for Bounds {
    fn from(tight: Aabb) -> Self {
        Self {
            min: tight.min(),
            max: tight.max(),
        }
    }
}

impl Bounds {
    fn union(self, other: Self) -> Self {
        Self {
            min: Vec2::new(self.min.x.min(other.min.x), self.min.y.min(other.min.y)),
            max: Vec2::new(self.max.x.max(other.max.x), self.max.y.max(other.max.y)),
        }
    }

    fn contains(self, other: Self) -> bool {
        self.min.x <= other.min.x
            && self.min.y <= other.min.y
            && other.max.x <= self.max.x
            && other.max.y <= self.max.y
    }

    fn overlaps(self, other: Self) -> bool {
        self.min.x <= other.max.x
            && other.min.x <= self.max.x
            && self.min.y <= other.max.y
            && other.min.y <= self.max.y
    }

    fn perimeter(self) -> f64 {
        let span = self.max - self.min;
        2.0 * (span.x + span.y)
    }

    fn overlap_fraction(self, other: Self) -> f64 {
        let overlap_x = self.max.x.min(other.max.x) - self.min.x.max(other.min.x);
        let overlap_y = self.max.y.min(other.max.y) - self.min.y.max(other.min.y);
        let a = self.max - self.min;
        let b = other.max - other.min;
        overlap_x.max(0.0) * overlap_y.max(0.0) / (a.x * a.y).min(b.x * b.y)
    }

    fn valid(self) -> bool {
        self.min.finite()
            && self.max.finite()
            && self.min.max_abs() <= WORLD_BOUND
            && self.max.max_abs() <= WORLD_BOUND
            && self.min.x < self.max.x
            && self.min.y < self.max.y
    }

    fn fatten(self, settings: TreeSettings) -> Result<Self, Error> {
        let expand = |low: f64, high: f64| {
            let pad = settings.padding(high - low);
            if pad == 0.0 {
                (low, high)
            } else {
                ((low - pad).next_down(), (high + pad).next_up())
            }
        };
        let (x0, x1) = expand(self.min.x, self.max.x);
        let (y0, y1) = expand(self.min.y, self.max.y);
        let result = Self {
            min: Vec2::new(x0, y0),
            max: Vec2::new(x1, y1),
        };
        if result.valid() && result.contains(self) {
            Ok(result)
        } else {
            Err(Error::Integrity("invalid fat bounds"))
        }
    }

    fn excessively_large(self, tight: Self, settings: TreeSettings) -> bool {
        let limit = |span: f64| SHRINK_FACTOR * (span + 2.0 * settings.padding(span));
        let old = self.max - self.min;
        let span = tight.max - tight.min;
        old.x > limit(span.x) || old.y > limit(span.y)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Leaf(u32),
    Branch([u32; 2]),
    Free(u32),
}

#[derive(Clone, Copy)]
struct Node {
    bounds: Bounds,
    parent: u32,
    height: u32,
    kind: Kind,
}

impl Node {
    fn leaf(bounds: Bounds, index: usize) -> Self {
        Self {
            bounds,
            parent: NONE,
            height: 0,
            kind: Kind::Leaf(index as u32),
        }
    }

    fn children(self) -> [u32; 2] {
        match self.kind {
            Kind::Branch(children) => children,
            _ => unreachable!("expected branch"),
        }
    }
}

#[derive(Default)]
struct Work {
    inserts: u64,
    removes: u64,
    retained: u64,
    escaped: u64,
    shrunk: u64,
    rotations: u64,
    refits: u64,
    sibling_visits: u64,
}

pub struct Tree {
    settings: TreeSettings,
    store: Store,
    nodes: Vec<Node>,
    leaf_by_slot: Vec<u32>,
    root: u32,
    free_head: u32,
    free_count: usize,
    pending: Vec<[u32; 2]>,
    work: Work,
    diagnostics: [(&'static str, u64); 24],
}

impl Tree {
    fn new(settings: TreeSettings) -> Self {
        Self {
            settings,
            store: Store::default(),
            nodes: Vec::new(),
            leaf_by_slot: Vec::new(),
            root: NONE,
            free_head: NONE,
            free_count: 0,
            pending: Vec::new(),
            work: Work::default(),
            diagnostics: [("", 0); 24],
        }
    }

    fn node(&self, index: u32) -> Node {
        self.nodes[index as usize]
    }

    fn reserve_nodes(&mut self, additional: usize) -> Result<(), Error> {
        let requested = self
            .nodes
            .len()
            .checked_add(additional.saturating_sub(self.free_count))
            .ok_or(Error::Limit("tree nodes"))?;
        reserve_bounded(&mut self.nodes, requested, MAX_NODES, "tree nodes")
    }

    fn allocate(&mut self, node: Node) -> u32 {
        if self.free_head == NONE {
            let index = self.nodes.len() as u32;
            self.nodes.push(node); // Capacity is preflighted or a parent was just released.
            index
        } else {
            let index = self.free_head;
            let Kind::Free(next) = self.node(index).kind else {
                unreachable!("free head")
            };
            self.free_head = next;
            self.free_count -= 1;
            self.nodes[index as usize] = node;
            index
        }
    }

    fn release(&mut self, index: u32) {
        self.nodes[index as usize].kind = Kind::Free(self.free_head);
        self.nodes[index as usize].parent = NONE;
        self.free_head = index;
        self.free_count += 1;
    }

    fn replace_subtree(&mut self, old: u32, new: u32) {
        let parent = self.node(old).parent;
        if parent == NONE {
            self.root = new;
        } else {
            let mut children = self.node(parent).children();
            let side = usize::from(children[1] == old);
            debug_assert_eq!(children[side], old);
            children[side] = new;
            self.nodes[parent as usize].kind = Kind::Branch(children);
        }
        self.nodes[new as usize].parent = parent;
    }

    fn refit(&mut self, index: u32) {
        let [a, b] = self.node(index).children().map(|id| self.node(id));
        let node = &mut self.nodes[index as usize];
        node.bounds = a.bounds.union(b.bounds);
        node.height = 1 + a.height.max(b.height);
        self.work.refits += 1;
    }

    /// Promote the child on side, moving its inner subtree to the old root.
    fn rotate(&mut self, index: u32, side: usize) -> u32 {
        let mut children = self.node(index).children();
        let pivot = children[side];
        let mut grandchildren = self.node(pivot).children();
        let inner = grandchildren[1 - side];
        self.replace_subtree(index, pivot);
        grandchildren[1 - side] = index;
        children[side] = inner;
        self.nodes[pivot as usize].kind = Kind::Branch(grandchildren);
        self.nodes[index as usize].kind = Kind::Branch(children);
        self.nodes[index as usize].parent = pivot;
        self.nodes[inner as usize].parent = index;
        self.refit(index);
        self.refit(pivot);
        self.work.rotations += 1;
        pivot
    }

    fn repair(&mut self, mut index: u32) -> Result<(), Error> {
        for _ in 0..=MAX_HEIGHT {
            if index == NONE {
                return Ok(());
            }
            self.refit(index);
            let children = self.node(index).children();
            let height = children.map(|child| self.node(child).height);
            if height[0].abs_diff(height[1]) > 1 {
                let side = usize::from(height[1] > height[0]);
                let [outer, inner] = if side == 0 {
                    self.node(children[0]).children()
                } else {
                    let [inner, outer] = self.node(children[1]).children();
                    [outer, inner]
                };
                if self.node(inner).height > self.node(outer).height {
                    self.rotate(children[side], 1 - side);
                }
                index = self.rotate(index, side);
            }
            index = self.node(index).parent;
        }
        Err(Error::Limit("tree maintenance depth"))
    }

    fn choose_sibling(&mut self, bounds: Bounds) -> Result<u32, Error> {
        let mut index = self.root;
        for _ in 0..=MAX_HEIGHT {
            self.work.sibling_visits += 1;
            let Kind::Branch(children) = self.node(index).kind else {
                return Ok(index);
            };
            let score = |child| {
                let child_node = self.node(child);
                let merged = child_node.bounds.union(bounds).perimeter();
                if child_node.height == 0 {
                    merged
                } else {
                    merged - child_node.bounds.perimeter()
                }
            };
            let [a, b] = children;
            let choice = score(a)
                .total_cmp(&score(b))
                .then_with(|| self.node(a).height.cmp(&self.node(b).height))
                .then(a.cmp(&b));
            index = if choice.is_gt() { b } else { a };
        }
        Err(Error::Limit("tree insertion depth"))
    }

    fn attach(&mut self, leaf: u32) -> Result<(), Error> {
        if self.root == NONE {
            self.root = leaf;
            return Ok(());
        }
        let bounds = self.node(leaf).bounds;
        let sibling = self.choose_sibling(bounds)?;
        let parent = self.allocate(Node {
            bounds: bounds.union(self.node(sibling).bounds),
            parent: NONE,
            height: 1,
            kind: Kind::Branch([sibling, leaf]),
        });
        self.replace_subtree(sibling, parent);
        self.nodes[sibling as usize].parent = parent;
        self.nodes[leaf as usize].parent = parent;
        self.repair(self.node(parent).parent)
    }

    fn detach(&mut self, leaf: u32) -> Result<(), Error> {
        let parent = self.node(leaf).parent;
        if parent == NONE {
            self.root = NONE;
            return Ok(());
        }
        let children = self.node(parent).children();
        let sibling = children[usize::from(children[0] == leaf)];
        let grandparent = self.node(parent).parent;
        self.replace_subtree(parent, sibling);
        self.nodes[leaf as usize].parent = NONE;
        self.release(parent);
        self.repair(grandparent)
    }

    fn insert(&mut self, proxy: Proxy) -> Result<(), Error> {
        let slot = proxy.id.slot as usize;
        if self
            .leaf_by_slot
            .get(slot)
            .is_some_and(|&leaf| leaf != NONE)
        {
            return Err(Error::UnexpectedInsert(proxy.id));
        }
        if slot >= MAX_LIVE {
            return Err(Error::Limit("tree collider lookup"));
        }
        let bounds = Bounds::from(proxy.bounds).fatten(self.settings)?;
        self.reserve_nodes(if self.root == NONE { 1 } else { 2 })?;
        reserve_bounded(
            &mut self.leaf_by_slot,
            slot + 1,
            MAX_LIVE,
            "tree collider lookup",
        )?;
        if slot >= self.leaf_by_slot.len() {
            self.leaf_by_slot.resize(slot + 1, NONE);
        }
        let index = self.store.proxies.len();
        self.store.apply(Change::Insert(proxy))?;
        let leaf = self.allocate(Node::leaf(bounds, index));
        self.leaf_by_slot[slot] = leaf;
        self.attach(leaf)?;
        self.work.inserts += 1;
        Ok(())
    }

    fn remove(&mut self, id: ColliderId) -> Result<(), Error> {
        let index = self.store.index(id)?;
        let leaf = self.leaf_by_slot[id.slot as usize];
        self.detach(leaf)?;
        self.release(leaf);
        self.leaf_by_slot[id.slot as usize] = NONE;
        self.store.apply(Change::Remove(id))?;
        if let Some(proxy) = self.store.proxies.get(index) {
            let moved = self.leaf_by_slot[proxy.id.slot as usize];
            self.nodes[moved as usize].kind = Kind::Leaf(index as u32);
        }
        self.work.removes += 1;
        Ok(())
    }
}

#[derive(Default)]
struct Traversal {
    visits: u64,
    pruned: u64,
    peak: usize,
}

#[derive(Clone, Copy)]
struct Limits {
    visits: u64,
    raw: u64,
    stack: usize,
}

const LIMITS: Limits = Limits {
    visits: MAX_VISITS,
    raw: MAX_RAW,
    stack: MAX_STACK,
};

impl Tree {
    fn bounds_update(&mut self, id: ColliderId, bounds: Aabb) -> Result<(), Error> {
        let index = self.store.index(id)?;
        if self.store.proxies[index].bounds == bounds {
            return Ok(());
        }
        let leaf = self.leaf_by_slot[id.slot as usize];
        let tight = Bounds::from(bounds);
        let current = self.node(leaf).bounds;
        let contained = current.contains(tight);
        if contained && !current.excessively_large(tight, self.settings) {
            self.store.proxies[index].bounds = bounds;
            self.work.retained += 1;
            return Ok(());
        }
        let updated = tight.fatten(self.settings)?;
        self.detach(leaf)?;
        self.nodes[leaf as usize].bounds = updated;
        self.attach(leaf)?;
        self.store.proxies[index].bounds = bounds;
        if contained {
            self.work.shrunk += 1;
        } else {
            self.work.escaped += 1;
        }
        Ok(())
    }

    fn traverse(
        &mut self,
        output: &mut Output,
        deadline: &Deadline,
        limits: Limits,
    ) -> Result<(Counts, Traversal), Error> {
        let mut stats = Traversal::default();
        let mut counts = Counts {
            ineligible: Some(0),
            disjoint: Some(0),
            ..Counts::default()
        };
        self.pending.clear();
        deadline.check()?;
        if self.root == NONE {
            return Ok((counts, stats));
        }
        reserve_bounded(
            &mut self.pending,
            limits.stack,
            MAX_STACK,
            "tree traversal scratch",
        )?;
        self.push(&[[self.root, self.root]], limits.stack)?;
        stats.peak = 1;
        while let Some([a_id, b_id]) = self.pending.pop() {
            if stats.visits == limits.visits {
                return Err(Error::Limit("tree node visits"));
            }
            if stats.visits.is_multiple_of(1024) {
                deadline.check()?;
            }
            stats.visits += 1;
            let a = self.node(a_id);
            if a_id == b_id {
                if let Kind::Branch([left, right]) = a.kind {
                    self.push(&[[right, right], [left, right], [left, left]], limits.stack)?;
                }
            } else {
                let b = self.node(b_id);
                if !a.bounds.overlaps(b.bounds) {
                    stats.pruned += 1;
                } else if let (Kind::Leaf(i), Kind::Leaf(j)) = (a.kind, b.kind) {
                    if counts.raw == limits.raw {
                        return Err(Error::Limit("tree raw encounters"));
                    }
                    counts.raw += 1;
                    filter(
                        self.store.proxies[i as usize],
                        self.store.proxies[j as usize],
                        output,
                        &mut counts,
                    )?;
                } else if a.height >= b.height {
                    let [left, right] = a.children();
                    self.push(&[[right, b_id], [left, b_id]], limits.stack)?;
                } else {
                    let [left, right] = b.children();
                    self.push(&[[a_id, right], [a_id, left]], limits.stack)?;
                }
            }
            stats.peak = stats.peak.max(self.pending.len());
        }
        deadline.check()?;
        Ok((counts, stats))
    }

    fn push(&mut self, pairs: &[[u32; 2]], limit: usize) -> Result<(), Error> {
        if self.pending.len() + pairs.len() > limit {
            return Err(Error::Limit("tree traversal scratch"));
        }
        self.pending.extend_from_slice(pairs);
        Ok(())
    }

    fn publish(&mut self, counts: Counts, traversal: Traversal) {
        let leaves = self.store.proxies.len();
        let height = if self.root == NONE {
            0
        } else {
            self.node(self.root).height
        };
        self.diagnostics = [
            ("tree_leaves", leaves as u64),
            ("tree_internals", leaves.saturating_sub(1) as u64),
            ("tree_height", u64::from(height)),
            ("tree_node_slots", self.nodes.len() as u64),
            ("tree_free_slots", self.free_count as u64),
            ("tree_reserved_nodes", self.nodes.capacity() as u64),
            ("tree_node_size", size_of::<Node>() as u64),
            ("tree_leaf_lookup_len", self.leaf_by_slot.len() as u64),
            (
                "tree_leaf_lookup_capacity",
                self.leaf_by_slot.capacity() as u64,
            ),
            ("tree_node_visits", traversal.visits),
            ("tree_pruned", traversal.pruned),
            ("tree_leaf_encounters", counts.raw),
            ("tree_ineligible", counts.ineligible.unwrap_or(0)),
            ("tree_tight_rejects", counts.disjoint.unwrap_or(0)),
            ("tree_accepted", counts.accepted as u64),
            ("tree_stack_peak", traversal.peak as u64),
            ("tree_inserts_pass", self.work.inserts),
            ("tree_removes_pass", self.work.removes),
            ("tree_retained_pass", self.work.retained),
            ("tree_escaped_pass", self.work.escaped),
            ("tree_shrunk_pass", self.work.shrunk),
            ("tree_rotations_pass", self.work.rotations),
            ("tree_refits_pass", self.work.refits),
            ("tree_sibling_visits_pass", self.work.sibling_visits),
        ];
    }
}

impl Candidate for Tree {
    type Settings = TreeSettings;

    fn configured(initial: &[Proxy], settings: Self::Settings) -> Result<Self, Error> {
        settings.validate()?;
        if initial.len() > MAX_LIVE {
            return Err(Error::Limit("tree live proxies"));
        }
        let mut tree = Self::new(settings);
        let nodes = initial
            .len()
            .checked_mul(2)
            .ok_or(Error::Limit("tree nodes"))?
            .saturating_sub(1);
        tree.reserve_nodes(nodes)?;
        match settings.build {
            BuildPolicy::Baseline => {
                for &proxy in initial {
                    tree.insert(proxy)?;
                }
            }
            BuildPolicy::Spatial => tree.build_spatial(initial)?,
        }
        tree.publish(Counts::default(), Traversal::default());
        Ok(tree)
    }

    fn apply(&mut self, change: Change) -> Result<(), Error> {
        match change {
            Change::Insert(proxy) => self.insert(proxy),
            Change::Remove(id) => self.remove(id),
            Change::Bounds(id, bounds) => self.bounds_update(id, bounds),
            Change::Policy(_, _) => self.store.apply(change).map(|_| ()),
        }
    }

    fn enumerate(&mut self, output: &mut Output, deadline: &Deadline) -> Result<Counts, Error> {
        let (counts, traversal) = self.traverse(output, deadline, LIMITS)?;
        self.publish(counts, traversal);
        Ok(counts)
    }

    fn memory(&self) -> Memory {
        let mut memory = self.store.memory();
        memory.index_live_bytes += (self.nodes.len() - self.free_count) * size_of::<Node>()
            + size_of_val(self.leaf_by_slot.as_slice());
        memory.index_bytes += self.nodes.capacity() * size_of::<Node>()
            + self.leaf_by_slot.capacity() * size_of::<u32>();
        // The pending stack is empty outside a successful enumeration. Its
        // peak live entries are reported separately with tree_stack_peak.
        memory.scratch_bytes = self.pending.capacity() * size_of::<[u32; 2]>();
        memory
    }

    fn validate(&self, state: &State) -> Result<(), Error> {
        checks::validate(self, state)
    }

    fn diagnostics(&self) -> &[(&'static str, u64)] {
        &self.diagnostics
    }

    fn quality(&self) -> impl Iterator<Item = (&'static str, f64)> {
        let (mut perimeters, mut inflation, mut max_inflation, mut max_balance) =
            (0.0, 0.0, 0.0_f64, 0);
        let (mut overlap_sum, mut overlapping, mut internal) = (0.0, 0, 0);
        for node in &self.nodes {
            match node.kind {
                Kind::Free(_) => continue,
                Kind::Leaf(index) => {
                    let tight = Bounds::from(self.store.proxies[index as usize].bounds);
                    let ratio = node.bounds.perimeter() / tight.perimeter();
                    inflation += ratio;
                    max_inflation = max_inflation.max(ratio);
                }
                Kind::Branch([a, b]) => {
                    let (a, b) = (self.node(a), self.node(b));
                    max_balance = max_balance.max(a.height.abs_diff(b.height));
                    let overlap = a.bounds.overlap_fraction(b.bounds);
                    overlap_sum += overlap;
                    overlapping += usize::from(overlap > 0.0);
                    internal += 1;
                }
            }
            perimeters += node.bounds.perimeter();
        }
        let present = self.root != NONE;
        let normalized = if present {
            [
                (
                    "tree_perimeter_ratio",
                    perimeters / self.node(self.root).bounds.perimeter(),
                ),
                (
                    "tree_mean_fat_ratio",
                    inflation / self.store.proxies.len() as f64,
                ),
                ("tree_max_fat_ratio", max_inflation),
                ("tree_max_balance", f64::from(max_balance)),
                (
                    "tree_sibling_overlap_mean",
                    overlap_sum / internal.max(1) as f64,
                ),
                (
                    "tree_sibling_overlap_fraction",
                    overlapping as f64 / internal.max(1) as f64,
                ),
            ]
        } else {
            [("", 0.0); 6]
        };
        normalized.into_iter().filter(move |_| present)
    }
}
