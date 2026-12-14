use crate::hir::hir::{HirBranch, HirFunc};

#[derive(Default)]
struct Scope {
    locals: Vec<usize>,
    groups: Vec<usize>,
}

pub(super) fn allocate_locals(func: &HirFunc) -> (usize, Vec<usize>) {
    if func.branch_groups.is_empty() {
        return (func.locals.len(), Vec::new());
    }

    let mut root = Scope::default();
    let mut groups: Vec<Vec<Scope>> = func.branch_groups.iter().map(|group| {
        (0..group.arm_count).map(|_| Scope::default()).collect()
    }).collect();
    for (index, group) in func.branch_groups.iter().enumerate() {
        scope_mut(&mut root, &mut groups, group.parent).groups.push(index);
    }
    for (index, local) in func.locals.iter().enumerate() {
        scope_mut(&mut root, &mut groups, local.branch).locals.push(index);
    }

    let mut slots = vec![0; func.locals.len()];
    let width = allocate_scope(&root, &groups, &mut slots, 0);
    if width == func.locals.len() {
        return (width, Vec::new());
    }

    let mut register_order = vec![None; width];
    let mut next = 0;
    for slot in &mut slots {
        *slot = *register_order[*slot].get_or_insert_with(|| {
            let register = next;
            next += 1;
            register
        });
    }
    (width, slots)
}

fn scope_mut<'a>(root: &'a mut Scope, groups: &'a mut [Vec<Scope>], branch: Option<HirBranch>) -> &'a mut Scope {
    match branch {
        Some(branch) => &mut groups[branch.group][branch.arm],
        None => root,
    }
}

fn allocate_scope(scope: &Scope, groups: &[Vec<Scope>], slots: &mut [usize], mut next: usize) -> usize {
    for &local in &scope.locals {
        slots[local] = next;
        next += 1;
    }
    for &group in &scope.groups {
        let start = next;
        for arm in &groups[group] {
            next = next.max(allocate_scope(arm, groups, slots, start));
        }
    }
    next
}
