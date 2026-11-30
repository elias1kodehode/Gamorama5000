use super::{Bounds, Kind, MAX_HEIGHT, MAX_LIVE, MAX_NODES, NONE, Tree};
use crate::contract::Error;
use crate::state::State;

pub(super) fn validate(tree: &Tree, authority: &State) -> Result<(), Error> {
    tree.store.validate(authority)?;
    let n = authority.len();
    let nodes = &tree.nodes;
    if nodes.len() > MAX_NODES
        || tree.leaf_by_slot.len() > MAX_LIVE
        || (tree.root == NONE) != (n == 0)
    {
        return Err(Error::Integrity("tree root or storage limit"));
    }
    let mut seen = vec![false; nodes.len()];
    let mut proxy_seen = vec![false; n];
    let mut stack = Vec::new();
    if tree.root != NONE {
        stack.push((tree.root, NONE));
    }
    let (mut leaves, mut internals) = (0, 0);
    while let Some((id, expected_parent)) = stack.pop() {
        let index = id as usize;
        let node = nodes
            .get(index)
            .ok_or(Error::Integrity("tree child index"))?;
        if seen[index] || node.parent != expected_parent {
            return Err(Error::Integrity("tree repeated node or wrong parent"));
        }
        seen[index] = true;
        if !node.bounds.valid() || node.height > MAX_HEIGHT {
            return Err(Error::Integrity("tree node bounds or height limit"));
        }
        match node.kind {
            Kind::Free(_) => return Err(Error::Integrity("tree reachable free node")),
            Kind::Leaf(dense) => {
                let dense = dense as usize;
                let proxy = tree
                    .store
                    .proxies
                    .get(dense)
                    .ok_or(Error::Integrity("tree leaf proxy index"))?;
                if proxy_seen[dense] || tree.leaf_by_slot.get(proxy.id.slot as usize) != Some(&id) {
                    return Err(Error::Integrity("tree duplicate leaf or wrong lookup"));
                }
                if node.height != 0 || !node.bounds.contains(Bounds::from(proxy.bounds)) {
                    return Err(Error::Integrity("tree leaf height or fat containment"));
                }
                proxy_seen[dense] = true;
                leaves += 1;
            }
            Kind::Branch([left, right]) => {
                if left == right {
                    return Err(Error::Integrity("tree duplicate child"));
                }
                let a = nodes
                    .get(left as usize)
                    .ok_or(Error::Integrity("tree child index"))?;
                let b = nodes
                    .get(right as usize)
                    .ok_or(Error::Integrity("tree child index"))?;
                if a.height >= node.height
                    || b.height >= node.height
                    || node.height != 1 + a.height.max(b.height)
                    || a.height.abs_diff(b.height) > 1
                    || node.bounds != a.bounds.union(b.bounds)
                {
                    return Err(Error::Integrity("tree union, height or balance"));
                }
                stack.push((right, id));
                stack.push((left, id));
                internals += 1;
            }
        }
    }
    for (slot, &leaf) in tree.leaf_by_slot.iter().enumerate() {
        if leaf == NONE {
            continue;
        }
        let Some(Kind::Leaf(dense)) = nodes.get(leaf as usize).map(|node| node.kind) else {
            return Err(Error::Integrity("tree lookup leaf missing"));
        };
        if !seen[leaf as usize]
            || tree
                .store
                .proxies
                .get(dense as usize)
                .is_none_or(|p| p.id.slot as usize != slot)
        {
            return Err(Error::Integrity("tree dangling lookup"));
        }
    }
    let mut free = tree.free_head;
    let mut free_count = 0;
    while free != NONE {
        let index = free as usize;
        let node = nodes
            .get(index)
            .ok_or(Error::Integrity("tree free index"))?;
        if seen[index] || node.parent != NONE {
            return Err(Error::Integrity("tree duplicate free node or free parent"));
        }
        let Kind::Free(next) = node.kind else {
            return Err(Error::Integrity("tree free list references live node"));
        };
        seen[index] = true;
        free = next;
        free_count += 1;
    }
    if seen.iter().any(|reached| !reached)
        || leaves != n
        || internals != n.saturating_sub(1)
        || free_count != tree.free_count
        || leaves + internals + free_count != nodes.len()
    {
        return Err(Error::Integrity("tree live/free node accounting"));
    }
    Ok(())
}
