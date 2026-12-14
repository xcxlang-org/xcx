use std::collections::{BTreeMap, BTreeSet};

fn intersect(mut left: usize, mut right: usize, parents: &[Option<usize>], rank: &[usize]) -> usize {
    while left != right {
        while rank[left] > rank[right] {
            left = parents[left].expect("reachable dominator chain");
        }
        while rank[right] > rank[left] {
            right = parents[right].expect("reachable dominator chain");
        }
    }
    left
}

pub fn native_loop_headers(block_starts: &[u32], edges: &[(u32, u32)]) -> Vec<usize> {
    let Some(&entry_offset) = block_starts.iter().min() else { return Vec::new() };
    let offsets: BTreeSet<_> = block_starts.iter().copied()
        .chain(edges.iter().flat_map(|&(from, to)| [from, to])).collect();
    let positions: BTreeMap<_, _> = offsets.iter().copied().enumerate().map(|(index, offset)| (offset, index)).collect();
    let entry = positions[&entry_offset];
    let mut successors = vec![Vec::new(); offsets.len()];
    let mut predecessors = vec![Vec::new(); offsets.len()];
    for &(from, to) in edges {
        let from = positions[&from];
        let to = positions[&to];
        successors[from].push(to);
        predecessors[to].push(from);
    }

    let mut seen = vec![false; offsets.len()];
    let mut order = Vec::new();
    let mut stack = vec![(entry, 0)];
    seen[entry] = true;
    while let Some((node, next)) = stack.last_mut() {
        if let Some(&successor) = successors[*node].get(*next) {
            *next += 1;
            if !seen[successor] {
                seen[successor] = true;
                stack.push((successor, 0));
            }
        } else {
            order.push(*node);
            stack.pop();
        }
    }
    order.reverse();
    let mut rank = vec![usize::MAX; offsets.len()];
    for (index, &node) in order.iter().enumerate() {
        rank[node] = index;
    }
    let mut parents = vec![None; offsets.len()];
    parents[entry] = Some(entry);
    let mut changed = true;
    while changed {
        changed = false;
        for &node in order.iter().skip(1) {
            let mut candidates = predecessors[node].iter().copied().filter(|&parent| parents[parent].is_some());
            let Some(first) = candidates.next() else { continue };
            let parent = candidates.fold(first, |prior, candidate| intersect(prior, candidate, &parents, &rank));
            if parents[node] != Some(parent) {
                parents[node] = Some(parent);
                changed = true;
            }
        }
    }

    let mut headers = BTreeSet::new();
    for &(from_offset, to_offset) in edges {
        let from = positions[&from_offset];
        let to = positions[&to_offset];
        if parents[from].is_none() || parents[to].is_none() { continue; }
        let mut ancestor = from;
        while rank[ancestor] > rank[to] {
            ancestor = parents[ancestor].expect("reachable dominator chain");
        }
        if ancestor == to {
            headers.insert(to_offset as usize);
        }
    }
    headers.into_iter().collect()
}
