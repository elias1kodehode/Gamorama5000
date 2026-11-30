use super::{Bounds, Error, Kind, MAX_LIVE, NONE, Node, Proxy, Store, Tree, reserve_bounded};

impl Tree {
    /// Build one balanced hierarchy. Subsequent updates use the same
    /// incremental paths as the sequential builder.
    pub(super) fn build_spatial(&mut self, initial: &[Proxy]) -> Result<(), Error> {
        let Some(last_slot) = initial.iter().map(|proxy| proxy.id.slot as usize).max() else {
            return Ok(());
        };
        if last_slot >= MAX_LIVE {
            return Err(Error::Limit("tree collider lookup"));
        }
        self.store = Store::build(initial)?;
        let slots = last_slot + 1;
        reserve_bounded(
            &mut self.leaf_by_slot,
            slots,
            MAX_LIVE,
            "tree collider lookup",
        )?;
        self.leaf_by_slot.resize(slots, NONE);
        let mut order = Vec::new();
        order
            .try_reserve_exact(initial.len())
            .map_err(|_| Error::Allocation)?;
        for (index, proxy) in initial.iter().enumerate() {
            let fat = Bounds::from(proxy.bounds).fatten(self.settings)?;
            let leaf = self.allocate(Node::leaf(fat, index));
            self.leaf_by_slot[proxy.id.slot as usize] = leaf;
            order.push(leaf);
        }
        self.root = self.spatial_subtree(&mut order);
        self.work.inserts = initial.len() as u64;
        Ok(())
    }

    // Each call halves a nonempty slice. At the 100k live cap the
    // recursion has no more than 18 frames including the leaf.
    fn spatial_subtree(&mut self, order: &mut [u32]) -> u32 {
        if order.len() == 1 {
            return order[0];
        }
        let center = |leaf| {
            let bounds = self.node(leaf).bounds;
            (bounds.min + bounds.max) * 0.5
        };
        let mut low = center(order[0]);
        let mut high = low;
        for &leaf in &order[1..] {
            let c = center(leaf);
            low.x = low.x.min(c.x);
            low.y = low.y.min(c.y);
            high.x = high.x.max(c.x);
            high.y = high.y.max(c.y);
        }
        let spread = high - low;
        let axis = usize::from(spread.y > spread.x);
        let median = order.len() / 2;
        order.select_nth_unstable_by(median, |&a, &b| {
            let id = |leaf| match self.node(leaf).kind {
                Kind::Leaf(dense) => self.store.proxies[dense as usize].id,
                _ => unreachable!("build order contains only leaves"),
            };
            center(a)
                .component(axis)
                .total_cmp(&center(b).component(axis))
                .then_with(|| id(a).cmp(&id(b)))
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
