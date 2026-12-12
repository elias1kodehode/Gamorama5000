//! Dynamic tree port from 009A.2C and 009A.2D.0.
use super::super::{
    PhysicsError,
    geometry::{Aabb, Vec2},
    storage::LocalId,
};
use super::{Limits, MAX_COLLIDERS, reserve_bounded};

pub(super) const NONE: u32 = u32::MAX;
const MAX_NODES: usize = 2 * MAX_COLLIDERS - 1;
const MAX_HEIGHT: u32 = 32;
const WORLD_BOUND: f64 = 1_100_000.0;
const SHRINK_FACTOR: f64 = 4.0;
pub(super) const MAX_STACK: usize = 4 * MAX_HEIGHT as usize + 8;

#[derive(Clone, Copy)]
struct TreeSettings {
    margin: f64,
    relative: f64,
}

impl TreeSettings {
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

    fn valid(self) -> bool {
        self.min.finite()
            && self.max.finite()
            && self.min.max_abs() <= WORLD_BOUND
            && self.max.max_abs() <= WORLD_BOUND
            && self.min.x < self.max.x
            && self.min.y < self.max.y
    }

    fn fatten(self, settings: TreeSettings) -> Result<Self, PhysicsError> {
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
            Err(PhysicsError::CollisionIntegrity("invalid fat bounds"))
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
    Leaf(LocalId),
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

#[derive(Clone, Copy)]
pub(super) struct BulkLeaf {
    center: Vec2,
    id: LocalId,
    node: u32,
}

impl BulkLeaf {
    pub(super) fn node(self) -> u32 {
        self.node
    }
}

impl Node {
    fn leaf(bounds: Bounds, id: LocalId) -> Self {
        Self {
            bounds,
            parent: NONE,
            height: 0,
            kind: Kind::Leaf(id),
        }
    }

    fn children(self) -> [u32; 2] {
        match self.kind {
            Kind::Branch(children) => children,
            _ => unreachable!("expected branch"),
        }
    }
}

pub(super) struct Tree {
    settings: TreeSettings,
    nodes: Vec<Node>,
    root: u32,
    free_head: u32,
    free_count: usize,
    pending: Vec<[u32; 2]>,
}

impl Default for Tree {
    fn default() -> Self {
        Self {
            settings: TreeSettings {
                margin: 0.1,
                relative: 0.05,
            },
            nodes: Vec::new(),
            root: NONE,
            free_head: NONE,
            free_count: 0,
            pending: Vec::new(),
        }
    }
}

#[derive(Default)]
pub(super) struct Traversal {
    pub(super) visits: u64,
    pub(super) raw: u64,
    pub(super) peak: usize,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Update {
    Retained,
    Escaped,
    Shrunk,
}

impl Tree {
    pub(super) fn reset_bulk(&mut self) {
        self.nodes.clear();
        self.root = NONE;
        self.free_head = NONE;
        self.free_count = 0;
        self.pending.clear();
    }

    /// Walk one shape through the existing hierarchy with a private DFS stack.
    pub(super) fn search(
        &self,
        limit: usize,
        intersects: impl Fn(Vec2, Vec2) -> bool,
        mut leaf: impl FnMut(LocalId) -> Result<(), PhysicsError>,
    ) -> Result<usize, PhysicsError> {
        if self.root == NONE {
            return Ok(0);
        }
        let mut stack = [NONE; MAX_HEIGHT as usize + 1];
        stack[0] = self.root;
        let mut len = 1;
        let mut visits = 0;
        while len != 0 {
            len -= 1;
            visits += 1;
            if visits > limit {
                return Err(PhysicsError::QueryLimit("tree visits"));
            }
            let node = self.node(stack[len]);
            if !intersects(node.bounds.min, node.bounds.max) {
                continue;
            }
            match node.kind {
                Kind::Leaf(id) => leaf(id)?,
                Kind::Branch(children) => {
                    let slots = stack
                        .get_mut(len..len + 2)
                        .ok_or(PhysicsError::QueryLimit("tree stack"))?;
                    slots.copy_from_slice(&children);
                    len += 2;
                }
                Kind::Free(_) => {
                    return Err(PhysicsError::CollisionIntegrity(
                        "query encountered a free tree node",
                    ));
                }
            }
        }
        Ok(visits)
    }

    pub(super) fn reserve_bulk(&mut self, count: usize) -> Result<(), PhysicsError> {
        self.reserve_nodes(count * 2 - 1)
    }

    pub(super) fn add_bulk_leaf(
        &mut self,
        id: LocalId,
        tight: Aabb,
    ) -> Result<BulkLeaf, PhysicsError> {
        let fat = Bounds::from(tight).fatten(self.settings)?;
        Ok(BulkLeaf {
            center: (fat.min + fat.max) * 0.5,
            id,
            node: self.allocate(Node::leaf(fat, id)),
        })
    }

    pub(super) fn finish_bulk(&mut self, order: &mut [BulkLeaf]) {
        self.root = self.spatial_subtree(order);
    }

    pub(super) fn insert(&mut self, id: LocalId, tight: Aabb) -> Result<u32, PhysicsError> {
        let fat = Bounds::from(tight).fatten(self.settings)?;
        self.reserve_nodes(if self.root == NONE { 1 } else { 2 })?;
        let leaf = self.allocate(Node::leaf(fat, id));
        self.attach(leaf)?;
        Ok(leaf)
    }

    fn leaf(&self, index: u32, id: LocalId) -> Result<Node, PhysicsError> {
        self.nodes
            .get(index as usize)
            .copied()
            .filter(|node| node.kind == Kind::Leaf(id))
            .ok_or(PhysicsError::CollisionIntegrity("stale tree leaf"))
    }

    pub(super) fn remove(&mut self, index: u32, id: LocalId) -> Result<(), PhysicsError> {
        self.leaf(index, id)?;
        self.detach(index)?;
        self.release(index);
        Ok(())
    }

    pub(super) fn update(
        &mut self,
        index: u32,
        id: LocalId,
        bounds: Aabb,
    ) -> Result<Update, PhysicsError> {
        let old = self.leaf(index, id)?.bounds;
        let tight = Bounds::from(bounds);
        let contained = old.contains(tight);
        if contained && !old.excessively_large(tight, self.settings) {
            return Ok(Update::Retained);
        }
        let fat = tight.fatten(self.settings)?;
        self.detach(index)?;
        self.nodes[index as usize].bounds = fat;
        self.attach(index)?;
        Ok(if contained {
            Update::Shrunk
        } else {
            Update::Escaped
        })
    }

    pub(super) fn traverse(
        &mut self,
        limits: Limits,
        mut emit: impl FnMut(LocalId, LocalId) -> Result<(), PhysicsError>,
    ) -> Result<Traversal, PhysicsError> {
        let mut stats = Traversal::default();
        self.pending.clear();
        if self.root == NONE {
            return Ok(stats);
        }
        reserve_bounded(
            &mut self.pending,
            MAX_STACK,
            MAX_STACK,
            "tree traversal scratch",
        )?;
        self.push(&[[self.root, self.root]])?;
        stats.peak = 1;
        while let Some([a_id, b_id]) = self.pending.pop() {
            if stats.visits == limits.visits {
                return Err(PhysicsError::CollisionLimit("tree node visits"));
            }
            stats.visits += 1;
            let a = self.node(a_id);
            if a_id == b_id {
                if let Kind::Branch([left, right]) = a.kind {
                    self.push(&[[right, right], [left, right], [left, left]])?;
                }
            } else {
                let b = self.node(b_id);
                if !a.bounds.overlaps(b.bounds) {
                    continue;
                }
                if let (Kind::Leaf(i), Kind::Leaf(j)) = (a.kind, b.kind) {
                    if stats.raw == limits.raw {
                        return Err(PhysicsError::CollisionLimit("raw leaf encounters"));
                    }
                    stats.raw += 1;
                    emit(i, j)?;
                } else if a.height >= b.height {
                    let [left, right] = a.children();
                    self.push(&[[right, b_id], [left, b_id]])?;
                } else {
                    let [left, right] = b.children();
                    self.push(&[[a_id, right], [a_id, left]])?;
                }
            }
            stats.peak = stats.peak.max(self.pending.len());
        }
        Ok(stats)
    }

    fn push(&mut self, tasks: &[[u32; 2]]) -> Result<(), PhysicsError> {
        if self.pending.len() + tasks.len() > MAX_STACK {
            return Err(PhysicsError::CollisionLimit("tree traversal scratch"));
        }
        self.pending.extend_from_slice(tasks);
        Ok(())
    }

    pub(super) fn height(&self) -> u32 {
        if self.root == NONE {
            0
        } else {
            self.node(self.root).height
        }
    }

    pub(super) fn node_slots(&self) -> usize {
        self.nodes.len()
    }
    pub(super) fn live_nodes(&self) -> usize {
        self.nodes.len() - self.free_count
    }
    pub(super) fn reserved_bytes(&self) -> usize {
        self.nodes.capacity() * std::mem::size_of::<Node>()
    }
    pub(super) fn live_bytes(&self) -> usize {
        self.live_nodes() * std::mem::size_of::<Node>()
    }
    pub(super) fn scratch_bytes(&self) -> usize {
        self.pending.capacity() * std::mem::size_of::<[u32; 2]>()
    }

    fn node(&self, index: u32) -> Node {
        self.nodes[index as usize]
    }

    fn reserve_nodes(&mut self, additional: usize) -> Result<(), PhysicsError> {
        let requested = self
            .nodes
            .len()
            .checked_add(additional.saturating_sub(self.free_count))
            .ok_or(PhysicsError::CollisionLimit("tree nodes"))?;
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

        pivot
    }

    fn repair(&mut self, mut index: u32) -> Result<(), PhysicsError> {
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
        Err(PhysicsError::CollisionLimit("tree maintenance depth"))
    }

    fn choose_sibling(&mut self, bounds: Bounds) -> Result<u32, PhysicsError> {
        let mut index = self.root;
        for _ in 0..=MAX_HEIGHT {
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
        Err(PhysicsError::CollisionLimit("tree insertion depth"))
    }

    fn attach(&mut self, leaf: u32) -> Result<(), PhysicsError> {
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

    fn detach(&mut self, leaf: u32) -> Result<(), PhysicsError> {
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

    // Each call halves a nonempty slice. At the 100k live cap the
    // recursion has no more than 18 frames including the leaf.
    fn spatial_subtree(&mut self, order: &mut [BulkLeaf]) -> u32 {
        if order.len() == 1 {
            return order[0].node;
        }
        let mut low = order[0].center;
        let mut high = low;
        for leaf in &order[1..] {
            let c = leaf.center;
            low.x = low.x.min(c.x);
            low.y = low.y.min(c.y);
            high.x = high.x.max(c.x);
            high.y = high.y.max(c.y);
        }
        let spread = high - low;
        let axis = usize::from(spread.y > spread.x);
        let median = order.len() / 2;
        order.select_nth_unstable_by(median, |a, b| {
            a.center
                .component(axis)
                .total_cmp(&b.center.component(axis))
                .then_with(|| a.id.cmp(&b.id))
        });
        let (left, right) = order.split_at_mut(median);
        let children = [self.spatial_subtree(left), self.spatial_subtree(right)];
        let [a, b] = children.map(|child| self.node(child));
        let branch = self.allocate(Node {
            bounds: a.bounds.union(b.bounds),
            height: 1 + a.height.max(b.height),
            parent: NONE,
            kind: Kind::Branch(children),
        });
        for child in children {
            self.nodes[child as usize].parent = branch;
        }
        branch
    }
}

#[cfg(any(test, feature = "profiling"))]
impl Tree {
    pub(super) fn validate(
        &self,
        expected_leaves: usize,
        mut leaf: impl FnMut(LocalId, u32) -> Result<Aabb, PhysicsError>,
    ) -> Result<(), PhysicsError> {
        let bad = || PhysicsError::CollisionIntegrity("tree reachability, balance or bounds");
        let mut reached = Vec::new();
        reached.try_reserve_exact(self.nodes.len())?;
        reached.resize(self.nodes.len(), false);
        let mut stack = Vec::new();
        stack.try_reserve_exact(MAX_STACK)?;
        if self.root != NONE {
            stack.push((self.root, NONE));
        }
        let mut leaves = 0;
        let mut branches = 0;
        while let Some((index, parent)) = stack.pop() {
            let node = self.nodes.get(index as usize).ok_or_else(bad)?;
            if std::mem::replace(&mut reached[index as usize], true)
                || node.parent != parent
                || node.height > MAX_HEIGHT
                || !node.bounds.valid()
            {
                return Err(bad());
            }
            match node.kind {
                Kind::Leaf(id) => {
                    leaves += 1;
                    if node.height != 0 || !node.bounds.contains(leaf(id, index)?.into()) {
                        return Err(bad());
                    }
                }
                Kind::Branch(children) => {
                    branches += 1;
                    let [a, b] = children.map(|c| self.nodes.get(c as usize));
                    let (Some(a), Some(b)) = (a, b) else {
                        return Err(bad());
                    };
                    if a.height >= MAX_HEIGHT
                        || b.height >= MAX_HEIGHT
                        || node.height != 1 + a.height.max(b.height)
                        || a.height.abs_diff(b.height) > 1
                        || node.bounds != a.bounds.union(b.bounds)
                        || stack.len() + 2 > MAX_STACK
                    {
                        return Err(bad());
                    }
                    stack.extend(children.map(|child| (child, index)));
                }
                Kind::Free(_) => return Err(bad()),
            }
        }
        let mut free = self.free_head;
        let mut free_count = 0;
        while free != NONE {
            let node = self.nodes.get(free as usize).ok_or_else(bad)?;
            if std::mem::replace(&mut reached[free as usize], true) || node.parent != NONE {
                return Err(bad());
            }
            let Kind::Free(next) = node.kind else {
                return Err(bad());
            };
            free = next;
            free_count += 1;
        }
        if leaves != expected_leaves
            || branches != leaves.saturating_sub(1)
            || free_count != self.free_count
            || reached.contains(&false)
        {
            return Err(bad());
        }
        Ok(())
    }
}
